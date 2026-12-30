package app.amber.car.ui

import androidx.compose.foundation.border
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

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
