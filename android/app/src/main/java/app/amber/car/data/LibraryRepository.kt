package app.amber.car.data

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.util.Log
import androidx.annotation.RequiresApi
import app.amber.car.StorageAccess
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.io.File

/** Outcome of a direct playlist export (no system file picker involved). */
data class ExportResult(val path: String, val label: String)

/** Result of exporting several playlists into one folder: the folder label and the file names written. */
data class PlaylistExportBatch(val dirLabel: String, val files: List<String>)

/**
 * Owns the scanned library, M3U imports and user playlists. All public methods may block on
 * file IO / SQLite, so callers invoke them on Dispatchers.IO and observe [state].
 */
class LibraryRepository(context: Context) {

    private val appContext = context.applicationContext
    private val scanner = StorageScanner(appContext)
    private val store = PlaylistStore(appContext)
    private val cache = LibraryCache(appContext)

    private val _state = MutableStateFlow(LibraryState())
    val state: StateFlow<LibraryState> = _state.asStateFlow()

    private var index = TrackIndex()
    private var m3uImports: List<M3uImport> = emptyList()
    private var restricted = false

    /** Serialises scans: folder picks / imports can request a scan while another one is running. */
    private val scanLock = Any()

    /** Signalled once the cached library has been restored (or found missing) off the main thread. */
    private val preloadDone = java.util.concurrent.CountDownLatch(1)

    init {
        // Restore the last scan result right away (TV / car units should not re-walk storage on
        // every launch). Parsing the cache can hold a library of thousands of tracks, so it runs
        // on a background thread: the activity can draw its first frame immediately instead of
        // blocking onCreate / composition on low-end TV boxes.
        Thread({
            try {
                val restored = runCatching { loadCachedLibrary() }.getOrDefault(false)
                if (!restored) {
                    // No usable cache: leave the restore screen and let the scan screen take over.
                    _state.update { it.copy(restoringCache = false) }
                }
            } finally {
                preloadDone.countDown()
            }
        }, "amber-cache-load").apply {
            isDaemon = true
            start()
        }
    }

    private fun loadCachedLibrary(): Boolean {
        val snap = cache.load() ?: return false
        synchronized(this) {
            index = TrackIndex(snap.tracks)
            m3uImports = snap.m3uImports
            restricted = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !StorageAccess.hasFullAccess(appContext)
            publish(
                allTracks = snap.tracks,
                scannedRoots = snap.scannedRoots,
                diagnostics = snap.diagnostics,
                safTrees = snap.safTrees,
                walkFound = snap.walkFound,
                mediaStoreFound = snap.mediaStoreFound,
                safFound = snap.safFound,
                manualFolders = snap.manualFolders,
                manualDirs = snap.manualDirs,
                loading = false,
                restoringCache = false,
                scanMessage = "",
            )
        }
        return true
    }

    /**
     * Startup entry point: waits for the background cache restore and only walks storage when no
     * usable cache exists. Explicit 「重新扫描」 keeps calling [scan] directly.
     */
    fun scanIfNeeded() {
        preloadDone.await()
        if (_state.value.scannedAt != 0L) return
        scan()
    }

    /**
     * Walks storage and republishes the library. The (potentially slow) walk itself runs outside
     * the monitor so that quick user actions such as liking a track do not wait for a rescan to
     * finish; only the final state swap is synchronised.
     */
    fun scan() {
        preloadDone.await()
        synchronized(scanLock) {
            _state.update { it.copy(loading = true, restoringCache = false, scanMessage = "准备扫描存储…") }
            val result = scanner.scan { msg -> _state.update { it.copy(scanMessage = msg) } }
            val newIndex = TrackIndex(result.allTracks)
            val newRestricted = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R && !StorageAccess.hasFullAccess(appContext)
            val newImports = result.m3uPlaylists + importedPlaylists()
            val safTrees = SafStorage.trees(appContext).map { it.toString() }
            synchronized(this) {
                index = newIndex
                restricted = newRestricted
                m3uImports = newImports
                publish(
                    allTracks = result.allTracks,
                    scannedRoots = result.scannedRoots,
                    diagnostics = result.diagnostics,
                    safTrees = safTrees,
                    walkFound = result.walkFound,
                    mediaStoreFound = result.mediaStoreFound,
                    safFound = result.safFound,
                    manualFolders = result.manualFolders,
                    manualDirs = result.manualDirs,
                    loading = false,
                    scanMessage = "",
                )
            }
            cache.save(
                LibraryCacheSnapshot(
                    tracks = result.allTracks,
                    m3uImports = newImports,
                    scannedRoots = result.scannedRoots,
                    diagnostics = result.diagnostics,
                    safTrees = safTrees,
                    walkFound = result.walkFound,
                    mediaStoreFound = result.mediaStoreFound,
                    safFound = result.safFound,
                    manualFolders = result.manualFolders,
                    manualDirs = result.manualDirs,
                ),
            )
        }
    }

    /**
     * Copies an M3U/M3U8 picked through the system file picker (SAF) into app storage so it can
     * be listed and re-resolved on every scan. Returns the playlist display name, or null.
     */
    @Synchronized
    fun importPlaylist(uri: Uri): String? {
        val resolver = appContext.contentResolver
        val displayName = runCatching {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            }
        }.getOrNull().orEmpty()

        val bytes = runCatching {
            resolver.openInputStream(uri)?.use { input ->
                val buf = ByteArray(MAX_M3U_BYTES + 1)
                var total = 0
                while (total < buf.size) {
                    val n = input.read(buf, total, buf.size - total)
                    if (n < 0) break
                    total += n
                }
                if (total > MAX_M3U_BYTES) null else buf.copyOf(total)
            }
        }.getOrNull() ?: return null
        if (bytes.isEmpty()) return null
        val parsed = M3u.parseBytes(bytes)
        if (parsed.entries.isEmpty()) return null

        val baseName = displayName.substringAfterLast('/').substringAfterLast('\\').ifBlank { "歌单.m3u8" }
        val stem = baseName.substringBeforeLast('.').ifBlank { baseName }
        val ext = if (baseName.substringAfterLast('.', "").lowercase() == "m3u") "m3u" else "m3u8"
        val safe = stem.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().take(60).ifBlank { "歌单" }

        val dir = importedDir()
        val target = File(dir, "$safe.$ext")
        val tmp = File(dir, "$safe.$ext.tmp")
        val written = runCatching {
            tmp.writeBytes(bytes)
            if (target.exists()) target.delete()
            if (!tmp.renameTo(target)) {
                tmp.copyTo(target, overwrite = true)
                tmp.delete()
            }
        }.isSuccess
        if (!written) {
            tmp.delete()
            return null
        }
        return parsed.name?.trim()?.takeIf { it.isNotEmpty() } ?: safe
    }

    /** Removes an imported playlist copy. Refuses paths outside the app's import folder. */
    fun deleteM3uPlaylist(path: String): Boolean {
        val removed = synchronized(this) {
            val canonical = runCatching { File(path).canonicalFile }.getOrNull() ?: return false
            if (canonical.parentFile != runCatching { importedDir().canonicalFile }.getOrNull()) return false
            canonical.delete()
        }
        if (removed) scan()
        return removed
    }

    @Synchronized
    fun createPlaylist(name: String): Long {
        val id = store.createPlaylist(name)
        publish()
        return id
    }

    @Synchronized
    fun renamePlaylist(id: Long, name: String) {
        store.renamePlaylist(id, name)
        publish()
    }

    @Synchronized
    fun deletePlaylist(id: Long) {
        store.deletePlaylist(id)
        publish()
    }

    /** Writes [playlist] as a desktop-compatible M3U8 document to the SAF [uri]. */
    @Synchronized
    fun exportPlaylist(uri: Uri, playlist: Playlist): Boolean {
        val bytes = M3u.format(playlist.name, playlist.tracks).toByteArray(Charsets.UTF_8)
        val resolver = appContext.contentResolver
        val written = runCatching {
            resolver.openOutputStream(uri, "wt")?.use { out ->
                out.write(bytes)
                out.flush()
                true
            }
        }.getOrNull()
        if (written == true) return true
        return runCatching {
            resolver.openOutputStream(uri, "w")?.use { out ->
                out.write(bytes)
                out.flush()
                true
            } ?: false
        }.getOrDefault(false)
    }

    /**
     * Direct export for devices without a system "save as" picker (most TVs / projectors): writes
     * `<name>.m3u8` to `Download/Amber/` via MediaStore (API 29+, no permission needed) or a plain
     * file, falling back to the app-specific external directory. Returns the user-facing location.
     */
    @Synchronized
    fun exportPlaylistToStorage(playlist: Playlist): ExportResult? {
        val bytes = M3u.format(playlist.name, playlist.tracks).toByteArray(Charsets.UTF_8)
        val baseName = exportFileName(playlist.name)
        val relative = "${Environment.DIRECTORY_DOWNLOADS}/$EXPORT_DIR"
        // 1) Plain file into the public Download/Amber folder (legacy storage + storage permission).
        val publicDir = File(
            runCatching { Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS) }.getOrNull()
                ?: File(Environment.getExternalStorageDirectory(), Environment.DIRECTORY_DOWNLOADS),
            EXPORT_DIR,
        )
        val publicResult = runCatching {
            if (!publicDir.exists()) publicDir.mkdirs()
            val target = File(publicDir, baseName)
            target.writeBytes(bytes)
            runCatching { target.setReadable(true, false) }
            ExportResult(target.absolutePath, "内部存储/$relative/$baseName")
        }.onFailure { Log.w(TAG, "public export failed: ${it.message}") }.getOrNull()
        if (publicResult != null) return publicResult
        // 2) MediaStore Downloads (API 29+, works on some devices without write permission).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val viaStore = runCatching { exportViaMediaStore(baseName, bytes) }
                .onFailure { Log.w(TAG, "MediaStore export failed: ${it.message}") }
                .getOrNull()
            if (viaStore != null) return viaStore
        }
        // 3) App-specific external directory, always writable without any permission.
        val appDir = File(
            appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: appContext.filesDir,
            EXPORT_DIR,
        )
        return runCatching {
            if (!appDir.exists()) appDir.mkdirs()
            val target = File(appDir, baseName)
            target.writeBytes(bytes)
            ExportResult(target.absolutePath, target.absolutePath)
        }.getOrNull()
    }

    /**
     * Writes [playlist] as `<name>.m3u8` into an arbitrary folder picked in the in-app browser
     * (internal storage or a USB drive root / sub folder). Returns the user-facing location.
     */
    @Synchronized
    fun exportPlaylistToDirectory(dirPath: String, playlist: Playlist): ExportResult? {
        val bytes = M3u.format(playlist.name, playlist.tracks).toByteArray(Charsets.UTF_8)
        val baseName = exportFileName(playlist.name)
        val dir = File(dirPath)
        return runCatching {
            if (!dir.exists()) dir.mkdirs()
            require(dir.isDirectory) { "not a directory" }
            val target = File(dir, baseName)
            target.writeBytes(bytes)
            runCatching { target.setReadable(true, false) }
            ExportResult(target.absolutePath, exportDirLabel(dir, baseName))
        }.onFailure { Log.w(TAG, "dir export failed: ${it.message}") }.getOrNull()
    }

    /**
     * Exports every non-empty playlist in [playlists] as its own `<name>.m3u8` into the default
     * `Download/Amber/` folder (public dir → MediaStore → app-specific dir). Duplicate names get a
     * ` (2)` suffix so nothing is overwritten.
     */
    @Synchronized
    fun exportPlaylistsToStorage(playlists: List<Playlist>): PlaylistExportBatch? {
        val exportable = playlists.filter { it.tracks.isNotEmpty() }
        if (exportable.isEmpty()) return null
        val relative = "${Environment.DIRECTORY_DOWNLOADS}/$EXPORT_DIR"
        val used = HashSet<String>()
        val names = exportable.map { uniqueExportName(it.name, used) }
        val payloads = exportable.mapIndexed { i, p ->
            names[i] to M3u.format(p.name, p.tracks).toByteArray(Charsets.UTF_8)
        }
        // 1) Plain files into the public Download/Amber folder (legacy storage + storage permission).
        val publicDir = File(
            runCatching { Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS) }.getOrNull()
                ?: File(Environment.getExternalStorageDirectory(), Environment.DIRECTORY_DOWNLOADS),
            EXPORT_DIR,
        )
        val publicBatch = runCatching {
            if (!publicDir.exists()) publicDir.mkdirs()
            val files = ArrayList<String>()
            for ((name, bytes) in payloads) {
                val target = File(publicDir, name)
                target.writeBytes(bytes)
                runCatching { target.setReadable(true, false) }
                files.add(name)
            }
            PlaylistExportBatch("内部存储/$relative", files)
        }.onFailure { Log.w(TAG, "public batch export failed: ${it.message}") }.getOrNull()
        if (publicBatch != null) return publicBatch
        // 2) MediaStore Downloads (API 29+, works on some devices without write permission).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val viaStore = runCatching {
                val files = ArrayList<String>()
                for ((name, bytes) in payloads) {
                    exportViaMediaStore(name, bytes) ?: error("mediastore failed for $name")
                    files.add(name)
                }
                PlaylistExportBatch("内部存储/$relative", files)
            }.onFailure { Log.w(TAG, "MediaStore batch export failed: ${it.message}") }.getOrNull()
            if (viaStore != null) return viaStore
        }
        // 3) App-specific external directory, always writable without any permission.
        val appDir = File(
            appContext.getExternalFilesDir(Environment.DIRECTORY_DOWNLOADS) ?: appContext.filesDir,
            EXPORT_DIR,
        )
        return runCatching {
            if (!appDir.exists()) appDir.mkdirs()
            val files = ArrayList<String>()
            for ((name, bytes) in payloads) {
                val target = File(appDir, name)
                target.writeBytes(bytes)
                files.add(name)
            }
            PlaylistExportBatch(appDir.absolutePath, files)
        }.onFailure { Log.w(TAG, "app dir batch export failed: ${it.message}") }.getOrNull()
    }

    /**
     * Exports every non-empty playlist in [playlists] as its own `<name>.m3u8` into the folder
     * picked in the in-app browser (internal storage or a USB drive root / sub folder).
     */
    @Synchronized
    fun exportPlaylistsToDirectory(dirPath: String, playlists: List<Playlist>): PlaylistExportBatch? {
        val exportable = playlists.filter { it.tracks.isNotEmpty() }
        if (exportable.isEmpty()) return null
        val dir = File(dirPath)
        return runCatching {
            if (!dir.exists()) dir.mkdirs()
            require(dir.isDirectory) { "not a directory" }
            val used = HashSet<String>()
            val files = ArrayList<String>()
            for (p in exportable) {
                val baseName = uniqueExportName(p.name, used)
                val target = File(dir, baseName)
                target.writeBytes(M3u.format(p.name, p.tracks).toByteArray(Charsets.UTF_8))
                runCatching { target.setReadable(true, false) }
                files.add(baseName)
            }
            PlaylistExportBatch(exportDirLabel(dir, "").trimEnd('/'), files)
        }.onFailure { Log.w(TAG, "batch dir export failed: ${it.message}") }.getOrNull()
    }

    private fun exportDirLabel(dir: File, baseName: String): String {
        val primary = runCatching { Environment.getExternalStorageDirectory()?.absolutePath }
            .getOrNull().orEmpty().trimEnd('/')
        val abs = dir.absolutePath.trimEnd('/')
        return when {
            primary.isNotBlank() && abs == primary -> "内部存储/$baseName"
            primary.isNotBlank() && abs.startsWith("$primary/") ->
                "内部存储/" + abs.removePrefix("$primary/") + "/$baseName"
            else -> "U盘 $abs/$baseName"
        }
    }

    @RequiresApi(Build.VERSION_CODES.Q)
    private fun exportViaMediaStore(baseName: String, bytes: ByteArray): ExportResult? {
        val resolver = appContext.contentResolver
        val relative = "${Environment.DIRECTORY_DOWNLOADS}/$EXPORT_DIR"
        val relativeWithSlash = "$relative/"
        val collection = MediaStore.Downloads.EXTERNAL_CONTENT_URI
        val existingId = runCatching {
            resolver.query(
                collection,
                arrayOf(MediaStore.Downloads._ID),
                "${MediaStore.Downloads.DISPLAY_NAME} = ? AND ${MediaStore.Downloads.RELATIVE_PATH} LIKE ?",
                arrayOf(baseName, "$relativeWithSlash%"),
                null,
            )?.use { c -> if (c.moveToFirst()) c.getLong(0) else null }
        }.getOrNull()
        val uri = if (existingId != null) {
            android.content.ContentUris.withAppendedId(collection, existingId)
        } else {
            val values = ContentValues().apply {
                put(MediaStore.Downloads.DISPLAY_NAME, baseName)
                put(MediaStore.Downloads.MIME_TYPE, "audio/x-mpegurl")
                put(MediaStore.Downloads.RELATIVE_PATH, relativeWithSlash)
                put(MediaStore.Downloads.IS_PENDING, 1)
            }
            resolver.insert(collection, values) ?: return null
        }
        val written = runCatching {
            resolver.openOutputStream(uri, "wt")?.use { out ->
                out.write(bytes)
                out.flush()
                true
            } ?: false
        }.getOrDefault(false)
        if (!written) {
            if (existingId == null) runCatching { resolver.delete(uri, null, null) }
            return null
        }
        if (existingId == null) {
            runCatching {
                resolver.update(uri, ContentValues().apply { put(MediaStore.Downloads.IS_PENDING, 0) }, null, null)
            }
        }
        return ExportResult("/storage/emulated/0/$relativeWithSlash$baseName", "内部存储/$relativeWithSlash$baseName")
    }

    private fun exportFileName(raw: String): String = uniqueExportName(raw, HashSet())

    /** Turns [raw] into a safe `<stem>.m3u8` file name, appending ` (2)`, ` (3)`… on collisions. */
    private fun uniqueExportName(raw: String, used: MutableSet<String>): String {
        val stem = raw.replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_").trim().take(60).ifBlank { "歌单" }
        var candidate = "$stem.m3u8"
        var n = 2
        while (!used.add(candidate.lowercase())) {
            candidate = "$stem ($n).m3u8"
            n++
        }
        return candidate
    }

    @Synchronized
    fun setPlaylistTracks(id: Long, tracks: List<Track>) {
        store.setTracks(id, tracks)
        publish()
    }

    /** Toggles the liked state of [path] and returns the new state (true = liked). */
    @Synchronized
    fun toggleLike(path: String): Boolean {
        val liked = store.likedPaths().contains(path)
        store.setLiked(path, !liked)
        publish()
        return !liked
    }

    /** Marks every path in [paths] as liked in one publish; returns how many were newly added. */
    @Synchronized
    fun addLiked(paths: List<String>): Int {
        val existing = store.likedPaths().toHashSet()
        val fresh = paths.filter { it.isNotBlank() && existing.add(it) }
        if (fresh.isEmpty()) return 0
        fresh.forEach { store.setLiked(it, true) }
        publish()
        return fresh.size
    }

    /** Moves [path] to the top of 最近播放. */
    @Synchronized
    fun recordRecent(path: String) {
        store.recordRecent(path, System.currentTimeMillis())
        publish()
    }

    @Synchronized
    fun clearRecent() {
        store.clearRecent()
        publish()
    }

    @Synchronized
    fun playlist(id: String): Playlist? {
        val s = _state.value
        return when (id) {
            Playlist.ID_LIKED -> s.liked
            Playlist.ID_RECENT -> s.recent
            else -> s.playlists.firstOrNull { it.id == id }
        }
    }

    private fun importedDir(): File = File(appContext.filesDir, "imported_playlists").apply { mkdirs() }

    private fun importedPlaylists(): List<M3uImport> {
        val dir = importedDir()
        val files = dir.listFiles { f ->
            f.isFile && f.length() in 1..MAX_M3U_BYTES &&
                f.extension.lowercase() in setOf("m3u", "m3u8")
        } ?: return emptyList()
        return files.sortedBy { it.name.lowercase() }.mapNotNull { file ->
            val parsed = runCatching { M3u.parseBytes(file.readBytes()) }.getOrNull() ?: return@mapNotNull null
            if (parsed.entries.isEmpty()) return@mapNotNull null
            val resolved = M3u.resolve(file.parentFile ?: dir, parsed, index)
            M3uImport(
                path = file.absolutePath,
                name = M3u.playlistName(file, parsed),
                tracks = resolved.tracks,
                missingCount = resolved.missingCount,
                imported = true,
            )
        }
    }

    private fun publish(
        allTracks: List<Track> = _state.value.allTracks,
        scannedRoots: List<String> = _state.value.scannedRoots,
        diagnostics: String = _state.value.diagnostics,
        safTrees: List<String> = _state.value.safTrees,
        walkFound: Int = _state.value.walkFound,
        mediaStoreFound: Int = _state.value.mediaStoreFound,
        safFound: Int = _state.value.safFound,
        manualFolders: Boolean = _state.value.manualFolders,
        manualDirs: List<String> = _state.value.manualDirs,
        // Quick actions (like / recent / playlist edits) keep a running scan's progress intact;
        // only the scan itself (and cache restore) clears it.
        loading: Boolean = _state.value.loading,
        scanMessage: String = _state.value.scanMessage,
        restoringCache: Boolean = _state.value.restoringCache,
    ) {
        val playlists = ArrayList<Playlist>()
        playlists.add(
            Playlist(
                id = Playlist.ID_ALL,
                name = "全部歌曲",
                kind = PlaylistKind.ALL,
                subtitle = when {
                    manualFolders -> "已选文件夹"
                    restricted -> "本机与 U 盘（受限模式）"
                    else -> "本机与 U 盘"
                },
                tracks = allTracks,
            ),
        )
        val liked = Playlist(
            id = Playlist.ID_LIKED,
            name = "我喜欢",
            kind = PlaylistKind.LIKED,
            subtitle = "收藏的歌曲",
            tracks = store.likedPaths().mapNotNull { index.findExact(it) },
        )
        val recent = Playlist(
            id = Playlist.ID_RECENT,
            name = "最近播放",
            kind = PlaylistKind.RECENT,
            subtitle = "最近听过",
            tracks = store.recentPaths(MAX_RECENT).mapNotNull { index.findExact(it) },
        )
        for (sp in store.listPlaylists()) {
            val stored = store.tracks(sp.id)
            val live = ArrayList<Track>()
            for (st in stored) {
                val track = index.findExact(st.path) ?: continue
                val base = File(track.path).nameWithoutExtension
                val titleFallback = TrackTitles.isFallbackTitle(track.title, base)
                val untagged = track.artist.isBlank() || titleFallback
                live.add(
                    if (untagged) {
                        track.copy(
                            title = if (titleFallback) st.title.ifBlank { track.title } else track.title,
                            artist = track.artist.ifBlank { st.artist },
                            durationMs = if (track.durationMs > 0) track.durationMs else st.durationMs,
                        )
                    } else {
                        track
                    },
                )
            }
            playlists.add(
                Playlist(
                    id = Playlist.userId(sp.id),
                    name = sp.name,
                    kind = PlaylistKind.USER,
                    subtitle = "自建歌单",
                    tracks = live,
                    missingCount = stored.size - live.size,
                ),
            )
        }
        for (imp in m3uImports) {
            val subtitle = when {
                imp.imported && imp.missingCount > 0 -> "已导入歌单 · 缺失 ${imp.missingCount} 首"
                imp.imported -> "已导入歌单"
                imp.missingCount > 0 -> "U 盘歌单 · 缺失 ${imp.missingCount} 首"
                else -> "U 盘歌单"
            }
            playlists.add(
                Playlist(
                    id = Playlist.m3uId(imp.path),
                    name = imp.name,
                    kind = PlaylistKind.M3U,
                    subtitle = subtitle,
                    tracks = imp.tracks,
                    missingCount = imp.missingCount,
                    imported = imp.imported,
                ),
            )
        }
        _state.value = LibraryState(
            loading = loading,
            scanMessage = scanMessage,
            restoringCache = restoringCache,
            allTracks = allTracks,
            playlists = playlists,
            scannedAt = System.currentTimeMillis(),
            restricted = restricted,
            scannedRoots = scannedRoots,
            diagnostics = diagnostics,
            safTrees = safTrees,
            walkFound = walkFound,
            mediaStoreFound = mediaStoreFound,
            safFound = safFound,
            manualFolders = manualFolders,
            manualDirs = manualDirs,
            liked = liked,
            recent = recent,
        )
    }

    private companion object {
        const val MAX_M3U_BYTES = 4 * 1024 * 1024
        const val MAX_RECENT = 200
        const val EXPORT_DIR = "Amber"
        const val TAG = "AmberExport"
    }
}
