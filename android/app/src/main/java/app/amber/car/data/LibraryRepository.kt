package app.amber.car.data

import android.content.Context
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.io.File

/**
 * Owns the scanned library, M3U imports and user playlists. All public methods may block on
 * file IO / SQLite, so callers invoke them on Dispatchers.IO and observe [state].
 */
class LibraryRepository(context: Context) {

    private val appContext = context.applicationContext
    private val scanner = StorageScanner(appContext)
    private val store = PlaylistStore(appContext)

    private val _state = MutableStateFlow(LibraryState())
    val state: StateFlow<LibraryState> = _state.asStateFlow()

    private var index = TrackIndex()
    private var m3uImports: List<M3uImport> = emptyList()

    @Synchronized
    fun scan() {
        _state.update { it.copy(loading = true, scanMessage = "准备扫描存储…") }
        val result = scanner.scan { msg -> _state.update { it.copy(scanMessage = msg) } }
        index = TrackIndex(result.allTracks)
        m3uImports = result.m3uPlaylists
        publish(result.allTracks)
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

    @Synchronized
    fun setPlaylistTracks(id: Long, tracks: List<Track>) {
        store.setTracks(id, tracks)
        publish()
    }

    @Synchronized
    fun playlist(id: String): Playlist? = _state.value.playlists.firstOrNull { it.id == id }

    private fun publish(allTracks: List<Track> = _state.value.allTracks) {
        val playlists = ArrayList<Playlist>()
        playlists.add(
            Playlist(
                id = Playlist.ID_ALL,
                name = "全部歌曲",
                kind = PlaylistKind.ALL,
                subtitle = "本机与 U 盘",
                tracks = allTracks,
            ),
        )
        for (sp in store.listPlaylists()) {
            val stored = store.tracks(sp.id)
            val live = ArrayList<Track>()
            for (st in stored) {
                val track = index.findExact(st.path) ?: continue
                val base = File(track.path).nameWithoutExtension
                val untagged = track.artist.isBlank() || track.title == base
                live.add(
                    if (untagged) {
                        track.copy(
                            title = st.title.ifBlank { track.title },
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
            playlists.add(
                Playlist(
                    id = Playlist.m3uId(imp.path),
                    name = imp.name,
                    kind = PlaylistKind.M3U,
                    subtitle = if (imp.missingCount > 0) "U 盘歌单 · 缺失 ${imp.missingCount} 首" else "U 盘歌单",
                    tracks = imp.tracks,
                    missingCount = imp.missingCount,
                ),
            )
        }
        _state.value = LibraryState(
            loading = false,
            scanMessage = "",
            allTracks = allTracks,
            playlists = playlists,
            scannedAt = System.currentTimeMillis(),
        )
    }
}
