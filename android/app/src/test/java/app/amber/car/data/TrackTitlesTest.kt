package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TrackTitlesTest {

    @Test
    fun stripsTrackNumberAndArtistPrefix() {
        assertEquals("稻香", TrackTitles.fromFileName("01. 周杰伦 - 稻香.mp3"))
        assertEquals("七里香", TrackTitles.fromFileName("02-周杰伦-七里香.flac"))
        assertEquals("晴天", TrackTitles.fromFileName("03、周杰伦-晴天.mp3"))
    }

    @Test
    fun parsesCommonArtistTitleSeparators() {
        assertEquals("稻香", TrackTitles.fromFileName("周杰伦 - 稻香.mp3"))
        assertEquals("稻香", TrackTitles.fromFileName("周杰伦–稻香.flac"))
        assertEquals("稻香", TrackTitles.fromFileName("周杰伦-稻香.mp3"))
        assertEquals("稻香", TrackTitles.fromFileName("[01] 稻香.mp3"))
    }

    @Test
    fun stripsZeroPaddedTrackNumberWithSpace() {
        assertEquals("稻香", TrackTitles.fromFileName("01 稻香.mp3"))
        assertEquals("七里香", TrackTitles.fromFileName("07 七里香.m4a"))
    }

    @Test
    fun keepsPlainAndEnglishTitlesIntact() {
        assertEquals("稻香", TrackTitles.fromFileName("稻香.mp3"))
        assertEquals("Love-Story", TrackTitles.fromFileName("Love-Story.mp3"))
        assertEquals("My_Song", TrackTitles.fromFileName("My_Song.flac"))
        assertEquals("7 Years", TrackTitles.fromFileName("7 Years.mp3"))
    }

    @Test
    fun usesKnownArtistToStripSuffixForm() {
        assertEquals("稻香", TrackTitles.fromFileName("稻香 - 周杰伦.mp3", "周杰伦"))
        assertEquals("稻香", TrackTitles.fromFileName("周杰伦 - 稻香.mp3", "周杰伦"))
        // Without an artist tag the conventional "artist - title" order still wins.
        assertEquals("稻香", TrackTitles.fromFileName("周杰伦 - 稻香.mp3"))
    }

    @Test
    fun fileNameLikeDetectsRawFileNames() {
        assertTrue(TrackTitles.isFileNameLike("", "稻香.mp3"))
        assertTrue(TrackTitles.isFileNameLike("稻香", "稻香.mp3"))
        assertTrue(TrackTitles.isFileNameLike("稻香.mp3", "稻香.mp3"))
        assertTrue(TrackTitles.isFileNameLike("01-稻香", "01-稻香.mp3"))
        assertFalse(TrackTitles.isFileNameLike("稻香", "01-稻香.mp3"))
        assertFalse(TrackTitles.isFileNameLike("七里香", "稻香.mp3"))
    }

    @Test
    fun displayTitlePrefersTagTitleAndCleansFileNames() {
        val raw = Track(path = "/music/01-周杰伦-稻香.mp3", title = "01-周杰伦-稻香", fileName = "01-周杰伦-稻香.mp3")
        assertEquals("稻香", raw.displayTitle)

        val tagged = Track(
            path = "/music/01-七里香.mp3",
            title = "七里香",
            artist = "周杰伦",
            fileName = "01-七里香.mp3",
        )
        assertEquals("七里香", tagged.displayTitle)

        val blank = Track(path = "/music/晴天.mp3", title = "", fileName = "晴天.mp3")
        assertEquals("晴天", blank.displayTitle)
    }
}
