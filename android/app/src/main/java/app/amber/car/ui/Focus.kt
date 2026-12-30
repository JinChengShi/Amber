package app.amber.car.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch

/** True on Android TV / remote-only big screens (TVs, TV boxes, projectors). */
val LocalTvMode = compositionLocalOf { false }

/** Bright outline drawn while an element owns D-pad / keyboard focus. */
fun Modifier.focusRing(
    shape: Shape = RoundedCornerShape(12.dp),
    color: Color = Amber,
    width: Dp = 2.dp,
): Modifier = composed {
    var focused by remember { mutableStateOf(false) }
    this.onFocusChanged { focused = it.isFocused }
        .then(if (focused) Modifier.border(width, color, shape) else Modifier)
}

/**
 * Lets a D-pad / remote (or keyboard) scroll a `verticalScroll` column even when the focusable
 * controls are all at the top and the rest of the page is plain text (feature lists, diagnostics).
 *
 * Pressing DOWN moves focus when there is another focusable control in that direction; when focus
 * is already at the edge the container scrolls by one step instead. Deliberately NOT gated on
 * [LocalTvMode]: some TV / projector firmware does not report itself as a TV (or ships a fake
 * touchscreen feature), yet the remote still sends hardware arrow keys. On touch phones these key
 * events never arrive, so leaving it always on is harmless.
 */
@Composable
fun Modifier.tvDpadScroll(state: ScrollState, step: Dp = 160.dp): Modifier {
    val focusManager = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    val stepPx = with(LocalDensity.current) { step.toPx() }
    return this.onPreviewKeyEvent { event ->
        if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
        val down = when (event.key) {
            Key.DirectionDown, Key.PageDown -> true
            Key.DirectionUp, Key.PageUp -> false
            else -> return@onPreviewKeyEvent false
        }
        val direction = if (down) FocusDirection.Down else FocusDirection.Up
        val moved = runCatching { focusManager.moveFocus(direction) }.getOrDefault(false)
        if (moved) return@onPreviewKeyEvent true
        val canScroll = if (down) state.canScrollForward else state.canScrollBackward
        if (!canScroll) return@onPreviewKeyEvent false
        scope.launch { state.animateScrollBy(if (down) stepPx else -stepPx) }
        true
    }
}

/** Same D-pad fallback scroll for a `LazyColumn` (lyrics panel, lists without focusable rows). */
@Composable
fun Modifier.tvDpadLazyScroll(state: LazyListState, step: Dp = 180.dp): Modifier {
    val focusManager = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    val stepPx = with(LocalDensity.current) { step.toPx() }
    return this.onPreviewKeyEvent { event ->
        if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
        val down = when (event.key) {
            Key.DirectionDown, Key.PageDown -> true
            Key.DirectionUp, Key.PageUp -> false
            else -> return@onPreviewKeyEvent false
        }
        val direction = if (down) FocusDirection.Down else FocusDirection.Up
        val moved = runCatching { focusManager.moveFocus(direction) }.getOrDefault(false)
        if (moved) return@onPreviewKeyEvent true
        val canScroll = if (down) state.canScrollForward else state.canScrollBackward
        if (!canScroll) return@onPreviewKeyEvent false
        scope.launch { state.animateScrollBy(if (down) stepPx else -stepPx) }
        true
    }
}
