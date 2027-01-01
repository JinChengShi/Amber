package app.amber.car.ui

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.PathBuilder
import androidx.compose.ui.graphics.vector.path
import androidx.compose.ui.unit.dp

/**
 * Hand-built icons (avoids pulling in the large material-icons-extended).
 * Transport glyphs are solid; the rest are drawn on a 24dp grid either as 2dp strokes or,
 * for the denser glyphs, as filled paths. All of them are tinted by the caller.
 */
object AppIcons {
    private fun strokeIcon(name: String, width: Float = 2f, block: PathBuilder.() -> Unit): ImageVector =
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
            path(
                stroke = SolidColor(Color.Black),
                strokeLineWidth = width,
                strokeLineCap = StrokeCap.Round,
                strokeLineJoin = StrokeJoin.Round,
                pathBuilder = block,
            )
        }.build()

    private fun fillIcon(name: String, block: PathBuilder.() -> Unit): ImageVector =
        ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
            path(fill = SolidColor(Color.Black), pathBuilder = block)
        }.build()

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

    // ---------------------------------------------------------------- play modes

    /** 顺序播放: list bars followed by a straight arrow. */
    val OrderPlay: ImageVector by lazy {
        strokeIcon("OrderPlay") {
            moveTo(3f, 7f); horizontalLineTo(8f)
            moveTo(3f, 12f); horizontalLineTo(8f)
            moveTo(3f, 17f); horizontalLineTo(8f)
            moveTo(11f, 12f); horizontalLineTo(21f)
            moveTo(17f, 8f); lineTo(21f, 12f); lineTo(17f, 16f)
        }
    }

    /** 列表循环: loop with two arrow heads. */
    val Repeat: ImageVector by lazy {
        strokeIcon("Repeat") {
            moveTo(17f, 2f); lineTo(21f, 6f); lineTo(17f, 10f)
            moveTo(3f, 11f); verticalLineTo(9f)
            curveToRelative(0f, -1.66f, 1.34f, -3f, 3f, -3f)
            horizontalLineTo(21f)
            moveTo(7f, 22f); lineTo(3f, 18f); lineTo(7f, 14f)
            moveTo(21f, 13f); verticalLineTo(15f)
            curveToRelative(0f, 1.66f, -1.34f, 3f, -3f, 3f)
            horizontalLineTo(3f)
        }
    }

    /** 单曲循环: loop with a "1" in the middle. */
    val RepeatOne: ImageVector by lazy {
        strokeIcon("RepeatOne") {
            moveTo(17f, 2f); lineTo(21f, 6f); lineTo(17f, 10f)
            moveTo(3f, 11f); verticalLineTo(9f)
            curveToRelative(0f, -1.66f, 1.34f, -3f, 3f, -3f)
            horizontalLineTo(21f)
            moveTo(7f, 22f); lineTo(3f, 18f); lineTo(7f, 14f)
            moveTo(21f, 13f); verticalLineTo(15f)
            curveToRelative(0f, 1.66f, -1.34f, 3f, -3f, 3f)
            horizontalLineTo(3f)
            moveTo(13.4f, 10.4f); lineTo(11.8f, 11.6f)
            moveTo(13.4f, 10.4f); verticalLineTo(15.2f)
        }
    }

    /** 随机播放: two crossing arrows. */
    val Shuffle: ImageVector by lazy {
        strokeIcon("Shuffle") {
            moveTo(3f, 7f); horizontalLineTo(6.8f)
            curveToRelative(1.8f, 0f, 3f, 0.9f, 4f, 2.5f)
            lineToRelative(2.4f, 4f)
            curveToRelative(1f, 1.6f, 2.2f, 2.5f, 4f, 2.5f)
            horizontalLineTo(21f)
            moveTo(3f, 17f); horizontalLineTo(6.8f)
            curveToRelative(1.8f, 0f, 3f, -0.9f, 4f, -2.5f)
            lineToRelative(2.4f, -4f)
            curveToRelative(1f, -1.6f, 2.2f, -2.5f, 4f, -2.5f)
            horizontalLineTo(21f)
            moveTo(18.2f, 4.4f); lineTo(21f, 7f); lineTo(18.2f, 9.6f)
            moveTo(18.2f, 14.4f); lineTo(21f, 17f); lineTo(18.2f, 19.6f)
        }
    }

    // ---------------------------------------------------------------- library / actions

    /** 添加到歌单: list lines with a plus sign. */
    val PlaylistAdd: ImageVector by lazy {
        strokeIcon("PlaylistAdd") {
            moveTo(3f, 6f); horizontalLineTo(15f)
            moveTo(3f, 12f); horizontalLineTo(11f)
            moveTo(3f, 18f); horizontalLineTo(8f)
            moveTo(18.5f, 11.5f); verticalLineTo(17.5f)
            moveTo(15.5f, 14.5f); horizontalLineTo(21.5f)
        }
    }

    val MusicNote: ImageVector by lazy {
        fillIcon("MusicNote") {
            moveTo(12f, 3f)
            verticalLineToRelative(10.55f)
            curveToRelative(-0.59f, -0.34f, -1.27f, -0.55f, -2f, -0.55f)
            curveToRelative(-2.21f, 0f, -4f, 1.79f, -4f, 4f)
            reflectiveCurveToRelative(1.79f, 4f, 4f, 4f)
            reflectiveCurveToRelative(4f, -1.79f, 4f, -4f)
            verticalLineTo(7f)
            horizontalLineToRelative(4f)
            verticalLineTo(3f)
            horizontalLineToRelative(-6f)
            close()
        }
    }

    /** 歌单: three lines with a play triangle. */
    val Playlist: ImageVector by lazy {
        fillIcon("Playlist") {
            moveTo(3f, 5f); horizontalLineTo(16f); verticalLineTo(7.4f); horizontalLineTo(3f); close()
            moveTo(3f, 10.8f); horizontalLineTo(16f); verticalLineTo(13.2f); horizontalLineTo(3f); close()
            moveTo(3f, 16.6f); horizontalLineTo(11f); verticalLineTo(19f); horizontalLineTo(3f); close()
            moveTo(15.5f, 12.4f); lineTo(21f, 15.6f); lineTo(15.5f, 18.8f); close()
        }
    }

    val Folder: ImageVector by lazy {
        fillIcon("Folder") {
            moveTo(3f, 6f)
            horizontalLineTo(8.2f)
            lineTo(9.8f, 8f)
            horizontalLineTo(21f)
            verticalLineTo(19f)
            horizontalLineTo(3f)
            close()
        }
    }

    val Plus: ImageVector by lazy {
        strokeIcon("Plus") {
            moveTo(12f, 5f); verticalLineTo(19f)
            moveTo(5f, 12f); horizontalLineTo(19f)
        }
    }

    val Check: ImageVector by lazy {
        strokeIcon("Check", width = 2.6f) {
            moveTo(4.5f, 12.5f); lineTo(9.5f, 17.5f); lineTo(19.5f, 6.5f)
        }
    }

    /** 重新扫描 / 刷新. */
    val Refresh: ImageVector by lazy {
        fillIcon("Refresh") {
            moveTo(17.65f, 6.35f)
            curveTo(16.2f, 4.9f, 14.21f, 4f, 12f, 4f)
            curveToRelative(-4.42f, 0f, -7.99f, 3.58f, -7.99f, 8f)
            reflectiveCurveToRelative(3.57f, 8f, 7.99f, 8f)
            curveToRelative(3.73f, 0f, 6.84f, -2.55f, 7.73f, -6f)
            horizontalLineToRelative(-2.08f)
            curveToRelative(-0.82f, 2.33f, -3.04f, 4f, -5.65f, 4f)
            curveToRelative(-3.31f, 0f, -6f, -2.69f, -6f, -6f)
            reflectiveCurveToRelative(2.69f, -6f, 6f, -6f)
            curveToRelative(1.66f, 0f, 3.14f, 0.69f, 4.22f, 1.78f)
            lineTo(13f, 11f)
            horizontalLineTo(20f)
            verticalLineTo(4f)
            lineToRelative(-2.35f, 2.35f)
            close()
        }
    }

    /** 导入歌单: download arrow into a tray. */
    val Import: ImageVector by lazy {
        fillIcon("Import") {
            moveTo(19f, 9f); horizontalLineTo(15f); verticalLineTo(3f); horizontalLineTo(9f)
            verticalLineTo(9f); horizontalLineTo(5f); lineTo(12f, 16f); lineTo(19f, 9f); close()
            moveTo(5f, 18f); verticalLineTo(20f); horizontalLineTo(19f); verticalLineTo(18f)
            horizontalLineTo(5f); close()
        }
    }

    /** 音效 · 皮肤: mixer sliders. */
    val Tune: ImageVector by lazy {
        fillIcon("Tune") {
            moveTo(3f, 17f); verticalLineTo(19f); horizontalLineTo(9f); verticalLineTo(17f); close()
            moveTo(3f, 5f); verticalLineTo(7f); horizontalLineTo(13f); verticalLineTo(5f); close()
            moveTo(13f, 21f); verticalLineTo(19f); horizontalLineTo(21f); verticalLineTo(17f)
            horizontalLineTo(13f); verticalLineTo(15f); horizontalLineTo(11f); verticalLineTo(21f)
            close()
            moveTo(7f, 9f); verticalLineTo(11f); horizontalLineTo(3f); verticalLineTo(13f)
            horizontalLineTo(7f); verticalLineTo(15f); horizontalLineTo(9f); verticalLineTo(9f)
            close()
            moveTo(21f, 13f); verticalLineTo(11f); horizontalLineTo(11f); verticalLineTo(13f)
            horizontalLineTo(21f); close()
            moveTo(15f, 9f); horizontalLineTo(17f); verticalLineTo(7f); horizontalLineTo(21f)
            verticalLineTo(5f); horizontalLineTo(17f); verticalLineTo(3f); horizontalLineTo(15f)
            verticalLineTo(9f); close()
        }
    }

    /** 存储与扫描: drive bay shape. */
    val Storage: ImageVector by lazy {
        fillIcon("Storage") {
            moveTo(2f, 20f); horizontalLineTo(22f); verticalLineTo(16f); horizontalLineTo(2f); close()
            moveTo(4f, 17f); horizontalLineTo(6f); verticalLineTo(19f); horizontalLineTo(4f); close()
            moveTo(2f, 4f); verticalLineTo(8f); horizontalLineTo(22f); verticalLineTo(4f); close()
            moveTo(6f, 7f); horizontalLineTo(4f); verticalLineTo(5f); horizontalLineTo(6f); close()
            moveTo(2f, 14f); horizontalLineTo(22f); verticalLineTo(10f); horizontalLineTo(2f); close()
            moveTo(4f, 11f); horizontalLineTo(6f); verticalLineTo(13f); horizontalLineTo(4f); close()
        }
    }

    /** 授权激活: key. */
    val Key: ImageVector by lazy {
        fillIcon("Key") {
            moveTo(12.65f, 10f)
            curveTo(11.83f, 7.67f, 9.61f, 6f, 7f, 6f)
            curveToRelative(-3.31f, 0f, -6f, 2.69f, -6f, 6f)
            reflectiveCurveToRelative(2.69f, 6f, 6f, 6f)
            curveToRelative(2.61f, 0f, 4.83f, -1.67f, 5.65f, -4f)
            horizontalLineTo(17f)
            verticalLineTo(14f)
            horizontalLineTo(21f)
            verticalLineTo(10f)
            horizontalLineTo(23f)
            verticalLineTo(6f)
            horizontalLineTo(12.65f)
            close()
            moveTo(7f, 14f)
            curveToRelative(-1.1f, 0f, -2f, -0.9f, -2f, -2f)
            reflectiveCurveToRelative(0.9f, -2f, 2f, -2f)
            reflectiveCurveToRelative(2f, 0.9f, 2f, 2f)
            reflectiveCurveToRelative(-0.9f, 2f, -2f, 2f)
            close()
        }
    }

    /** Collapse / close the player: a downward chevron (like Kugou's "v" button). */
    val ChevronDown: ImageVector by lazy {
        strokeIcon("ChevronDown", width = 2.4f) {
            moveTo(5.5f, 9f)
            lineTo(12f, 15.5f)
            lineTo(18.5f, 9f)
        }
    }

    // ---------------------------------------------------------------- home / social

    /** 喜欢（未收藏）: heart outline. */
    val Heart: ImageVector by lazy {
        strokeIcon("Heart", width = 1.9f) {
            moveTo(12f, 20.35f)
            lineTo(10.55f, 19.03f)
            curveTo(5.4f, 14.36f, 2f, 11.28f, 2f, 7.5f)
            curveTo(2f, 4.42f, 4.42f, 2f, 7.5f, 2f)
            curveTo(9.24f, 2f, 10.91f, 2.81f, 12f, 4.09f)
            curveTo(13.09f, 2.81f, 14.76f, 2f, 16.5f, 2f)
            curveTo(19.58f, 2f, 22f, 4.42f, 22f, 7.5f)
            curveTo(22f, 11.28f, 18.6f, 14.36f, 13.45f, 19.04f)
            close()
        }
    }

    /** 已喜欢: solid heart. */
    val HeartFilled: ImageVector by lazy {
        fillIcon("HeartFilled") {
            moveTo(12f, 21.35f)
            lineTo(10.55f, 20.03f)
            curveTo(5.4f, 15.36f, 2f, 12.28f, 2f, 8.5f)
            curveTo(2f, 5.42f, 4.42f, 3f, 7.5f, 3f)
            curveTo(9.24f, 3f, 10.91f, 3.81f, 12f, 5.09f)
            curveTo(13.09f, 3.81f, 14.76f, 3f, 16.5f, 3f)
            curveTo(19.58f, 3f, 22f, 5.42f, 22f, 8.5f)
            curveTo(22f, 12.28f, 18.6f, 15.36f, 13.45f, 20.04f)
            close()
        }
    }

    /** 最近播放: clock face. */
    val Clock: ImageVector by lazy {
        strokeIcon("Clock", width = 1.9f) {
            moveTo(12f, 3f)
            arcTo(9f, 9f, 0f, false, true, 12f, 21f)
            arcTo(9f, 9f, 0f, false, true, 12f, 3f)
            moveTo(12f, 7f)
            verticalLineTo(12f)
            lineTo(15.2f, 13.9f)
        }
    }

    /** 设置: cog wheel (outer ring, eight teeth, centre hole). */
    val Settings: ImageVector by lazy {
        strokeIcon("Settings", width = 1.8f) {
            moveTo(12f, 5.8f)
            arcTo(6.2f, 6.2f, 0f, false, true, 12f, 18.2f)
            arcTo(6.2f, 6.2f, 0f, false, true, 12f, 5.8f)
            moveTo(12f, 2.2f); verticalLineTo(4.6f)
            moveTo(12f, 19.4f); verticalLineTo(21.8f)
            moveTo(2.2f, 12f); horizontalLineTo(4.6f)
            moveTo(19.4f, 12f); horizontalLineTo(21.8f)
            moveTo(5.1f, 5.1f); lineTo(6.8f, 6.8f)
            moveTo(17.2f, 17.2f); lineTo(18.9f, 18.9f)
            moveTo(18.9f, 5.1f); lineTo(17.2f, 6.8f)
            moveTo(6.8f, 17.2f); lineTo(5.1f, 18.9f)
            moveTo(12f, 9.6f)
            arcTo(2.4f, 2.4f, 0f, false, true, 12f, 14.4f)
            arcTo(2.4f, 2.4f, 0f, false, true, 12f, 9.6f)
        }
    }

    /** 导出歌单: arrow rising out of a tray. */
    val Export: ImageVector by lazy {
        strokeIcon("Export", width = 2f) {
            moveTo(12f, 15f); verticalLineTo(3.5f)
            moveTo(7.5f, 8f); lineTo(12f, 3.5f); lineTo(16.5f, 8f)
            moveTo(4.5f, 15.5f); verticalLineTo(20f); horizontalLineTo(19.5f); verticalLineTo(15.5f)
        }
    }

    /** 皮肤: artist palette with paint dots. */
    val Palette: ImageVector by lazy {
        strokeIcon("Palette", width = 1.8f) {
            moveTo(12f, 3f)
            curveTo(7f, 3f, 3f, 7f, 3f, 12f)
            curveToRelative(0f, 5f, 4f, 9f, 9f, 9f)
            curveToRelative(1.3f, 0f, 2.2f, -0.9f, 2.2f, -2f)
            curveToRelative(0f, -0.5f, -0.2f, -0.9f, -0.5f, -1.3f)
            curveToRelative(-0.3f, -0.4f, -0.5f, -0.8f, -0.5f, -1.2f)
            curveToRelative(0f, -1.1f, 0.9f, -2f, 2f, -2f)
            horizontalLineTo(18f)
            curveToRelative(1.7f, 0f, 3f, -1.3f, 3f, -3f)
            curveTo(21f, 6.4f, 17f, 3f, 12f, 3f)
            close()
            moveTo(7.2f, 11.2f)
            arcTo(0.9f, 0.9f, 0f, false, true, 9f, 11.2f)
            arcTo(0.9f, 0.9f, 0f, false, true, 7.2f, 11.2f)
            moveTo(10f, 7.4f)
            arcTo(0.9f, 0.9f, 0f, false, true, 11.8f, 7.4f)
            arcTo(0.9f, 0.9f, 0f, false, true, 10f, 7.4f)
            moveTo(14.4f, 7.6f)
            arcTo(0.9f, 0.9f, 0f, false, true, 16.2f, 7.6f)
            arcTo(0.9f, 0.9f, 0f, false, true, 14.4f, 7.6f)
        }
    }

    /** 关于: circled "i". */
    val Info: ImageVector by lazy {
        strokeIcon("Info", width = 1.9f) {
            moveTo(12f, 3f)
            arcTo(9f, 9f, 0f, false, true, 12f, 21f)
            arcTo(9f, 9f, 0f, false, true, 12f, 3f)
            moveTo(12f, 11f); verticalLineTo(16.4f)
            moveTo(12f, 7.6f); verticalLineTo(7.9f)
        }
    }

    /** 全屏歌词: four outward corner brackets. */
    val Fullscreen: ImageVector by lazy {
        strokeIcon("Fullscreen", width = 2f) {
            moveTo(4f, 9f); verticalLineTo(4f); horizontalLineTo(9f)
            moveTo(15f, 4f); horizontalLineTo(20f); verticalLineTo(9f)
            moveTo(20f, 15f); verticalLineTo(20f); horizontalLineTo(15f)
            moveTo(9f, 20f); horizontalLineTo(4f); verticalLineTo(15f)
        }
    }

    /** 自动全屏: full-screen corner brackets wrapping a small clock (enters full screen after idle). */
    val AutoFullscreen: ImageVector by lazy {
        strokeIcon("AutoFullscreen", width = 2f) {
            moveTo(4f, 9f); verticalLineTo(4f); horizontalLineTo(9f)
            moveTo(15f, 4f); horizontalLineTo(20f); verticalLineTo(9f)
            moveTo(20f, 15f); verticalLineTo(20f); horizontalLineTo(15f)
            moveTo(9f, 20f); horizontalLineTo(4f); verticalLineTo(15f)
            moveTo(12f, 8.6f)
            arcTo(3.4f, 3.4f, 0f, false, true, 12f, 15.4f)
            arcTo(3.4f, 3.4f, 0f, false, true, 12f, 8.6f)
            moveTo(12f, 10.4f); verticalLineTo(12f); horizontalLineTo(13.2f)
        }
    }

    /** 息屏播放: a display with a diagonal slash (screen off while playback continues). */
    val ScreenOff: ImageVector by lazy {
        strokeIcon("ScreenOff", width = 2f) {
            moveTo(4f, 5f); horizontalLineTo(20f); verticalLineTo(16f); horizontalLineTo(4f); close()
            moveTo(12f, 16f); verticalLineTo(19.5f)
            moveTo(8.5f, 19.5f); horizontalLineTo(15.5f)
            moveTo(4.5f, 20f); lineTo(19.5f, 4f)
        }
    }

    /** 搜索: magnifier. */
    val Search: ImageVector by lazy {
        strokeIcon("Search", width = 2f) {
            moveTo(11f, 4f)
            arcTo(7f, 7f, 0f, false, true, 11f, 18f)
            arcTo(7f, 7f, 0f, false, true, 11f, 4f)
            moveTo(16.2f, 16.2f); lineTo(20f, 20f)
        }
    }

    /** 艺人: head-and-shoulders silhouette used as the photo fallback. */
    val Artist: ImageVector by lazy {
        strokeIcon("Artist", width = 1.9f) {
            moveTo(12f, 4f)
            arcTo(3.6f, 3.6f, 0f, false, true, 12f, 11.2f)
            arcTo(3.6f, 3.6f, 0f, false, true, 12f, 4f)
            moveTo(5f, 20f)
            curveTo(5f, 16.4f, 8.1f, 14f, 12f, 14f)
            curveTo(15.9f, 14f, 19f, 16.4f, 19f, 20f)
        }
    }

    /** 专辑: vinyl record with a centre hole. */
    val Album: ImageVector by lazy {
        strokeIcon("Album", width = 1.9f) {
            moveTo(12f, 3f)
            arcTo(9f, 9f, 0f, false, true, 12f, 21f)
            arcTo(9f, 9f, 0f, false, true, 12f, 3f)
            moveTo(12f, 9.4f)
            arcTo(2.6f, 2.6f, 0f, false, true, 12f, 14.6f)
            arcTo(2.6f, 2.6f, 0f, false, true, 12f, 9.4f)
        }
    }
}
