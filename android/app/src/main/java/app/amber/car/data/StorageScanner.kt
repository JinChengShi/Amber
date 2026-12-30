package app.amber.car.data

import android.content.ContentUris
import android.content.Context
import android.database.Cursor
import android.net.Uri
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
import kotlin.math.abs

data class ScanResult(
    val allTracks: List<Track>,
    val m3uPlaylists: List<M3uImport>,
    val m3uFileCount: Int,
    val rootCount: Int,
    val scannedRoots: List<String> = emptyList(),
    val diagnostics: String = "",
    val walkFound: Int = 0,
    val mediaStoreFound: Int = 0,
    val safFound: Int = 0,
    val safTreeCount: Int = 0,
    /** True when the user picked folders manually: only those folders are scanned / listed. */
    val manualFolders: Boolean = false,
)

/**
 * Discovers audio files and M3U / M3U8 playlists.
 *
 * Three sources are combined on every scan:
 *  1. Direct directory walk of every mounted volume (works with all-files access and also in
 *     restricted mode on many TVs / projectors where raw media reads are allowed but MediaStore
 *     never indexed the USB drive).
 *  2. The system media library (MediaStore) across all external volumes.
 *  3. Folders explicitly granted through the system folder picker (SAF), which works even when the
 *     firmware refuses direct filesystem access to USB drives.
 *
 * Car head units and projectors mount USB drives in firmware-specific places, so roots are
 * collected from app-specific external dirs, StorageManager, the kernel mount table and a list of
 * well-known mount directories (plus their children).
 */
class StorageScanner(private val context: Context) {

    private data class MediaMeta(
        val title: String,
        val artist: String,
        val album: String,
        val durationMs: Long,
    )

    private data class MediaStoreItem(
        val track: Track,
        val dataPath: String?,
        val isMusic: Boolean,
    )

    fun scan(onProgress: (String) -> Unit): ScanResult {
        val diag = ArrayList<String>()
        val fullAccess = StorageAccess.hasFullAccess(context)
        val restricted = !fullAccess && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        diag += "设备：${Build.MANUFACTURER} ${Build.MODEL}"
        diag += "系统：Android ${Build.VERSION.RELEASE}（API ${Build.VERSION.SDK_INT}）"
        diag += "全部文件访问：${yesNo(fullAccess)}"
        diag += "受限模式：${yesNo(restricted && StorageAccess.isRestrictedMode(context))}"
        diag += "媒体权限（${StorageAccess.mediaPermission().substringAfterLast('.')}）：${yesNo(StorageAccess.hasMediaPermission(context))}"
        diag += "系统文件夹选择器：${yesNo(StorageAccess.hasDocumentTreePicker(context))}"
        // Once the user picks scan folders by hand (SAF tree grants), only those folders are used:
        // automatic walks / MediaStore results from other directories are dropped, so the library
        // contains exactly what the user chose.
        val manual = SafStorage.trees(context).isNotEmpty()
        diag += "扫描模式：${if (manual) "仅已选文件夹（手动选择，忽略自动扫描）" else "自动扫描全部存储"}"
        diag += ""

        val roots = if (manual) emptyList() else storageRoots()
        Log.i(TAG, "scan roots (${roots.size}): " + roots.joinToString { it.absolutePath })
        val audioFiles = LinkedHashMap<String, File>()
        val m3uFiles = LinkedHashMap<String, File>()
        val rootStats = ArrayList<String>()
        var visited = 0
        var discovered = 0

        for (root in roots) {
            if (!root.isDirectory) {
                rootStats += "· ${root.absolutePath}（不是目录）"
                continue
            }
            if (!root.canRead()) {
                rootStats += "· ${root.absolutePath}（不可读）"
                continue
            }
            val listed = runCatching { root.list()?.size }.getOrNull() ?: 0
            var rootAudio = 0
            onProgress("正在扫描 ${root.displayName()}…")
            var walkError: String? = null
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
                                        if (audioFiles.putIfAbsent(key, f) == null) {
                                            discovered++
                                            rootAudio++
                                        }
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
            } catch (e: Exception) {
                walkError = e.javaClass.simpleName
            }
            rootStats += "· ${root.absolutePath} · 列出 $listed 项 · 音频 $rootAudio 首" +
                (walkError?.let { " · 中断：$it" } ?: "")
        }

        onProgress("正在读取歌曲信息…")
        val msNotes = ArrayList<String>()
        val msItems = if (manual) {
            msNotes.add("（已手动选择文件夹，跳过系统媒体库）")
            emptyList()
        } else {
            mediaStoreItems(preferContentUri = restricted, notes = msNotes)
        }
        val metaByPath = HashMap<String, MediaMeta>()
        for (item in msItems) {
            val data = item.dataPath ?: item.track.path.takeIf { it.startsWith("/") } ?: continue
            metaByPath[pathKey(data)] = MediaMeta(
                title = item.track.title,
                artist = item.track.artist,
                album = item.track.album,
                durationMs = item.track.durationMs,
            )
        }

        val tracksByPath = LinkedHashMap<String, Track>()
        for ((key, file) in audioFiles) {
            val m = metaByPath[key]
            tracksByPath[key] = Track(
                path = file.absolutePath,
                title = m?.title?.takeIf { it.isNotBlank() } ?: file.nameWithoutExtension,
                artist = m?.artist.orEmpty(),
                album = m?.album.orEmpty(),
                durationMs = m?.durationMs ?: 0L,
                fileName = file.name,
            )
        }
        val walkFound = tracksByPath.size

        val durationsByName = HashMap<String, MutableList<Long>>()
        fun nameKey(t: Track): String = t.fileName.ifBlank { fileNameLower(t.path) }.lowercase()
        fun remember(t: Track) {
            durationsByName.getOrPut(nameKey(t)) { ArrayList() }.add(t.durationMs)
        }
        fun looksSame(t: Track): Boolean {
            val list = durationsByName[nameKey(t)] ?: return false
            return list.any { d -> t.durationMs <= 0L || d <= 0L || abs(d - t.durationMs) < 2000L }
        }
        for (t in tracksByPath.values) remember(t)

        // Merge MediaStore results: in restricted mode every MediaStore track is addressed by its
        // content:// URI (direct file paths may be blocked); elsewhere keep the real path.
        var mediaStoreAdded = 0
        for (item in msItems) {
            if (!item.isMusic) continue
            val t = item.track
            val key = pathKey(t.path)
            if (key in tracksByPath) continue
            if (t.path.startsWith("/") && !runCatching { File(t.path).isFile }.getOrDefault(false)) continue
            if (looksSame(t)) continue
            tracksByPath[key] = t
            remember(t)
            mediaStoreAdded++
        }

        onProgress("正在读取已选文件夹…")
        val safResult = SafStorage.scan(context, onProgress, diag)
        var safAdded = 0
        for (t in safResult.tracks) {
            val key = pathKey(t.path)
            if (key in tracksByPath) continue
            if (looksSame(t)) continue
            tracksByPath[key] = t
            remember(t)
            safAdded++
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
        for (sp in safResult.playlists) {
            val resolved = runCatching { M3u.resolve(File("/"), sp.parsed, index) }.getOrNull() ?: continue
            val baseName = sp.displayName.substringBeforeLast('.').ifBlank { "歌单" }
            val rawName = sp.parsed.name?.trim()?.takeIf { it.isNotEmpty() } ?: baseName
            m3uImports.add(M3uImport(sp.uri.toString(), rawName, resolved.tracks, resolved.missingCount))
        }
        val deduped = dedupeNames(m3uImports.sortedWith(compareBy(String.CASE_INSENSITIVE_ORDER) { it.name }))

        diag += ""
        diag += "=== 扫描结果 ==="
        if (manual) {
            diag += "手动选择文件夹：仅保留已选文件夹内的歌曲（其他目录不参与）"
        }
        diag += "目录遍历：$walkFound 首（访问 $visited 个文件）"
        diag += "系统媒体库补充：$mediaStoreAdded 首"
        diag += "已选文件夹：$safAdded 首"
        diag += ""
        diag += "=== 存储根目录（${roots.size}）==="
        diag.addAll(rootStats.ifEmpty {
            listOf(if (manual) "（已手动选择文件夹，未遍历自动根目录）" else "（未找到任何候选存储目录）")
        })
        diag += ""
        diag += "=== 系统媒体库（MediaStore）==="
        diag.addAll(msNotes.ifEmpty { listOf("（无记录）") })
        val mounts = mountDiagnostics()
        if (mounts.isNotEmpty()) {
            diag += ""
            diag += "=== 存储挂载（/proc/mounts）==="
            diag.addAll(mounts.take(30))
        }

        return ScanResult(
            allTracks = allTracks,
            m3uPlaylists = deduped,
            m3uFileCount = m3uFiles.size + safResult.playlists.size,
            rootCount = roots.size,
            scannedRoots = roots.filter { runCatching { it.canRead() }.getOrDefault(false) }.map { it.absolutePath },
            diagnostics = diag.joinToString("\n"),
            walkFound = walkFound,
            mediaStoreFound = mediaStoreAdded,
            safFound = safAdded,
            safTreeCount = safResult.treeCount,
            manualFolders = manual,
        )
    }

    private fun mediaStoreItems(
        preferContentUri: Boolean,
        notes: MutableList<String>,
    ): List<MediaStoreItem> {
        val out = LinkedHashMap<String, MediaStoreItem>()
        val projection = arrayOf(
            MediaStore.Audio.Media._ID,
            MediaStore.Audio.Media.DATA,
            MediaStore.Audio.Media.DISPLAY_NAME,
            MediaStore.Audio.Media.TITLE,
            MediaStore.Audio.Media.ARTIST,
            MediaStore.Audio.Media.ALBUM,
            MediaStore.Audio.Media.DURATION,
            MediaStore.Audio.Media.IS_MUSIC,
        )
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val n = queryCollection(
                MediaStore.Audio.Media.EXTERNAL_CONTENT_URI,
                projection,
                preferContentUri,
                out,
                notes,
                "external",
            )
            notes.add("· external：$n 首")
            return out.values.toList()
        }
        val volumes = runCatching { MediaStore.getExternalVolumeNames(context) }
            .getOrElse {
                notes.add("获取存储卷失败：${it.javaClass.simpleName}: ${it.message}")
                emptySet()
            }
            .ifEmpty { setOf(MediaStore.VOLUME_EXTERNAL) }
        for (volume in volumes) {
            val collection = MediaStore.Audio.Media.getContentUri(volume)
            var error: String? = null
            val n = runCatching {
                queryCollection(collection, projection, preferContentUri, out, notes, volume)
            }.getOrElse {
                error = "${it.javaClass.simpleName}: ${it.message}"
                0
            }
            notes.add("· $volume：$n 首" + (error?.let { "（$it）" } ?: ""))
        }
        return out.values.toList()
    }

    private fun queryCollection(
        collection: Uri,
        projection: Array<String>,
        preferContentUri: Boolean,
        out: MutableMap<String, MediaStoreItem>,
        notes: MutableList<String>,
        label: String,
    ): Int {
        val cursor = context.contentResolver.query(collection, projection, null, null, null)
        if (cursor == null) {
            notes.add("· $label 查询返回空游标")
            return 0
        }
        var count = 0
        cursor.use { c ->
            val idIdx = c.getColumnIndex(MediaStore.Audio.Media._ID)
            val dataIdx = c.getColumnIndex(MediaStore.Audio.Media.DATA)
            val displayIdx = c.getColumnIndex(MediaStore.Audio.Media.DISPLAY_NAME)
            val titleIdx = c.getColumnIndex(MediaStore.Audio.Media.TITLE)
            val artistIdx = c.getColumnIndex(MediaStore.Audio.Media.ARTIST)
            val albumIdx = c.getColumnIndex(MediaStore.Audio.Media.ALBUM)
            val durIdx = c.getColumnIndex(MediaStore.Audio.Media.DURATION)
            val musicIdx = c.getColumnIndex(MediaStore.Audio.Media.IS_MUSIC)
            while (c.moveToNext()) {
                val id = if (idIdx >= 0 && !c.isNull(idIdx)) c.getLong(idIdx) else -1L
                val data = if (dataIdx >= 0 && !c.isNull(dataIdx)) c.getString(dataIdx)?.takeIf { it.isNotBlank() } else null
                val contentUri = if (id >= 0) ContentUris.withAppendedId(collection, id).toString() else null
                val path = (if (preferContentUri) contentUri else data ?: contentUri) ?: continue
                val display = (if (displayIdx >= 0) c.str(displayIdx) else null).orEmpty()
                    .ifBlank { data?.substringAfterLast('/') ?: path.substringAfterLast('/') }
                val base = display.substringBeforeLast('.', display).ifBlank { display }
                val title = (if (titleIdx >= 0) c.str(titleIdx) else null)?.cleanTagValue()
                    ?.takeIf { it.isNotBlank() } ?: base
                val artist = (if (artistIdx >= 0) c.str(artistIdx) else null)?.cleanTagValue().orEmpty()
                val album = (if (albumIdx >= 0) c.str(albumIdx) else null)?.cleanTagValue().orEmpty()
                val duration = if (durIdx >= 0) c.long(durIdx).coerceAtLeast(0L) else 0L
                val isMusic = if (musicIdx >= 0 && !c.isNull(musicIdx)) c.getInt(musicIdx) != 0 else true
                val track = Track(
                    path = path,
                    title = title,
                    artist = artist,
                    album = album,
                    durationMs = duration,
                    fileName = display,
                )
                out[pathKey(path)] = MediaStoreItem(track, data, isMusic)
                count++
            }
        }
        return count
    }

    private fun Cursor.str(index: Int): String? {
        return if (index >= 0 && !isNull(index)) getString(index) else null
    }

    private fun Cursor.long(index: Int): Long {
        return if (index >= 0 && !isNull(index)) getLong(index) else 0L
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

    fun storageRoots(): List<File> {
        val candidates = LinkedHashMap<String, File>()

        fun add(rawPath: String?) {
            if (rawPath.isNullOrBlank()) return
            val clean = rawPath.replace('\\', '/').trimEnd('/')
            if (clean.isEmpty()) return
            // The volume itself (/storage/emulated/0) is added separately; skip its wrapper dir.
            if (clean == "/storage/emulated" || clean == "/storage/self") return
            val f = File(clean)
            if (!runCatching { f.isDirectory }.getOrDefault(false)) return
            val canonical = runCatching { f.canonicalFile }.getOrDefault(f.absoluteFile)
            if (!runCatching { canonical.isDirectory }.getOrDefault(false)) return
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

        // Kernel mount table: catches USB sticks mounted by TV / projector firmware outside the
        // StorageManager API (and on API levels where StorageManager.storageVolumes is empty).
        for (mountPoint in mountPoints()) add(mountPoint)

        // Probe well-known mount destinations and list children of common mount parents.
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
            if (fsType.lowercase() in NON_STORAGE_FS) return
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

    private fun mountDiagnostics(): List<String> {
        val out = LinkedHashSet<String>()
        runCatching {
            File("/proc/mounts").readLines().forEach { line ->
                val parts = line.split(' ')
                if (parts.size < 3) return@forEach
                val mp = unescapeMount(parts[1])
                val type = parts[2]
                if (type.lowercase() in NON_STORAGE_FS) return@forEach
                if (!isPlausibleMount(mp) || isSystemMount(mp)) return@forEach
                out.add("$mp（$type）")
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

    private fun yesNo(v: Boolean): String = if (v) "是" else "否"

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
            "/mnt/pass_through", "/mnt/secure", "/mnt/appfuse", "/mnt/media_rw",
            "/proc", "/sys", "/dev", "/system", "/vendor", "/data", "/cache", "/apex",
            "/product", "/odm", "/metadata", "/linkerconfig", "/bootstrap-apex",
        )

        /** Filesystem types that are never removable music storage. */
        val NON_STORAGE_FS = setOf(
            "proc", "sysfs", "tmpfs", "devpts", "devtmpfs", "cgroup", "cgroup2", "debugfs",
            "tracefs", "securityfs", "selinuxfs", "pstore", "bpf", "configfs", "functionfs",
            "fusectl", "mqueue", "hugetlbfs", "autofs", "ramfs", "overlay", "nsfs", "efivarfs",
            "rpc_pipefs", "inotifyfs", "binfmt_misc", "binder", "pstorefs",
        )

        /** Firmware-specific mount points seen on car head units, TVs, projectors and TV boxes. */
        val PROBE_DIRS = listOf(
            "/storage/sdcard1", "/storage/usb0", "/storage/usb1", "/storage/usb2",
            "/storage/usb3", "/storage/usbdisk", "/storage/usb_disk", "/storage/usbstorage",
            "/storage/usbotg", "/storage/udisk", "/storage/udisk0", "/storage/usbhost",
            "/storage/external_sd", "/storage/external_storage", "/storage/external",
            "/storage/extsd", "/storage/extsd1", "/mnt/usb", "/mnt/usb0", "/mnt/usb1",
            "/mnt/usb2", "/mnt/usb3", "/mnt/usb4", "/mnt/usb_disk", "/mnt/usbdisk",
            "/mnt/usb-storage", "/mnt/usb_storage", "/mnt/usbstorage", "/mnt/usbhost",
            "/mnt/usbhost1", "/mnt/usbhost2", "/mnt/usbhost3", "/mnt/usbhost4",
            "/mnt/udisk", "/mnt/udisk0", "/mnt/udisks", "/mnt/UDISK", "/mnt/external_sd",
            "/mnt/external", "/mnt/extsd", "/mnt/extsd1", "/mnt/sdcard", "/mnt/sdcard2",
            "/mnt/sdcard/ext_sd", "/mnt/sdcard/extsd", "/mnt/media", "/mnt/media_rw",
            "/usb", "/usb_storage", "/udisk", "/media", "/media_rw", "/sdcard",
        )
        val PROBE_PARENTS = listOf(
            "/storage", "/mnt", "/mnt/usb", "/mnt/usb_storage", "/mnt/usbhost", "/mnt/usb_disk",
            "/mnt/udisk", "/mnt/external_sd", "/mnt/extsd", "/mnt/sdcard", "/mnt/media",
            "/storage/usb", "/storage/external_storage",
        )
    }
}
