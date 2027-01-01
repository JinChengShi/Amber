package app.amber.car.ui

import android.content.pm.PackageManager
import android.content.res.Configuration
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay

/** A selectable colour scheme. Mirrors the desktop skins (see ui/app.js SKINS). */
data class AmberSkin(
    val id: String,
    val name: String,
    val desc: String,
    val bg: Color,
    val panel: Color,
    val accent: Color,
    val ink: Color,
    val text: Color,
)

val AmberSkins: List<AmberSkin> = listOf(
    AmberSkin("amber", "琥珀暖金", "默认 · 暖黑底与琥珀橙", Color(0xFF1A1412), Color(0xFF231B18), Color(0xFFE8A33D), Color(0xFF241507), Color(0xFFF2E9DE)),
    AmberSkin("midnight", "午夜靛蓝", "低饱和靛蓝底 · 雾蓝柔光", Color(0xFF0D1119), Color(0xFF141924), Color(0xFF7C9CF2), Color(0xFF0A1128), Color(0xFFE9EDF6)),
    AmberSkin("forest", "松林晨雾", "墨松冷杉底 · 玉青薄雾", Color(0xFF0C1311), Color(0xFF121C19), Color(0xFF63BFA0), Color(0xFF06201A), Color(0xFFE7F0EC)),
    AmberSkin("kugou", "极夜翡翠", "玄黑机壳 · 翡翠流光", Color(0xFF0D0F10), Color(0xFF141718), Color(0xFF2FC9A0), Color(0xFF041A15), Color(0xFFEDF1F1)),
    AmberSkin("sakura", "夜樱玫瑰", "暖炭暗绯底 · 雾粉玫瑰", Color(0xFF161012), Color(0xFF201619), Color(0xFFEF8FA8), Color(0xFF2A0C15), Color(0xFFF7ECEE)),
    AmberSkin("graphite", "石墨银灰", "冷灰金属底 · 银白高光", Color(0xFF101214), Color(0xFF181B1F), Color(0xFFD3DBE4), Color(0xFF14181D), Color(0xFFEEF1F4)),
)

/** Currently active skin; changing it recomposes every composable that reads the palette below. */
var currentSkin: AmberSkin by mutableStateOf(AmberSkins[0])
    private set

fun applySkin(id: String?) {
    currentSkin = AmberSkins.firstOrNull { it.id == id } ?: AmberSkins[0]
}

private fun blend(base: Color, over: Color, fraction: Float): Color = Color(
    red = base.red + (over.red - base.red) * fraction,
    green = base.green + (over.green - base.green) * fraction,
    blue = base.blue + (over.blue - base.blue) * fraction,
    alpha = 1f,
)

// Palette accessors (state-backed getters so skin changes propagate through Compose).
val Ink: Color get() = currentSkin.bg
val Surface1: Color get() = currentSkin.panel
val Surface2: Color get() = blend(currentSkin.panel, currentSkin.text, 0.07f)
val Amber: Color get() = currentSkin.accent
val AmberBright: Color get() = blend(currentSkin.accent, Color.White, 0.22f)
val AmberSoft: Color get() = blend(currentSkin.bg, currentSkin.accent, 0.22f)
val OnAccent: Color get() = currentSkin.ink
val TextMain: Color get() = currentSkin.text
val TextDim: Color get() = blend(currentSkin.text, currentSkin.panel, 0.30f)
val Hairline: Color get() = blend(currentSkin.bg, currentSkin.text, 0.14f)
/** Row / card background while focused by D-pad or keyboard. */
val FocusBg: Color get() = blend(Surface2, currentSkin.accent, 0.10f)

private fun amberColorScheme() = darkColorScheme(
    primary = Amber,
    onPrimary = OnAccent,
    primaryContainer = AmberSoft,
    onPrimaryContainer = blend(Amber, TextMain, 0.55f),
    secondary = blend(Amber, TextMain, 0.35f),
    onSecondary = OnAccent,
    secondaryContainer = Surface2,
    onSecondaryContainer = TextMain,
    background = Ink,
    onBackground = TextMain,
    surface = Surface1,
    onSurface = TextMain,
    surfaceVariant = Surface2,
    onSurfaceVariant = TextDim,
    outline = blend(Hairline, TextMain, 0.28f),
    outlineVariant = Hairline,
    error = Color(0xFFFF6B6B),
    onError = Color(0xFF3B0000),
)

private val AmberTypography = Typography(
    headlineSmall = TextStyle(fontSize = 24.sp, fontWeight = FontWeight.Bold, letterSpacing = 0.2.sp),
    titleLarge = TextStyle(fontSize = 21.sp, fontWeight = FontWeight.SemiBold),
    titleMedium = TextStyle(fontSize = 18.sp, fontWeight = FontWeight.SemiBold),
    bodyLarge = TextStyle(fontSize = 17.sp, fontWeight = FontWeight.Normal),
    bodyMedium = TextStyle(fontSize = 15.sp, fontWeight = FontWeight.Normal),
    bodySmall = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Normal),
    labelLarge = TextStyle(fontSize = 15.sp, fontWeight = FontWeight.SemiBold),
    labelMedium = TextStyle(fontSize = 13.sp, fontWeight = FontWeight.Medium),
)

/** Larger type for the ~2–3 m viewing distance of TVs and projectors. */
private const val TV_FONT_SCALE = 1.25f

/** Android TV, Google TV, or any remote-only big screen (projectors, TV boxes). */
@Composable
fun isTvLikeUi(): Boolean {
    val context = LocalContext.current
    val configuration = LocalConfiguration.current
    return remember(context, configuration.uiMode) {
        val uiMode = configuration.uiMode and Configuration.UI_MODE_TYPE_MASK
        uiMode == Configuration.UI_MODE_TYPE_TELEVISION ||
            context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK) ||
            !context.packageManager.hasSystemFeature(PackageManager.FEATURE_TOUCHSCREEN)
    }
}

@Composable
fun AmberCarTheme(content: @Composable () -> Unit) {
    val tv = isTvLikeUi()
    val baseDensity = LocalDensity.current
    val density = remember(tv, baseDensity) {
        if (tv) Density(baseDensity.density, baseDensity.fontScale * TV_FONT_SCALE) else baseDensity
    }
    val focusReturn = remember { FocusReturn() }
    // Focus anchors may be rebuilt by the same state change that asks for focus back (page / tab
    // switches); retry briefly until the rebuilt control is attached, then give up.
    LaunchedEffect(focusReturn.pendingKey) {
        val key = focusReturn.pendingKey ?: return@LaunchedEffect
        repeat(8) {
            delay(50)
            if (focusReturn.pendingKey != key) return@LaunchedEffect
            if (focusReturn.applyPending()) return@LaunchedEffect
        }
        focusReturn.clearPending()
    }
    CompositionLocalProvider(
        LocalTvMode provides tv,
        LocalDensity provides density,
        LocalFocusReturn provides focusReturn,
    ) {
        MaterialTheme(
            colorScheme = amberColorScheme(),
            typography = AmberTypography,
            content = content,
        )
    }
}
