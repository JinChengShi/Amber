package app.amber.car.data

/**
 * Derives a listener-friendly song title from an audio file name when no embedded title tag is
 * available. Common file naming schemes are understood:
 *
 *  - `01. 稻香.mp3`, `01 - 稻香.mp3`, `01、稻香.flac`, `01 稻香.mp3`  → `稻香`
 *  - `周杰伦 - 稻香.mp3`, `周杰伦–稻香.flac`, `周杰伦-稻香.mp3`          → `稻香`
 *  - `稻香 - 周杰伦.mp3` with artist tag `周杰伦`                      → `稻香`
 *
 * Plain names without a recognisable prefix (including English titles such as `Love-Story`)
 * are kept as-is so song titles are never mangled.
 */
object TrackTitles {
    private val AUDIO_EXTS = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")
    private val TRACK_PREFIX = Regex("^\\s*(?:(?:\\[\\d{1,3}]|\\(\\d{1,3}\\))\\s*[-._、．)）]?\\s*|\\d{1,3}\\s*[-._、．)）]\\s*)")
    private val TRACK_SPACE = Regex("^\\s*(\\d{1,3})\\s+(?=\\S)")
    private val ANY_DASH = Regex("\\s+[-–—]\\s+")
    private val COMPACT_CJK_SPLIT = Regex("^([^-_–—]+)[-_–—](.+)$")

    /** Strips the extension when it is a known audio suffix. */
    fun stripExtension(name: String): String {
        val trimmed = name.trim()
        val dot = trimmed.lastIndexOf('.')
        if (dot > 0 && dot < trimmed.length - 1 && trimmed.substring(dot + 1).lowercase() in AUDIO_EXTS) {
            return trimmed.substring(0, dot)
        }
        return trimmed
    }

    /** True when [title] is empty or merely repeats the file name / stem of the audio file. */
    fun isFileNameLike(title: String, fileName: String): Boolean {
        val t = title.trim()
        if (t.isEmpty()) return true
        val name = fileName.trim()
        if (name.isEmpty()) return false
        val base = stripExtension(name)
        return t.equals(name, ignoreCase = true) || t.equals(base, ignoreCase = true)
    }

    /** Extracts the song title from a file name (or stem), optionally using the known artist. */
    fun fromFileName(fileName: String, artist: String = ""): String {
        val original = fileName.trim()
        var s = stripExtension(original).trim()
        if (s.isEmpty()) return original

        // "01. 稻香" / "01-稻香" / "01、稻香" / "[01] 稻香" / "01 稻香"
        val prefix = TRACK_PREFIX.find(s)
        if (prefix != null) {
            s = s.substring(prefix.range.last + 1).trim()
        } else {
            val space = TRACK_SPACE.find(s)
            if (space != null) {
                val number = space.groupValues[1]
                val rest = s.substring(space.range.last + 1).trim()
                // Only treat "NN " as a track number when it is zero-padded (01 …) or followed by
                // a CJK title, so titles such as "7 Years" remain untouched.
                val cjkTitle = rest.firstOrNull()?.let { it.code >= 0x2E80 } == true
                if (rest.isNotEmpty() && (number.startsWith("0") || cjkTitle)) {
                    s = rest
                }
            }
        }
        if (s.isEmpty()) return original

        val a = artist.trim()
        if (a.isNotEmpty()) {
            // "周杰伦 - 稻香" / "周杰伦-稻香" / "周杰伦_稻香" (artist tag known)
            val sepAfterArtist = s.startsWith(a, ignoreCase = true) && s.length > a.length + 1
            if (sepAfterArtist) {
                val rest = s.substring(a.length)
                val trimmedRest = rest.trimStart(' ', '-', '–', '—', '_')
                if (trimmedRest.length < rest.length && trimmedRest.isNotEmpty()) {
                    s = trimmedRest
                }
            }
            // "稻香 - 周杰伦" (artist at the end)
            for (sep in listOf(" - ", " – ", " — ", "-", "–", "—", "_")) {
                val suffix = sep + a
                if (s.endsWith(suffix, ignoreCase = true) && s.length > suffix.length) {
                    s = s.substring(0, s.length - suffix.length).trim()
                    break
                }
            }
        }

        // "歌手 - 歌名" → 歌名 (spaced separator is the conventional artist/title form)
        val dash = ANY_DASH.find(s)
        if (dash != null) {
            val right = s.substring(dash.range.last + 1).trim()
            if (right.isNotEmpty()) s = right
        } else {
            // "歌手-歌名" / "歌手_歌名" without spaces: only split for CJK prefixes so English
            // titles like "Love-Story" or "My_Song" stay intact.
            val m = COMPACT_CJK_SPLIT.matchEntire(s)
            if (m != null) {
                val left = m.groupValues[1].trim()
                val right = m.groupValues[2].trim()
                if (left.isNotEmpty() && right.isNotEmpty() &&
                    left.any { it.code >= 0x2E80 } && left.length <= 16 && left.none { it.isDigit() }
                ) {
                    s = right
                }
            }
        }
        return s.trim().ifEmpty { stripExtension(original).ifEmpty { original } }
    }
}
