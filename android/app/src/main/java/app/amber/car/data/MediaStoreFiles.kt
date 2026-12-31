package app.amber.car.data

import android.content.ContentUris
import android.content.Context
import android.media.MediaScannerConnection
import android.net.Uri
import android.os.Build
import android.provider.MediaStore
import java.io.File
import java.util.Collections
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/** One directory entry as seen through MediaStore.Files (raw listing is not available there). */
data class StoreFile(
    val file: File,
    val size: Long,
    val isDir: Boolean,
    val uri: Uri?,
)

/**
 * MediaStore.Files based fallback for directories the app cannot enumerate with `File.listFiles()`.
 *
 * Some car head units mount the USB stick at a firmware-specific path (e.g. `/mnt/knox`) that only
 * MediaProvider is allowed to read: third-party apps get EACCES on `opendir()` even with "all files
 * access", while the songs still show up in the library because the system media library indexed
 * the volume and Amber lists / plays them through the MediaStore rows. The same rows let the
 * in-app license browser list `.lic` files in that folder, and opening the returned `content://`
 * URI streams the bytes through MediaProvider (which does have read access to the mount).
 */
object MediaStoreFiles {

    /** Raw row returned by MediaStore.Files: absolute path + size + content URI. */
    data class Row(val path: String, val size: Long, val uri: Uri?)

    private const val MAX_ROWS = 6000
    private val scanRequested: MutableSet<String> = Collections.synchronizedSet(HashSet())

    /**
     * Asks the media scanner to index [dir] (and its files) so freshly copied `.lic` files show up
     * in MediaStore.Files. Waits at most [timeoutMs] for the callback; only attempted once per
     * directory per process because some firmwares simply ignore directory scan requests.
     */
    fun requestScan(context: Context, dir: File, timeoutMs: Long = 1200L): Boolean {
        val path = dir.absolutePath
        if (!scanRequested.add(path)) return false
        val latch = CountDownLatch(1)
        val ok = runCatching {
            MediaScannerConnection.scanFile(
                context.applicationContext,
                arrayOf(path),
                null,
            ) { _, _ -> latch.countDown() }
        }.isSuccess
        if (!ok) return false
        runCatching { latch.await(timeoutMs, TimeUnit.MILLISECONDS) }
        return true
    }

    /**
     * Asks the media scanner to index one exact file path. Directory scan requests are ignored on
     * some firmwares, while scanning a single file path is the most widely supported entry point.
     */
    fun scanFile(context: Context, file: File, timeoutMs: Long = 1200L): Boolean {
        val latch = CountDownLatch(1)
        val ok = runCatching {
            MediaScannerConnection.scanFile(
                context.applicationContext,
                arrayOf(file.absolutePath),
                null,
            ) { _, _ -> latch.countDown() }
        }.isSuccess
        if (!ok) return false
        runCatching { latch.await(timeoutMs, TimeUnit.MILLISECONDS) }
        return true
    }

    /**
     * Every MediaStore.Files row whose path is below [dir]. Returns null when the provider could
     * not be queried at all (no media access / broken provider), an empty list when the query
     * worked but nothing under that directory is indexed.
     */
    fun rowsUnder(context: Context, dir: File): List<Row>? {
        val prefix = dir.absolutePath.trimEnd('/')
        if (prefix.isEmpty() || prefix == "/") return null
        val columns = arrayOf(
            MediaStore.Files.FileColumns._ID,
            MediaStore.Files.FileColumns.DATA,
            MediaStore.Files.FileColumns.SIZE,
            MediaStore.Files.FileColumns.MEDIA_TYPE,
        )
        val selection = "${MediaStore.Files.FileColumns.DATA} LIKE ?"
        val args = arrayOf("$prefix/%")
        var anyQuery = false
        val out = LinkedHashMap<String, Row>()
        for (collection in collections(context)) {
            val cursor = runCatching {
                context.contentResolver.query(collection, columns, selection, args, null)
            }.getOrNull() ?: continue
            anyQuery = true
            runCatching {
                cursor.use { c ->
                    val idIdx = c.getColumnIndex(MediaStore.Files.FileColumns._ID)
                    val dataIdx = c.getColumnIndex(MediaStore.Files.FileColumns.DATA)
                    val sizeIdx = c.getColumnIndex(MediaStore.Files.FileColumns.SIZE)
                    val typeIdx = c.getColumnIndex(MediaStore.Files.FileColumns.MEDIA_TYPE)
                    if (dataIdx < 0) return@use
                    var read = 0
                    while (c.moveToNext() && read < MAX_ROWS) {
                        val data = if (!c.isNull(dataIdx)) c.getString(dataIdx) else null
                        if (data.isNullOrBlank()) continue
                        val clean = data.trimEnd('/')
                        if (clean == prefix || !clean.startsWith("$prefix/")) continue
                        // MediaProvider stores directory rows too (SIZE and MEDIA_TYPE both NULL).
                        // Directories are synthesized from the paths of deeper file rows instead.
                        val sizeNull = sizeIdx >= 0 && c.isNull(sizeIdx)
                        val typeNull = typeIdx < 0 || c.isNull(typeIdx)
                        if (sizeNull && typeNull) continue
                        val size = if (sizeIdx >= 0 && !c.isNull(sizeIdx)) c.getLong(sizeIdx) else -1L
                        val id = if (idIdx >= 0 && !c.isNull(idIdx)) c.getLong(idIdx) else -1L
                        val uri = if (id >= 0) runCatching { ContentUris.withAppendedId(collection, id) }.getOrNull() else null
                        if (out.putIfAbsent(clean, Row(clean, size, uri)) == null) read++
                    }
                }
            }
        }
        return if (anyQuery) out.values.toList() else null
    }

    /** Direct children (files + directories found in the paths of deeper rows) of [dir]. */
    fun listChildren(context: Context, dir: File): List<StoreFile>? {
        val rows = rowsUnder(context, dir) ?: return null
        return directChildren(dir, rows)
    }

    /** Looks up a direct child of [dir] by file name (case-insensitive), keeping its content URI. */
    fun findByName(context: Context, dir: File, name: String): StoreFile? {
        val want = name.trim().lowercase(Locale.US)
        if (want.isEmpty()) return null
        val rows = rowsUnder(context, dir) ?: return null
        return directChildren(dir, rows).firstOrNull { !it.isDir && it.file.name.lowercase(Locale.US) == want }
    }

    /** First directory under [roots] whose indexed rows contain a `.lic` / `.txt` file. */
    fun findLicenseDir(context: Context, roots: List<File>, maxBytes: Long = 64L * 1024L): File? {
        for (root in roots) {
            val rows = rowsUnder(context, root) ?: continue
            for (row in rows) {
                val name = row.path.substringAfterLast('/')
                if (name.isEmpty() || name.startsWith(".")) continue
                val ext = name.substringAfterLast('.', "").lowercase(Locale.US)
                if (ext != "lic" && ext != "txt") continue
                if (row.size > maxBytes) continue
                val parent = row.path.substringBeforeLast('/')
                if (parent.isNotBlank()) return File(parent)
            }
        }
        return null
    }

    /**
     * Collapses all rows below [dir] into its direct children: the files sitting in [dir] plus one
     * directory entry for each first path segment seen in deeper rows. Pure function for testing.
     */
    internal fun directChildren(dir: File, rows: List<Row>): List<StoreFile> {
        // Normalise separators so the pure function behaves the same in JVM unit tests on Windows.
        val prefix = dir.absolutePath.replace('\\', '/').trimEnd('/')
        if (prefix.isEmpty() || prefix == "/") return emptyList()
        val dirs = LinkedHashMap<String, File>()
        val files = LinkedHashMap<String, StoreFile>()
        for (row in rows) {
            val path = row.path.trimEnd('/')
            if (!path.startsWith("$prefix/")) continue
            val rel = path.substring(prefix.length + 1)
            if (rel.isEmpty()) continue
            val slash = rel.indexOf('/')
            if (slash >= 0) {
                val name = rel.substring(0, slash)
                if (name.isNotEmpty()) dirs.putIfAbsent(name, File(dir, name))
            } else {
                files.putIfAbsent(rel, StoreFile(File(dir, rel), row.size, false, row.uri))
            }
        }
        // A name cannot be both a file and a directory: a deeper row below it wins.
        dirs.keys.forEach { files.remove(it) }
        val out = ArrayList<StoreFile>(dirs.size + files.size)
        dirs.values.forEach { out.add(StoreFile(it, -1L, true, null)) }
        files.values.forEach { out.add(it) }
        return out
    }

    private fun collections(context: Context): List<Uri> {
        val out = LinkedHashSet<Uri>()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            runCatching { MediaStore.getExternalVolumeNames(context) }.getOrNull().orEmpty().forEach { v ->
                runCatching { MediaStore.Files.getContentUri(v) }.getOrNull()?.let { out.add(it) }
            }
        }
        // "external" aggregates every external volume on API 29+ and is the only collection below 29.
        runCatching { MediaStore.Files.getContentUri("external") }.getOrNull()?.let { out.add(it) }
        return out.toList()
    }
}
