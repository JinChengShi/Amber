package app.amber.car.data

/**
 * One playable audio file. `path` is the absolute filesystem path on Android storage, or a
 * `content://` MediaStore URI in restricted mode. `fileName` carries the original file name
 * (e.g. `01-七里香.mp3`) so playlists can still match tracks stored as content URIs.
 */
data class Track(
    val path: String,
    val title: String,
    val artist: String = "",
    val album: String = "",
    val durationMs: Long = 0L,
    val fileName: String = "",
    /** Parent directory of the audio file on storage (empty for SAF / some MediaStore rows). */
    val directory: String = "",
) {
    val displayArtist: String get() = artist.ifBlank { "未知艺人" }

    /** Song title for display: the embedded tag title (never a filename heuristic). */
    val displayTitle: String get() {
        val name = fileName.ifBlank {
            if (path.startsWith("content://")) "" else path.substringAfterLast('/').substringAfterLast('\\')
        }
        if (title.isNotBlank() && !TrackTitles.isFallbackTitle(title, name)) return title
        return TrackTitles.fallbackTitle(name).ifBlank { title }
    }
}

enum class PlaylistKind { ALL, USER, M3U, LIKED, RECENT, GROUP }

/** A playlist as presented in the UI. `tracks` only contains files that are currently present. */
data class Playlist(
    val id: String,
    val name: String,
    val kind: PlaylistKind,
    val subtitle: String = "",
    val tracks: List<Track> = emptyList(),
    val missingCount: Int = 0,
    /** True for M3U playlists copied into app storage through the system file picker. */
    val imported: Boolean = false,
) {
    val totalDurationMs: Long get() = tracks.sumOf { it.durationMs }

    companion object {
        const val ID_ALL = "all"
        const val ID_LIKED = "liked"
        const val ID_RECENT = "recent"
        const val M3U_PREFIX = "m3u:"
        fun userId(id: Long): String = "user:$id"
        fun m3uId(path: String): String = "$M3U_PREFIX$path"
    }
}

data class M3uImport(
    val path: String,
    val name: String,
    val tracks: List<Track>,
    val missingCount: Int,
    val imported: Boolean = false,
)

data class LibraryState(
    val loading: Boolean = true,
    val scanMessage: String = "",
    /**
     * True only while the persisted cache is being restored on startup, before any scan starts.
     * Lets the UI show 「正在载入曲库」 instead of the scan progress screen so a cached cold start
     * never looks like a full re-scan.
     */
    val restoringCache: Boolean = true,
    val allTracks: List<Track> = emptyList(),
    val playlists: List<Playlist> = emptyList(),
    val scannedAt: Long = 0L,
    /** True when the library comes from MediaStore because all-files access is not available. */
    val restricted: Boolean = false,
    /** Storage roots that were actually walked during the last scan (for diagnostics). */
    val scannedRoots: List<String> = emptyList(),
    /** Full multi-line scan diagnostics shown on the 「存储与扫描」 page. */
    val diagnostics: String = "",
    /** SAF tree URIs the user granted through the system folder picker. */
    val safTrees: List<String> = emptyList(),
    /** How many tracks came from each source in the last scan. */
    val walkFound: Int = 0,
    val mediaStoreFound: Int = 0,
    val safFound: Int = 0,
    /** True when folders were picked manually: only their songs are in the library. */
    val manualFolders: Boolean = false,
    /** Raw directory paths picked in the in-app folder browser (projectors without SAF). */
    val manualDirs: List<String> = emptyList(),
    /** 我喜欢：liked tracks, most recently liked first. */
    val liked: Playlist = Playlist(Playlist.ID_LIKED, "我喜欢", PlaylistKind.LIKED, "收藏的歌曲"),
    /** 最近播放：recently played tracks, newest first. */
    val recent: Playlist = Playlist(Playlist.ID_RECENT, "最近播放", PlaylistKind.RECENT, "最近听过"),
)

/** Stored user playlist row, before resolving its tracks against the live library. */
data class StoredPlaylist(val id: Long, val name: String, val createdAt: Long)

data class StoredTrack(
    val path: String,
    val title: String,
    val artist: String,
    val durationMs: Long,
)
