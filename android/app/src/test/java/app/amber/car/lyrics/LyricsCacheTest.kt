package app.amber.car.lyrics

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class LyricsCacheTest {

    @get:Rule
    val tmp = TemporaryFolder()

    @Test
    fun roundTripsSyncedDocumentWithSpecialCharacters() {
        val doc = LyricsDocument(
            listOf(
                LyricLine(0L, "第一行"),
                LyricLine(12_340L, "带\t制表符\\反斜杠"),
                LyricLine(65_432L, "含\n换行与\r回车"),
                LyricLine(120_000L, "最后一行"),
            ),
            synced = true,
        )
        val entry = LyricsCacheEntry(doc, "在线歌词 · QQ音乐", 1_700_000_000_000L)
        val encoded = LyricsCacheCodec.encode(entry)
        // One physical line per lyric row: embedded newlines/tabs are escaped, not written raw.
        assertEquals(5 + doc.lines.size, encoded.trimEnd('\n').split('\n').size)
        assertEquals(1, encoded.lines().count { it.startsWith("line\t") && it.endsWith("\\t制表符\\\\反斜杠") })
        assertEquals(entry, LyricsCacheCodec.decode(encoded))
    }

    @Test
    fun roundTripsPlainAndNegativeEntries() {
        val plain = LyricsCacheEntry(
            LyricsDocument(listOf(LyricLine(-1L, "纯文本歌词"), LyricLine(-1L, "第二句")), synced = false),
            "在线歌词 · 网易云音乐",
            123L,
        )
        val decodedPlain = LyricsCacheCodec.decode(LyricsCacheCodec.encode(plain))
        assertEquals(plain, decodedPlain)
        assertEquals(false, decodedPlain?.doc?.synced)

        val negative = LyricsCacheEntry(null, "", 456L)
        assertEquals(negative, LyricsCacheCodec.decode(LyricsCacheCodec.encode(negative)))
    }

    @Test
    fun rejectsCorruptOrForeignFiles() {
        assertNull(LyricsCacheCodec.decode(""))
        assertNull(LyricsCacheCodec.decode("AMBERLYRICS1\nsource\tQQ音乐\n"))
        assertNull(LyricsCacheCodec.decode("AMBERLYRICS2\nsavedAt\t1\ndoc\t0\n"))
        assertNull(LyricsCacheCodec.decode("AMBERLYRICS1\nsavedAt\t1\ndoc\t0\ngarbage\t1\n"))
        // Positive entry without any lyric lines is invalid.
        assertNull(LyricsCacheCodec.decode("AMBERLYRICS1\nsource\tQQ音乐\nsavedAt\t1\ndoc\t1\nsynced\t1\n"))
        // Positive entry without a source name is invalid.
        assertNull(LyricsCacheCodec.decode("AMBERLYRICS1\nsource\t\nsavedAt\t1\ndoc\t1\nline\t0\t一句\n"))
    }

    @Test
    fun stableKeyDependsOnTitleArtistAndDurationSecondsOnly() {
        val a = LyricsDiskCache.keyFor(" 晴天 ", "周杰伦", 269_400L)
        val b = LyricsDiskCache.keyFor("晴天", "周杰伦", 269_900L)
        assertEquals(a, b)
        assertEquals(40, a.length)
        assertTrue(a.all { it in "0123456789abcdef" })
        assertNotEquals(a, LyricsDiskCache.keyFor("晴天", "周杰伦", 271_000L))
        assertNotEquals(a, LyricsDiskCache.keyFor("晴天", "林俊杰", 269_400L))
        assertNotEquals(a, LyricsDiskCache.keyFor("稻香", "周杰伦", 269_400L))
    }

    @Test
    fun diskCacheReadsPositiveEntryRegardlessOfAge() {
        val cache = LyricsDiskCache(tmp.newFolder("lyrics"))
        val key = LyricsDiskCache.keyFor("七里香", "周杰伦", 299_000L)
        val doc = LyricsDocument(listOf(LyricLine(1_000L, "窗外的麻雀")), synced = true)
        cache.write(key, LyricsCacheEntry(doc, "在线歌词 · 酷狗", 1_000L))

        val later = 1_000L + 400L * 24 * 60 * 60 * 1000
        val read = cache.read(key, nowMs = later)
        assertEquals(doc, read?.doc)
        assertEquals("在线歌词 · 酷狗", read?.source)
    }

    @Test
    fun negativeEntryExpiresAfterSevenDays() {
        val cache = LyricsDiskCache(tmp.newFolder("lyrics"))
        val key = LyricsDiskCache.keyFor("纯音乐", "", 180_000L)
        val savedAt = 10_000L
        cache.write(key, LyricsCacheEntry(null, "", savedAt))

        assertNotNull(cache.read(key, nowMs = savedAt + 6L * 24 * 60 * 60 * 1000))
        assertNull(cache.read(key, nowMs = savedAt + LyricsDiskCache.NEGATIVE_TTL_MS))
        // File is still there, just treated as expired until rewritten.
        assertTrue(File(tmp.root, "lyrics").listFiles()?.isNotEmpty() == true)
    }

    @Test
    fun overwritingReplacesSourceAndCreatesSingleFile() {
        val dir = tmp.newFolder("lyrics")
        val cache = LyricsDiskCache(dir)
        val key = LyricsDiskCache.keyFor("稻香", "周杰伦", 223_000L)
        val first = LyricsDocument(listOf(LyricLine(0L, "第一版")), synced = true)
        val second = LyricsDocument(listOf(LyricLine(0L, "第二版")), synced = true)
        cache.write(key, LyricsCacheEntry(first, "在线歌词 · QQ音乐", 1L))
        cache.write(key, LyricsCacheEntry(second, "在线歌词 · 网易云音乐", 2L))

        val read = cache.read(key)
        assertEquals(second, read?.doc)
        assertEquals("在线歌词 · 网易云音乐", read?.source)
        assertEquals(1, dir.listFiles()?.count { it.name.endsWith(LyricsDiskCache.SUFFIX) })
    }

    @Test
    fun prunesOldestFilesWhenOverLimit() {
        val dir = tmp.newFolder("lyrics")
        val cache = LyricsDiskCache(dir, maxFiles = 3)
        val keys = (1..3).map { LyricsDiskCache.keyFor("歌$it", "艺人", 100_000L) }
        keys.forEachIndexed { i, key ->
            cache.write(key, LyricsCacheEntry(LyricsDocument(listOf(LyricLine(0L, "词")), true), "在线歌词 · QQ音乐", i.toLong()))
            File(dir, "$key${LyricsDiskCache.SUFFIX}").setLastModified((i + 1) * 10_000L)
        }
        val fourth = LyricsDiskCache.keyFor("歌4", "艺人", 100_000L)
        cache.write(fourth, LyricsCacheEntry(LyricsDocument(listOf(LyricLine(0L, "词")), true), "在线歌词 · QQ音乐", 99L))

        val remaining = dir.listFiles { f -> f.name.endsWith(LyricsDiskCache.SUFFIX) }!!.map { it.name }.toSet()
        assertEquals(2, remaining.size)
        assertTrue(remaining.contains("$fourth${LyricsDiskCache.SUFFIX}"))
        assertTrue(remaining.contains("${keys[2]}${LyricsDiskCache.SUFFIX}"))
        assertFalse(remaining.contains("${keys[0]}${LyricsDiskCache.SUFFIX}"))
    }

    @Test
    fun corruptFileIsTreatedAsMissAndRemoved() {
        val dir = tmp.newFolder("lyrics")
        val cache = LyricsDiskCache(dir)
        val key = LyricsDiskCache.keyFor("损坏", "艺人", 100_000L)
        val file = File(dir, "$key${LyricsDiskCache.SUFFIX}")
        file.writeText("not a lyrics cache")

        assertNull(cache.read(key))
        assertFalse(file.exists())
    }
}
