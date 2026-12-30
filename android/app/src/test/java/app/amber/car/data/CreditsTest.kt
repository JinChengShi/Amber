package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class CreditsTest {
    @Test
    fun splitsCjkSeparators() {
        assertEquals(listOf("周杰伦", "费玉清"), Credits.splitArtists("周杰伦/费玉清"))
        assertEquals(listOf("A-Lin", "叶蒨文"), Credits.splitArtists("A-Lin、叶蒨文"))
        assertEquals(listOf("张远", "韦礼安"), Credits.splitArtists("张远; 韦礼安"))
        assertEquals(listOf("周杰伦", "费玉清"), Credits.splitArtists("周杰伦, 费玉清"))
        assertEquals(listOf("陈奕迅", "王菲"), Credits.splitArtists("陈奕迅 × 王菲"))
    }

    @Test
    fun splitsConnectors() {
        assertEquals(listOf("陈奕迅", "王菲"), Credits.splitArtists("陈奕迅 feat. 王菲"))
        assertEquals(listOf("陈奕迅", "王菲"), Credits.splitArtists("陈奕迅ft.王菲"))
        assertEquals(listOf("Eminem", "Rihanna"), Credits.splitArtists("Eminem featuring Rihanna"))
        assertEquals(listOf("陈奕迅", "王菲"), Credits.splitArtists("陈奕迅feat.王菲"))
        assertEquals(listOf("Tizzy T", "Vinida"), Credits.splitArtists("Tizzy T x Vinida"))
    }

    @Test
    fun keepsBandsAndConnectorNamesIntact() {
        assertEquals(listOf("Simon & Garfunkel"), Credits.splitArtists("Simon & Garfunkel"))
        assertEquals(listOf("AC/DC"), Credits.splitArtists("AC/DC"))
        assertEquals(listOf("Earth, Wind & Fire"), Credits.splitArtists("Earth, Wind & Fire"))
        assertEquals(listOf("Tyler, The Creator"), Credits.splitArtists("Tyler, The Creator"))
        assertEquals(listOf("伍佰 & China Blue"), Credits.splitArtists("伍佰 & China Blue"))
        assertEquals(listOf("Malcolm X"), Credits.splitArtists("Malcolm X"))
    }

    @Test
    fun deduplicatesAndCleans() {
        assertEquals(listOf("周杰伦"), Credits.splitArtists("周杰伦、周杰伦"))
        assertEquals(listOf("周杰伦", "Jolin"), Credits.splitArtists(" 周杰伦  /  Jolin / "))
        assertEquals(emptyList<String>(), Credits.splitArtists("   "))
        assertEquals("周杰伦", Credits.cleanName("  周杰伦 / "))
    }

    @Test
    fun artistKeyIgnoresCase() {
        assertEquals("a-lin", Credits.artistKey("A-Lin"))
        assertEquals(Credits.artistKey("A-Lin"), Credits.artistKey("a-lin "))
    }

    @Test
    fun creditHasArtistChecksSplitNames() {
        assertTrue(Credits.creditHasArtist("周杰伦/费玉清", "费玉清"))
        assertFalse(Credits.creditHasArtist("周杰伦/费玉清", "周杰"))
        assertFalse(Credits.creditHasArtist("", "周杰伦"))
    }
}
