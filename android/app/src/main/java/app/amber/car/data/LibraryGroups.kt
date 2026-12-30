package app.amber.car.data

/** One artist card on the 「本地音乐 · 艺人」 page. `key` is the case-insensitive grouping key. */
data class ArtistGroup(
    val name: String,
    val key: String,
    val tracks: List<Track>,
)

/** One album card on the 「本地音乐 · 专辑」 page. */
data class AlbumGroup(
    val name: String,
    val key: String,
    val artist: String,
    val tracks: List<Track>,
)

/**
 * Groups the local library into artists and albums for the 本地音乐 browse pages, and provides
 * the keyword matching shared by the list search fields. Pure Kotlin so it can be unit tested.
 */
object LibraryGroups {
    const val UNKNOWN_ARTIST = "未知艺人"
    const val UNKNOWN_ALBUM = "未知专辑"
    /** Synthetic playlist ids used when playing from an artist / album card. */
    const val ARTIST_ID_PREFIX = "artist:"
    const val ALBUM_ID_PREFIX = "album:"

    private val UNKNOWN_ARTIST_ALIASES = setOf(
        "未知艺人",
        "未知艺术家",
        "未知歌手",
        "未知",
        "unknown",
        "unknown artist",
        "<unknown>",
        "unknownartist",
        "unknown_artist",
    )

    fun isUnknownArtistName(name: String): Boolean {
        val t = name.trim()
        return t.isEmpty() || t.lowercase() in UNKNOWN_ARTIST_ALIASES
    }

    /**
     * Groups tracks by artist. Collaboration credits are split first ("周杰伦/费玉清" puts the
     * track in both artist cards), see [Credits.splitArtists].
     */
    fun artists(tracks: List<Track>): List<ArtistGroup> {
        class Acc(val name: String) {
            val tracks = ArrayList<Track>()
            val seen = HashSet<String>()
        }
        val map = LinkedHashMap<String, Acc>()
        for (track in tracks) {
            val raw = track.artist.trim()
            val parts = Credits.splitArtists(raw)
                .ifEmpty { listOf(UNKNOWN_ARTIST) }
                .map { if (isUnknownArtistName(it)) UNKNOWN_ARTIST else it }
                .distinctBy { it.lowercase() }
            for (part in parts) {
                val name = if (isUnknownArtistName(part)) UNKNOWN_ARTIST else Credits.cleanName(part)
                if (name.isEmpty()) continue
                val key = Credits.artistKey(name)
                val acc = map.getOrPut(key) { Acc(name) }
                if (acc.seen.add(track.path)) acc.tracks.add(track)
            }
        }
        return map.values
            .map { ArtistGroup(it.name, Credits.artistKey(it.name), it.tracks) }
            .sortedWith(compareByDescending<ArtistGroup> { it.tracks.size }.thenBy { it.name.lowercase() })
    }

    /** Groups tracks by album name (case-insensitive); the card artist is the most common credit. */
    fun albums(tracks: List<Track>): List<AlbumGroup> {
        class Acc(val name: String) {
            val tracks = ArrayList<Track>()
        }
        val map = LinkedHashMap<String, Acc>()
        for (track in tracks) {
            val raw = track.album.trim().replace(Regex("\\s+"), " ")
            val name = if (raw.isEmpty()) UNKNOWN_ALBUM else raw
            val key = name.lowercase()
            map.getOrPut(key) { Acc(name) }.tracks.add(track)
        }
        return map.values
            .map { AlbumGroup(it.name, it.name.lowercase(), mostCommonArtist(it.tracks), it.tracks) }
            .sortedWith(compareByDescending<AlbumGroup> { it.tracks.size }.thenBy { it.name.lowercase() })
    }

    private fun mostCommonArtist(tracks: List<Track>): String {
        val counts = LinkedHashMap<String, Int>()
        for (track in tracks) {
            val artist = track.artist.trim()
            if (artist.isEmpty() || isUnknownArtistName(artist)) continue
            counts[artist] = (counts[artist] ?: 0) + 1
        }
        var best: String = ""
        var bestCount = 0
        for ((name, count) in counts) {
            if (count > bestCount) {
                best = name
                bestCount = count
            }
        }
        return best
    }

    /**
     * Rebuilds the synthetic playlist behind an artist / album card id (used to restore the
     * playback session after the app restarts).
     */
    fun groupPlaylist(id: String, tracks: List<Track>): Playlist? {
        if (id.startsWith(ARTIST_ID_PREFIX)) {
            val key = id.removePrefix(ARTIST_ID_PREFIX)
            val group = artists(tracks).firstOrNull { it.key == key } ?: return null
            return Playlist(
                id = id,
                name = group.name,
                kind = PlaylistKind.GROUP,
                subtitle = "本地音乐 · 艺人",
                tracks = group.tracks,
            )
        }
        if (id.startsWith(ALBUM_ID_PREFIX)) {
            val key = id.removePrefix(ALBUM_ID_PREFIX)
            val group = albums(tracks).firstOrNull { it.key == key } ?: return null
            return Playlist(
                id = id,
                name = group.name,
                kind = PlaylistKind.GROUP,
                subtitle = if (group.artist.isNotBlank()) "专辑 · ${group.artist}" else "本地音乐 · 专辑",
                tracks = group.tracks,
            )
        }
        return null
    }

    /** True when any of the track's title / artist / album contains [query]. */
    fun trackMatches(track: Track, query: String): Boolean {
        val q = query.trim()
        if (q.isEmpty()) return true
        return track.title.contains(q, ignoreCase = true) ||
            track.displayTitle.contains(q, ignoreCase = true) ||
            track.artist.contains(q, ignoreCase = true) ||
            track.displayArtist.contains(q, ignoreCase = true) ||
            track.album.contains(q, ignoreCase = true)
    }

    fun artistMatches(group: ArtistGroup, query: String): Boolean {
        val q = query.trim()
        return q.isEmpty() || group.name.contains(q, ignoreCase = true)
    }

    fun albumMatches(group: AlbumGroup, query: String): Boolean {
        val q = query.trim()
        return q.isEmpty() ||
            group.name.contains(q, ignoreCase = true) ||
            group.artist.contains(q, ignoreCase = true)
    }
}
