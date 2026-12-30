package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import app.amber.car.data.formatTime
import app.amber.car.playback.PlayerUiState
import app.amber.car.playback.PlayerViewModel

/** Persistent bottom transport bar: now playing info, shuffle/repeat, transport keys, seek bar. */
@Composable
fun PlayerBar(player: PlayerUiState, vm: PlayerViewModel) {
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    var dragMs by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(player.currentPath) { dragMs = null }

    Surface(color = Surface2) {
        Column(Modifier.fillMaxWidth().background(Surface2)) {
            HorizontalDivider(color = Hairline)
            Column(Modifier.padding(start = 24.dp, end = 24.dp, top = 8.dp, bottom = 4.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Box(
                        Modifier.size(52.dp).clip(RoundedCornerShape(14.dp)).background(AmberSoft),
                        contentAlignment = Alignment.Center,
                    ) {
                        Text("♪", color = Amber, fontSize = 26.sp, fontWeight = FontWeight.Bold)
                    }
                    Spacer(Modifier.width(14.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            if (hasTrack) player.title else "未在播放",
                            fontSize = 17.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = if (hasTrack) TextMain else TextDim,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Spacer(Modifier.height(2.dp))
                        Text(
                            if (hasTrack) player.artist.ifBlank { "未知艺人" } else "选择一个歌单，开始播放",
                            fontSize = 13.sp,
                            color = TextDim,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Spacer(Modifier.width(12.dp))
                    TogglePill(label = "随机", active = player.shuffle, onClick = vm::toggleShuffle)
                    Spacer(Modifier.width(8.dp))
                    val repeatLabel = when (player.repeatMode) {
                        Player.REPEAT_MODE_ONE -> "单曲循环"
                        Player.REPEAT_MODE_OFF -> "顺序播放"
                        else -> "列表循环"
                    }
                    val repeatActive = player.repeatMode != Player.REPEAT_MODE_OFF
                    TogglePill(label = repeatLabel, active = repeatActive, onClick = vm::cycleRepeatMode)
                    Spacer(Modifier.width(10.dp))
                    TransportButton(AppIcons.SkipPrevious, "上一首", 54.dp, hasTrack, vm::skipPrevious)
                    Spacer(Modifier.width(2.dp))
                    PlayPauseButton(player, vm::togglePlayPause)
                    Spacer(Modifier.width(2.dp))
                    TransportButton(AppIcons.SkipNext, "下一首", 54.dp, hasTrack, vm::skipNext)
                }

                Row(verticalAlignment = Alignment.CenterVertically) {
                    val dur = player.durationMs.coerceAtLeast(0L)
                    val shownPos = (dragMs?.toLong() ?: player.positionMs).coerceIn(0L, if (dur > 0) dur else 0L)
                    Text(
                        formatTime(shownPos),
                        fontSize = 12.sp,
                        color = TextDim,
                        modifier = Modifier.width(52.dp),
                    )
                    val sliderValue = if (dur > 0) {
                        (dragMs ?: player.positionMs.toFloat()).coerceIn(0f, dur.toFloat())
                    } else 0f
                    Slider(
                        value = sliderValue,
                        onValueChange = { if (dur > 0) dragMs = it },
                        onValueChangeFinished = {
                            val target = dragMs
                            dragMs = null
                            if (target != null && dur > 0) vm.seekTo(target.toLong())
                        },
                        valueRange = 0f..maxOf(dur.toFloat(), 1f),
                        enabled = dur > 0,
                        modifier = Modifier.weight(1f).height(32.dp).focusRing(RoundedCornerShape(12.dp)),
                        colors = SliderDefaults.colors(
                            thumbColor = Amber,
                            activeTrackColor = Amber,
                            inactiveTrackColor = Color(0xFF3A3A44),
                            disabledThumbColor = Amber.copy(alpha = 0.4f),
                            disabledActiveTrackColor = Amber.copy(alpha = 0.3f),
                            disabledInactiveTrackColor = Color(0xFF33333C),
                        ),
                    )
                    Text(
                        formatTime(dur),
                        fontSize = 12.sp,
                        color = TextDim,
                        textAlign = TextAlign.End,
                        modifier = Modifier.width(52.dp),
                    )
                }
            }
        }
    }
}

@Composable
private fun PlayPauseButton(player: PlayerUiState, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = Amber,
        border = if (focused) BorderStroke(3.dp, TextMain) else null,
        modifier = Modifier.size(64.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (player.buffering && player.playWhenReady) {
                CircularProgressIndicator(
                    modifier = Modifier.size(26.dp),
                    color = Color(0xFF201600),
                    strokeWidth = 3.dp,
                )
            } else {
                Icon(
                    imageVector = if (player.isPlaying) AppIcons.Pause else AppIcons.Play,
                    contentDescription = if (player.isPlaying) "暂停" else "播放",
                    modifier = Modifier.size(32.dp),
                    tint = Color(0xFF1A1200),
                )
            }
        }
    }
}

@Composable
private fun TogglePill(label: String, active: Boolean, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(12.dp),
        color = when {
            focused -> Surface2
            active -> AmberSoft
            else -> Color.Transparent
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> if (active) TextMain else Amber
                active -> Amber.copy(alpha = 0.7f)
                else -> Hairline
            },
        ),
        modifier = Modifier.height(44.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 13.sp,
                fontWeight = FontWeight.Medium,
                color = if (active) Amber else TextDim,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun TransportButton(
    icon: ImageVector,
    description: String,
    size: Dp,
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
            modifier = Modifier.size(30.dp),
            tint = if (enabled) TextMain else TextDim.copy(alpha = 0.35f),
        )
    }
}
