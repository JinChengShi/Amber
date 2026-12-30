package app.amber.car.data

import android.content.ContentUris
import android.content.Context
import android.database.Cursor
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.MediaStore
import android.util.Log
import app.amber.car.StorageAccess
import java.io.File
import java.nio.file.FileVisitResult
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.SimpleFileVisitor
import java.nio.file.attribute.BasicFileAttributes

data class ScanResult(
    val allTracks: List<Track>,
    val m3uPlaylists: List<M3uImport>,
    val m3uFileCount: Int,
    val rootCount: Int,
    val scannedRoots: List<String> = emptyList(),
)

/**
 * Discovers audio files and M3U / M3U8 playlists. With full storage access (car units, phones,
 * Android 10 and below) it walks every mounted volume. Without it (Android TV / projectors that
 * lack the all-files screen) it falls back to the system media library (MediaStore), while
 * playlists are supplied separately through the system file picker.
 *
 * Car head units frequently mount USB drives in firmware-specific places that the public
 * StorageManager API does not report (e.g. /mnt/usb_storage/USB_DISK0/udisk0), so roots are also
 * collected from the kernel mount table and by probing common head-unit mount directories.
 */
class StorageScanner(private val context: Context) {

    private data class MediaMeta(
        val title: String,
        val artist: String,
        val album: String,
        val durationMs: Long,
    )

    fun scan(onProgress: (String) -> Unit): ScanResult {
        if (!StorageAccess.hasFullAccess(context) && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            return scanMediaStore(onProgress)
        }
        val roots = storageRoots()
        Log.i(TAG, "scan roots (${roots.size}): " + roots.joinToString { it.absolutePath })
        val audioFiles = LinkedHashMap<String, File>()
        val m3uFiles = LinkedHashMap<String, File>()
        var visited = 0
        var discovered = 0

        for (root in roots) {
            if (!root.isDirectory || !root.canRead()) continue
            onProgress("正在扫描 ${root.displayName()}…")
            try {
                Files.walkFileTree(
                    root.toPath(),
                    emptySet(),
                    MAX_DEPTH,
                    object : SimpleFileVisitor<Path>() {
                        override fun preVisitDirectory(dir: Path, attrs: BasicFileAttributes): FileVisitResult {
                            if (dir != root.toPath()) {
                                val name = dir.fileName?.toString().orEmpty()
                                if (shouldSkipDir(name)) return FileVisitResult.SKIP_SUBTREE
                            }
                            if (visited >= MAX_VISITED) return FileVisitResult.TERMINATE
                            return FileVisitResult.CONTINUE
                        }

                        override fun visitFile(file: Path, attrs: BasicFileAttributes): FileVisitResult {
                            visited++
                            if (visited % 400 == 0) {
                                onProgress("正在扫描存储…已发现 $discovered 首歌曲")
                            }
                            if (visited > MAX_VISITED) return FileVisitResult.TERMINATE
                            if (!attrs.isRegularFile) return FileVisitResult.CONTINUE
                            val f = file.toFile()
                            val name = f.name
                            if (name.startsWith(".")) return FileVisitResult.CONTINUE
                            val ext = name.substringAfterLast('.', "").lowercase()
                            when (ext) {
                                in AUDIO_EXTENSIONS -> {
                                    if (f.length() > 0) {
                                        val key = pathKey(f.absolutePath)
                                        if (audioFiles.putIfAbsent(key, f) == null) discovered++
                                    }
                                }
                                "m3u", "m3u8" -> if (f.length() in 1..MAX_M3U_BYTES) {
                                    m3uFiles.putIfAbsent(pathKey(f.absolutePath), f)
                                }
                            }
                            return FileVisitResult.CONTINUE
                        }

                        override fun visitFileFailed(file: Path, exc: java.io.IOException?): FileVisitResult =
                            FileVisitResult.CONTINUE
                    },
                )
            } catch (_: Exception) {
                // Unreadable volume / permission error: keep scanning the others.
            }
        }

        onProgress("正在读取歌曲信息…")
        val meta = mediaStoreMeta()

        val tracksByPath = LinkedHashMap<String, Track>()
        for ((key, file) in audioFiles) {
            val m = meta[key]
            tracksByPath[key] = Track(
                path = file.absolutePath,
                title = m?.title?.takeIf { it.isNotBlank() } ?: file.nameWithoutExtension,
                artist = m?.artist.orEmpty(),
                album = m?.album.orEmpty(),
                durationMs = m?.durationMs ?: 0L,
            )
        }

        // Safety net: some head units expose USB music only through MediaStore (the mount point is
        // hidden from apps). Merge any indexed music file that really exists on disk but was not
        // reached by the directory walk.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            var added = 0
            for (ms in mediaStoreAudio(onlyMusic = true)) {
                val p = ms.path
                if (!p.startsWith("/")) continue
                val key = pathKey(p)
                if (key in tracksByPath) continue
                if (!runCatching { File(p).isFile }.getOrDefault(false)) continue
                tracksByPath[key] = ms
                added++
            }
            if (added > 0) Log.i(TAG, "MediaStore fallback added $added tracks")
        }
        val allTracks = sortTracks(tracksByPath.values.toList())

        val index = TrackIndex(allTracks)
        onProgress("正在整理 U 盘歌单…")
        val m3uImports = ArrayList<M3uImport>()
        for (file in m3uFiles.values.sortedBy { it.absolutePath.lowercase() }) {
            val parsed = runCatching { M3u.parseBytes(file.readBytes()) }.getOrNull() ?: continue
            if (parsed.entries.isEmpty()) continue
            val resolved = M3u.resolve(file.parentFile ?: continue, parsed, index)
            val rawName = M3u.playlistName(file, parsed)
            m3uImports.add(M3uImport(file.absolutePath, rawName, resolved.tracks, resolved.missingCount))
        }
        val deduped = dedupeNames(m3uImports.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.name }))

        return ScanResult(
            allTracks = allTracks,
            m3uPlaylists = deduped,
            m3uFileCount = m3uFiles.size,
            rootCount = roots.size,
            scannedRoots = roots.map { it.absolutePath },
        )
    }

    /** Restricted mode: songs come from the system media library on every mounted volume. */
    private fun scanMediaStore(onProgress: (String) -> Unit): ScanResult {
        onProgress("正在读取系统媒体库…")
        val tracks = sortTracks(mediaStoreAudio())
        return ScanResult(
            allTracks = tracks,
            m3uPlaylists = emptyList(),
            m3uFileCount = 0,
            rootCount = 1,
            scannedRoots = emptyList(),
        )
    }

    private fun mediaStoreAudio(onlyMusic: Boolean = false): List<Track> {
        val out = LinkedHashMap<String, Track>()
        val projection = arrayOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.DATA,
            MediaStore.Audio.Media.DISPLAY_NAME,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.DURATION,
        )
        val selection = if (onlyMusic) "${MediaStore.Audio.Media.IS_MUSIC} != 0" else null
        val volumes = runCatching { MediaStore.getExternalVolumeNames(context) }
            .getOrDefault(setOf(MediaStore.VOLUME_EXTERNAL))
        for (volume in volumes) {
            val collection = MediaStore.Audio.Media.getContentUri(volume)
            runCatching {
                val cursor = runCatching {
                    context.contentResolver.query(collection, projection, selection, null, null)
                }.getOrNull() ?: if (selection != null) {
                    runCatching {
                        context.contentResolver.query(collection, projection, null, null, null)
                    }.getOrNull()
                } else null
                cursor?.use { c ->
                    val idIdx = c.getColumnIndex(MediaStore.Audio.Media._ID)
                    while (c.moveToNext()) {
                        val data = c.str(MediaStore.Audio.Media.DATA)?.takeIf { it.isNotBlank() }
                        val id = if (idIdx >= 0) c.getLong(idIdx) else -1L
                        val path = data
                            ?: if (id >= 0) ContentUris.withAppendedId(collection, id).toString() else continue
                        val display = c.str(MediaStore.Audio.Media.DISPLAY_NAME).orEmpty()
                        val base = display.substringBeforeLast('.', display)
                            .ifBlank { path.substringAfterLast('/') }
                        val track = Track(
                            path = path,
                            title = c.str(MediaStore.Audio.Media.TITLE)?.cleanTagValue()
                                ?.takeIf { it.isNotBlank() } ?: base,
                            artist = c.str(MediaStore.Audio.Media.ARTIST)?.cleanTagValue().orEmpty(),
                            album = c.str(MediaStore.Audio.Media.ALBUM)?.cleanTagValue().orEmpty(),
                            durationMs = c.long(MediaStore.Audio.Media.DURATION).coerceAtLeast(0L),
                            fileName = display,
                        )
                        out[pathKey(path)] = track
                    }
                }
            }.onFailure {
                Log.w(TAG, "MediaStore query failed for $volume", it)
            }
        }
        return out.values.toList()
    }

    private fun Cursor.str(column: String): String? {
        val idx = getColumnIndex(column)
        return if (idx >= 0 && !isNull(idx)) getString(idx) else null
    }

    private fun Cursor.long(column: String): Long {
        val idx = getColumnIndex(column)
        return if (idx >= 0 && !isNull(idx)) getLong(idx) else 0L
    }

    private fun sortTracks(tracks: List<Track>): List<Track> =
        tracks.sortedWith(
            compareBy<Track, String>(String.CASE_INSENSITIVE_ORDER) { it.title }
                .thenBy(String.CASE_INSENSITIVE_ORDER) { it.artist }
                .thenBy(String.CASE_INSENSITIVE_ORDER) { it.path },
        )

    private fun dedupeNames(imports: List<M3uImport>): List<M3uImport> {
        val used = HashSet<String>()
        return imports.map { imp ->
            var candidate = imp.name
            var n = 2
            while (!used.add(candidate.lowercase())) {
                candidate = "${imp.name} ($n)"
                n++
            }
            if (candidate != imp.name) imp.copy(name = candidate) else imp
        }
    }

    private fun storageRoots(): List<File> {
        val candidates = LinkedHashMap<String, File>()

        fun add(rawPath: String?) {
            if (rawPath.isNullOrBlank()) return
            val clean = rawPath.replace('\\', '/').trimEnd('/')
            if (clean.isEmpty()) return
            val f = File(clean)
            if (!runCatching { f.isDirectory && f.canRead() }.getOrDefault(false)) return
            val canonical = runCatching { f.canonicalFile }.getOrDefault(f.absoluteFile)
            if (!runCatching { canonical.isDirectory && canonical.canRead() }.getOrDefault(false)) return
            val key = canonical.absolutePath
            if (isSystemMount(key)) return
            candidates.putIfAbsent(key, canonical)
        }

        // App-specific dirs exist on every mounted volume (internal + USB/SD) without permission;
        // strip "/Android/data/<pkg>/files" to get the volume root.
        runCatching {
            context.getExternalFilesDirs(null).forEach { dir ->
                if (dir == null) return@forEach
                val p = dir.absolutePath.replace('\\', '/')
                val idx = p.indexOf("/Android/data/")
                add(if (idx > 0) p.substring(0, idx) else p)
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching {
                val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
                sm?.storageVolumes?.forEach { volume ->
                    runCatching { volume.directory?.let { add(it.absolutePath) } }
                }
            }
        }
        runCatching { Environment.getExternalStorageDirectory()?.let { add(it.absolutePath) } }

        // Kernel mount table: catches USB sticks mounted by head-unit firmware outside the
        // StorageManager API (and on API levels where StorageManager.storageVolumes is empty).
        for (mountPoint in mountPoints()) add(mountPoint)

        // Probe known head-unit mount directories and list the children of /storage and /mnt.
        for (dir in PROBE_DIRS) add(dir)
        for (parent in PROBE_PARENTS) {
            runCatching {
                File(parent).listFiles()?.forEach { child ->
                    if (child.isDirectory) add(child.absolutePath)
                }
            }
        }

        // Drop roots nested inside another root so the same tree is not walked twice.
        val kept = ArrayList<File>()
        for (root in candidates.values.sortedBy { it.absolutePath.length }) {
            val rp = root.absolutePath.trimEnd('/')
            if (kept.any { k -> rp == k.absolutePath || rp.startsWith(k.absolutePath.trimEnd('/') + "/") }) {
                continue
            }
            kept.add(root)
        }
        return kept.sortedBy { it.absolutePath }
    }

    /** Parses /proc/mounts (falling back to /proc/self/mountinfo) for mounted storage volumes. */
    private fun mountPoints(): List<String> {
        val out = LinkedHashSet<String>()
        fun consider(mountPoint: String, fsType: String) {
            val mp = unescapeMount(mountPoint)
            if (fsType.lowercase() !in STORAGE_FS) return
            if (!isPlausibleMount(mp)) return
            if (isSystemMount(mp)) return
            out.add(mp)
        }
        runCatching {
            File("/proc/mounts").readLines().forEach { line ->
                val parts = line.split(' ')
                if (parts.size >= 3) consider(parts[1], parts[2])
            }
        }
        if (out.isEmpty()) {
            runCatching {
                File("/proc/self/mountinfo").readLines().forEach { line ->
                    val arrow = line.indexOf(" - ")
                    if (arrow < 0) return@forEach
                    val left = line.substring(0, arrow).split(' ')
                    val right = line.substring(arrow + 3).split(' ')
                    if (left.size < 5 || right.isEmpty()) return@forEach
                    consider(left[4], right[0])
                }
            }
        }
        return out.toList()
    }

    private fun unescapeMount(s: String): String =
        s.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\")

    private fun isPlausibleMount(path: String): Boolean {
        val p = path.trimEnd('/')
        return p.startsWith("/storage/") ||
            p.startsWith("/mnt/") ||
            p.startsWith("/media/") ||
            p.startsWith("/usb") ||
            p.startsWith("/udisk") ||
            p == "/storage" ||
            p.startsWith("/sdcard")
    }

    private fun isSystemMount(path: String): Boolean {
        val p = path.trimEnd('/')
        if (p.isEmpty() || p == "/") return true
        return BLOCKED_ROOTS.any { p == it || p.startsWith("$it/") }
    }

    private fun mediaStoreMeta(): Map<String, MediaMeta> {
        val out = HashMap<String, MediaMeta>()
        val projection = arrayOf(
            MediaStore.Audio.Media.DATA,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.DURATION,
        )
        runCatching {
            context.contentResolver.query(
                MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
                projection,
                null,
                null,
                null,
            )?.use { c ->
                val dataIdx = c.getColumnIndex(MediaStore.Audio.Media.DATA)
                val titleIdx = c.getColumnIndex(MediaStore.Audio.Media.TITLE)
                val artistIdx = c.getColumnIndex(MediaStore.Audio.Media.ARTIST)
                val albumIdx = c.getColumnIndex(MediaStore.Audio.Media.ALBUM)
                val durIdx = c.getColumnIndex(MediaStore.Audio.Media.DURATION)
                if (dataIdx < 0) return@use
                while (c.moveToNext()) {
                    val path = c.getString(dataIdx) ?: continue
                    out[pathKey(path)] = MediaMeta(
                        title = c.getString(titleIdx)?.cleanTagValue().orEmpty(),
                        artist = c.getString(artistIdx)?.cleanTagValue().orEmpty(),
                        album = c.getString(albumIdx)?.cleanTagValue().orEmpty(),
                        durationMs = if (durIdx >= 0) c.getLong(durIdx).coerceAtLeast(0L) else 0L,
                    )
                }
            }
        }
        return out
    }

    private fun String.cleanTagValue(): String =
        trim().takeUnless { it.isEmpty() || it.equals("<unknown>", ignoreCase = true) }.orEmpty()

    private fun shouldSkipDir(name: String): Boolean {
        if (name.startsWith(".")) return true
        return name.lowercase() in SKIP_DIRS
    }

    private fun File.displayName(): String {
        val external = Environment.getExternalStorageDirectory()?.absolutePath
        val primary = listOfNotNull(external, external?.substringBeforeLast('/')).contains(absolutePath)
        return if (primary) "本机存储" else "外部存储 $name"
    }

    private companion object {
        const val TAG = "AmberScanner"
        const val MAX_DEPTH = 12
        const val MAX_VISITED = 250_000
        const val MAX_M3U_BYTES = 4L * 1024 * 1024
        val AUDIO_EXTENSIONS = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")
        val SKIP_DIRS = setOf(
            "android",
            "lost.dir",
            "\$recycle.bin",
            "system volume information",
            "lost+found",
        )

        /** Directories that never hold user music (system mounts, app-private storage). */
        val BLOCKED_ROOTS = listOf(
            "/mnt/obb", "/mnt/asec", "/mnt/expand", "/mnt/runtime", "/mnt/user", "/mnt/data",
            "/mnt/vendor", "/mnt/product", "/mnt/system", "/mnt/installer", "/mnt/shell",
            "/mnt/pass_through", "/mnt/secure", "/mnt/appfuse",
            "/proc", "/sys", "/dev", "/system", "/vendor", "/data", "/cache", "/apex",
            "/product", "/odm", "/metadata", "/linkerconfig", "/bootstrap-apex",
        )

        /** Firmware-specific mount points seen on car head units, TVs and TV boxes. */
        val PROBE_DIRS = listOf(
            "/storage/sdcard1", "/storage/usb0", "/storage/usb1", "/storage/usbotg",
            "/storage/udisk", "/storage/external_sd", "/storage/external_storage", "/storage/extsd",
            "/mnt/usb", "/mnt/usb_storage", "/mnt/usbhost", "/mnt/usbhost1", "/mnt/usbhost2",
            "/mnt/usbhost3", "/mnt/usbhost4", "/mnt/udisk", "/mnt/udisks", "/mnt/udisk0",
            "/mnt/external_sd", "/mnt/extsd", "/mnt/extsd1", "/mnt/sdcard", "/mnt/sdcard2",
            "/mnt/sdcard/ext_sd", "/mnt/media", "/mnt/media_rw", "/usb", "/usb_storage",
            "/udisk", "/media", "/media_rw", "/sdcard",
        )
        val PROBE_PARENTS = listOf("/storage", "/mnt")
        val STORAGE_FS = setOf(
            "vfat", "exfat", "exfatfs", "ntfs", "ntfs3", "fuseblk", "msdos", "texfat", "tntfs",
            "iso9660", "udf", "fuse", "sdcardfs", "esdfs", "f2fs", "ext4", "ext3", "ext2",
            "hfsplus", "ufsd",
        )
    }
}
