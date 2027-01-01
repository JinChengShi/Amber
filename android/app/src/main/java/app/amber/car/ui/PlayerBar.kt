package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import app.amber.car.data.CoverArt
import app.amber.car.lyrics.LyricsRepository
import app.amber.car.lyrics.LyricsState
import app.amber.car.playback.PlayerUiState
import app.amber.car.playback.PlayerViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * Persistent bottom transport bar: now playing info, shuffle/repeat, transport keys, seek bar.
 * Clicking the cover / title area opens the expanded now-playing page with cover art and lyrics.
 */
@Composable
fun PlayerBar(player: PlayerUiState, vm: PlayerViewModel, onExpand: () -> Unit = {}) {
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    val context = LocalContext.current
    val tv = LocalTvMode.current
    val cover by produceState<ImageBitmap?>(
        initialValue = player.currentPath?.let { CoverArt.memoryCached(it)?.asImageBitmap() },
        player.currentPath,
    ) {
        val path = player.currentPath
        value = if (path.isNullOrBlank()) {
            null
        } else {
            CoverArt.load(context, path, listOf(path))?.asImageBitmap()
        }
    }
    // Show the lyric line being sung right now in the bottom bar (same cache key as the
    // now-playing page so an already-fetched lyric is reused without a second request).
    val trackKey = listOf(
        player.currentPath.orEmpty(), player.title, player.artist, player.album, player.durationMs.toString(),
    ).joinToString("|")
    val lyricsRevision by LyricsRepository.revision.collectAsState()
    val lyrics by produceState<LyricsState>(initialValue = LyricsState.Idle, trackKey, hasTrack, lyricsRevision) {
        if (!hasTrack) {
            value = LyricsState.Idle
            return@produceState
        }
        val cached = LyricsRepository.cached(trackKey)
        value = cached ?: withContext(Dispatchers.IO) {
            LyricsRepository.fetch(
                cacheKey = trackKey,
                title = player.title,
                artist = player.artist,
                album = player.album,
                durationMs = player.durationMs,
                path = player.currentPath,
            )
        }
    }
    val lyricDoc = (lyrics as? LyricsState.Ready)?.document
    val activeLyric = if (hasTrack && lyricDoc?.synced == true) {
        lyricDoc.lines.indexOfLast { it.timeMs in 0..player.positionMs }
            .takeIf { it >= 0 }
            ?.let { lyricDoc.lines.getOrNull(it)?.text?.takeIf(String::isNotBlank) }
    } else {
        null
    }

    Surface(color = Surface2) {
        BoxWithConstraints(Modifier.fillMaxWidth().background(Surface2)) {
            // Portrait phones: keep the mini bar compact and low (Kugou-style) so the song title,
            // artist and the live lyric line keep most of the width and aren't crowded by the
            // transport keys.
            val compact = maxWidth < 600.dp
            val hPad = if (compact) 14.dp else 24.dp
            val coverSize = if (compact) 42.dp else 52.dp
            val coverRadius = if (compact) 12.dp else 14.dp
            val infoHeight = if (compact) 54.dp else 68.dp
            val modeSize = if (compact) 32.dp else 46.dp
            val skipSize = if (compact) 34.dp else 54.dp
            val skipIcon = if (compact) 20.dp else 30.dp
            val playSize = if (compact) 40.dp else 64.dp
            val playIcon = if (compact) 20.dp else 32.dp
            Column(Modifier.fillMaxWidth().background(Surface2)) {
                HorizontalDivider(color = Hairline)
                Column(Modifier.padding(start = hPad, end = hPad, top = if (compact) 5.dp else 8.dp, bottom = 2.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Surface(
                            onClick = onExpand,
                            shape = RoundedCornerShape(14.dp),
                            color = Color.Transparent,
                            modifier = Modifier.weight(1f).height(infoHeight)
                                .focusReturn("player-bar")
                                .focusRing(RoundedCornerShape(14.dp)),
                        ) {
                            Row(
                                Modifier.fillMaxWidth().padding(end = if (compact) 4.dp else 8.dp),
                                verticalAlignment = Alignment.CenterVertically,
                            ) {
                                Box(
                                    Modifier.size(coverSize).clip(RoundedCornerShape(coverRadius)).background(AmberSoft),
                                    contentAlignment = Alignment.Center,
                                ) {
                                    if (cover != null) {
                                        Image(
                                            bitmap = cover!!,
                                            contentDescription = "专辑封面",
                                            contentScale = ContentScale.Crop,
                                            modifier = Modifier.fillMaxSize().clip(RoundedCornerShape(coverRadius)),
                                        )
                                    } else {
                                        Text("♪", color = Amber, fontSize = if (compact) 22.sp else 26.sp, fontWeight = FontWeight.Bold)
                                    }
                                }
                                Spacer(Modifier.width(if (compact) 10.dp else 14.dp))
                                Column(Modifier.weight(1f)) {
                                    Text(
                                        if (hasTrack) player.title else "未在播放",
                                        fontSize = if (compact) 15.sp else 17.sp,
                                        fontWeight = FontWeight.SemiBold,
                                        color = if (hasTrack) TextMain else TextDim,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                    Spacer(Modifier.height(2.dp))
                                    Text(
                                        if (hasTrack) {
                                            val artist = player.artist.ifBlank { "未知艺人" }
                                            when {
                                                activeLyric != null -> "$artist · $activeLyric"
                                                tv -> "$artist · 确定键展开歌词"
                                                else -> "$artist · 点击展开封面与歌词"
                                            }
                                        } else {
                                            "选择一个歌单，开始播放"
                                        },
                                        fontSize = if (compact) 12.sp else 13.sp,
                                        color = TextDim,
                                        maxLines = 1,
                                        overflow = TextOverflow.Ellipsis,
                                    )
                                }
                            }
                        }
                        Spacer(Modifier.width(if (compact) 6.dp else 12.dp))
                        PlayModeButton(player = player, size = modeSize, onClick = vm::cyclePlayMode, glass = false)
                        Spacer(Modifier.width(if (compact) 2.dp else 10.dp))
                        TransportButton(AppIcons.SkipPrevious, "上一首", skipSize, skipIcon, hasTrack, vm::skipPrevious)
                        Spacer(Modifier.width(if (compact) 0.dp else 2.dp))
                        PlayPauseButton(player, onClick = vm::togglePlayPause, size = playSize, iconSize = playIcon)
                        Spacer(Modifier.width(if (compact) 0.dp else 2.dp))
                        TransportButton(AppIcons.SkipNext, "下一首", skipSize, skipIcon, hasTrack, vm::skipNext)
                    }

                    SeekBar(
                        positionMs = player.positionMs,
                        durationMs = player.durationMs,
                        currentPath = player.currentPath,
                        onSeek = vm::seekTo,
                        labelWidth = if (compact) 40.dp else 52.dp,
                        timeColor = TextDim,
                        inactiveTrack = Hairline,
                        sliderHeight = if (compact) 24.dp else 32.dp,
                    )
                }
            }
        }
    }
}

@Composable
private fun PlayPauseButton(player: PlayerUiState, onClick: () -> Unit, size: Dp = 64.dp, iconSize: Dp = 32.dp) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = Amber,
        border = if (focused) BorderStroke(if (size < 50.dp) 2.dp else 3.dp, TextMain) else null,
        modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (player.buffering && player.playWhenReady) {
                CircularProgressIndicator(
                    modifier = Modifier.size(iconSize * 0.8f),
                    color = OnAccent,
                    strokeWidth = 3.dp,
                )
            } else {
                Icon(
                    imageVector = if (player.isPlaying) AppIcons.Pause else AppIcons.Play,
                    contentDescription = if (player.isPlaying) "暂停" else "播放",
                    modifier = Modifier.size(iconSize),
                    tint = OnAccent,
                )
            }
        }
    }
}

@Composable
private fun TransportButton(
    icon: ImageVector,
    description: String,
    size: Dp,
    iconSize: Dp,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    IconButton(
        onClick = onClick,
        enabled = enabled,
        modifier = Modifier.size(size).focusRing(CircleShape),
    ) {
        Icon(
            imageVector = icon,
            contentDescription = description,
            modifier = Modifier.size(iconSize),
            tint = if (enabled) TextMain else TextDim.copy(alpha = 0.35f),
        )
    }
}
