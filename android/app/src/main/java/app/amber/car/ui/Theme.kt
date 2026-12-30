package app.amber.car.ui

import android.content.pm.PackageManager
import android.content.res.Configuration
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.sp

val Amber = Color(0xFFFFB020)
val AmberSoft = Color(0xFF3D2A00)
val Ink = Color(0xFF0B0B0D)
val Surface1 = Color(0xFF121216)
val Surface2 = Color(0xFF1B1B21)
val TextMain = Color(0xFFF4F0E7)
val TextDim = Color(0xFFB4AEA1)
val Hairline = Color(0xFF2B2B32)

private val AmberColors = darkColorScheme(
    primary = Amber,
    onPrimary = Color(0xFF201600),
    primaryContainer = AmberSoft,
    onPrimaryContainer = Color(0xFFFFE0A3),
    secondary = Color(0xFFE6C688),
    onSecondary = Color(0xFF2A1F00),
    secondaryContainer = Color(0xFF2D2618),
    onSecondaryContainer = Color(0xFFF0DDB4),
    background = Ink,
    onBackground = TextMain,
    surface = Surface1,
    onSurface = TextMain,
    surfaceVariant = Surface2,
    onSurfaceVariant = TextDim,
    outline = Color(0xFF474751),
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
    CompositionLocalProvider(
        LocalTvMode provides tv,
        LocalDensity provides density,
    ) {
        MaterialTheme(
            colorScheme = AmberColors,
            typography = AmberTypography,
            content = content,
        )
    }
}
