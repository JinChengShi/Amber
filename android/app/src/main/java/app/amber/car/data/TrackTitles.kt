package app.amber.car.data

/**
 * Song-title helpers. Titles come from the embedded audio tags (same as artist / album); a file
 * name is only used as a last-resort fallback when the track has no usable title tag, and then
 * only the extension is stripped — file-name patterns are not parsed into titles.
 */
object TrackTitles {
    private val AUDIO_EXTS = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")

    /** Strips the extension when it is a known audio suffix. */
    fun stripExtension(name: String): String {
        val trimmed = name.trim()
        val dot = trimmed.lastIndexOf('.')
        if (dot > 0 && dot < trimmed.length - 1 && trimmed.substring(dot + 1).lowercase() in AUDIO_EXTS) {
            return trimmed.substring(0, dot)
        }
        return trimmed
    }

    /** Fallback title for an untagged file: the file name without its audio extension. */
    fun fallbackTitle(fileName: String): String = stripExtension(fileName.trim()).trim()

    /**
     * True when [title] is empty or merely repeats the file name / stem of the audio file, i.e. the
     * track still needs its title read from the embedded tags.
     */
    fun isFallbackTitle(title: String, fileName: String): Boolean {
        val t = title.trim()
        if (t.isEmpty()) return true
        val name = fileName.trim()
        if (name.isEmpty()) return false
        return t.equals(name, ignoreCase = true) || t.equals(stripExtension(name), ignoreCase = true)
    }
}
