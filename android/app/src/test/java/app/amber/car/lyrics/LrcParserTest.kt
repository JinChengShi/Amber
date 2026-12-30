package app.amber.car.lyrics

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LrcParserTest {

    @Test
    fun parsesSyncedLinesAndSortsThem() {
        val raw = """
            [ti:晴天]
            [ar:周杰伦]
            [00:28.50]故事的小黄花
            [00:32.10]从出生那年就飘着
            [00:01.00][00:40.00]副歌重复
        """.trimIndent()
        val doc = LrcParser.parse(raw)
        assertNotNull(doc)
        assertTrue(doc!!.synced)
        assertEquals(4, doc.lines.size)
        assertEquals(1_000L, doc.lines[0].timeMs)
        assertEquals(28_500L, doc.lines[1].timeMs)
        assertEquals("故事的小黄花", doc.lines[1].text)
        assertEquals(32_100L, doc.lines[2].timeMs)
        assertEquals(40_000L, doc.lines[3].timeMs)
        assertEquals("副歌重复", doc.lines[3].text)
    }

    @Test
    fun appliesOffsetTagAndStripsWordTimestamps() {
        val raw = """
            [offset:500]
            [00:10.00]<00:10.00>Hello <00:11.50>world
        """.trimIndent()
        val doc = LrcParser.parse(raw)!!
        assertEquals(1, doc.lines.size)
        assertEquals(9_500L, doc.lines[0].timeMs)
        assertEquals("Hello world", doc.lines[0].text)
    }

    @Test
    fun fallsBackToPlainTextWhenNoTimestamps() {
        val doc = LrcParser.parse("第一句\n\n第二句\n第三句")
        assertNotNull(doc)
        assertFalse(doc!!.synced)
        assertEquals(listOf("第一句", "第二句", "第三句"), doc.lines.map { it.text })
        assertTrue(doc.lines.all { it.timeMs == -1L })
    }

    @Test
    fun returnsNullForBlankOrMetaOnlyInput() {
        assertNull(LrcParser.parse("   \n\n"))
        assertNull(LrcParser.parse("[ti:只有标题]\n[ar:只有歌手]"))
    }

    @Test
    fun splitsLegacyFileNameAndIgnoresPlaceholderArtist() {
        assertEquals("晴天" to "周杰伦", LyricsRepository.normalize("周杰伦 - 晴天", "未知艺人"))
        assertEquals("晴天" to "", LyricsRepository.normalize("晴天", ""))
        assertEquals("七里香" to "周杰伦", LyricsRepository.normalize("周杰伦 - 七里香.mp3", ""))
        assertEquals("晴天" to "", LyricsRepository.normalize("晴天", "未知艺人"))
        assertEquals("Mr. Blue" to "", LyricsRepository.normalize("Mr. Blue", "unknown"))
    }
}
