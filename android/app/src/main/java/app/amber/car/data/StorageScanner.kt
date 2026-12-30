package app.amber.car.data

import android.content.ContentUris
import android.content.Context
import android.database.Cursor
import android.os.Build
import android.os.Environment
import android.os.storage.StorageManager
import android.provider.MediaStore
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
)

/**
 * Discovers audio files and M3U / M3U8 playlists. With full storage access (car units, phones,
 * Android 10 and below) it walks every mounted volume. Without it (Android TV / projectors that
 * lack the all-files screen) it falls back to the system media library (MediaStore), while
 * playlists are supplied separately through the system file picker.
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
        val audioFiles = ArrayList<File>()
        val m3uFiles = ArrayList<File>()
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
                                        audioFiles.add(f)
                                        discovered++
                                    }
                                }
                                "m3u", "m3u8" -> if (f.length() in 1..MAX_M3U_BYTES) m3uFiles.add(f)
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

        val allTracks = audioFiles.map { file ->
            val m = meta[pathKey(file.path)]
            Track(
                path = file.absolutePath,
                title = m?.title?.takeIf { it.isNotBlank() } ?: file.nameWithoutExtension,
                artist = m?.artist.orEmpty(),
                album = m?.album.orEmpty(),
                durationMs = m?.durationMs ?: 0L,
            )
        }.let(::sortTracks)

        val index = TrackIndex(allTracks)
        onProgress("正在整理 U 盘歌单…")
        val m3uImports = ArrayList<M3uImport>()
        for (file in m3uFiles.sortedBy { it.absolutePath.lowercase() }) {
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
        )
    }

    private fun mediaStoreAudio(): List<Track> {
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
        val volumes = runCatching { MediaStore.getExternalVolumeNames(context) }
            .getOrDefault(setOf(MediaStore.VOLUME_EXTERNAL))
        for (volume in volumes) {
            val collection = MediaStore.Audio.Media.getContentUri(volume)
            runCatching {
                context.contentResolver.query(collection, projection, null, null, null)?.use { c ->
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
                android.util.Log.w("AmberScanner", "MediaStore query failed for $volume", it)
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
        val roots = LinkedHashSet<File>()
        // App-specific dirs exist on every mounted volume (internal + USB/SD) without permission;
        // strip "/Android/data/<pkg>/files" to get the volume root.
        runCatching {
            context.getExternalFilesDirs(null).forEach { dir ->
                if (dir == null) return@forEach
                val p = dir.absolutePath.replace('\\', '/')
                val idx = p.indexOf("/Android/data/")
                val root = if (idx > 0) p.substring(0, idx) else p
                roots.add(File(root))
            }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching {
                val sm = context.getSystemService(Context.STORAGE_SERVICE) as? StorageManager
                sm?.storageVolumes?.forEach { volume ->
                    runCatching { volume.directory?.let { roots.add(it) } }
                }
            }
        }
        runCatching { Environment.getExternalStorageDirectory()?.let { roots.add(it) } }
        return roots
            .filter { it.isDirectory }
            .distinctBy { pathKey(it.path) }
            .sortedBy { it.path }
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

    private fun File.displayName(): String =
        if (path == Environment.getExternalStorageDirectory()?.path) "本机存储" else "外部存储 ${name}"

    private companion object {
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
    }
}
