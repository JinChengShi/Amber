package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TrackTitlesTest {

    @Test
    fun stripsKnownAudioExtensionOnly() {
        assertEquals("稻香", TrackTitles.fallbackTitle("稻香.mp3"))
        assertEquals("01-周杰伦-稻香", TrackTitles.fallbackTitle("01-周杰伦-稻香.flac"))
        assertEquals("Mr. Brightside", TrackTitles.fallbackTitle("Mr. Brightside.mp3"))
        assertEquals("7 Years", TrackTitles.fallbackTitle("7 Years.mp3"))
        assertEquals("no extension", TrackTitles.fallbackTitle("no extension"))
        assertEquals("archive.zip", TrackTitles.fallbackTitle("archive.zip"))
    }

    @Test
    fun fallbackTitleDoesNotParseFileNamePatterns() {
        // Song names come from embedded tags; file-name patterns are never parsed into titles.
        assertEquals("01. 周杰伦 - 稻香", TrackTitles.fallbackTitle("01. 周杰伦 - 稻香.mp3"))
        assertEquals("周杰伦 - 稻香", TrackTitles.fallbackTitle("周杰伦 - 稻香.mp3"))
        assertEquals("Love-Story", TrackTitles.fallbackTitle("Love-Story.mp3"))
    }

    @Test
    fun detectsPlaceholderTitles() {
        assertTrue(TrackTitles.isFallbackTitle("", "稻香.mp3"))
        assertTrue(TrackTitles.isFallbackTitle("稻香", "稻香.mp3"))
        assertTrue(TrackTitles.isFallbackTitle("稻香.mp3", "稻香.mp3"))
        assertTrue(TrackTitles.isFallbackTitle("01-稻香", "01-稻香.mp3"))
        assertTrue(TrackTitles.isFallbackTitle("01-稻香.mp3", "01-稻香.mp3"))
        assertFalse(TrackTitles.isFallbackTitle("稻香", "01-稻香.mp3"))
        assertFalse(TrackTitles.isFallbackTitle("七里香", "稻香.mp3"))
        assertFalse(TrackTitles.isFallbackTitle("稻香", ""))
    }

    @Test
    fun displayTitleUsesEmbeddedTagTitle() {
        val tagged = Track(
            path = "/music/01-track01.mp3",
            title = "稻香",
            artist = "周杰伦",
            fileName = "01-track01.mp3",
        )
        assertEquals("稻香", tagged.displayTitle)

        val winsOverFileName = Track(
            path = "/music/周杰伦 - 晴天.mp3",
            title = "晴天 (Live)",
            artist = "周杰伦",
            fileName = "周杰伦 - 晴天.mp3",
        )
        assertEquals("晴天 (Live)", winsOverFileName.displayTitle)
    }

    @Test
    fun displayTitleFallsBackToFileStemWithoutParsing() {
        val legacy = Track(
            path = "/music/01-周杰伦-稻香.mp3",
            title = "01-周杰伦-稻香",
            fileName = "01-周杰伦-稻香.mp3",
        )
        assertEquals("01-周杰伦-稻香", legacy.displayTitle)

        val rawName = Track(
            path = "/music/晴天.mp3",
            title = "晴天.mp3",
            fileName = "晴天.mp3",
        )
        assertEquals("晴天", rawName.displayTitle)

        val blank = Track(path = "/music/晴天.mp3", title = "", fileName = "晴天.mp3")
        assertEquals("晴天", blank.displayTitle)
    }
}
