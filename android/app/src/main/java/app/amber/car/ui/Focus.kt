package app.amber.car.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.animateScrollBy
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
 * Lets a D-pad / remote scroll a `verticalScroll` column on TV and projectors.
 *
 * Plain text sections (feature lists, diagnostics) contain no focusable children, so pressing
 * DOWN would otherwise do nothing and the lower half of the page could never be reached. When a
 * focus move in the pressed direction succeeds we let it happen; only when focus is already at
 * the edge do we scroll the container by one step.
 */
@Composable
fun Modifier.tvDpadScroll(state: ScrollState, step: Dp = 140.dp): Modifier {
    val tv = LocalTvMode.current
    val focusManager = LocalFocusManager.current
    val scope = rememberCoroutineScope()
    val stepPx = with(LocalDensity.current) { step.toPx() }
    if (!tv) return this
    return this.onPreviewKeyEvent { event ->
        if (event.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
        val down = when (event.key) {
            Key.DirectionDown -> true
            Key.DirectionUp -> false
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
