package app.amber.car.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.util.Log
import android.util.LruCache
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.security.MessageDigest
import java.util.Collections
import java.util.concurrent.atomic.AtomicInteger

/**
 * Embedded album art (ID3 APIC / FLAC PICTURE / MP4 covr, or `content://` via
 * MediaMetadataRetriever) with a two-level cache:
 *
 *  - in-memory bitmap cache sized in bytes (grid + now-playing share it),
 *  - on-disk JPEG thumbnails in the app's private storage so the album grid shows covers
 *    instantly on later visits without touching the audio files again.
 *
 * Extraction runs on two dedicated background lanes decoding at a grid-friendly size, so
 * scrolling a 2000+ album library never floods the IO pool or starves audio playback.
 */
object CoverArt {
    private const val TAG = "AmberCoverArt"
    private const val THUMB_DIR = "cover_thumbs"
    const val THUMB_PX = 512
    const val GRID_PX = 256
    private const val THUMB_QUALITY = 82
    private const val MEM_BYTES = 16 * 1024 * 1024
    private const val MAX_SOURCES = 4
    private const val MAX_THUMB_FILES = 1200
    private const val PRUNE_EVERY = 64

    private val memory = object : LruCache<String, Bitmap>(MEM_BYTES) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }
    private val misses: MutableSet<String> = Collections.synchronizedSet(HashSet())
    private val saved = AtomicInteger(0)

    /**
     * Two background lanes for cover extraction / decoding. Blocking work is only ever run here
     * (never directly on Dispatchers.IO), bounding CPU and storage contention while music plays.
     */
    @OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
    private val lanes = Dispatchers.IO.limitedParallelism(2)

    private fun memKey(key: String, maxPx: Int): String = "$key@$maxPx"

    /** Bitmap already in memory (if any) so a composable can show it on its first frame. */
    fun memoryCached(key: String, maxPx: Int = THUMB_PX): Bitmap? {
        if (key.isBlank()) return null
        return memory.get(memKey(key, maxPx))
    }

    /**
     * Loads the cover for [key] from memory, the disk thumbnail cache, or by reading the
     * embedded picture from [paths] (tried in order, e.g. the first few tracks of an album).
     * Returns null when none of the files carries a cover; that miss is remembered.
     */
    suspend fun load(
        context: Context,
        key: String,
        paths: List<String>,
        maxPx: Int = THUMB_PX,
    ): Bitmap? {
        if (key.isBlank()) return null
        val sources = paths.filter { it.isNotBlank() }.take(MAX_SOURCES)
        if (sources.isEmpty()) return null
        val mk = memKey(key, maxPx)
        memory.get(mk)?.let { return it }
        if (key in misses) return null
        val app = context.applicationContext
        return withContext(lanes) {
            memory.get(mk)?.let { return@withContext it }
            if (key in misses) return@withContext null
            val dir = File(app.filesDir, THUMB_DIR)
            val thumb = File(dir, sha1(key) + ".jpg")
            if (thumb.isFile) {
                decodeFile(thumb, THUMB_PX)?.let { stored ->
                    val out = fit(stored, maxPx)
                    memory.put(mk, out)
                    return@withContext out
                }
                runCatching { thumb.delete() }
            }
            val bytes = firstCoverBytes(app, sources)
            if (bytes == null) {
                misses.add(key)
                return@withContext null
            }
            val full = decodeBytes(bytes, THUMB_PX)
            if (full == null) {
                misses.add(key)
                return@withContext null
            }
            // Persist the full-size thumbnail first so even the grid-sized request warms the
            // disk cache for the now-playing page (and for the next launch).
            saveThumb(dir, thumb, full)
            val out = fit(full, maxPx)
            memory.put(mk, out)
            out
        }
    }

    private fun firstCoverBytes(app: Context, paths: List<String>): ByteArray? {
        for (path in paths) {
            val bytes = if (path.startsWith("content://")) {
                runCatching { coverFromUri(app, path) }.getOrNull()
            } else {
                runCatching { AudioTags.readCover(File(path)) }.getOrNull()
            }
            if (bytes != null && bytes.isNotEmpty()) return bytes
        }
        return null
    }

    /** `content://` tracks (restricted mode / SAF) cannot be opened as plain files. */
    private fun coverFromUri(context: Context, path: String): ByteArray? {
        val retriever = MediaMetadataRetriever()
        try {
            retriever.setDataSource(context, Uri.parse(path))
            return retriever.embeddedPicture
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun decodeFile(file: File, maxPx: Int): Bitmap? =
        runCatching { decodeBytes(file.readBytes(), maxPx) }.getOrNull()

    private fun decodeBytes(bytes: ByteArray, maxPx: Int): Bitmap? {
        if (bytes.isEmpty()) return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
        var sample = 1
        val longest = maxOf(bounds.outWidth, bounds.outHeight)
        while (longest / sample > maxPx) sample *= 2
        val opts = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    }

    private fun fit(bitmap: Bitmap, maxPx: Int): Bitmap {
        val longest = maxOf(bitmap.width, bitmap.height)
        if (longest <= maxPx || longest <= 0) return bitmap
        val scale = maxPx.toFloat() / longest
        val w = (bitmap.width * scale).toInt().coerceAtLeast(1)
        val h = (bitmap.height * scale).toInt().coerceAtLeast(1)
        return runCatching { Bitmap.createScaledBitmap(bitmap, w, h, true) }.getOrDefault(bitmap)
    }

    private fun saveThumb(dir: File, target: File, bitmap: Bitmap) {
        runCatching {
            dir.mkdirs()
            val tmp = File(dir, target.name + ".tmp")
            tmp.outputStream().use { out ->
                bitmap.compress(Bitmap.CompressFormat.JPEG, THUMB_QUALITY, out)
            }
            if (!tmp.renameTo(target)) {
                tmp.copyTo(target, overwrite = true)
                tmp.delete()
            }
            if (saved.incrementAndGet() % PRUNE_EVERY == 0) prune(dir)
        }.onFailure { Log.d(TAG, "thumb save failed: ${it.javaClass.simpleName}") }
    }

    /** Keeps the thumbnail directory bounded (~1200 covers) by dropping the oldest files. */
    private fun prune(dir: File) {
        val files = dir.listFiles { f -> f.isFile && f.name.endsWith(".jpg") } ?: return
        if (files.size <= MAX_THUMB_FILES) return
        val target = MAX_THUMB_FILES - 200
        files.sortedBy { it.lastModified() }
            .take(files.size - target)
            .forEach { runCatching { it.delete() } }
    }

    private fun sha1(text: String): String {
        val digest = MessageDigest.getInstance("SHA-1").digest(text.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(it) }
    }

    fun clear() {
        memory.evictAll()
        misses.clear()
    }
}
