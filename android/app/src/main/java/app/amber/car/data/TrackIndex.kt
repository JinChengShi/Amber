package app.amber.car.data

import java.io.File

/** Lowercase filename (no directory) used for fallback matching of stale paths in M3U files. */
fun fileNameLower(path: String): String = path.substringAfterLast('/').substringAfterLast('\\').lowercase()

/** Normalises separators and drops empty / `.` / `..` segments for relative playlist entries. */
fun normalizeRelativePath(raw: String): String {
    val out = ArrayList<String>()
    for (seg in raw.replace('\\', '/').split('/')) {
        when (seg) {
            "", "." -> Unit
            ".." -> if (out.isNotEmpty()) out.removeAt(out.size - 1)
            else -> out.add(seg)
        }
    }
    return out.joinToString("/")
}

/**
 * Index of all scanned tracks. Playlist entries are resolved by exact canonical path first and
 * by filename/suffix afterwards, so playlists exported on a PC (with drive letters, relative
 * paths or a different mount point on the USB drive) still resolve on the head unit.
 */
class TrackIndex(tracks: List<Track> = emptyList()) {
    private val byPath = HashMap<String, Track>()
    private val byName = HashMap<String, MutableList<Track>>()

    init {
        tracks.forEach { add(it) }
    }

    val size: Int get() = byPath.size

    fun add(track: Track) {
        byPath[pathKey(track.path)] = track
        val name = track.fileName.trim().lowercase().ifBlank { fileNameLower(track.path) }
        byName.getOrPut(name) { ArrayList() }.add(track)
    }

    fun tracks(): Collection<Track> = byPath.values

    fun findExact(path: String): Track? = byPath[pathKey(path)]

    fun findBySuffix(rawSuffix: String): Track? {
        val suffix = rawSuffix.replace('\\', '/').trimStart('/').lowercase()
        if (suffix.isEmpty()) return null
        val name = suffix.substringAfterLast('/')
        val candidates = byName[name] ?: return null
        if (!suffix.contains('/')) return candidates.firstOrNull()
        return candidates.firstOrNull { pathKey(it.path).replace('\\', '/').lowercase().endsWith("/$suffix") }
            ?: candidates.firstOrNull { pathKey(it.path).replace('\\', '/').lowercase() == suffix }
            ?: candidates.firstOrNull()
    }
}

fun pathKey(path: String): String {
    if (path.startsWith("content://")) return path
    val f = File(path)
    return runCatching { f.canonicalPath }.getOrDefault(f.absolutePath).replace('\\', '/')
}
