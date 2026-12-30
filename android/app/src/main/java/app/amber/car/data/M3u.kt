package app.amber.car.data

import java.io.File
import java.nio.charset.Charset

data class M3uEntry(
    val location: String,
    val title: String? = null,
    val artist: String? = null,
    val durationMs: Long = 0L,
)

data class ParsedM3u(
    val name: String? = null,
    val entries: List<M3uEntry> = emptyList(),
)

data class ResolvedM3u(
    val tracks: List<Track>,
    val missingCount: Int,
)

/**
 * Parser and resolver for M3U / M3U8 playlists. Compatible with playlists exported by the
 * desktop Amber app (`#EXTM3U`, `#PLAYLIST:name`, `#EXTINF:secs, artist - title`, paths relative
 * to the playlist file or absolute paths) as well as common third-party M3U files.
 */
object M3u {
    private const val BOM = '\uFEFF'
    private val PROTOCOL = Regex("^[a-zA-Z][a-zA-Z0-9+.-]*://.*")

    fun parseBytes(bytes: ByteArray): ParsedM3u {
        var text = bytes.toString(Charsets.UTF_8)
        if (text.contains('\uFFFD')) {
            // Legacy Chinese M3U files are often GBK encoded.
            val gbk = runCatching { bytes.toString(Charset.forName("GBK")) }.getOrNull()
            if (gbk != null && !gbk.contains('\uFFFD')) text = gbk
        }
        return parse(text)
    }

    fun parse(text: String): ParsedM3u {
        var name: String? = null
        val entries = ArrayList<M3uEntry>()
        var pending: M3uEntry? = null

        for (rawLine in text.removePrefix(BOM.toString()).lineSequence()) {
            val line = rawLine.trim().trimStart(BOM)
            if (line.isEmpty()) continue
            when {
                line.startsWith("#EXTINF:", ignoreCase = true) -> {
                    val body = line.substringAfter(':')
                    val seconds = body.substringBefore(',').trim().toLongOrNull() ?: -1L
                    val display = body.substringAfter(',', "").trim()
                    val (artist, title) = splitExtinfDisplay(display)
                    pending = M3uEntry(
                        location = "",
                        title = title,
                        artist = artist,
                        durationMs = seconds.coerceAtLeast(0L) * 1000L,
                    )
                }
                line.startsWith("#PLAYLIST:", ignoreCase = true) -> {
                    name = line.substringAfter(':').trim().ifEmpty { null }
                }
                line.startsWith("#") -> Unit
                else -> {
                    val base = pending
                    pending = null
                    entries.add(
                        M3uEntry(
                            location = line,
                            title = base?.title,
                            artist = base?.artist,
                            durationMs = base?.durationMs ?: 0L,
                        ),
                    )
                }
            }
        }
        return ParsedM3u(name = name, entries = entries)
    }

    /** `"Artist - Title"` -> (artist, title); a bare title has no artist. */
    private fun splitExtinfDisplay(display: String): Pair<String?, String?> {
        if (display.isEmpty()) return null to null
        val idx = display.indexOf(" - ")
        return if (idx > 0 && idx + 3 < display.length) {
            display.substring(0, idx).trim().ifEmpty { null } to display.substring(idx + 3).trim().ifEmpty { null }
        } else {
            null to display
        }
    }

    fun playlistName(file: File, parsed: ParsedM3u): String =
        parsed.name?.trim().takeUnless { it.isNullOrEmpty() } ?: file.nameWithoutExtension

    /**
     * Resolves playlist entries to library tracks. Entries whose files cannot be found are
     * counted in [ResolvedM3u.missingCount] and omitted from the playable list.
     */
    fun resolve(playlistDir: File, parsed: ParsedM3u, index: TrackIndex): ResolvedM3u {
        val out = ArrayList<Track>()
        var missing = 0
        for (entry in parsed.entries) {
            val loc = entry.location.trim()
            if (loc.isEmpty() || PROTOCOL.matches(loc)) {
                missing++
                continue
            }
            val norm = loc.replace('\\', '/')
            val absolute = norm.startsWith("/") || Regex("^[A-Za-z]:/").containsMatchIn(norm)
            val hit = if (absolute) {
                index.findExact(norm) ?: index.findBySuffix(norm)
            } else {
                val direct = File(playlistDir, norm)
                index.findExact(direct.path) ?: index.findBySuffix(normalizeRelativePath(norm))
            }
            if (hit == null) {
                missing++
                continue
            }
            out.add(applyExtinfFallback(hit, entry))
        }
        return ResolvedM3u(out, missing)
    }

    /**
     * Serialises a playlist as desktop-compatible M3U8 (`#EXTM3U`, `#PLAYLIST:name`, one `#EXTINF`
     * before each absolute track path). Round-trips through [parse].
     */
    fun format(name: String, tracks: List<Track>): String {
        val sb = StringBuilder()
        sb.append("#EXTM3U\n")
        sb.append("#PLAYLIST:").append(name.replace('\n', ' ').replace('\r', ' ').trim()).append('\n')
        sb.append("# 琥珀 Amber 歌单导出\n")
        for (t in tracks) {
            val seconds = if (t.durationMs > 0) t.durationMs / 1000 else -1
            val display = if (t.artist.isNotBlank()) "${t.artist} - ${t.displayTitle}" else t.displayTitle
            sb.append("#EXTINF:").append(seconds).append(", ").append(display).append('\n')
            sb.append(t.path).append('\n')
        }
        return sb.toString()
    }

    /** Uses `#EXTINF` text when the library has no tags for the file (e.g. USB not indexed yet). */
    private fun applyExtinfFallback(track: Track, entry: M3uEntry): Track {
        val base = track.path.substringAfterLast('/').substringAfterLast('\\').substringBeforeLast('.')
        val titleFallback = TrackTitles.isFallbackTitle(track.title, base)
        val untagged = track.artist.isBlank() || titleFallback
        if (!untagged) return track
        val title = if (titleFallback) {
            entry.title?.takeIf { it.isNotBlank() } ?: track.title
        } else {
            track.title
        }
        val artist = track.artist.ifBlank { entry.artist.orEmpty() }
        val duration = if (track.durationMs > 0) track.durationMs else entry.durationMs
        return track.copy(title = title, artist = artist, durationMs = duration)
    }
}
