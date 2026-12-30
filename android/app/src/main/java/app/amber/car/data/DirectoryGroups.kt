package app.amber.car.data

/** One folder on storage that directly contains audio files (shown on the 目录 page). */
data class DirectoryGroup(
    val path: String,
    val name: String,
    val tracks: List<Track>,
) {
    /** Human readable location: strips the internal-storage prefix for clarity. */
    val displayPath: String
        get() = when {
            path.isEmpty() -> "系统媒体库"
            path == INTERNAL_STORAGE -> "内部存储"
            path.startsWith("$INTERNAL_STORAGE/") -> "内部存储/" + path.removePrefix("$INTERNAL_STORAGE/")
            else -> path
        }

    companion object {
        const val INTERNAL_STORAGE = "/storage/emulated/0"
    }
}

/**
 * Groups the local library by the folder that holds each audio file so the 「目录」 page can list
 * every directory that has songs and open a folder as a playable song list.
 */
object DirectoryGroups {
    const val DIR_ID_PREFIX = "dir:"
    const val UNKNOWN_DIR_NAME = "媒体库"

    fun directoryOf(track: Track): String {
        val stored = track.directory.trim().trimEnd('/')
        if (stored.isNotEmpty()) return stored
        val path = track.path
        if (path.startsWith("/")) {
            val slash = path.lastIndexOf('/')
            if (slash > 0) return path.substring(0, slash)
        }
        return ""
    }

    fun directories(tracks: List<Track>): List<DirectoryGroup> {
        val map = LinkedHashMap<String, MutableList<Track>>()
        for (track in tracks) {
            val dir = directoryOf(track)
            map.getOrPut(dir) { ArrayList() }.add(track)
        }
        return map.map { (dir, list) -> DirectoryGroup(dir, dirName(dir), list) }
            .sortedWith(
                compareByDescending<DirectoryGroup> { it.tracks.size }
                    .thenBy(String.CASE_INSENSITIVE_ORDER) { it.name }
                    .thenBy(String.CASE_INSENSITIVE_ORDER) { it.path },
            )
    }

    fun dirName(path: String): String = when {
        path.isEmpty() -> UNKNOWN_DIR_NAME
        path == DirectoryGroup.INTERNAL_STORAGE -> "内部存储"
        else -> path.substringAfterLast('/').ifBlank { path }
    }

    fun playlistFor(group: DirectoryGroup): Playlist = Playlist(
        id = DIR_ID_PREFIX + group.path,
        name = group.name,
        kind = PlaylistKind.GROUP,
        subtitle = if (group.path.isEmpty()) "本地音乐 · 目录" else "目录 · ${group.displayPath}",
        tracks = group.tracks,
    )

    /** Rebuilds the synthetic playlist behind a folder id (used to restore the playback session). */
    fun groupPlaylist(id: String, tracks: List<Track>): Playlist? {
        if (!id.startsWith(DIR_ID_PREFIX)) return null
        val path = id.removePrefix(DIR_ID_PREFIX)
        val group = directories(tracks).firstOrNull { it.path == path } ?: return null
        return playlistFor(group)
    }
}
