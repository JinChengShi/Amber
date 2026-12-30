package app.amber.car.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.data.formatTime
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** D-pad step on TV / remote: 5 seconds per press (hold the key to repeat). */
const val SEEK_KEY_STEP_MS = 5_000L

/** After the last left / right press, wait this long before actually seeking (keeps holds smooth). */
private const val SEEK_COMMIT_DELAY_MS = 550L

/**
 * Seek bar shared by the bottom player bar and the now-playing page.
 *
 * Touch drag works through the Material slider. On TV / remotes the Material slider is focusable but
 * ignores D-pad keys, so when focused: LEFT / RIGHT step the position by [SEEK_KEY_STEP_MS] (previewing
 * the time labels immediately and seeking once the key is released), CENTER / ENTER commits at once.
 */
@Composable
fun SeekBar(
    positionMs: Long,
    durationMs: Long,
    currentPath: String?,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
    labelWidth: Dp = 52.dp,
    timeColor: Color = TextDim,
    inactiveTrack: Color = Hairline,
    sliderHeight: Dp = 32.dp,
) {
    val dur = durationMs.coerceAtLeast(0L)
    var dragMs by remember { mutableStateOf<Float?>(null) }
    var keyTargetMs by remember { mutableStateOf<Long?>(null) }
    val commitJob = remember { mutableStateOf<Job?>(null) }
    val scope = rememberCoroutineScope()
    val seek by rememberUpdatedState(onSeek)

    fun commitKeySeek() {
        val target = keyTargetMs ?: return
        keyTargetMs = null
        dragMs = null
        commitJob.value = null
        if (dur > 0) seek(target.coerceIn(0L, dur))
    }

    fun cancelPending() {
        commitJob.value?.cancel()
        commitJob.value = null
        keyTargetMs = null
        dragMs = null
    }

    // New track: drop any leftover preview from the previous song.
    LaunchedEffect(currentPath) { cancelPending() }
    DisposableEffect(Unit) { onDispose { commitJob.value?.cancel() } }

    val shownPos = (dragMs?.toLong() ?: positionMs).coerceIn(0L, dur)
    val sliderValue = if (dur > 0) {
        (dragMs ?: positionMs.toFloat()).coerceIn(0f, dur.toFloat())
    } else 0f

    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = modifier.fillMaxWidth(),
    ) {
        Text(
            formatTime(shownPos),
            fontSize = 12.sp,
            color = timeColor,
            modifier = Modifier.width(labelWidth),
        )
        Slider(
            value = sliderValue,
            onValueChange = { value ->
                if (dur > 0) {
                    keyTargetMs = null
                    commitJob.value?.cancel()
                    commitJob.value = null
                    dragMs = value
                }
            },
            onValueChangeFinished = {
                val target = dragMs
                dragMs = null
                keyTargetMs = null
                commitJob.value?.cancel()
                commitJob.value = null
                if (target != null && dur > 0) seek(target.toLong().coerceIn(0L, dur))
            },
            valueRange = 0f..maxOf(dur.toFloat(), 1f),
            enabled = dur > 0,
            modifier = Modifier
                .weight(1f)
                .height(sliderHeight)
                .onFocusChanged { state ->
                    // Leaving the bar (D-pad up / down / back) should not swallow the last seek.
                    if (!state.isFocused) {
                        commitJob.value?.cancel()
                        commitJob.value = null
                        commitKeySeek()
                    }
                }
                .onPreviewKeyEvent { event ->
                    if (dur <= 0L) return@onPreviewKeyEvent false
                    when (event.key) {
                        Key.DirectionLeft, Key.DirectionRight -> {
                            if (event.type == KeyEventType.KeyDown) {
                                val step = if (event.key == Key.DirectionRight) {
                                    SEEK_KEY_STEP_MS
                                } else {
                                    -SEEK_KEY_STEP_MS
                                }
                                val base = keyTargetMs ?: dragMs?.toLong() ?: positionMs
                                val next = (base + step).coerceIn(0L, dur)
                                keyTargetMs = next
                                dragMs = next.toFloat()
                                commitJob.value?.cancel()
                                commitJob.value = scope.launch {
                                    delay(SEEK_COMMIT_DELAY_MS)
                                    commitKeySeek()
                                }
                            }
                            true
                        }
                        Key.DirectionCenter, Key.Enter, Key.NumPadEnter -> {
                            if (keyTargetMs != null) {
                                commitJob.value?.cancel()
                                commitJob.value = null
                                commitKeySeek()
                                true
                            } else {
                                false
                            }
                        }
                        else -> false
                    }
                }
                .focusRing(RoundedCornerShape(12.dp)),
            colors = SliderDefaults.colors(
                thumbColor = Amber,
                activeTrackColor = Amber,
                inactiveTrackColor = inactiveTrack,
                disabledThumbColor = Amber.copy(alpha = 0.4f),
                disabledActiveTrackColor = Amber.copy(alpha = 0.3f),
                disabledInactiveTrackColor = inactiveTrack.copy(alpha = 0.6f),
            ),
        )
        Text(
            formatTime(dur),
            fontSize = 12.sp,
            color = timeColor,
            textAlign = TextAlign.End,
            modifier = Modifier.width(labelWidth),
        )
    }
}
