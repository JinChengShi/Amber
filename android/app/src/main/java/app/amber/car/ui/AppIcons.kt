package app.amber.car.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/** Minimal hand-built transport icons (avoids pulling in the large material-icons-extended). */
object AppIcons {
    val Play: ImageVector by lazy {
        ImageVector.Builder("Play", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(8f, 5f)
                lineTo(19f, 12f)
                lineTo(8f, 19f)
                close()
            }
        }.build()
    }

    val Pause: ImageVector by lazy {
        ImageVector.Builder("Pause", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(6.5f, 5f)
                lineTo(10.2f, 5f)
                lineTo(10.2f, 19f)
                lineTo(6.5f, 19f)
                close()
                moveTo(13.8f, 5f)
                lineTo(17.5f, 5f)
                lineTo(17.5f, 19f)
                lineTo(13.8f, 19f)
                close()
            }
        }.build()
    }

    val SkipNext: ImageVector by lazy {
        ImageVector.Builder("SkipNext", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(5f, 5f)
                lineTo(15.5f, 12f)
                lineTo(5f, 19f)
                close()
                moveTo(16.8f, 5f)
                lineTo(19.4f, 5f)
                lineTo(19.4f, 19f)
                lineTo(16.8f, 19f)
                close()
            }
        }.build()
    }

    val SkipPrevious: ImageVector by lazy {
        ImageVector.Builder("SkipPrevious", 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = SolidColor(Color.Black)) {
                moveTo(19f, 5f)
                lineTo(8.5f, 12f)
                lineTo(19f, 19f)
                close()
                moveTo(7.2f, 5f)
                lineTo(4.6f, 5f)
                lineTo(4.6f, 19f)
                lineTo(7.2f, 19f)
                close()
            }
        }.build()
    }
}
