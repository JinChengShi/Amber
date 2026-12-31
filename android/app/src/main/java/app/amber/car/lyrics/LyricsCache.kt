package app.amber.car.lyrics

import java.io.File
import java.security.MessageDigest

/**
 * A persisted online-lyrics lookup. [doc] == null records a "not found" result that expires
 * after [LyricsDiskCache.NEGATIVE_TTL_MS]; a real document never expires.
 */
internal data class LyricsCacheEntry(
    val doc: LyricsDocument?,
    val source: String,
    val savedAtMs: Long,
)

/**
 * Line-based text format so the cache stays tiny (a few KB per song), is human-readable in
 * `filesDir/lyrics` and can be unit-tested on the JVM without Android's org.json stubs:
 *
 * ```
 * AMBERLYRICS1
 * source	在线歌词 · QQ音乐
 * savedAt	1700000000000
 * doc	1
 * synced	1
 * line	12340	窗外的麻雀在电线杆上多嘴
 * ```
 *
 * `doc == 0` is a negative ("not found") entry and has no `synced` / `line` rows.
 */
internal object LyricsCacheCodec {
    private const val HEADER = "AMBERLYRICS1"

    fun encode(entry: LyricsCacheEntry): String = buildString {
        append(HEADER).append('\n')
        append("source\t").append(escape(entry.source)).append('\n')
        append("savedAt\t").append(entry.savedAtMs).append('\n')
        val doc = entry.doc
        if (doc == null) {
            append("doc\t0\n")
        } else {
            append("doc\t1\n")
            append("synced\t").append(if (doc.synced) 1 else 0).append('\n')
            for (line in doc.lines) {
                append("line\t").append(line.timeMs).append('\t').append(escape(line.text)).append('\n')
            }
        }
    }

    /** Returns null on any malformed / foreign file so a bad cache file is just a cache miss. */
    fun decode(text: String): LyricsCacheEntry? {
        val rows = text.replace("\r\n", "\n").split('\n')
        if (rows.firstOrNull() != HEADER) return null
        var source = ""
        var savedAt = -1L
        var docFlag = -1
        var synced = true
        val lines = ArrayList<LyricLine>()
        for (i in 1 until rows.size) {
            val row = rows[i]
            if (row.isEmpty()) continue
            val parts = row.split('\t')
            when (parts[0]) {
                "source" -> source = unescape(parts.getOrNull(1) ?: return null)
                "savedAt" -> savedAt = parts.getOrNull(1)?.toLongOrNull() ?: return null
                "doc" -> docFlag = parts.getOrNull(1)?.toIntOrNull() ?: return null
                "synced" -> synced = parts.getOrNull(1) == "1"
                "line" -> {
                    val time = parts.getOrNull(1)?.toLongOrNull() ?: return null
                    val body = unescape(parts.getOrNull(2) ?: "")
                    lines.add(LyricLine(time, body))
                }
                else -> return null
            }
        }
        if (savedAt < 0L || docFlag !in 0..1) return null
        if (docFlag == 0) return LyricsCacheEntry(null, source, savedAt)
        if (lines.isEmpty() || source.isEmpty()) return null
        return LyricsCacheEntry(LyricsDocument(lines, synced), source, savedAt)
    }

    internal fun escape(s: String): String = buildString {
        for (c in s) {
            when (c) {
                '\\' -> append("\\\\")
                '\t' -> append("\\t")
                '\n' -> append("\\n")
                '\r' -> append("\\r")
                else -> append(c)
            }
        }
    }

    internal fun unescape(s: String): String {
        if ('\\' !in s) return s
        val out = StringBuilder(s.length)
        var i = 0
        while (i < s.length) {
            val c = s[i]
            if (c == '\\' && i + 1 < s.length) {
                when (s[i + 1]) {
                    '\\' -> {
                        out.append('\\')
                        i += 2
                        continue
                    }
                    't' -> {
                        out.append('\t')
                        i += 2
                        continue
                    }
                    'n' -> {
                        out.append('\n')
                        i += 2
                        continue
                    }
                    'r' -> {
                        out.append('\r')
                        i += 2
                        continue
                    }
                }
            }
            out.append(c)
            i += 1
        }
        return out.toString()
    }
}

/**
 * Small on-disk store for online lyrics under `filesDir/lyrics/<sha1>.lrcache`. Positive entries
 * never expire; "not found" entries expire after [negativeTtlMs]; old files beyond [maxFiles] are
 * pruned by last-modified time.
 */
internal class LyricsDiskCache(
    private val dir: File,
    private val maxFiles: Int = MAX_FILES,
    private val negativeTtlMs: Long = NEGATIVE_TTL_MS,
) {
    private val lock = Any()

    /** Only usable entries are returned: expired negative entries read as null. */
    fun read(key: String, nowMs: Long = System.currentTimeMillis()): LyricsCacheEntry? {
        synchronized(lock) {
            val file = fileFor(key)
            val text = runCatching { if (file.isFile) file.readText() else null }.getOrNull() ?: return null
            val entry = LyricsCacheCodec.decode(text) ?: run {
                runCatching { file.delete() }
                return null
            }
            if (entry.doc == null && nowMs - entry.savedAtMs >= negativeTtlMs) return null
            return entry
        }
    }

    fun write(key: String, entry: LyricsCacheEntry) {
        synchronized(lock) {
            runCatching {
                if (!dir.isDirectory && !dir.mkdirs()) return
                val target = fileFor(key)
                val tmp = File(dir, "$key.tmp")
                tmp.writeText(LyricsCacheCodec.encode(entry))
                if (!tmp.renameTo(target)) {
                    target.delete()
                    if (!tmp.renameTo(target)) {
                        tmp.delete()
                        return
                    }
                }
                pruneLocked()
            }
        }
    }

    private fun pruneLocked() {
        val files = dir.listFiles { f -> f.isFile && f.name.endsWith(SUFFIX) }?.toMutableList() ?: return
        if (files.size <= maxFiles) return
        files.sortBy { it.lastModified() }
        val keep = (maxFiles * 4 / 5).coerceAtLeast(1)
        var excess = files.size - keep
        for (f in files) {
            if (excess <= 0) break
            if (runCatching { f.delete() }.getOrDefault(false)) excess--
        }
    }

    private fun fileFor(key: String) = File(dir, "$key$SUFFIX")

    companion object {
        const val SUFFIX = ".lrcache"
        const val MAX_FILES = 4000
        const val NEGATIVE_TTL_MS = 7L * 24 * 60 * 60 * 1000

        /**
         * Stable content key: same normalized title + artist + duration (to the second) shares one
         * file even when the song is moved / renamed / duplicated, and never leaks the file path.
         */
        fun keyFor(title: String, artist: String, durationMs: Long): String {
            val raw = title.trim() + "\u0000" + artist.trim() + "\u0000" +
                (durationMs.coerceAtLeast(0L) / 1000L)
            val digest = MessageDigest.getInstance("SHA-1").digest(raw.toByteArray(Charsets.UTF_8))
            val out = StringBuilder(digest.size * 2)
            for (b in digest) {
                val v = b.toInt() and 0xff
                out.append(HEX[v ushr 4]).append(HEX[v and 0x0f])
            }
            return out.toString()
        }

        private const val HEX = "0123456789abcdef"
    }
}
