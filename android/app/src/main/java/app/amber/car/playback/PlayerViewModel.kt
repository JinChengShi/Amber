package app.amber.car.playback

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.net.Uri
import androidx.core.content.ContextCompat
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.session.MediaController
import androidx.media3.session.SessionToken
import app.amber.car.StorageAccess
import app.amber.car.data.LibraryRepository
import app.amber.car.data.LibraryState
import app.amber.car.data.LibraryGroups
import app.amber.car.data.DirectoryGroups
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.SafStorage
import app.amber.car.data.Track
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.random.Random

data class PlayerUiState(
    val connected: Boolean = false,
    val hasQueue: Boolean = false,
    val isPlaying: Boolean = false,
    val playWhenReady: Boolean = false,
    val buffering: Boolean = false,
    val currentIndex: Int = -1,
    val currentPath: String? = null,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val title: String = "",
    val artist: String = "",
    val album: String = "",
    val shuffle: Boolean = false,
    val repeatMode: Int = Player.REPEAT_MODE_ALL,
    val queuePlaylistId: String? = null,
    /** Snapshot of the current play queue, used by the expanded player's queue sheet. */
    val queue: List<Track> = emptyList(),
)

/**
 * Activity-scoped state holder: owns the library repository, talks to [PlaybackService] through a
 * MediaController and persists the last playback session so ignition cycles resume where the
 * driver left off.
 */
class PlayerViewModel(app: Application) : AndroidViewModel(app) {

    private val repo = LibraryRepository(app)
    val library: StateFlow<LibraryState> = repo.state

    private val prefs = app.getSharedPreferences("amber_car", Context.MODE_PRIVATE)

    private val _player = MutableStateFlow(
        PlayerUiState(
            shuffle = prefs.getBoolean(KEY_SHUFFLE, false),
            repeatMode = prefs.getInt(KEY_REPEAT, Player.REPEAT_MODE_ALL),
            queuePlaylistId = prefs.getString(KEY_PLAYLIST_ID, null),
        ),
    )
    val player: StateFlow<PlayerUiState> = _player.asStateFlow()

    private val _messages = MutableSharedFlow<String>(extraBufferCapacity = 4)
    val messages: SharedFlow<String> = _messages.asSharedFlow()

    private var controller: MediaController? = null
    private val controllerFuture =
        MediaController.Builder(
            app,
            SessionToken(app, ComponentName(app, PlaybackService::class.java)),
        ).buildAsync()

    private var queue: List<Track> = emptyList()
    private var queuePlaylistId: String? = _player.value.queuePlaylistId
    private var scanJob: Job? = null
    private var lastRecentPath: String? = null
    private var restoreChecked = false
    private var lastSavedPositionMs = -1L
    private var errorStreak = 0

    private val listener = object : Player.Listener {
        override fun onEvents(player: Player, events: Player.Events) {
            errorStreak = if (player.playbackState == Player.STATE_READY) 0 else errorStreak
            syncFromController()
            // The library scan and the controller handshake finish in arbitrary order.
            restoreSessionIfNeeded()
        }

        override fun onPlayerError(error: PlaybackException) {
            val c = controller
            val failedTitle = _player.value.title.ifBlank { "当前歌曲" }
            errorStreak++
            if (c != null && errorStreak <= 1 && c.mediaItemCount > 1 && c.hasNextMediaItem()) {
                _messages.tryEmit("无法播放「$failedTitle」，已跳到下一首")
                c.seekToNextMediaItem()
                c.prepare()
                c.play()
            } else {
                _messages.tryEmit("无法播放「$failedTitle」：文件可能已损坏或格式不支持")
                c?.pause()
            }
        }
    }

    init {
        controllerFuture.addListener(
            {
                runCatching {
                    val c = controllerFuture.get()
                    controller = c
                    // ExoPlayer starts with REPEAT_MODE_OFF; apply Amber's persisted car defaults
                    // (list loop + previous shuffle setting) before any playback starts.
                    c.repeatMode = prefs.getInt(KEY_REPEAT, Player.REPEAT_MODE_ALL)
                    c.shuffleModeEnabled = prefs.getBoolean(KEY_SHUFFLE, false)
                    c.addListener(listener)
                    _player.update { it.copy(connected = true) }
                    syncFromController()
                    restoreSessionIfNeeded()
                }.onFailure {
                    _messages.tryEmit("播放服务连接失败：${it.message ?: "未知错误"}")
                }
            },
            ContextCompat.getMainExecutor(app),
        )
        // Position clock for the progress bar, plus periodic session persistence.
        viewModelScope.launch {
            while (isActive) {
                delay(300)
                val c = controller ?: continue
                val d = c.duration
                _player.update { state ->
                    state.copy(
                        positionMs = c.currentPosition.coerceAtLeast(0L),
                        durationMs = if (d > 0 && d != C.TIME_UNSET) d else state.durationMs,
                        isPlaying = c.isPlaying,
                        playWhenReady = c.playWhenReady,
                        buffering = c.playbackState == Player.STATE_BUFFERING,
                    )
                }
                persistSessionThrottled(position = c.currentPosition)
                maybeRecordRecent(c)
            }
        }
    }

    /** Records the current track into 最近播放 once per transition, when playback actually starts. */
    private fun maybeRecordRecent(c: MediaController) {
        val path = c.currentMediaItem?.mediaId
        if (!c.playWhenReady || path.isNullOrBlank()) {
            if (path.isNullOrBlank() || c.playbackState == Player.STATE_ENDED) lastRecentPath = null
            return
        }
        if (path == lastRecentPath) return
        lastRecentPath = path
        viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.recordRecent(path) }
        }
    }

    // ------------------------------------------------------------------ library

    fun scanLibrary() {
        if (scanJob?.isActive == true) return
        scanJob = viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.scan() }
            restoreSessionIfNeeded()
        }
    }

    /** Startup helper: uses the cached library when present, scans only when there is no cache. */
    fun ensureLibrary() {
        if (scanJob?.isActive == true) return
        scanJob = viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.scanIfNeeded() }
            restoreSessionIfNeeded()
        }
    }

    fun createPlaylist(name: String, onCreated: (String) -> Unit) {
        val clean = name.trim()
        if (clean.isEmpty()) return
        viewModelScope.launch {
            val id = withContext(Dispatchers.IO) { repo.createPlaylist(clean) }
            onCreated(Playlist.userId(id))
        }
    }

    fun renamePlaylist(id: String, name: String) {
        val numeric = id.removePrefix("user:").toLongOrNull() ?: return
        val clean = name.trim()
        if (clean.isEmpty()) return
        viewModelScope.launch { withContext(Dispatchers.IO) { repo.renamePlaylist(numeric, clean) } }
    }

    fun deletePlaylist(id: String) {
        val numeric = id.removePrefix("user:").toLongOrNull()
        val m3uPath = id.takeIf { it.startsWith(Playlist.M3U_PREFIX) }?.removePrefix(Playlist.M3U_PREFIX)
        if (numeric == null && m3uPath == null) return
        viewModelScope.launch {
            val removed = withContext(Dispatchers.IO) {
                if (numeric != null) {
                    repo.deletePlaylist(numeric)
                    true
                } else {
                    repo.deleteM3uPlaylist(m3uPath!!)
                }
            }
            if (removed && queuePlaylistId == id) {
                // Keep playing the in-memory queue but stop highlighting a playlist that is gone.
                queuePlaylistId = null
                _player.update { it.copy(queuePlaylistId = null) }
                prefs.edit().remove(KEY_PLAYLIST_ID).apply()
            }
        }
    }

    fun importPlaylist(uri: Uri) {
        viewModelScope.launch {
            val name = withContext(Dispatchers.IO) { repo.importPlaylist(uri) }
            if (name == null) {
                _messages.tryEmit("导入歌单失败：所选文件不是有效的 M3U / M3U8 歌单")
                return@launch
            }
            withContext(Dispatchers.IO) { repo.scan() }
            restoreSessionIfNeeded()
            _messages.tryEmit("已导入歌单「$name」")
        }
    }

    /** Persists a folder grant from the system folder picker and rescans the library. */
    fun addSafTree(uri: Uri) {
        viewModelScope.launch {
            val err = withContext(Dispatchers.IO) {
                SafStorage.addTree(getApplication(), uri)
            }
            if (err != null) {
                _messages.tryEmit(err)
                return@launch
            }
            withContext(Dispatchers.IO) { repo.scan() }
            restoreSessionIfNeeded()
            _messages.tryEmit("已添加文件夹并重新扫描曲库")
        }
    }

    /** Releases a persisted folder grant and rescans. */
    fun removeSafTree(uri: Uri) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                SafStorage.removeTree(getApplication(), uri)
                repo.scan()
            }
            restoreSessionIfNeeded()
            _messages.tryEmit("已移除文件夹授权")
        }
    }

    /** Stores a folder picked in the in-app browser (no system picker) and rescans only it. */
    fun addManualDir(path: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                StorageAccess.addManualDir(getApplication(), path)
                repo.scan()
            }
            restoreSessionIfNeeded()
            _messages.tryEmit("已选择文件夹并重新扫描曲库")
        }
    }

    fun removeManualDir(path: String) {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                StorageAccess.removeManualDir(getApplication(), path)
                repo.scan()
            }
            restoreSessionIfNeeded()
            _messages.tryEmit("已移除文件夹")
        }
    }

    /** Drops every manually picked folder so automatic scanning of all storage resumes. */
    fun clearSafTrees() {
        viewModelScope.launch {
            withContext(Dispatchers.IO) {
                val app = getApplication<Application>()
                SafStorage.trees(app).forEach { SafStorage.removeTree(app, it) }
                StorageAccess.clearManualDirs(app)
                repo.scan()
            }
            restoreSessionIfNeeded()
            _messages.tryEmit("已清除已选文件夹，恢复自动扫描")
        }
    }

    fun setPlaylistTracks(id: String, tracks: List<Track>) {
        val numeric = id.removePrefix("user:").toLongOrNull() ?: return
        viewModelScope.launch { withContext(Dispatchers.IO) { repo.setPlaylistTracks(numeric, tracks) } }
    }

    /** Appends a track to a user playlist (used by the player's «添加到歌单» dialog). */
    fun addTrackToPlaylist(playlistId: String, track: Track) {
        val playlist = repo.playlist(playlistId) ?: return
        if (playlist.kind != PlaylistKind.USER) return
        val numeric = playlistId.removePrefix("user:").toLongOrNull() ?: return
        if (playlist.tracks.any { it.path == track.path }) {
            _messages.tryEmit("「${playlist.name}」里已经有这首歌了")
            return
        }
        val updated = playlist.tracks + track
        viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.setPlaylistTracks(numeric, updated) }
            _messages.tryEmit("已添加到歌单「${playlist.name}」")
        }
    }

    /**
     * Batch variant of [addTrackToPlaylist]: appends every track not already in the playlist
     * (duplicates inside [tracks] are collapsed too) and reports how many were added / skipped.
     */
    fun addTracksToPlaylist(playlistId: String, tracks: List<Track>) {
        if (playlistId == Playlist.ID_LIKED) {
            addTracksToLiked(tracks)
            return
        }
        val playlist = repo.playlist(playlistId) ?: return
        if (playlist.kind != PlaylistKind.USER) return
        val numeric = playlistId.removePrefix("user:").toLongOrNull() ?: return
        val seen = playlist.tracks.mapTo(HashSet()) { it.path }
        val fresh = tracks.filter { it.path.isNotBlank() && seen.add(it.path) }
        if (fresh.isEmpty()) {
            val single = tracks.size <= 1
            _messages.tryEmit(
                if (single) "「${playlist.name}」里已经有这首歌了"
                else "所选歌曲都已在「${playlist.name}」里了",
            )
            return
        }
        val updated = playlist.tracks + fresh
        viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.setPlaylistTracks(numeric, updated) }
            val skipped = tracks.size - fresh.size
            _messages.tryEmit(
                when {
                    tracks.size == 1 -> "已添加到歌单「${playlist.name}」"
                    skipped > 0 -> "已添加 ${fresh.size} 首到歌单「${playlist.name}」（跳过 $skipped 首已存在）"
                    else -> "已添加 ${fresh.size} 首到歌单「${playlist.name}」"
                },
            )
        }
    }

    /** Adds [tracks] to 我喜欢 (skipping ones already liked) and reports the result. */
    private fun addTracksToLiked(tracks: List<Track>) {
        val liked = repo.playlist(Playlist.ID_LIKED) ?: return
        val seen = liked.tracks.mapTo(HashSet()) { it.path }
        val fresh = tracks.filter { it.path.isNotBlank() && seen.add(it.path) }
        if (fresh.isEmpty()) {
            val single = tracks.size <= 1
            _messages.tryEmit(
                if (single) "「我喜欢」里已经有这首歌了"
                else "所选歌曲都已在「我喜欢」里了",
            )
            return
        }
        viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.addLiked(fresh.map { it.path }) }
            val skipped = tracks.size - fresh.size
            _messages.tryEmit(
                when {
                    tracks.size == 1 -> "已添加到「我喜欢」"
                    skipped > 0 -> "已添加 ${fresh.size} 首到「我喜欢」（跳过 $skipped 首已存在）"
                    else -> "已添加 ${fresh.size} 首到「我喜欢」"
                },
            )
        }
    }

    /**
     * Toggles the track in 我喜欢. [notify] is false when the caller already shows its own
     * in-page feedback (the now-playing screen), so no duplicate toast is queued for later.
     */
    fun toggleLike(track: Track, notify: Boolean = true) {
        if (track.path.isBlank()) return
        viewModelScope.launch {
            val liked = withContext(Dispatchers.IO) { repo.toggleLike(track.path) }
            if (notify) _messages.tryEmit(if (liked) "已添加到「我喜欢」" else "已取消喜欢")
        }
    }

    fun clearRecent() {
        viewModelScope.launch {
            withContext(Dispatchers.IO) { repo.clearRecent() }
            _messages.tryEmit("已清空最近播放")
        }
    }

    fun exportPlaylist(uri: Uri, playlist: Playlist) {
        viewModelScope.launch {
            val ok = withContext(Dispatchers.IO) { repo.exportPlaylist(uri, playlist) }
            _messages.tryEmit(if (ok) "已导出歌单「${playlist.name}」" else "导出歌单失败，请重试")
        }
    }

    /**
     * Export without a system save dialog (most TVs / projectors): writes into Download/Amber and
     * reports the location, so 导出歌单 always works even without a file picker.
     */
    fun exportPlaylistDirect(playlist: Playlist) {
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) { repo.exportPlaylistToStorage(playlist) }
            if (result == null) {
                _messages.tryEmit("导出歌单失败，请检查存储权限后重试")
            } else {
                _messages.tryEmit("已导出「${playlist.name}」→ ${result.label}")
            }
        }
    }

    /** Export into a folder chosen in the in-app browser (internal storage or USB drive). */
    fun exportPlaylistToDir(dirPath: String, playlist: Playlist) {
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) {
                repo.exportPlaylistToDirectory(dirPath, playlist)
            }
            if (result == null) {
                _messages.tryEmit("导出歌单失败：该文件夹无法写入，请换一个 U 盘文件夹或检查存储权限")
            } else {
                _messages.tryEmit("已导出「${playlist.name}」→ ${result.label}")
            }
        }
    }

    /** Exports every playlist (including 我喜欢) into the default Download/Amber folder. */
    fun exportAllPlaylistsDirect(playlists: List<Playlist>) {
        viewModelScope.launch {
            val batch = withContext(Dispatchers.IO) { repo.exportPlaylistsToStorage(playlists) }
            if (batch == null) {
                _messages.tryEmit("导出歌单失败，请检查存储权限后重试")
            } else {
                _messages.tryEmit("已导出 ${batch.files.size} 个歌单 → ${batch.dirLabel}")
            }
        }
    }

    /** Exports every playlist (including 我喜欢) into a folder chosen in the in-app browser. */
    fun exportAllPlaylistsToDir(dirPath: String, playlists: List<Playlist>) {
        viewModelScope.launch {
            val batch = withContext(Dispatchers.IO) {
                repo.exportPlaylistsToDirectory(dirPath, playlists)
            }
            if (batch == null) {
                _messages.tryEmit("导出歌单失败：该文件夹无法写入，请换一个 U 盘文件夹或检查存储权限")
            } else {
                _messages.tryEmit("已导出 ${batch.files.size} 个歌单 → ${batch.dirLabel}")
            }
        }
    }

    // ------------------------------------------------------------------ playback

    fun playPlaylist(playlist: Playlist, startIndex: Int = 0, shuffle: Boolean? = null) {
        val c = controller ?: run {
            _messages.tryEmit("播放服务尚未就绪，请稍后再试")
            return
        }
        if (playlist.tracks.isEmpty()) {
            _messages.tryEmit("「${playlist.name}」里还没有可播放的歌曲")
            return
        }
        val idx = startIndex.coerceIn(0, playlist.tracks.lastIndex)
        val items = playlist.tracks.map { it.toMediaItem() }
        queue = playlist.tracks
        queuePlaylistId = playlist.id
        errorStreak = 0
        if (shuffle != null) c.shuffleModeEnabled = shuffle
        c.setMediaItems(items, idx, 0L)
        c.prepare()
        c.play()
        saveQueueMeta()
        syncFromController()
    }

    /** Shuffle-play a whole playlist, starting at a random track. */
    fun shufflePlay(playlist: Playlist) {
        if (playlist.tracks.isEmpty()) {
            _messages.tryEmit("「${playlist.name}」里还没有可播放的歌曲")
            return
        }
        playPlaylist(playlist, Random.nextInt(playlist.tracks.size), shuffle = true)
    }

    fun togglePlayPause() {
        val c = controller ?: return
        if (c.mediaItemCount == 0) {
            _messages.tryEmit("请先在歌单里选择歌曲播放")
            return
        }
        if (c.playbackState == Player.STATE_ENDED) {
            c.seekTo(0, 0L)
            c.prepare()
            c.play()
        } else if (c.playWhenReady) {
            c.pause()
        } else {
            c.play()
        }
    }

    /** Jumps straight to a queue row from the expanded player's queue sheet. */
    fun playQueueIndex(index: Int) {
        val c = controller ?: return
        if (index !in 0 until c.mediaItemCount) return
        c.seekTo(index, 0L)
        c.play()
        syncFromController()
    }

    fun skipNext() {
        val c = controller ?: return
        if (c.mediaItemCount == 0) return
        val saved = c.repeatMode
        val wrap = saved == Player.REPEAT_MODE_ALL
        if (saved == Player.REPEAT_MODE_ONE) c.repeatMode = Player.REPEAT_MODE_ALL
        if (c.hasNextMediaItem()) {
            c.seekToNextMediaItem()
        } else if (wrap || c.mediaItemCount == 1) {
            c.seekTo(0, 0L)
            if (!c.playWhenReady && c.playbackState == Player.STATE_ENDED) c.prepare()
        }
        if (saved == Player.REPEAT_MODE_ONE) c.repeatMode = Player.REPEAT_MODE_ONE
    }

    fun skipPrevious() {
        val c = controller ?: return
        if (c.mediaItemCount == 0) return
        val saved = c.repeatMode
        if (saved == Player.REPEAT_MODE_ONE) c.repeatMode = Player.REPEAT_MODE_ALL
        if (c.hasPreviousMediaItem()) {
            c.seekToPreviousMediaItem()
        } else {
            c.seekTo(c.mediaItemCount - 1, 0L)
        }
        if (saved == Player.REPEAT_MODE_ONE) c.repeatMode = Player.REPEAT_MODE_ONE
    }

    fun seekTo(positionMs: Long) {
        val c = controller ?: return
        if (c.mediaItemCount == 0) return
        c.seekTo(positionMs.coerceAtLeast(0L))
        _player.update { it.copy(positionMs = positionMs.coerceAtLeast(0L)) }
        persistSessionThrottled(position = positionMs)
    }

    /**
     * Single play-mode button: 顺序播放 → 列表循环 → 单曲循环 → 随机播放 → 顺序播放.
     * Matches the four desktop play modes (order / repeat_all / repeat_one / shuffle).
     */
    fun cyclePlayMode() {
        val c = controller ?: return
        val nextShuffle: Boolean
        val nextRepeat: Int
        when {
            c.shuffleModeEnabled -> {
                // 随机播放 → 顺序播放
                nextShuffle = false
                nextRepeat = Player.REPEAT_MODE_OFF
            }
            c.repeatMode == Player.REPEAT_MODE_OFF -> {
                // 顺序播放 → 列表循环
                nextShuffle = false
                nextRepeat = Player.REPEAT_MODE_ALL
            }
            c.repeatMode == Player.REPEAT_MODE_ALL -> {
                // 列表循环 → 单曲循环
                nextShuffle = false
                nextRepeat = Player.REPEAT_MODE_ONE
            }
            else -> {
                // 单曲循环 → 随机播放（列表循环 + 随机）
                nextShuffle = true
                nextRepeat = Player.REPEAT_MODE_ALL
            }
        }
        c.shuffleModeEnabled = nextShuffle
        c.repeatMode = nextRepeat
        prefs.edit()
            .putBoolean(KEY_SHUFFLE, nextShuffle)
            .putInt(KEY_REPEAT, nextRepeat)
            .apply()
        syncFromController()
    }

    // ------------------------------------------------------------------ session restore / persist

    private fun restoreSessionIfNeeded() {
        val c = controller ?: return
        if (repo.state.value.scannedAt == 0L) return
        if (restoreChecked) return
        // If another controller (e.g. the notification) already queued something, leave it alone.
        if (c.mediaItemCount > 0) {
            restoreChecked = true
            return
        }
        restoreChecked = true
        val playlistId = prefs.getString(KEY_PLAYLIST_ID, null) ?: return
        val savedPath = prefs.getString(KEY_TRACK_PATH, null)
        val savedIndex = prefs.getInt(KEY_TRACK_INDEX, 0)
        val savedPosition = prefs.getLong(KEY_POSITION, 0L).coerceAtLeast(0L)
        val shuffle = prefs.getBoolean(KEY_SHUFFLE, false)
        val repeat = prefs.getInt(KEY_REPEAT, Player.REPEAT_MODE_ALL)
        // Rebuilding a full queue (「全部歌曲」 can hold thousands of tracks) used to happen on the
        // main thread the moment the controller connected, freezing the first frame of the
        // activity when reopening from background. Resolve the playlist and build the media
        // items on a background thread, then attach them on the main thread.
        viewModelScope.launch {
            val restored = withContext(Dispatchers.IO) {
                val tracks = repo.state.value.allTracks
                val playlist = repo.playlist(playlistId)
                    ?: LibraryGroups.groupPlaylist(playlistId, tracks)
                    ?: DirectoryGroups.groupPlaylist(playlistId, tracks)
                    ?: return@withContext null
                if (playlist.tracks.isEmpty()) return@withContext null
                val index = playlist.tracks.indexOfFirst { it.path == savedPath }
                    .let { if (it >= 0) it else savedIndex.coerceIn(0, playlist.tracks.lastIndex) }
                Triple(playlist, index, playlist.tracks.map { it.toMediaItem() })
            } ?: return@launch
            val current = controller ?: return@launch
            // A track picked by the user while restoring wins over the saved session.
            if (current.mediaItemCount > 0) return@launch
            val (playlist, index, items) = restored
            queue = playlist.tracks
            queuePlaylistId = playlist.id
            current.shuffleModeEnabled = shuffle
            current.repeatMode = repeat
            current.setMediaItems(items, index, savedPosition)
            current.prepare()
            _player.update {
                it.copy(
                    queuePlaylistId = playlist.id,
                    shuffle = current.shuffleModeEnabled,
                    repeatMode = current.repeatMode,
                    positionMs = savedPosition,
                )
            }
            syncFromController()
        }
    }

    private fun persistSessionThrottled(position: Long) {
        val c = controller ?: return
        if (c.mediaItemCount == 0) return
        if (position > 0 && kotlin.math.abs(position - lastSavedPositionMs) < 2000L) return
        lastSavedPositionMs = position
        saveQueueMeta()
        c.currentMediaItem?.mediaId?.let { prefs.edit().putString(KEY_TRACK_PATH, it).apply() }
        prefs.edit()
            .putInt(KEY_TRACK_INDEX, c.currentMediaItemIndex)
            .putLong(KEY_POSITION, position.coerceAtLeast(0L))
            .putBoolean(KEY_SHUFFLE, c.shuffleModeEnabled)
            .putInt(KEY_REPEAT, c.repeatMode)
            .apply()
    }

    private fun saveQueueMeta() {
        val c = controller ?: return
        val pid = queuePlaylistId
        val editor = prefs.edit()
        if (pid == null) editor.remove(KEY_PLAYLIST_ID) else editor.putString(KEY_PLAYLIST_ID, pid)
        editor.putInt(KEY_TRACK_INDEX, c.currentMediaItemIndex.coerceAtLeast(0))
        editor.apply()
    }

    private fun syncFromController() {
        val c = controller ?: return
        val media = c.currentMediaItem
        val d = c.duration
        _player.update { state ->
            state.copy(
                connected = true,
                hasQueue = c.mediaItemCount > 0,
                isPlaying = c.isPlaying,
                playWhenReady = c.playWhenReady,
                buffering = c.playbackState == Player.STATE_BUFFERING,
                currentIndex = c.currentMediaItemIndex,
                currentPath = media?.mediaId,
                durationMs = if (d > 0 && d != C.TIME_UNSET) d else state.durationMs,
                title = media?.mediaMetadata?.title?.toString().orEmpty(),
                artist = media?.mediaMetadata?.artist?.toString().orEmpty(),
                album = media?.mediaMetadata?.albumTitle?.toString().orEmpty(),
                shuffle = c.shuffleModeEnabled,
                repeatMode = c.repeatMode,
                queuePlaylistId = queuePlaylistId,
                queue = queue,
            )
        }
    }

    private fun Track.toMediaItem(): MediaItem =
        MediaItem.Builder()
            .setUri(
                if (path.startsWith("content://")) Uri.parse(path) else Uri.fromFile(File(path)),
            )
            .setMediaId(path)
            .setMediaMetadata(
                MediaMetadata.Builder()
                    .setTitle(displayTitle)
                    .setArtist(displayArtist)
                    .setAlbumTitle(album.ifBlank { null })
                    .build(),
            )
            .build()

    override fun onCleared() {
        val c = controller
        if (c != null) {
            persistSessionThrottled(position = c.currentPosition)
            c.removeListener(listener)
        }
        runCatching {
            if (controllerFuture.isDone) controllerFuture.get().release()
            else MediaController.releaseFuture(controllerFuture)
        }
        controller = null
        super.onCleared()
    }

    private companion object {
        const val KEY_PLAYLIST_ID = "last_playlist_id"
        const val KEY_TRACK_PATH = "last_track_path"
        const val KEY_TRACK_INDEX = "last_track_index"
        const val KEY_POSITION = "last_position_ms"
        const val KEY_SHUFFLE = "shuffle"
        const val KEY_REPEAT = "repeat_mode"
    }
}
