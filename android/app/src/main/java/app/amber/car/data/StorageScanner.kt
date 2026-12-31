package app.amber.car.data

import android.content.ContentUris
import android.content.Context
import android.database.Cursor
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.SystemClock
import android.os.storage.StorageManager
import android.provider.MediaStore
import android.util.Log
import app.amber.car.StorageAccess
import java.io.File
import java.util.concurrent.atomic.AtomicInteger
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
    /** Raw directory paths picked in the in-app folder browser (used when SAF is unavailable). */
    val manualDirs: List<String> = emptyList(),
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

    /** Tags read on earlier scans; turns a rescan of a big USB drive from minutes into seconds. */
    private val tagCache = TagCache.forApp(context)
    private val tagCacheHits = AtomicInteger(0)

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
        val scanStartedAt = SystemClock.elapsedRealtime()
        tagCacheHits.set(0)
        val diag = ArrayList<String>()
        val fullAccess = StorageAccess.hasFullAccess(context)
        val restricted = !fullAccess && Build.VERSION.SDK_INT >= Build.VERSION_CODES.R
        val versionName = runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull().orEmpty()
        diag += "Amber 版本：${versionName.ifBlank { "未知" }}（targetSdk ${context.applicationInfo.targetSdkVersion}）"
        diag += "设备：${Build.MANUFACTURER} ${Build.MODEL}"
        diag += "系统：Android ${Build.VERSION.RELEASE}（API ${Build.VERSION.SDK_INT}）"
        diag += "旧版存储兼容（targetSdk 29）：${yesNo(StorageAccess.usesLegacyStorage(context))}"
        diag += "全部文件访问：${yesNo(fullAccess)}"
        diag += "受限模式：${yesNo(restricted && StorageAccess.isRestrictedMode(context))}"
        diag += "媒体权限（${StorageAccess.mediaPermission().substringAfterLast('.')}）：${yesNo(StorageAccess.hasMediaPermission(context))}"
        // Once the user picks scan folders by hand (SAF tree grants or in-app raw folder picks), only
        // those folders are used: automatic walks / MediaStore results from other directories are
        // dropped, so the library contains exactly what the user chose.
        val safTreeCount = SafStorage.trees(context).size
        val manualDirs = StorageAccess.manualDirs(context)
        val manual = safTreeCount > 0 || manualDirs.isNotEmpty()
        diag += "系统文件选择器：${yesNo(StorageAccess.hasDocumentTreePicker(context))}"
        diag += "文件选择器：${StorageAccess.pickerDiagnostics(context)}"
        diag += "应用专属目录：${StorageAccess.appDirs(context).joinToString("、") { it.absolutePath }}"
        diag += "扫描模式：${if (manual) "仅已选文件夹（手动选择，忽略自动扫描）" else "自动扫描全部存储"}"
        if (manualDirs.isNotEmpty()) {
            diag += "手动选择的文件夹（目录）：${manualDirs.joinToString("、")}"
        }
        diag += ""

        val roots = if (manual) {
            manualDirs.map { File(it) }
        } else {
            storageRoots()
        }
        Log.i(TAG, "scan roots (${roots.size}): " + roots.joinToString { it.absolutePath })
        val audioFiles = LinkedHashMap<String, File>()
        val m3uFiles = LinkedHashMap<String, File>()
        val rootStats = ArrayList<String>()
        var visited = 0
        var discovered = 0
        // pathKey() resolves canonical paths (a stat per path component, slow on USB / FUSE); all
        // files of one directory share the same canonical parent, so resolve it once per folder.
        val dirCanon = HashMap<String, String>()
        fun walkKey(f: File): String {
            val parent = f.parent ?: return pathKey(f.absolutePath)
            val pk = dirCanon.getOrPut(parent) {
                runCatching { File(parent).canonicalPath }.getOrDefault(parent).replace('\\', '/')
            }
            return if (pk.endsWith("/")) pk + f.name else "$pk/${f.name}"
        }

        for (root in roots) {
            if (!root.isDirectory) {
                rootStats += "· ${root.absolutePath}（不是目录或无法访问）"
                continue
            }
            if (!root.canRead()) {
                rootStats += "· ${root.absolutePath}（不可读）"
                continue
            }
            val rootChildren = runCatching { root.list() }.getOrNull()
            if (rootChildren == null) {
                rootStats += "· ${root.absolutePath}（无法列出目录）"
                continue
            }
            var rootAudio = 0
            var filesSeen = 0
            var dirsSeen = 0
            val rootLabel = root.displayName()
            var lastWalkProgress = SystemClock.elapsedRealtime()
            onProgress("正在扫描 $rootLabel…")
            var walkError: String? = null
            // Plain java.io traversal instead of Files.walkFileTree: some TV / projector firmware
            // ships FUSE-backed USB mounts where NIO throws (or silently reports nothing), while
            // File.listFiles() still works (the in-app file browser relies on it).
            val stack = ArrayDeque<Pair<File, Int>>()
            stack.add(root to 0)
            while (stack.isNotEmpty() && visited < MAX_VISITED) {
                val (dir, depth) = stack.removeLast()
                val children = runCatching { dir.listFiles() }.getOrNull()
                if (children == null) {
                    if (dir == root) walkError = "无法列出目录"
                    continue
                }
                for (f in children) {
                    if (visited >= MAX_VISITED) break
                    val name = f.name
                    if (name.startsWith(".")) continue
                    if (runCatching { f.isDirectory }.getOrDefault(false)) {
                        dirsSeen++
                        if (depth < MAX_DEPTH && !shouldSkipDir(name)) {
                            stack.add(f to (depth + 1))
                        }
                        continue
                    }
                    // Do not gate on File.isFile / length(): on Android 11+ restricted mode the
                    // FUSE layer may deny stat on files the app is not allowed to open (returning
                    // false / 0), even though their names are still listed. Classifying by file
                    // name keeps such tracks visible; playback or MediaStore decides what is usable.
                    visited++
                    filesSeen++
                    if (visited % 64 == 0) {
                        val now = SystemClock.elapsedRealtime()
                        if (now - lastWalkProgress >= 900L) {
                            lastWalkProgress = now
                            onProgress("正在扫描 $rootLabel…已发现 $discovered 首")
                        }
                    }
                    val ext = name.substringAfterLast('.', "").lowercase()
                    when (ext) {
                        in AUDIO_EXTENSIONS -> {
                            val key = walkKey(f)
                            if (audioFiles.putIfAbsent(key, f) == null) {
                                discovered++
                                rootAudio++
                            }
                        }
                        "m3u", "m3u8" -> {
                            val len = runCatching { f.length() }.getOrDefault(0L)
                            if (len <= MAX_M3U_BYTES && !isExportedPlaylist(f)) {
                                m3uFiles.putIfAbsent(walkKey(f), f)
                            }
                        }
                    }
                }
            }
            rootStats += "· ${root.absolutePath} · 列出 ${rootChildren.size} 项（目录 $dirsSeen · 文件 $filesSeen）· 音频 $rootAudio 首" +
                (walkError?.let { " · 中断：$it" } ?: "")
        }

        onProgress("正在读取歌曲信息…")
        val msNotes = ArrayList<String>()
        val msAll = if (manual && manualDirs.isEmpty()) {
            msNotes.add("（已手动选择文件夹，跳过系统媒体库）")
            emptyList()
        } else {
            mediaStoreItems(preferContentUri = restricted, notes = msNotes)
        }
        // With raw folders picked in-app (projectors without SAF) MediaStore can still be the only
        // source of playable content:// URIs, but only records inside the picked folders are kept.
        val msItems = if (manualDirs.isNotEmpty()) {
            val prefixes = manualDirs.map { it.trimEnd('/') }
            val kept = msAll.filter { item ->
                val data = item.dataPath ?: return@filter false
                prefixes.any { p -> data == p || data.startsWith("$p/") }
            }
            msNotes.add("（仅保留已选文件夹内的系统媒体库记录：${kept.size} 首）")
            kept
        } else {
            msAll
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

        // Prefer the playable MediaStore content:// entry when a walked file has the same file name
        // and the raw path cannot be read: on restricted mode, and also on car head units whose USB
        // stick lives on a firmware-specific mount (e.g. /mnt/knox) that only MediaProvider may open
        // even when the app holds "all files access" — readdir() may work while open() gets EACCES.
        val msByName = HashMap<String, MediaStoreItem>()
        for (item in msItems) {
            if (!item.isMusic && isSystemSoundPath(item.dataPath)) continue
            msByName.putIfAbsent(item.track.fileName.lowercase(), item)
        }
        var msPreferred = 0
        val tracksByPath = LinkedHashMap<String, Track>()
        for ((key, file) in audioFiles) {
            val m = metaByPath[key]
            val rawReadable = runCatching { file.canRead() }.getOrDefault(false)
            val ms = if (restricted || !rawReadable) msByName[file.name.lowercase()] else null
            if (ms != null) {
                val dir = ms.track.directory.ifBlank { file.parentFile?.absolutePath.orEmpty() }
                val t = ms.track.copy(
                    fileName = ms.track.fileName.ifBlank { file.name },
                    directory = dir,
                )
                tracksByPath[pathKey(t.path)] = t
                msPreferred++
            } else {
                tracksByPath[key] = Track(
                    path = file.absolutePath,
                    title = m?.title?.takeIf { it.isNotBlank() } ?: TrackTitles.fallbackTitle(file.name),
                    artist = m?.artist.orEmpty(),
                    album = m?.album.orEmpty(),
                    durationMs = m?.durationMs ?: 0L,
                    fileName = file.name,
                    directory = file.parentFile?.absolutePath.orEmpty(),
                )
            }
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
            // Some TV firmwares mark ordinary audio files with IS_MUSIC = 0; keep them unless they
            // are system notification / ringtone sounds.
            if (!item.isMusic && isSystemSoundPath(item.dataPath)) continue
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
            // SAF tracks are the whole library in manual-folder mode (raw walk / MediaStore are
            // skipped), so same-name files in different folders are real separate tracks — e.g.
            // a copy of a song kept in 「单曲循环」 next to the original in 「0212」 must both show
            // up on the 目录 page. Only the exact document URI is treated as a duplicate.
            tracksByPath[key] = t
            remember(t)
            safAdded++
        }

        // Tag enrichment is the slowest part of a scan on USB drives (every track needs a file
        // open); run it on a few worker threads and report progress so a big library never looks
        // frozen on the scan screen.
        val entries = tracksByPath.entries.toList()
        val totalTracks = entries.size
        var tagged = 0
        val enriched = LinkedHashMap<String, Track>(totalTracks)
        if (totalTracks > 0) {
            onProgress("正在读取歌曲标签… 0/$totalTracks")
            val results = arrayOfNulls<Track>(totalTracks)
            val nextIndex = AtomicInteger(0)
            val doneCount = AtomicInteger(0)
            val taggedCount = AtomicInteger(0)
            val cores = Runtime.getRuntime().availableProcessors()
            val workers = maxOf(1, minOf(4, maxOf(2, cores), totalTracks))
            val progressLock = Any()
            var lastProgressAt = SystemClock.elapsedRealtime()
            fun reportProgress(force: Boolean) {
                synchronized(progressLock) {
                    val n = doneCount.get()
                    val now = SystemClock.elapsedRealtime()
                    if (force || n == totalTracks || n % 25 == 0 || now - lastProgressAt >= 700L) {
                        lastProgressAt = now
                        onProgress("正在读取歌曲标签… $n/$totalTracks")
                    }
                }
            }
            val threads = ArrayList<Thread>(workers)
            repeat(workers) { worker ->
                val t = Thread({
                    while (true) {
                        val i = nextIndex.getAndIncrement()
                        if (i >= totalTracks) break
                        val (_, track) = entries[i]
                        val filled = try {
                            enrichTrackTags(track)
                        } catch (_: Throwable) {
                            track
                        }
                        results[i] = filled
                        if (filled !== track) taggedCount.incrementAndGet()
                        doneCount.incrementAndGet()
                        reportProgress(false)
                    }
                }, "amber-tags-$worker")
                t.isDaemon = true
                threads += t
                t.start()
            }
            var interrupted = false
            for (t in threads) {
                while (t.isAlive) {
                    try {
                        t.join()
                    } catch (_: InterruptedException) {
                        interrupted = true
                    }
                }
            }
            if (interrupted) Thread.currentThread().interrupt()
            for (i in entries.indices) {
                enriched[entries[i].key] = results[i] ?: entries[i].value
            }
            tagged = taggedCount.get()
            runCatching { tagCache.flush() }
        }
        if (tagged > 0) diag += "内嵌标签补充：$tagged 首（艺人 / 专辑 / 标题直接读自音频文件标签）"
        diag += "标签缓存命中：${tagCacheHits.get()} 首（未变动的文件不再重新读取）"
        val allTracks = sortTracks(enriched.values.toList())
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
        if (msPreferred > 0) diag += "媒体库地址替换（受限模式 / 文件无法直读）：$msPreferred 首"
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
        diag += ""
        diag += "扫描耗时：${SystemClock.elapsedRealtime() - scanStartedAt} ms"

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
            manualDirs = manualDirs,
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
        var anyFailed = false
        for (volume in volumes) {
            var error: String? = null
            var n = 0
            // Some builds return a volume name from getExternalVolumeNames() that MediaProvider
            // rejects in its per-volume content URI ("Volume ... not found" — e.g. a case mismatch
            // or a removable volume MediaProvider has not registered yet): try the other spelling
            // before giving up on the volume.
            for (candidate in listOf(volume, volume.uppercase(), volume.lowercase()).distinct()) {
                val collection = MediaStore.Audio.Media.getContentUri(candidate)
                error = null
                n = runCatching {
                    queryCollection(collection, projection, preferContentUri, out, notes, candidate)
                }.getOrElse {
                    error = "${it.javaClass.simpleName}: ${it.message}"
                    0
                }
                if (error == null) break
            }
            notes.add("· $volume：$n 首" + (error?.let { "（$it）" } ?: ""))
            if (error != null) anyFailed = true
        }
        if (anyFailed) {
            // "external" is the virtual volume covering every attached volume; when a per-volume
            // query is rejected this still returns the USB drive's indexed tracks.
            val collection = MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
            var error: String? = null
            val n = runCatching {
                queryCollection(collection, projection, preferContentUri, out, notes, "external")
            }.getOrElse {
                error = "${it.javaClass.simpleName}: ${it.message}"
                0
            }
            notes.add("· external（全部卷回退）：$n 首" + (error?.let { "（$it）" } ?: ""))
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
                // A raw path that the app cannot open (open() would fail with EACCES even though the
                // media library lists it, e.g. removable storage on vendor mounts like /mnt/knox) must stay
                // addressed through MediaProvider's content:// URI so ExoPlayer can play it.
                val rawReadable = data != null && runCatching { File(data).canRead() }.getOrDefault(false)
                val path = when {
                    preferContentUri -> contentUri ?: data ?: continue
                    !rawReadable && contentUri != null -> contentUri
                    else -> data ?: contentUri ?: continue
                }
                val display = (if (displayIdx >= 0) c.str(displayIdx) else null).orEmpty()
                    .ifBlank { data?.substringAfterLast('/') ?: path.substringAfterLast('/') }
                val base = TrackTitles.fallbackTitle(display).ifBlank { display }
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
                    directory = data?.substringBeforeLast('/', "").orEmpty(),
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
            val abs = f.absoluteFile
            val canonical = runCatching { f.canonicalFile }.getOrDefault(abs)
            if (!runCatching { canonical.isDirectory }.getOrDefault(false)) return
            // Prefer the canonical path, except when it resolves into a system-only raw mount
            // (e.g. a /storage/... symlink pointing at /mnt/media_rw/...): apps must keep using
            // the /storage alias, so keep that path instead of dropping the volume.
            val key = if (isSystemMount(canonical.absolutePath) && !isSystemMount(abs.absolutePath)) {
                abs.absolutePath
            } else {
                canonical.absolutePath
            }
            if (isSystemMount(key)) return
            candidates.putIfAbsent(key, if (key == abs.absolutePath) abs else canonical)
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

    /**
     * Fills title / artist / album from embedded tags when the track has no title tag or the
     * system media library only supplied file-name placeholders. Title is treated exactly like
     * artist / album: the embedded tag wins; the file name (without extension) is only the
     * fallback when the file carries no title tag. Walks the same sources the desktop scanner
     * reads with lofty: ID3v2 / ID3v1, Vorbis comments, MP4 ilst atoms and RIFF INFO. `content://`
     * tracks (MediaStore in restricted mode / SAF) go through MediaMetadataRetriever instead since
     * they cannot be opened as plain files.
     */
    private fun enrichTrackTags(track: Track): Track {
        val name = track.fileName.ifBlank { track.path.substringAfterLast('/').substringAfterLast('\\') }
        val titleIsFallback = TrackTitles.isFallbackTitle(track.title, name)
        if (track.artist.isNotBlank() && track.album.isNotBlank() && !titleIsFallback) return track
        val isUri = track.path.startsWith("content://")
        val file = if (isUri) null else File(track.path)
        // Cache key: file size + mtime for real files (so a replaced file re-reads its tags),
        // constant for content:// documents (their provider URI is stable for the same file).
        val sig = if (file != null) {
            val len = runCatching { file.length() }.getOrDefault(-1L)
            if (len > 0L) "$len:${runCatching { file.lastModified() }.getOrDefault(0L)}" else null
        } else {
            URI_SIG
        }
        val cached = if (sig != null) tagCache.get(track.path, sig) else null
        val info: TagInfo? = if (cached != null) {
            tagCacheHits.incrementAndGet()
            cached
        } else {
            val read = if (isUri) readTagsFromUri(track.path, name) else AudioTags.read(file!!)
            if (sig != null) tagCache.put(track.path, sig, read ?: TagInfo())
            read
        }
        val newArtist = track.artist.ifBlank { info?.artist.orEmpty() }
        val newAlbum = track.album.ifBlank { info?.album.orEmpty() }
        val tagTitle = info?.title?.trim().orEmpty()
        val newTitle = if (!titleIsFallback) {
            track.title
        } else {
            tagTitle.ifBlank { TrackTitles.fallbackTitle(name) }.ifBlank { track.title }
        }
        if (newTitle == track.title && newArtist == track.artist && newAlbum == track.album) return track
        return track.copy(title = newTitle, artist = newArtist, album = newAlbum)
    }

    /**
     * Reads tags for a `content://` track. MP3 / FLAC / Ogg / WAV keep their tag block near the
     * start of the stream, so the pure-Kotlin reader handles them without spinning up the native
     * MediaMetadataRetriever for every document (which made SAF scans of big folders take
     * minutes). MP4 / M4A — and MP3 files whose tags live only in a trailing ID3v1 chunk — still
     * use the platform retriever.
     */
    private fun readTagsFromUri(path: String, fileName: String): TagInfo? {
        val uri = runCatching { Uri.parse(path) }.getOrNull() ?: return null
        val ext = fileName.substringAfterLast('.', "").lowercase()
        if (ext in STREAM_TAG_EXTENSIONS) {
            val streamed = runCatching {
                context.contentResolver.openInputStream(uri)?.use { input ->
                    AudioTags.readStream(input, ext)
                }
            }.getOrNull()
            if (streamed != null && !streamed.isEmpty()) return streamed
            if (ext != "mp3") return null
        }
        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(context, uri)
            val info = TagInfo(
                title = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_TITLE)?.cleanTagValue().orEmpty(),
                artist = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ARTIST)?.cleanTagValue().orEmpty(),
                album = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_ALBUM)?.cleanTagValue().orEmpty(),
            )
            info.takeUnless { it.isEmpty() }
        } catch (_: Throwable) {
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun shouldSkipDir(name: String): Boolean {
        if (name.startsWith(".")) return true
        return name.lowercase() in SKIP_DIRS
    }

    /** Playlists Amber itself wrote to Download/Amber (via 导出歌单) should not reappear as U-disk playlists. */
    private fun isExportedPlaylist(f: File): Boolean {
        val parent = f.parentFile ?: return false
        if (!parent.name.equals("Amber", ignoreCase = true)) return false
        return parent.parentFile?.name.equals("Download", ignoreCase = true)
    }

    private fun isSystemSoundPath(path: String?): Boolean {
        val p = path?.lowercase() ?: return false
        return p.contains("/ringtones/") || p.contains("/alarms/") ||
            p.contains("/notifications/") || p.contains("/ui/")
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
        const val URI_SIG = "content"
        val AUDIO_EXTENSIONS = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")
        /** Formats whose tag block sits at the start of the file and can be parsed from a stream. */
        val STREAM_TAG_EXTENSIONS = setOf("mp3", "flac", "wav", "ogg", "opus")
        val SKIP_DIRS = setOf(
            "android",
            "lost.dir",
            "\$recycle.bin",
            "system volume information",
            "lost+found",
        )

        /** Directories that never hold user music (system mounts, app-private storage). */
        val BLOCKED_ROOTS = listOf(
            "/mnt/obb", "/mnt/asec", "/mnt/expand", "/mnt/runtime", "/mnt/user", "/mnt/data", "/mnt/androidwritable",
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
