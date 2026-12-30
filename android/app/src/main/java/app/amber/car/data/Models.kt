package app.amber.car.data

/** One playable audio file. `path` is the absolute filesystem path on Android storage. */
data class Track(
    val path: String,
    val title: String,
    val artist: String = "",
    val album: String = "",
    val durationMs: Long = 0L,
) {
    val displayArtist: String get() = artist.ifBlank { "未知艺人" }
}

enum class PlaylistKind { ALL, USER, M3U }

/** A playlist as presented in the UI. `tracks` only contains files that are currently present. */
data class Playlist(
    val id: String,
    val name: String,
    val kind: PlaylistKind,
    val subtitle: String = "",
    val tracks: List<Track> = emptyList(),
    val missingCount: Int = 0,
) {
    val totalDurationMs: Long get() = tracks.sumOf { it.durationMs }

    companion object {
        const val ID_ALL = "all"
        fun userId(id: Long): String = "user:$id"
        fun m3uId(path: String): String = "m3u:$path"
    }
}

data class M3uImport(
    val path: String,
    val name: String,
    val tracks: List<Track>,
    val missingCount: Int,
)

data class LibraryState(
    val loading: Boolean = true,
    val scanMessage: String = "",
    val allTracks: List<Track> = emptyList(),
    val playlists: List<Playlist> = emptyList(),
    val scannedAt: Long = 0L,
)

/** Stored user playlist row, before resolving its tracks against the live library. */
data class StoredPlaylist(val id: Long, val name: String, val createdAt: Long)

data class StoredTrack(
    val path: String,
    val title: String,
    val artist: String,
    val durationMs: Long,
)
