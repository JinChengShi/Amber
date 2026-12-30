package app.amber.car.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Log
import android.util.LruCache
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.sync.Semaphore
import kotlinx.coroutines.sync.withPermit
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Online artist photos — same source and matching rules as the desktop app (QQ Music smart-box
 * search, 500×500 square pictures). Only the artist name is sent; hits and misses are cached in
 * the app's private storage (`artist_images/`) so a photo is looked up at most once.
 *
 * Placeholder credits ("未知艺人", "群星", "Various Artists", …) are never looked up. A failed
 * search is remembered as a miss; network errors are only retried after a short cool-down so a
 * flaky connection does not hammer the endpoint from a grid of cards.
 */
object ArtistImages {
    private const val TAG = "AmberArtistImage"
    private const val UA = "Amber/0.4.7 (local music player; artist photo lookup)"
    private const val REFERER = "https://y.qq.com/"
    const val SOURCE = "qq"
    private const val DIR = "artist_images"
    private const val INDEX_FILE = "index.json"
    private const val MAX_PHOTO_BYTES = 12_000_000
    private const val MIN_PHOTO_BYTES = 512
    private const val SEARCH_TIMEOUT_MS = 6_000
    private const val PHOTO_TIMEOUT_MS = 10_000
    private const val FAIL_COOLDOWN_MS = 5 * 60_000L
    /** Parallel online lookups. Cached photos never wait behind these (see [load]). */
    private const val MAX_CONCURRENT_LOOKUPS = 6
    /** Photos are shown in ~130dp grid cards; 320px is plenty and 4x cheaper to decode. */
    private const val DECODE_PX = 320
    private const val MEM_BYTES = 24 * 1024 * 1024
    /** QQ Music serves singer photos as `T001R150x150M000…`; 500×500 gives a crisp square. */
    private const val SMALL_SUFFIX = "T001R150x150"
    private const val LARGE_SUFFIX = "T001R500x500"

    /** Names that are placeholders rather than real artists — never look these up. */
    private val SKIP_NAMES = listOf(
        "未知艺人",
        "未知艺术家",
        "未知歌手",
        "未知",
        "群星",
        "Various Artists",
        "Various",
        "V.A.",
        "VA",
        "Unknown",
        "Unknown Artist",
        "Various Artist",
    )

    data class SingerHit(val name: String, val pic: String)

    private data class CacheEntry(val file: String, val source: String, val hit: Boolean)

    private sealed interface Lookup {
        data class Found(val bytes: ByteArray, val source: String, val matchedName: String) : Lookup
        data object NotFound : Lookup
        data class Transient(val reason: String) : Lookup
    }

    private val memory = object : LruCache<String, Bitmap>(MEM_BYTES) {
        override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
    }
    private val failedAt = ConcurrentHashMap<String, Long>()
    private val gate = Semaphore(MAX_CONCURRENT_LOOKUPS)
    private val lock = Any()
    @Volatile
    private var indexCache: MutableMap<String, CacheEntry>? = null
    private val indexDirty = AtomicBoolean(false)
    private val indexWriter = Executors.newSingleThreadExecutor { r ->
        Thread(r, "amber-artist-index").apply { isDaemon = true }
    }

    // ---------------------------------------------------------------- pure helpers (unit tested)

    fun shouldSkip(name: String): Boolean {
        val t = name.trim()
        if (t.isEmpty() || t.length > 80) return true
        return SKIP_NAMES.any { it.equals(t, ignoreCase = true) }
    }

    private fun norm(s: String): String = buildString {
        for (c in s) if (c.isLetterOrDigit()) append(c.lowercaseChar())
    }

    /**
     * Picks the best matching singer from the search hits. Exact name (ignoring case / spaces /
     * punctuation) wins; otherwise a longer name that starts with the local one is accepted.
     * Ties keep the first (most relevant) hit.
     */
    fun pickSinger(hits: List<SingerHit>, query: String): SingerHit? {
        val q = norm(query)
        if (q.isEmpty()) return null
        var exactRaw: SingerHit? = null
        var exactNorm: SingerHit? = null
        var fuzzy: SingerHit? = null
        for (hit in hits) {
            val name = hit.name.trim()
            val pic = hit.pic.trim()
            if (name.isEmpty() || pic.isEmpty()) continue
            val c = norm(name)
            if (c.isEmpty()) continue
            if (name.equals(query.trim(), ignoreCase = true)) {
                if (exactRaw == null) exactRaw = hit
            } else if (c == q) {
                if (exactNorm == null) exactNorm = hit
            } else if (fuzzy == null && q.length >= 2 && c.length >= 2 &&
                (c.startsWith(q) || q.startsWith(c))
            ) {
                fuzzy = hit
            }
        }
        return exactRaw ?: exactNorm ?: fuzzy
    }

    fun largePicUrl(pic: String): String {
        var url = pic.trim()
        if (url.contains(SMALL_SUFFIX)) url = url.replace(SMALL_SUFFIX, LARGE_SUFFIX)
        if (url.startsWith("http://")) url = "https://" + url.removePrefix("http://")
        return url
    }

    fun looksLikeImage(bytes: ByteArray): Boolean {
        if (bytes.size >= 3 &&
            bytes[0] == 0xFF.toByte() && bytes[1] == 0xD8.toByte() && bytes[2] == 0xFF.toByte()
        ) return true
        if (bytes.size >= 4 &&
            bytes[0] == 0x89.toByte() && bytes[1] == 'P'.code.toByte() &&
            bytes[2] == 'N'.code.toByte() && bytes[3] == 'G'.code.toByte()
        ) return true
        if (bytes.size >= 12 &&
            String(bytes, 0, 4, Charsets.ISO_8859_1) == "RIFF" &&
            String(bytes, 8, 4, Charsets.ISO_8859_1) == "WEBP"
        ) return true
        return false
    }

    /**
     * Parses the QQ Music smart-box response. Returns null when the payload is malformed or the
     * endpoint reports an error code (so the caller treats it as a transient failure).
     */
    fun parseSingerHits(json: String): List<SingerHit>? {
        val root = runCatching { JSONObject(json) }.getOrNull() ?: return null
        val code = root.optInt("code", 0)
        if (code != 0) return null
        val items = root.optJSONObject("data")
            ?.optJSONObject("singer")
            ?.optJSONArray("itemlist")
            ?: return emptyList()
        val out = ArrayList<SingerHit>(items.length())
        for (i in 0 until items.length()) {
            val o = items.optJSONObject(i) ?: continue
            out.add(SingerHit(o.optString("name"), o.optString("pic")))
        }
        return out
    }

    // ------------------------------------------------------------------------------- cache API

    fun memoryCached(artist: String): Bitmap? {
        val key = Credits.artistKey(artist)
        if (key.isEmpty()) return null
        return memory.get(key)
    }

    /**
     * Returns the artist photo, loading it from the memory / disk cache or looking it up online.
     * Safe to call from a composition (`produceState`); blocking work runs on [Dispatchers.IO].
     * Returns null when the artist has no usable photo (or is a placeholder name).
     *
     * Cached photos are served without taking a network slot so they never queue behind slow
     * lookups; only real network fetches go through [gate].
     */
    suspend fun load(context: Context, artist: String): Bitmap? {
        val raw = artist.trim()
        if (shouldSkip(raw)) return null
        val key = Credits.artistKey(raw)
        if (key.isEmpty()) return null
        memory.get(key)?.let { return it }
        val app = context.applicationContext
        val dir = File(app.filesDir, DIR)
        return withContext(Dispatchers.IO) {
            memory.get(key)?.let { return@withContext it }
            loadFromDisk(dir, key)?.let { bmp ->
                memory.put(key, bmp)
                return@withContext bmp
            }
            if (isKnownMiss(dir, key)) return@withContext null
            gate.withPermit {
                memory.get(key)?.let { return@withPermit it }
                loadFromDisk(dir, key)?.let { bmp ->
                    memory.put(key, bmp)
                    return@withPermit bmp
                }
                if (isKnownMiss(dir, key)) return@withPermit null
                fetchAndStore(app, dir, raw, key)
            }
        }
    }

    /** Reads a cached photo from the disk index; cleans entries whose file is gone/corrupt. */
    private fun loadFromDisk(dir: File, key: String): Bitmap? {
        val entries = loadIndex(dir)
        val cached = synchronized(lock) { entries[key] } ?: return null
        if (!cached.hit || cached.file.isEmpty()) return null
        val file = File(dir, cached.file)
        if (!file.isFile) {
            forget(dir, key, entries)
            return null
        }
        val bmp = decodeFile(file)
        if (bmp == null) {
            forget(dir, key, entries)
            return null
        }
        return bmp
    }

    /** True when the index already recorded "no photo" or a recent network failure. */
    private fun isKnownMiss(dir: File, key: String): Boolean {
        val entries = loadIndex(dir)
        val entry = synchronized(lock) { entries[key] }
        if (entry != null && !entry.hit) return true
        val lastFail = failedAt[key] ?: return false
        return System.currentTimeMillis() - lastFail < FAIL_COOLDOWN_MS
    }

    private fun forget(dir: File, key: String, entries: MutableMap<String, CacheEntry>) {
        synchronized(lock) { entries.remove(key) }
        scheduleIndexSave(dir)
    }

    private fun fetchAndStore(app: Context, dir: File, raw: String, key: String): Bitmap? {
        return when (val outcome = fetchOnline(raw)) {
            is Lookup.Found -> {
                val savedName = sha1(key) + ".jpg"
                val saved = runCatching {
                    dir.mkdirs()
                    File(dir, savedName).writeBytes(outcome.bytes)
                    true
                }.getOrDefault(false)
                val bmp = if (saved) decodeFile(File(dir, savedName)) else decodeBytes(outcome.bytes)
                if (saved) {
                    synchronized(lock) {
                        loadIndex(dir)[key] = CacheEntry(savedName, outcome.source, true)
                    }
                    scheduleIndexSave(dir)
                }
                failedAt.remove(key)
                if (bmp != null) memory.put(key, bmp)
                bmp
            }
            Lookup.NotFound -> {
                synchronized(lock) {
                    loadIndex(dir)[key] = CacheEntry("", "", false)
                }
                scheduleIndexSave(dir)
                null
            }
            is Lookup.Transient -> {
                Log.d(TAG, "lookup failed for $raw: ${outcome.reason}")
                failedAt[key] = System.currentTimeMillis()
                null
            }
        }
    }

    private fun loadIndex(dir: File): MutableMap<String, CacheEntry> {
        indexCache?.let { return it }
        synchronized(lock) {
            indexCache?.let { return it }
            val map = HashMap<String, CacheEntry>()
            val file = File(dir, INDEX_FILE)
            if (file.isFile) {
                runCatching {
                    val root = JSONObject(file.readText())
                    val entries = root.optJSONObject("entries") ?: JSONObject()
                    val keys = entries.keys()
                    while (keys.hasNext()) {
                        val k = keys.next()
                        val o = entries.optJSONObject(k) ?: continue
                        map[k] = CacheEntry(
                            file = o.optString("f"),
                            source = o.optString("s"),
                            hit = o.optBoolean("hit", false),
                        )
                    }
                }.onFailure { Log.d(TAG, "bad artist image index: ${it.javaClass.simpleName}") }
            }
            indexCache = map
            return map
        }
    }

    /**
     * Persists the index off the calling thread, coalescing bursts of lookups into a single
     * write. The old implementation serialised the whole JSON under [lock] after every new
     * artist, stalling every other lookup. A snapshot is taken under the lock; the disk write
     * happens on a dedicated daemon thread.
     */
    private fun scheduleIndexSave(dir: File) {
        if (!indexDirty.compareAndSet(false, true)) return
        indexWriter.execute {
            try {
                do {
                    indexDirty.set(false)
                    val snapshot = synchronized(lock) { loadIndex(dir).toMap() }
                    writeIndex(dir, snapshot)
                } while (indexDirty.get())
            } catch (e: Throwable) {
                indexDirty.set(false)
                Log.d(TAG, "save artist image index failed: ${e.javaClass.simpleName}")
            }
        }
    }

    private fun writeIndex(dir: File, entries: Map<String, CacheEntry>) {
        runCatching {
            dir.mkdirs()
            val obj = JSONObject()
            for ((k, e) in entries) {
                obj.put(
                    k,
                    JSONObject().apply {
                        put("f", e.file)
                        put("s", e.source)
                        put("hit", e.hit)
                    },
                )
            }
            val root = JSONObject().apply {
                put("version", 1)
                put("entries", obj)
            }
            val target = File(dir, INDEX_FILE)
            val tmp = File(dir, "$INDEX_FILE.tmp")
            tmp.writeText(root.toString())
            if (!tmp.renameTo(target)) {
                target.delete()
                tmp.renameTo(target)
            }
        }.onFailure { Log.d(TAG, "save artist image index failed: ${it.javaClass.simpleName}") }
    }

    // ------------------------------------------------------------------------------ networking

    private fun fetchOnline(name: String): Lookup {
        return when (val full = fetchQq(name)) {
            is Lookup.Found -> full
            is Lookup.Transient -> full
            Lookup.NotFound -> {
                val primary = primaryArtist(name)
                if (primary != null) fetchQq(primary) else Lookup.NotFound
            }
        }
    }

    /** For collaboration credits like "A-Lin、叶蒨文", falls back to the first listed artist. */
    private fun primaryArtist(name: String): String? {
        val parts = Credits.splitArtists(name)
        if (parts.size > 1) {
            val first = parts[0].trim()
            if (first.length >= 2 && !shouldSkip(first)) return first
        }
        return null
    }

    private fun fetchQq(query: String): Lookup {
        val url = "https://c.y.qq.com/splcloud/fcgi-bin/smartbox_new.fcg" +
            "?key=${enc(query)}&format=json&inCharset=utf8&outCharset=utf-8&uin=0&platform=yqq" +
            "&hostUin=0&needNewCode=0"
        val body = httpGetText(url, SEARCH_TIMEOUT_MS, "application/json, text/plain, */*")
            ?: return Lookup.Transient("搜索请求失败")
        val root = runCatching { JSONObject(body) }.getOrNull()
            ?: return Lookup.Transient("搜索接口解析失败")
        val code = root.optInt("code", 0)
        if (code != 0) return Lookup.Transient("搜索接口返回 $code")
        val hits = parseSingerHits(body) ?: return Lookup.Transient("搜索接口返回异常")
        if (hits.isEmpty()) return Lookup.NotFound
        val hit = pickSinger(hits, query) ?: return Lookup.NotFound
        val bytes = httpGetBytes(largePicUrl(hit.pic), PHOTO_TIMEOUT_MS)
            ?: return Lookup.Transient("图片下载失败")
        if (bytes.size < MIN_PHOTO_BYTES || bytes.size > MAX_PHOTO_BYTES || !looksLikeImage(bytes)) {
            return Lookup.NotFound
        }
        return Lookup.Found(bytes, SOURCE, hit.name)
    }

    private fun enc(s: String): String = URLEncoder.encode(s, "UTF-8")

    private fun open(url: String, timeoutMs: Int, accept: String): HttpURLConnection? {
        val conn = (URL(url).openConnection() as HttpURLConnection).apply {
            requestMethod = "GET"
            connectTimeout = timeoutMs
            readTimeout = timeoutMs + 2_000
            setRequestProperty("User-Agent", UA)
            setRequestProperty("Accept", accept)
            setRequestProperty("Referer", REFERER)
            instanceFollowRedirects = true
        }
        return try {
            if (conn.responseCode !in 200..299) {
                conn.disconnect()
                null
            } else {
                conn
            }
        } catch (e: Exception) {
            Log.d(TAG, "request failed: ${url.substringBefore('?')} (${e.javaClass.simpleName})")
            runCatching { conn.disconnect() }
            null
        }
    }

    private fun httpGetText(url: String, timeoutMs: Int, accept: String): String? {
        val conn = open(url, timeoutMs, accept) ?: return null
        return try {
            conn.inputStream.use { it.readBytes().toString(Charsets.UTF_8) }
        } catch (e: Exception) {
            Log.d(TAG, "read failed: ${url.substringBefore('?')} (${e.javaClass.simpleName})")
            null
        } finally {
            runCatching { conn.disconnect() }
        }
    }

    private fun httpGetBytes(url: String, timeoutMs: Int): ByteArray? {
        val conn = open(url, timeoutMs, "image/*,*/*;q=0.8") ?: return null
        return try {
            conn.inputStream.use { it.readBytes() }
        } catch (e: Exception) {
            Log.d(TAG, "image read failed: ${url.substringBefore('?')} (${e.javaClass.simpleName})")
            null
        } finally {
            runCatching { conn.disconnect() }
        }
    }

    private fun decodeFile(file: File): Bitmap? =
        runCatching { decodeBytes(file.readBytes()) }.getOrNull()

    private fun decodeBytes(bytes: ByteArray): Bitmap? {
        if (bytes.isEmpty()) return null
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sample = 1
        val longest = maxOf(bounds.outWidth, bounds.outHeight)
        while (longest / sample > DECODE_PX) sample *= 2
        val opts = BitmapFactory.Options().apply { inSampleSize = sample }
        return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
    }

    private fun sha1(text: String): String {
        val digest = MessageDigest.getInstance("SHA-1").digest(text.toByteArray(Charsets.UTF_8))
        return digest.joinToString("") { "%02x".format(it) }
    }

    /** Drops in-memory bitmaps (e.g. after a cache wipe); disk cache stays. */
    fun clearMemory() {
        memory.evictAll()
        failedAt.clear()
    }
}
