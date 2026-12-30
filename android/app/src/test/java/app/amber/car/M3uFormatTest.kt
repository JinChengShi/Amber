package app.amber.car

import app.amber.car.data.M3u
import app.amber.car.data.Track
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class M3uFormatTest {

    @Test
    fun exportRoundTripsThroughParser() {
        val tracks = listOf(
            Track(path = "/storage/emulated/0/Music/七里香.flac", title = "七里香", artist = "周杰伦", durationMs = 299_000L),
            Track(path = "/mnt/usb_disk/unknown.mp3", title = "unknown", artist = "", durationMs = 0L),
        )
        val text = M3u.format("周末车途", tracks)
        assertTrue(text.startsWith("#EXTM3U\n#PLAYLIST:周末车途\n"))
        val parsed = M3u.parse(text)
        assertEquals("周末车途", parsed.name)
        assertEquals(2, parsed.entries.size)
        assertEquals("/storage/emulated/0/Music/七里香.flac", parsed.entries[0].location)
        assertEquals("周杰伦", parsed.entries[0].artist)
        assertEquals("七里香", parsed.entries[0].title)
        assertEquals(299_000L, parsed.entries[0].durationMs)
        assertEquals("/mnt/usb_disk/unknown.mp3", parsed.entries[1].location)
        assertNull(parsed.entries[1].artist)
        assertEquals("unknown", parsed.entries[1].title)
    }

    @Test
    fun newlinesInPlaylistNameAreSanitised() {
        val text = M3u.format("a\nb", listOf(Track(path = "/x/y.mp3", title = "y")))
        val parsed = M3u.parse(text)
        assertEquals("a b", parsed.name)
        assertEquals(1, parsed.entries.size)
    }
}
