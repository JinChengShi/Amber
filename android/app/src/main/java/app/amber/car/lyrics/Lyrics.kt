package app.amber.car.lyrics

import android.content.Context
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.util.Log
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.Base64
import java.util.concurrent.Callable
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.ExecutorCompletionService
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.zip.DataFormatException
import java.util.zip.Inflater
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlin.math.abs
import kotlin.math.min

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

private data class SearchCandidate(
    val title: String,
    val artist: String,
    val durationMs: Long,
    val id: String,
)

private data class OnlineDoc(val doc: LyricsDocument, val source: String)

/**
 * Online lyrics via QQ Music, Kugou, NetEase Cloud Music and LRCLIB (queried in parallel, the
 * first usable match wins — same sources/ranking as the desktop app), with a local `song.lrc` /
 * `song.krc` fallback next to the audio file. Only the song title / artist / album / duration are
 * sent — never the file path, machine code or any personal data. Results are cached in memory for
 * the session and persisted to `filesDir/lyrics` (see [LyricsDiskCache]) so later launches reuse
 * them offline without a network round-trip; 「更新」 still forces a fresh lookup and overwrites
 * the cached source.
 */
object LyricsRepository {
    private const val TAG = "AmberLyrics"
    private const val UA = "Amber/0.2.0 (local music player; lyrics lookup)"
    private const val MAX_LOCAL_LRC = 512 * 1024
    private const val ONLINE_BUDGET_MS = 9_000L
    private const val PLAIN_GRACE_MS = 1_500L

    private val cache = ConcurrentHashMap<String, LyricsState>()

    @Volatile
    private var appContext: Context? = null

    @Volatile
    private var diskCache: LyricsDiskCache? = null

    /** Last time any HTTP response was received from a lyrics source (detects dead networks). */
    @Volatile
    private var lastHttpContactAt = 0L

    /** Wires the app context once (called from MainActivity); without it the cache stays memory-only. */
    fun init(context: Context) {
        if (diskCache != null) return
        synchronized(this) {
            if (diskCache == null) {
                val app = context.applicationContext
                appContext = app
                diskCache = LyricsDiskCache(File(app.filesDir, "lyrics"))
            }
        }
    }

    /** Bumped whenever a fresh lyric document is cached so the bottom bar can refresh its line. */
    private val _revision = MutableStateFlow(0)
    val revision: StateFlow<Int> = _revision.asStateFlow()

    /** Online lyric providers in rotation order (「更新」 cycles through them). */
    internal val ONLINE_SOURCES = listOf("QQ音乐", "酷狗", "网易云音乐", "LRCLIB")

    /** The provider name that follows [current] when the user taps 「更新」. */
    internal fun nextSourceName(current: String?): String {
        val idx = ONLINE_SOURCES.indexOf(current)
        return ONLINE_SOURCES[(idx + 1) % ONLINE_SOURCES.size]
    }

    private fun cachePut(key: String, state: LyricsState) {
        cache[key] = state
        _revision.value += 1
    }

    fun cached(key: String): LyricsState? = cache[key]

    fun fetch(
        cacheKey: String,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        path: String?,
        force: Boolean = false,
    ): LyricsState {
        cache[cacheKey]?.let { return it }
        localLyrics(path)?.let { doc ->
            val state = LyricsState.Ready(doc, "本地歌词")
            cachePut(cacheKey, state)
            return state
        }
        val (t, a) = normalize(title, artist)
        if (t.isBlank()) {
            return LyricsState.Missing("歌曲名称为空，无法搜索歌词")
        }
        val diskKey = LyricsDiskCache.keyFor(t, a, durationMs)
        if (!force) {
            diskCache?.read(diskKey)?.let { entry ->
                val doc = entry.doc
                if (doc != null) {
                    Log.d(TAG, "lyrics disk cache hit: ${entry.source} (${doc.lines.size} lines)")
                    val state = LyricsState.Ready(doc, entry.source)
                    cachePut(cacheKey, state)
                    return state
                }
                Log.d(TAG, "lyrics disk cache hit: not found")
                return LyricsState.Missing("未找到「$t」的在线歌词")
            }
        }
        if (!hasNetwork()) {
            return LyricsState.Missing("获取在线歌词失败，请检查网络后重试")
        }
        val contactBefore = lastHttpContactAt
        val outcome = runCatching {
            fetchOnline(t, a, album.trim(), durationMs)
        }.getOrElse { e ->
            Log.w(TAG, "online lyrics failed", e)
            return LyricsState.Missing("获取在线歌词失败，请检查网络后重试")
        }
        if (outcome == null) {
            // Only remember "not found" when at least one source actually answered (a dead network
            // must not poison the cache with negative entries).
            if (lastHttpContactAt != contactBefore) {
                diskCache?.write(
                    diskKey,
                    LyricsCacheEntry(null, "", System.currentTimeMillis()),
                )
                Log.d(TAG, "lyrics disk cache saved: not found")
            }
            return LyricsState.Missing("未找到「$t」的在线歌词")
        }
        val state = LyricsState.Ready(outcome.doc, "在线歌词 · ${outcome.source}")
        rememberOnline(diskKey, state, outcome.doc)
        cachePut(cacheKey, state)
        return state
    }

    /** Persists a freshly found online document (or overwrites the previous source) to disk. */
    private fun rememberOnline(diskKey: String, state: LyricsState.Ready, doc: LyricsDocument) {
        diskCache?.write(diskKey, LyricsCacheEntry(doc, state.source, System.currentTimeMillis()))
        Log.d(TAG, "lyrics disk cache saved: ${state.source} (${doc.lines.size} lines)")
    }

    private fun hasNetwork(): Boolean {
        val ctx = appContext ?: return true
        return try {
            val cm = ctx.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
                ?: return true
            val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return false
            caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        } catch (_: Exception) {
            true
        }
    }

    /**
     * Re-fetches the lyrics from the next online provider after the one currently shown (「更新」),
     * ignoring the cached document. Every other provider is tried in rotation; when none of them
     * returns lyrics the current state is kept.
     */
    fun switchSource(
        cacheKey: String,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
        path: String?,
    ): LyricsState {
        val current = cache[cacheKey]
        val currentName = (current as? LyricsState.Ready)?.source
            ?.takeIf { it.startsWith("在线歌词") }
            ?.removePrefix("在线歌词 · ")
        Log.d(TAG, "switchSource (from ${currentName ?: "none"})")
        val (t, a) = normalize(title, artist)
        if (t.isBlank()) return LyricsState.Missing("歌曲名称为空，无法搜索歌词")
        val start = if (currentName != null) {
            (ONLINE_SOURCES.indexOf(currentName) + 1).coerceAtLeast(0) % ONLINE_SOURCES.size
        } else {
            0
        }
        for (offset in ONLINE_SOURCES.indices) {
            val name = ONLINE_SOURCES[(start + offset) % ONLINE_SOURCES.size]
            if (name == currentName) continue
            val found = fetchOnlineSource(name, t, a, album.trim(), durationMs) ?: continue
            val state = LyricsState.Ready(found.doc, "在线歌词 · ${found.source}")
            rememberOnline(LyricsDiskCache.keyFor(t, a, durationMs), state, found.doc)
            cachePut(cacheKey, state)
            return state
        }
        return current ?: LyricsState.Missing("未找到「$t」的在线歌词")
    }

    private fun fetchOnlineSource(
        name: String,
        title: String,
        artist: String,
        album: String,
        durationMs: Long,
    ): OnlineDoc? = runCatching {
        when (name) {
            "QQ音乐" -> fetchQq(title, artist, durationMs)
            "酷狗" -> fetchKugou(title, artist, durationMs)
            "网易云音乐" -> fetchNetease(title, artist, durationMs)
            "LRCLIB" -> fetchLrclib(title, artist, album, durationMs)
            else -> null
        }
    }.onFailure { e ->
        Log.w(TAG, "lyrics source $name failed", e)
    }.getOrNull()

    private fun localLyrics(path: String?): LyricsDocument? {
        if (path.isNullOrBlank() || path.startsWith("content://")) return null
        return runCatching {
            val audio = File(path)
            val lrc = File(audio.parentFile, audio.nameWithoutExtension + ".lrc")
            if (lrc.isFile && lrc.length() in 1..MAX_LOCAL_LRC.toLong()) {
                val doc = LrcParser.parse(readText(lrc.readBytes()))
                if (doc != null) return@runCatching simplifyDoc(doc)
            }
            val krc = File(audio.parentFile, audio.nameWithoutExtension + ".krc")
            if (krc.isFile && krc.length() in 1..MAX_LOCAL_LRC.toLong()) {
                val lines = decodeKrc(krc.readBytes())
                if (lines.isNotEmpty()) {
                    return@runCatching LyricsDocument(
                        lines.map { it.copy(text = ChineseText.toSimplified(it.text)) },
                        synced = true,
                    )
                }
            }
            null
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

    // ------------------------------------------------------------------ multi-source lookup

    private fun fetchOnline(title: String, artist: String, album: String, durationMs: Long): OnlineDoc? {
        val sources: List<() -> OnlineDoc?> = ONLINE_SOURCES.map { name ->
            { fetchOnlineSource(name, title, artist, album, durationMs) }
        }
        val pool = Executors.newFixedThreadPool(sources.size) { r ->
            Thread(r, "amber-lyrics").apply { isDaemon = true }
        }
        val ecs = ExecutorCompletionService<OnlineDoc?>(pool)
        for (source in sources) ecs.submit(Callable { source() })
        val deadline = System.currentTimeMillis() + ONLINE_BUDGET_MS
        var plain: OnlineDoc? = null
        var plainDeadline = 0L
        var remaining = sources.size
        try {
            while (remaining > 0) {
                val now = System.currentTimeMillis()
                val until = if (plainDeadline > 0L) min(plainDeadline, deadline) else deadline
                if (now >= until) break
                val future = ecs.poll(until - now, TimeUnit.MILLISECONDS) ?: break
                remaining--
                val doc = runCatching { future.get() }.getOrNull() ?: continue
                if (doc.doc.synced) return doc
                if (plain == null) {
                    plain = doc
                    plainDeadline = System.currentTimeMillis() + PLAIN_GRACE_MS
                }
            }
        } finally {
            pool.shutdownNow()
        }
        return plain
    }

    // ---- QQ Music (unofficial, removable adapter)

    private fun fetchQq(title: String, artist: String, durationMs: Long): OnlineDoc? {
        val keyword = "$artist $title".trim()
        val searchUrl = "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg" +
            "?key=${enc(keyword)}&format=json&inCharset=utf8&outCharset=utf-8" +
            "&uin=0&platform=yqq&hostUin=0&needNewCode=0"
        val search = getJson(searchUrl, mapOf("Referer" to "https://y.qq.com/")) ?: return null
        if (search.optInt("code", 0) != 0) return null
        val items = search.optJSONObject("data")?.optJSONObject("song")?.optJSONArray("itemlist")
            ?: return null
        val cands = ArrayList<SearchCandidate>()
        for (i in 0 until items.length()) {
            val it = items.optJSONObject(i) ?: continue
            val name = it.optString("name").trim()
            val mid = it.optString("mid").trim()
            if (name.isEmpty() || mid.isEmpty()) continue
            cands.add(SearchCandidate(name, it.optString("singer"), 0L, mid))
        }
        for (idx in rankCandidates(title, artist, durationMs, cands).take(3)) {
            val mid = cands[idx].id
            val url = "https://c.y.qq.com/lyric/fcgi-bin/fcg_query_lyric_new.fcg" +
                "?songmid=${enc(mid)}&format=json&nobase64=1&g_tk=5381"
            val json = getJson(url, mapOf("Referer" to "https://y.qq.com/")) ?: continue
            if (json.optInt("retcode", 0) != 0) continue
            val raw = json.optString("lyric")
            val doc = docFromText("QQ音乐", decodeEntities(raw)) ?: continue
            return doc
        }
        return null
    }

    // ---- Kugou (unofficial, removable adapter)

    private fun fetchKugou(title: String, artist: String, durationMs: Long): OnlineDoc? {
        val keyword = "$artist $title".trim()
        // The mobile CDN's TLS certificate is rejected on some networks, so the read-only search
        // goes over plain HTTP (cleartext allowed in the manifest for this host use-case).
        val searchUrl = "http://mobilecdn.kugou.com/api/v3/search/song" +
            "?format=json&keyword=${enc(keyword)}&page=1&pagesize=8&showtype=1"
        val search = getJson(searchUrl) ?: return null
        val infos = search.optJSONObject("data")?.optJSONArray("info") ?: return null
        val songs = ArrayList<SearchCandidate>()
        for (i in 0 until infos.length()) {
            val it = infos.optJSONObject(i) ?: continue
            val name = it.optString("songname").trim()
            val hash = it.optString("hash").trim()
            if (name.isEmpty() || hash.isEmpty()) continue
            songs.add(
                SearchCandidate(
                    title = name,
                    artist = it.optString("singername"),
                    durationMs = (it.optDouble("duration", 0.0) * 1000.0).toLong(),
                    id = hash,
                ),
            )
        }
        val songIdx = rankCandidates(title, artist, durationMs, songs).firstOrNull() ?: return null
        val song = songs[songIdx]
        val durSec = if (song.durationMs > 0) song.durationMs / 1000 else durationMs / 1000
        val lyrUrl = "https://lyrics.kugou.com/search?ver=1&man=yes&client=pc" +
            "&keyword=${enc(keyword)}&duration=$durSec&hash=${enc(song.id)}"
        val lyr = getJson(lyrUrl) ?: return null
        val candsJson = lyr.optJSONArray("candidates") ?: return null
        val lyrCands = ArrayList<SearchCandidate>()
        for (i in 0 until candsJson.length()) {
            val c = candsJson.optJSONObject(i) ?: continue
            val id = c.optString("id").trim()
            val accesskey = c.optString("accesskey").trim()
            if (id.isEmpty() || accesskey.isEmpty()) continue
            lyrCands.add(
                SearchCandidate(
                    title = c.optString("song"),
                    artist = c.optString("singer"),
                    durationMs = c.optLong("duration", 0L),
                    id = "$id|$accesskey",
                ),
            )
        }
        var order = rankCandidates(title, artist, durationMs, lyrCands)
        if (order.isEmpty()) order = lyrCands.indices.take(3).toList()
        for (idx in order.take(3)) {
            val parts = lyrCands[idx].id.split("|", limit = 2)
            if (parts.size != 2) continue
            val (id, accesskey) = parts
            for (fmt in listOf("krc", "lrc")) {
                val url = "https://lyrics.kugou.com/download?ver=1&client=pc" +
                    "&id=${enc(id)}&accesskey=${enc(accesskey)}&fmt=$fmt&charset=utf8"
                val json = getJson(url) ?: continue
                val content = json.optString("content")
                if (content.isEmpty()) continue
                val bytes = runCatching { Base64.getMimeDecoder().decode(content.trim()) }.getOrNull()
                    ?: continue
                if (bytes.isNotEmpty()) {
                    if (bytes.startsWithAscii("krc1") || fmt == "krc") {
                        val lines = decodeKrc(bytes)
                        if (lines.isNotEmpty() && !isPlaceholder(lines)) {
                            val converted = lines.map {
                                it.copy(text = ChineseText.toSimplified(it.text))
                            }
                            return OnlineDoc(LyricsDocument(converted, synced = true), "酷狗")
                        }
                    }
                    docFromText("酷狗", decodeText(bytes))?.let { return it }
                }
            }
        }
        return null
    }

    // ---- NetEase Cloud Music (unofficial, removable adapter)

    private fun fetchNetease(title: String, artist: String, durationMs: Long): OnlineDoc? {
        val keyword = "$artist $title".trim()
        val headers = mapOf(
            "Referer" to "https://music.163.com/",
            "Cookie" to "appver=2.0.2",
        )
        val searchUrl = "https://music.163.com/api/search/get/web?type=1&offset=0&total=true" +
            "&limit=12&s=${enc(keyword)}"
        val search = getJson(searchUrl, headers) ?: return null
        if (search.optInt("code", 0) != 200) return null
        val songs = search.optJSONObject("result")?.optJSONArray("songs") ?: return null
        val cands = ArrayList<SearchCandidate>()
        for (i in 0 until songs.length()) {
            val s = songs.optJSONObject(i) ?: continue
            val name = s.optString("name").trim()
            val id = s.opt("id")?.toString()?.trim().orEmpty()
            if (name.isEmpty() || id.isEmpty()) continue
            val artists = s.optJSONArray("artists")
            val names = ArrayList<String>()
            if (artists != null) {
                for (j in 0 until artists.length()) {
                    val an = artists.optJSONObject(j)?.optString("name").orEmpty()
                    if (an.isNotBlank()) names.add(an)
                }
            }
            cands.add(
                SearchCandidate(
                    title = name,
                    artist = names.joinToString(" / "),
                    durationMs = s.optLong("duration", 0L),
                    id = id,
                ),
            )
        }
        for (idx in rankCandidates(title, artist, durationMs, cands).take(4)) {
            val id = cands[idx].id
            val url = "https://music.163.com/api/song/lyric?id=${enc(id)}&lv=-1&kv=-1&tv=-1"
            val lyric = getJson(url, headers) ?: continue
            val lrc = lyric.optJSONObject("lrc")?.optString("lyric").orEmpty()
            val doc = docFromText("网易云音乐", lrc) ?: continue
            return doc
        }
        return null
    }

    // ---- LRCLIB (public API)

    private fun fetchLrclib(title: String, artist: String, album: String, durationMs: Long): OnlineDoc? {
        val durationSec = if (durationMs > 0) Math.round(durationMs / 1000.0) else 0L
        if (artist.isNotBlank()) {
            val params = buildString {
                append("track_name=").append(enc(title))
                append("&artist_name=").append(enc(artist))
                if (album.isNotBlank()) append("&album_name=").append(enc(album))
                if (durationSec > 0) append("&duration=").append(durationSec)
            }
            getJson("https://lrclib.net/api/get?$params", timeoutMs = 6_000)?.let { obj ->
                lrclibDoc(obj, title, artist)?.let { return it }
            }
        }
        val params = buildString {
            append("track_name=").append(enc(title))
            if (artist.isNotBlank()) append("&artist_name=").append(enc(artist))
        }
        val arr = getJsonArray("https://lrclib.net/api/search?$params", timeoutMs = 6_000) ?: return null
        var best: OnlineDoc? = null
        var bestScore = Int.MIN_VALUE
        for (i in 0 until arr.length()) {
            val item = arr.optJSONObject(i) ?: continue
            val cTitle = item.optString("trackName")
            val cArtist = item.optString("artistName")
            val ts = titleScore(title, cTitle)
            val ars = artistScore(artist, cArtist)
            if (ts < 2 || ars == 0) continue
            val dur = (item.optDouble("duration", 0.0) * 1000.0).toLong()
            if (durationMs > 0 && dur > 0 && abs(dur - durationMs) > 10_000) continue
            val doc = lrclibDoc(item, title, artist) ?: continue
            val diff = if (durationMs > 0 && dur > 0) abs(dur - durationMs) else 0L
            val score = ts * 20 + ars * 12 - min(diff / 1000, 30).toInt()
            if (score > bestScore) {
                bestScore = score
                best = doc
            }
        }
        return best
    }

    private fun lrclibDoc(item: JSONObject, title: String, artist: String): OnlineDoc? {
        val cTitle = item.optString("trackName")
        val cArtist = item.optString("artistName")
        if (titleScore(title, cTitle) < 2 || artistScore(artist, cArtist) == 0) return null
        val synced = item.optString("syncedLyrics").trim()
        if (synced.isNotEmpty()) docFromText("LRCLIB", synced)?.let { return it }
        val plain = item.optString("plainLyrics").trim()
        if (plain.isNotEmpty()) docFromText("LRCLIB", plain)?.let { return it }
        return null
    }

    // ------------------------------------------------------------------ helpers

    private fun docFromText(source: String, raw: String): OnlineDoc? {
        val text = raw.trim()
        if (text.isEmpty()) return null
        val simplified = ChineseText.toSimplified(text)
        val doc = LrcParser.parse(simplified) ?: return null
        if (isPlaceholder(doc.lines)) return null
        return OnlineDoc(doc, source)
    }

    private fun simplifyDoc(doc: LyricsDocument): LyricsDocument = doc.copy(
        lines = doc.lines.map { it.copy(text = ChineseText.toSimplified(it.text)) },
    )

    internal fun normalizeText(s: String): String = buildString {
        for (c in s) if (c.isLetterOrDigit()) append(c.lowercaseChar())
    }

    private fun baseTitle(s: String): String {
        val out = StringBuilder()
        var depth = 0
        for (ch in s) {
            when (ch) {
                '(', '（', '[', '【', '{' -> depth++
                ')', '）', ']', '】', '}' -> if (depth > 0) depth--
                else -> if (depth == 0) out.append(ch)
            }
        }
        val trimmed = out.toString().trim()
        return if (depth > 0 || trimmed.isEmpty()) s else trimmed
    }

    private fun titleForms(s: String): List<String> {
        val v = ArrayList<String>(2)
        val a = normalizeText(s)
        val b = normalizeText(baseTitle(s))
        if (a.isNotEmpty()) v.add(a)
        if (b.isNotEmpty() && b != a) v.add(b)
        return v
    }

    /** 3 = exact (ignoring brackets/punctuation), 2 = one contains the other, 0 = unrelated. */
    internal fun titleScore(want: String, cand: String): Int {
        val w = titleForms(want)
        val c = titleForms(cand)
        if (w.isEmpty() || c.isEmpty()) return 0
        var best = 0
        for (a in w) for (b in c) {
            if (a == b) return 3
            if (a.contains(b) || b.contains(a)) best = maxOf(best, 2)
        }
        return best
    }

    private val ARTIST_SPLIT = Regex("[、，;；/／×|｜&]|\\s+(?:feat\\.?|ft\\.?|featuring|x|X)\\s+")

    private fun artistParts(s: String): List<String> =
        s.split(ARTIST_SPLIT).map { normalizeText(it) }.filter { it.isNotEmpty() }

    /** 2 = one listed artist matches, 1 = partial/contained, 0 = different, 1 when artist unknown. */
    internal fun artistScore(want: String, cand: String): Int {
        val w = want.trim()
        if (w.isEmpty() || w.lowercase() in PLACEHOLDER_ARTISTS) return 1
        val c = normalizeText(cand)
        if (c.isEmpty()) return 0
        val wparts = artistParts(w)
        val cparts = artistParts(cand)
        if (wparts.any { wp -> cparts.any { it == wp } }) return 2
        val whole = normalizeText(w)
        if (whole.isNotEmpty() && (c.contains(whole) || whole.contains(c))) return 2
        if (wparts.any { wp -> cparts.any { it.contains(wp) || wp.contains(it) } }) return 1
        return 0
    }

    private fun rankCandidates(
        wantTitle: String,
        wantArtist: String,
        targetMs: Long,
        cands: List<SearchCandidate>,
    ): List<Int> {
        val scored = ArrayList<Triple<Int, Int, Long>>()
        for ((i, c) in cands.withIndex()) {
            val ts = titleScore(wantTitle, c.title)
            if (ts < 2) continue
            val ars = artistScore(wantArtist, c.artist)
            if (ars == 0) continue
            val diff = if (targetMs > 0 && c.durationMs > 0) abs(c.durationMs - targetMs) else 0L
            val score = ts * 20 + ars * 12 - min(diff / 1000, 30L).toInt()
            scored.add(Triple(score, i, diff))
        }
        val strict = scored.filter { targetMs <= 0 || it.third <= 10_000 }
        val chosen = if (strict.isNotEmpty()) strict else scored
        return chosen.sortedWith(compareByDescending<Triple<Int, Int, Long>> { it.first }.thenBy { it.third })
            .map { it.second }
    }

    private fun isPlaceholder(lines: List<LyricLine>): Boolean {
        val compact = buildString {
            for (line in lines) for (c in line.text) {
                if (!c.isWhitespace() && !(c.code < 128 && !c.isLetterOrDigit())) append(c)
            }
        }.lowercase()
        if (compact.isEmpty()) return true
        if (compact.contains("暂无歌词") || compact.contains("没有歌词")) return true
        if (compact.contains("纯音乐") || compact.contains("没有填词") ||
            compact.contains("请您欣赏") || compact.contains("instrumental")
        ) {
            return compact.length <= 40
        }
        return false
    }

    private fun decodeEntities(s: String): String = s
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")

    private fun ByteArray.startsWithAscii(prefix: String): Boolean {
        if (size < prefix.length) return false
        for (i in prefix.indices) if (this[i] != prefix[i].code.toByte()) return false
        return true
    }

    private fun decodeText(bytes: ByteArray): String {
        if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() &&
            bytes[2] == 0xBF.toByte()
        ) {
            return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
        }
        val utf8 = String(bytes, Charsets.UTF_8)
        if (!utf8.contains('\uFFFD')) return utf8
        return runCatching { String(bytes, charset("GB18030")) }.getOrDefault(utf8)
    }

    private fun readText(bytes: ByteArray): String {
        if (bytes.size >= 3 && bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() &&
            bytes[2] == 0xBF.toByte()
        ) {
            return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
        }
        return decodeText(bytes)
    }

    // ---- KRC (Kugou)

    private val KRC_KEY = byteArrayOf(
        0x40, 0x47, 0x61, 0x77, 0x5e, 0x32, 0x74, 0x47,
        0x51, 0x36, 0x31, 0x2d, 0xce.toByte(), 0xd2.toByte(), 0x6e, 0x69,
    )
    private val KRC_LINE = Regex("^\\[(\\d+),(\\d+)](.*)$")
    private val KRC_WORD = Regex("<[^>]*>")

    private fun parseKrcText(text: String): List<LyricLine> {
        val out = ArrayList<LyricLine>()
        for (raw in text.lineSequence()) {
            val line = raw.trim()
            val m = KRC_LINE.matchEntire(line) ?: continue
            val start = m.groupValues[1].toLongOrNull() ?: continue
            val content = KRC_WORD.replace(m.groupValues[3], "").trim()
            if (content.isEmpty()) continue
            val last = out.lastOrNull()
            if (last != null && last.timeMs == start) continue
            out.add(LyricLine(start.coerceAtLeast(0L), content))
        }
        out.sortBy { it.timeMs }
        return out
    }

    private fun xorDecrypt(data: ByteArray): ByteArray = ByteArray(data.size) { i ->
        (data[i].toInt() xor KRC_KEY[i % KRC_KEY.size].toInt()).toByte()
    }

    private fun inflateZlib(data: ByteArray): ByteArray? {
        val inflater = Inflater()
        inflater.setInput(data)
        val out = ByteArrayOutputStream()
        val buf = ByteArray(4096)
        try {
            while (!inflater.finished()) {
                val n = inflater.inflate(buf)
                if (n > 0) {
                    out.write(buf, 0, n)
                } else if (inflater.needsInput() || inflater.needsDictionary()) {
                    break
                }
            }
        } catch (_: DataFormatException) {
            return null
        } finally {
            inflater.end()
        }
        return if (out.size() > 0) out.toByteArray() else null
    }

    private fun decodeKrc(data: ByteArray): List<LyricLine> {
        if (data.isEmpty()) return emptyList()
        val offsets = if (data.size >= 4 && data[0] == 'k'.code.toByte() &&
            data[1] == 'r'.code.toByte() && data[2] == 'c'.code.toByte() && data[3] == '1'.code.toByte()
        ) {
            intArrayOf(4, 8, 0)
        } else {
            intArrayOf(0, 4)
        }
        for (off in offsets) {
            if (off > data.size) continue
            val payload = data.copyOfRange(off, data.size)
            val dec = xorDecrypt(payload)
            inflateZlib(dec)?.let { bytes ->
                val lines = parseKrcText(String(bytes, Charsets.UTF_8))
                if (lines.isNotEmpty()) return lines
            }
            inflateZlib(payload)?.let { bytes ->
                val lines = parseKrcText(String(bytes, Charsets.UTF_8))
                if (lines.isNotEmpty()) return lines
            }
        }
        return emptyList()
    }

    // ---- HTTP

    private fun getJson(
        url: String,
        headers: Map<String, String> = emptyMap(),
        timeoutMs: Int = 4_000,
    ): JSONObject? = runCatching { JSONObject(httpGet(url, headers, timeoutMs) ?: return null) }.getOrNull()

    private fun getJsonArray(
        url: String,
        headers: Map<String, String> = emptyMap(),
        timeoutMs: Int = 4_000,
    ): JSONArray? = runCatching { JSONArray(httpGet(url, headers, timeoutMs) ?: return null) }.getOrNull()

    private fun httpGet(
        url: String,
        headers: Map<String, String> = emptyMap(),
        timeoutMs: Int = 4_000,
    ): String? {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = timeoutMs
            readTimeout = timeoutMs + 2_000
            setRequestProperty("User-Agent", UA)
            setRequestProperty("Accept", "application/json, text/plain, */*")
            for ((k, v) in headers) setRequestProperty(k, v)
        }
        return try {
            val code = conn.responseCode
            lastHttpContactAt = System.currentTimeMillis()
            if (code !in 200..299) return null
            conn.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }
        } catch (e: Exception) {
            Log.d(TAG, "request failed: ${url.substringBefore('?')} (${e.javaClass.simpleName})")
            null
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
