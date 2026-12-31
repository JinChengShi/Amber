package app.amber.car.ui

import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.isSpecified
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import app.amber.car.R

/**
 * Gold glyphs for the sound-effect presets. The artwork is taken 1:1 from the desktop build
 * (ui/icons.js, FX_P) and converted to VectorDrawable resources by scripts/gen_fx_vectors.py,
 * so the Android 音效 page / 「选择音效」 dialog shows the same icons as Windows / macOS.
 */
object FxIcons {
    private val goldIds = setOf(
        "3d_plus", "viper", "3d", "surround", "hifi_live", "concert", "classical",
        "vocal", "panorama", "rotate", "surround3d", "spatial", "bass", "vinyl", "virtual",
    )

    fun res(id: String?): Int = when (id) {
        "3d_plus" -> R.drawable.fx_3d_plus
        "viper" -> R.drawable.fx_viper
        "3d" -> R.drawable.fx_3d
        "surround" -> R.drawable.fx_surround
        "hifi_live" -> R.drawable.fx_hifi_live
        "concert" -> R.drawable.fx_concert
        "classical" -> R.drawable.fx_classical
        "vocal" -> R.drawable.fx_vocal
        "panorama" -> R.drawable.fx_panorama
        "rotate" -> R.drawable.fx_rotate
        "surround3d" -> R.drawable.fx_surround3d
        "spatial" -> R.drawable.fx_spatial
        "bass" -> R.drawable.fx_bass
        "vinyl" -> R.drawable.fx_vinyl
        "virtual" -> R.drawable.fx_virtual
        else -> R.drawable.fx_off
    }

    /** 原声（以及未知 id 的回退）是单色图形，按 [FxGlyph] 的 tint 着色；其余预设自带金色渐变。 */
    fun isMonochrome(id: String?): Boolean = id !in goldIds
}

/**
 * Renders one preset glyph. Monochrome glyphs (原声) are tinted with [tint]; gold preset glyphs
 * keep their own gradient and ignore [tint].
 */
@Composable
fun FxGlyph(
    id: String?,
    size: Dp,
    modifier: Modifier = Modifier,
    tint: Color = Color.Unspecified,
) {
    Image(
        painter = painterResource(FxIcons.res(id)),
        contentDescription = null,
        modifier = modifier.size(size),
        colorFilter = if (FxIcons.isMonochrome(id) && tint.isSpecified) ColorFilter.tint(tint) else null,
    )
}
