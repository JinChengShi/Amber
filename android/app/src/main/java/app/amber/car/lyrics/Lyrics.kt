package app.amber.car.lyrics

import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.concurrent.ConcurrentHashMap
import kotlin.math.abs

/** One lyric row. `timeMs` is the start time for synced lyrics, or -1 for plain text. */
data class LyricLine(val timeMs: Long, val text: String)

data class LyricsDocument(val lines: List<LyricLine>, val synced: Boolean)

/** UI state for the lyrics panel. */
sealed interface LyricsState {
    data object Idle : LyricsState
    data object Loading : LyricsState
    data class Ready(val document: LyricsDocument, val source: String) : LyricsState
    data class Missing(val message: String) : LyricsState
}

/** Parses LRC (`[mm:ss.xx]line`, multiple timestamps per line, `[offset:]` tag) and plain lyrics. */
object LrcParser {
    private val TIME_TAG = Regex("\\[(\\d{1,3}):(\\d{1,2})(?:[.:](\\d{1,3}))?]")
    private val WORD_TAG = Regex("<\\d{1,3}:\\d{1,2}(?:[.:]\\d{1,3})?>")
    private val META_TAG = Regex("^\\[(ti|ar|al|au|by|re|ve|length|offset):.*]$", RegexOption.IGNORE_CASE)

    fun parse(raw: String): LyricsDocument? {
        val text = raw.replace("\r\n", "\n").replace('\r', '\n')
        var offset = 0L
        val timed = ArrayList<LyricLine>()
        val plain = ArrayList<String>()
        for (line in text.lineSequence()) {
            val trimmed = line.trim()
            if (trimmed.isEmpty()) continue
            val meta = META_TAG.find(trimmed)
            if (meta != null) {
                if (meta.groupValues[1].equals("offset", ignoreCase = true)) {
                    val value = trimmed.substringAfter(':', "").substringBefore(']').trim()
                    val n = value.toLongOrNull()
                    if (n != null) offset = n
                }
                continue
            }
            val matches = TIME_TAG.findAll(trimmed).toList()
            if (matches.isEmpty()) {
                val clean = WORD_TAG.replace(trimmed, "").trim()
                if (clean.isNotEmpty()) plain.add(clean)
                continue
            }
            val content = WORD_TAG.replace(TIME_TAG.replace(trimmed, ""), "").trim()
            if (content.isEmpty()) continue
            for (m in matches) {
                val min = m.groupValues[1].toLongOrNull() ?: continue
                val sec = m.groupValues[2].toLongOrNull() ?: 0L
                val fracRaw = m.groupValues[3]
                val frac = when (fracRaw.length) {
                    0 -> 0L
                    1 -> fracRaw.toLong() * 100
                    2 -> fracRaw.toLong() * 10
                    else -> fracRaw.take(3).toLong()
                }
                val ms = min * 60_000L + sec * 1000L + frac
                timed.add(LyricLine(ms, content))
            }
        }
        return when {
            timed.isNotEmpty() -> {
                // Positive [offset:] values in LRC delay the lyrics.
                val adjusted = if (offset != 0L) {
                    timed.map { it.copy(timeMs = (it.timeMs - offset).coerceAtLeast(0L)) }
                } else {
                    timed
                }
                LyricsDocument(adjusted.sortedBy { it.timeMs }, synced = true)
            }
            plain.isNotEmpty() -> LyricsDocument(plain.map { LyricLine(-1L, it) }, synced = false)
            else -> null
        }
    }
}

/**
 * Online lyrics via the free LRCLIB database (https://lrclib.net) with a local `song.lrc` fallback
 * next to the audio file. Only the song title / artist / album / duration are sent — never the
 * file path, machine code or any personal data. Results are cached for the session.
 */
object LyricsRepository {
    private const val TAG = "AmberLyrics"
    private const val API = "https://lrclib.net/api"
    private const val USER_AGENT = "AmberCar/0.2.6 (Android offline music player)"
    private const val MAX_LOCAL_LRC = 512 * 1024

    private val cache = ConcurrentHashMap<String, LyricsState>()

    fun cached(key: String): LyricsState? = cache[key]

    fun fetch(
        cacheKey: String,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        path: String?,
    ): LyricsState {
        cache[cacheKey]?.let { return it }
        localLyrics(path)?.let { doc ->
            val state = LyricsState.Ready(doc, "本地歌词")
            cache[cacheKey] = state
            return state
        }
        val query = normalize(title, artist)
        if (query.first.isBlank()) {
            return LyricsState.Missing("歌曲名称为空，无法搜索歌词")
        }
        val outcome = runCatching {
            fetchOnline(query.first, query.second, album.trim(), durationMs)
        }.getOrElse { e ->
            Log.w(TAG, "online lyrics failed", e)
            return LyricsState.Missing("获取在线歌词失败，请检查网络后重试")
        }
        val state = outcome ?: return LyricsState.Missing("未找到「${query.first}」的在线歌词")
        cache[cacheKey] = state
        return state
    }

    private fun localLyrics(path: String?): LyricsDocument? {
        if (path.isNullOrBlank() || path.startsWith("content://")) return null
        return runCatching {
            val audio = File(path)
            val lrc = File(audio.parentFile, audio.nameWithoutExtension + ".lrc")
            if (!lrc.isFile || lrc.length() !in 1..MAX_LOCAL_LRC.toLong()) return null
            LrcParser.parse(lrc.readBytes().toString(Charsets.UTF_8))
        }.getOrNull()
    }

    /** Splits legacy "歌手 - 歌名" file titles and ignores placeholder artists. */
    internal fun normalize(title: String, artist: String): Pair<String, String> {
        var t = title.trim()
        val ext = t.substringAfterLast('.', "").lowercase()
        if (ext in setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")) {
            t = t.substringBeforeLast('.')
        }
        var a = artist.trim()
        if (a.lowercase() in PLACEHOLDER_ARTISTS) a = ""
        if (a.isEmpty()) {
            val parts = t.split(" - ", limit = 2)
            if (parts.size == 2 && parts[0].isNotBlank() && parts[1].isNotBlank()) {
                a = parts[0].trim()
                t = parts[1].trim()
            }
        }
        return t to a
    }

    private fun fetchOnline(title: String, artist: String, album: String, durationMs: Long): LyricsState? {
        val durationSec = if (durationMs > 0) Math.round(durationMs / 1000.0) else 0L
        // 1. Exact lookup when we know the artist.
        if (artist.isNotBlank()) {
            val params = buildString {
                append("track_name=").append(enc(title))
                append("&artist_name=").append(enc(artist))
                if (album.isNotBlank()) append("&album_name=").append(enc(album))
                if (durationSec > 0) append("&duration=").append(durationSec)
            }
            getJson("$API/get?$params")?.let { obj ->
                parseSong(obj)?.let { return it }
            }
        }
        // 2. Search fallback (works without artist, and finds versions with slightly different titles).
        val params = buildString {
            append("track_name=").append(enc(title))
            if (artist.isNotBlank()) append("&artist_name=").append(enc(artist))
        }
        val array = getJsonArray("$API/search?$params") ?: return null
        var best: LyricsState.Ready? = null
        var bestScore = Int.MIN_VALUE
        for (i in 0 until array.length()) {
            val obj = array.optJSONObject(i) ?: continue
            val parsed = parseSong(obj) ?: continue
            val entryDurationMs = (obj.optDouble("duration", 0.0) * 1000).toLong()
            var score = if (parsed.document.synced) 10 else 0
            if (durationMs > 0 && entryDurationMs > 0) {
                val diff = abs(entryDurationMs - durationMs)
                if (diff <= 3000) score += 6 else if (diff > 15000) score -= 4
            }
            val trackName = obj.optString("trackName").trim()
            if (trackName.equals(title, ignoreCase = true)) score += 4
            val artistName = obj.optString("artistName").trim()
            if (artist.isNotBlank() && artistName.contains(artist, ignoreCase = true)) score += 3
            if (score > bestScore) {
                bestScore = score
                best = parsed
            }
        }
        return best
    }

    private fun parseSong(obj: JSONObject): LyricsState.Ready? {
        val synced = obj.optString("syncedLyrics").trim()
        if (synced.isNotEmpty()) {
            val doc = LrcParser.parse(synced)
            if (doc != null && doc.synced) return LyricsState.Ready(doc, "在线歌词 · LRCLIB")
        }
        val plain = obj.optString("plainLyrics").trim()
        if (plain.isNotEmpty()) {
            val doc = LrcParser.parse(plain)
            if (doc != null) return LyricsState.Ready(doc, "在线歌词 · LRCLIB")
        }
        return null
    }

    private fun getJson(url: String): JSONObject? {
        val text = httpGet(url) ?: return null
        return runCatching { JSONObject(text) }.getOrNull()
    }

    private fun getJsonArray(url: String): JSONArray? {
        val text = httpGet(url) ?: return null
        return runCatching { JSONArray(text) }.getOrNull()
    }

    private fun httpGet(url: String): String? {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = 5_000
            readTimeout = 8_000
            setRequestProperty("User-Agent", USER_AGENT)
            setRequestProperty("Accept", "application/json")
        }
        try {
            val code = conn.responseCode
            if (code !in 200..299) return null
            return conn.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }
        } finally {
            conn.disconnect()
        }
    }

    private fun enc(s: String): String = URLEncoder.encode(s, "UTF-8")

    private val PLACEHOLDER_ARTISTS = setOf(
        "未知艺人",
        "unknown",
        "unknown artist",
        "<unknown>",
        "未知",
        "various artists",
    )
}
