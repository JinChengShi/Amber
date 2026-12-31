package app.amber.car.ui

import app.amber.car.R
import app.amber.car.playback.SoundEffects
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** Guards the preset id -> gold glyph drawable mapping used by the 音效 cards. */
class FxIconsTest {
    @Test
    fun everyPresetHasItsOwnGlyph() {
        val ids = SoundEffects.all.map { it.id }
        val glyphs = ids.associateWith { FxIcons.res(it) }
        assertTrue(glyphs.values.all { it != 0 })
        assertEquals(ids.size, glyphs.values.toSet().size)
        assertTrue(FxIcons.isMonochrome("off"))
        assertTrue(ids.filter { it != "off" }.none { FxIcons.isMonochrome(it) })
    }

    @Test
    fun unknownIdFallsBackToOriginGlyph() {
        assertEquals(R.drawable.fx_off, FxIcons.res("no_such_effect"))
        assertTrue(FxIcons.isMonochrome("no_such_effect"))
    }
}
