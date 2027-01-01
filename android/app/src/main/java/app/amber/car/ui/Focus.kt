package app.amber.car.ui

import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.currentCompositeKeyHash
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.composed
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusManager
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.input.InputMode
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
 * Remembers the control that last owned keyboard / D-pad focus so an overlay or a page switch
 * can hand focus back to it on close instead of letting focus jump to some unrelated button or
 * vanish.
 *
 * Anchors are identified by a stable key (an explicit one, or the control's position in the
 * composition) rather than by the [FocusRequester] alone, because a full-page switch destroys the
 * old controls and rebuilds them with fresh requesters: the saved key finds the rebuilt control.
 *
 * Touch taps never focus a control, so nothing is saved for them: [restore] then clears focus
 * instead, which keeps stray focus boxes from flashing on screen for touch users.
 */
@Stable
class FocusReturn {
    private var current: FocusRequester? = null
    private var currentKey: Any? = null
    private val anchors = HashMap<Any, FocusRequester>()
    private val saved = ArrayDeque<Pair<FocusRequester?, Any?>>()

    /** Anchor that should get focus back as soon as it is re-attached (set across a rebuild). */
    var pendingKey: Any? by mutableStateOf(null)
        private set

    internal fun onFocused(key: Any, requester: FocusRequester) {
        current = requester
        currentKey = key
    }

    internal fun register(key: Any, requester: FocusRequester) {
        anchors[key] = requester
    }

    internal fun unregister(key: Any, requester: FocusRequester) {
        if (anchors[key] === requester) anchors.remove(key)
    }

    /** Remembers the control that is opening an overlay or leaving the page. */
    fun save(inputMode: InputMode) {
        saved.addLast(
            if (inputMode == InputMode.Keyboard && current != null) current to currentKey
            else null to null,
        )
    }

    /** Remembers an explicit control as the return target (e.g. the opener is about to vanish). */
    fun save(requester: FocusRequester?) {
        saved.addLast(requester to null)
    }

    /** Hands focus back to the saved control, or clears focus when the user is in touch mode. */
    fun restore(inputMode: InputMode, focusManager: FocusManager) {
        val entry = if (saved.isEmpty()) null else saved.removeLast()
        val target = entry?.first
        val key = entry?.second
        if (inputMode != InputMode.Keyboard) {
            pendingKey = null
            runCatching { focusManager.clearFocus() }
            return
        }
        val anchor = target ?: key?.let { anchors[it] }
        if (anchor != null && runCatching { anchor.requestFocus() }.isSuccess) {
            pendingKey = null
        } else if (key != null) {
            // The opener may be rebuilt by the same state change (full-page navigation or a tab
            // switch) — wait until its new node registers and focus it then.
            pendingKey = key
        }
    }

    /** Keeps focus on the control that owned it when the surrounding page is rebuilt. */
    fun keepFocusAfterRebuild(inputMode: InputMode, focusManager: FocusManager) {
        if (inputMode != InputMode.Keyboard) {
            pendingKey = null
            runCatching { focusManager.clearFocus() }
        } else {
            pendingKey = currentKey
        }
    }

    /** Re-tries focusing the [pendingKey] anchor after recomposition; true once focus is taken. */
    fun applyPending(): Boolean {
        val key = pendingKey ?: return true
        val requester = anchors[key] ?: return false
        val ok = runCatching { requester.requestFocus() }.isSuccess
        if (ok) pendingKey = null
        return ok
    }

    fun clearPending() {
        pendingKey = null
    }
}

val LocalFocusReturn = compositionLocalOf { FocusReturn() }

/**
 * Marks a control as a focus-return anchor: it registers under [key] (or its composition
 * position when omitted) and reports its focus to [LocalFocusReturn], which can then restore
 * focus to it when an overlay or page opened from it closes. Stacks with the existing
 * `.onFocusChanged { focused = ... }` used for the highlight box.
 *
 * Pass an explicit key for controls that must be found again after their page is rebuilt in a
 * different place (tabs, home cards), or when several controls share one layout slot.
 */
fun Modifier.focusReturn(key: Any? = null): Modifier = composed {
    val focusReturn = LocalFocusReturn.current
    val anchorKey: Any = key ?: currentCompositeKeyHash
    val requester = remember { FocusRequester() }
    DisposableEffect(anchorKey, focusReturn) {
        focusReturn.register(anchorKey, requester)
        onDispose { focusReturn.unregister(anchorKey, requester) }
    }
    this.focusRequester(requester)
        .onFocusChanged { if (it.isFocused) focusReturn.onFocused(anchorKey, requester) }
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
