package app.amber.car.ui

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.ContextWrapper
import android.content.Intent
import android.content.IntentFilter
import android.view.WindowManager
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.focusable
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.Player
import app.amber.car.ScreenOff
import app.amber.car.data.CoverArt
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.Track
import app.amber.car.data.formatTime
import app.amber.car.lyrics.LyricLine
import app.amber.car.lyrics.LyricsRepository
import app.amber.car.lyrics.LyricsState
import app.amber.car.playback.PlayerUiState
import app.amber.car.playback.PlayerViewModel
import app.amber.car.playback.SoundEffectPreset
import app.amber.car.playback.SoundEffects
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.sin
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.withContext

/**
 * Expanded 「正在播放」 page, redesigned after the Kugou full-screen player: a colour wash from
 * the album cover, title/artist + synced lyrics on the left, a spinning vinyl disc on the right,
 * transport controls along the bottom, a slide-in play queue and a Kugou-style 「选择歌单」 sheet.
 */
@Composable
fun NowPlayingScreen(
    player: PlayerUiState,
    vm: PlayerViewModel,
    effectId: String,
    onSelectEffect: (String) -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val library by vm.library.collectAsStateWithLifecycle()
    val userPlaylists = library.playlists.filter { it.kind == PlaylistKind.USER }
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    val path = player.currentPath
    val currentTrack = player.queue.getOrNull(player.currentIndex)
        ?: if (hasTrack) Track(path.orEmpty(), player.title, player.artist, player.album, player.durationMs) else null
    val likedPaths = library.liked.tracks.mapTo(HashSet()) { it.path }
    val likedFromLibrary = currentTrack?.path?.let { it in likedPaths } == true
    // Optimistic heart state: lights up immediately on tap (the repository update is async) and
    // syncs back once the library flow catches up.
    var optimisticLiked by remember(currentTrack?.path) { mutableStateOf<Boolean?>(null) }
    val liked = optimisticLiked ?: likedFromLibrary
    LaunchedEffect(likedFromLibrary, currentTrack?.path) { optimisticLiked = null }

    val cover by produceState<ImageBitmap?>(
        initialValue = path?.let { CoverArt.memoryCached(it)?.asImageBitmap() },
        path,
    ) {
        value = if (path.isNullOrBlank()) {
            null
        } else {
            CoverArt.load(context, path, listOf(path))?.asImageBitmap()
        }
    }
    var palette by remember { mutableStateOf(DefaultPalette) }
    LaunchedEffect(cover) {
        val bmp = cover
        palette = if (bmp != null) {
            withContext(Dispatchers.Default) { coverPalette(bmp) }
        } else {
            DefaultPalette
        }
    }
    val prefs = remember {
        context.getSharedPreferences(SoundEffects.PREFS, Context.MODE_PRIVATE)
    }
    // Idle auto full-screen toggle, persisted so the choice survives restarts.
    var autoImmersive by remember { mutableStateOf(prefs.getBoolean(PREF_AUTO_IMMERSIVE, true)) }
    var showEffects by remember { mutableStateOf(false) }
    var notice by remember { mutableStateOf<String?>(null) }
    // 息屏播放 (TV / projector only): a 5 s countdown with a visible prompt; any key or tap
    // cancels it. Once the screen goes black, any key or tap wakes it again. Playback never pauses.
    var screenOffCountdown by remember { mutableStateOf(0) }
    var screenOff by remember { mutableStateOf(false) }
    // True when the system itself was put to sleep (real screen-off via [ScreenOffService]):
    // the projector lamp goes out, so the window must NOT be kept awake / dimmed by hand.
    var screenOffSleep by remember { mutableStateOf(false) }
    // Shown when the helper accessibility service is not enabled yet.
    var showScreenOffGuide by remember { mutableStateOf(false) }
    var swallowKeyUp by remember { mutableStateOf(false) }
    val screenGuardFocus = remember { FocusRequester() }
    val activity = remember(context) { context.findActivity() }
    // Countdown ticks once per second and turns into screen-off when it reaches zero.
    LaunchedEffect(screenOffCountdown) {
        val remaining = screenOffCountdown
        if (remaining <= 0) return@LaunchedEffect
        delay(SCREEN_OFF_COUNTDOWN_MS)
        if (screenOffCountdown == remaining) {
            if (remaining <= 1) {
                // Ask the system to put the display to sleep: on TVs / projectors that turns the
                // light engine off (a black window alone still emits light). Accessibility helper
                // first, device admin lockNow() as fallback; when neither is available or both are
                // refused, fall back to the old dimmed-black window.
                val slept = ScreenOff.sleep(context)
                screenOffSleep = slept
                screenOff = true
                screenOffCountdown = 0
            } else {
                screenOffCountdown = remaining - 1
            }
        }
    }
    // Fallback only (real display sleep does not need it): dim the window to zero and keep it
    // awake so audio keeps playing while the panel stays black.
    DisposableEffect(screenOff, screenOffSleep, activity) {
        val window = activity?.window
        if (screenOff && !screenOffSleep && window != null) {
            val previous = window.attributes.screenBrightness
            val attrs = window.attributes
            attrs.screenBrightness = WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_OFF
            window.attributes = attrs
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
            onDispose {
                window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
                val restore = window.attributes
                restore.screenBrightness = previous
                window.attributes = restore
            }
        } else {
            onDispose { }
        }
    }
    // The guard overlay takes focus so every remote key lands on it (and is swallowed) instead
    // of activating whatever control sits underneath; it persists across countdown → screen-off.
    LaunchedEffect(screenOff, screenOffCountdown > 0) {
        if (screenOff || screenOffCountdown > 0) {
            delay(60)
            runCatching { screenGuardFocus.requestFocus() }
        }
    }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(2200)
            notice = null
        }
    }
    // Player-wide messages (playback errors, add-to-playlist results …) are shown right here
    // instead of being queued for the home snackbar that is not composed on this page.
    LaunchedEffect(Unit) {
        vm.messages.collect { notice = it }
    }

    val trackKey = listOf(
        path.orEmpty(), player.title, player.artist, player.album, player.durationMs.toString(),
    ).joinToString("|")
    var lyrics by remember(trackKey) { mutableStateOf<LyricsState>(LyricsState.Idle) }
    var retry by remember(trackKey) { mutableStateOf(0) }
    var lyricsShift by remember(trackKey) { mutableStateOf(0) }
    LaunchedEffect(trackKey, retry, hasTrack) {
        if (!hasTrack) {
            lyrics = LyricsState.Idle
            return@LaunchedEffect
        }
        val cached = LyricsRepository.cached(trackKey)
        if (cached != null) {
            lyrics = cached
            return@LaunchedEffect
        }
        lyrics = LyricsState.Loading
        lyrics = withContext(Dispatchers.IO) {
            LyricsRepository.fetch(
                cacheKey = trackKey,
                title = player.title,
                artist = player.artist,
                album = player.album,
                durationMs = player.durationMs,
                path = path,
                // 「重新搜索歌词」 must bypass the cached "not found" entry.
                force = retry > 0,
            )
        }
    }
    // 「更新」 next to the online-lyrics source chip: re-query the next online provider.
    // Keep the current lyrics visible while the next provider is queried so the chip stays
    // focused on a TV remote instead of disappearing mid-switch.
    LaunchedEffect(lyricsShift) {
        if (lyricsShift == 0 || !hasTrack) return@LaunchedEffect
        val before = (lyrics as? LyricsState.Ready)?.source
        val next = withContext(Dispatchers.IO) {
            LyricsRepository.switchSource(
                cacheKey = trackKey,
                title = player.title,
                artist = player.artist,
                album = player.album,
                durationMs = player.durationMs,
                path = path,
            )
        }
        lyrics = next
        val after = (next as? LyricsState.Ready)?.source
        notice = when {
            next is LyricsState.Ready && after != before ->
                "歌词源已切换到 ${after.orEmpty().removePrefix("在线歌词 · ")}"
            next is LyricsState.Ready -> "其他歌词源暂未找到歌词，当前仍为 ${after.orEmpty().removePrefix("在线歌词 · ")}"
            next is LyricsState.Missing -> next.message
            else -> null
        }
    }

    val doc = (lyrics as? LyricsState.Ready)?.document
    val currentLine = if (doc != null && doc.synced) {
        doc.lines.indexOfLast { it.timeMs in 0..player.positionMs }
    } else {
        -1
    }
    val listState = rememberLazyListState()
    var holdUntil by remember { mutableStateOf(0L) }
    var autoScrolling by remember { mutableStateOf(false) }
    LaunchedEffect(trackKey, doc) {
        if (doc != null) runCatching { listState.scrollToItem(0) }
    }
    LaunchedEffect(listState) {
        snapshotFlow { listState.isScrollInProgress }.collect { scrolling ->
            // Only a manual drag/fling should pause the follow for a moment; our own smooth
            // scroll must not extend the hold (otherwise the follow would re-trigger itself).
            if (scrolling && !autoScrolling) holdUntil = System.currentTimeMillis() + MANUAL_SCROLL_HOLD_MS
        }
    }
    LaunchedEffect(currentLine, doc, holdUntil) {
        if (doc?.synced != true || currentLine < 0) return@LaunchedEffect
        val wait = holdUntil - System.currentTimeMillis()
        if (wait > 0) delay(wait)
        autoScrolling = true
        try {
            keepActiveLineAboveMiddle(listState, currentLine)
        } finally {
            autoScrolling = false
        }
    }

    var showQueue by remember { mutableStateOf(false) }
    var addTargets by remember { mutableStateOf<List<Track>?>(null) }
    var createFor by remember { mutableStateOf<List<Track>?>(null) }

    BackHandler(enabled = createFor != null) { createFor = null }
    BackHandler(enabled = createFor == null && addTargets != null) { addTargets = null }
    BackHandler(enabled = createFor == null && addTargets == null && showQueue) { showQueue = false }
    BackHandler(enabled = showEffects) { showEffects = false }

    // Kugou-style full-screen lyrics mode: only lyrics + spinning cover, all controls hidden.
    // Tapping / clicking the page (or OK on a remote) brings the controls back; Back also exits.
    var immersive by remember { mutableStateOf(false) }
    var immersiveFocused by remember { mutableStateOf(false) }
    var controlsFocused by remember { mutableStateOf(false) }
    // Idle auto full-screen: any remote key / touch restarts the countdown; when the page sits
    // untouched for [AUTO_IMMERSIVE_MS] it enters the Kugou-style full-screen lyrics mode.
    var idleTick by remember { mutableStateOf(0) }
    LaunchedEffect(
        idleTick, immersive, hasTrack, showQueue, addTargets, createFor, showEffects, autoImmersive,
        screenOff, screenOffCountdown > 0, showScreenOffGuide,
    ) {
        if (!autoImmersive || immersive || !hasTrack) return@LaunchedEffect
        if (showQueue || addTargets != null || createFor != null || showEffects || showScreenOffGuide) return@LaunchedEffect
        if (screenOff || screenOffCountdown > 0) return@LaunchedEffect
        delay(AUTO_IMMERSIVE_MS)
        immersive = true
    }
    BackHandler(enabled = immersive && createFor == null && addTargets == null && showQueue == false && !showEffects) {
        immersive = false
    }

    val playFocus = remember { FocusRequester() }
    val immersiveFocus = remember { FocusRequester() }
    val focusReturn = LocalFocusReturn.current
    val focusManager = LocalFocusManager.current
    val inputModeManager = LocalInputModeManager.current
    val inputMode = inputModeManager.inputMode
    // Overlays remember the control that opened them and hand focus back when they close.
    val restoreOverlayFocus = { focusReturn.restore(inputModeManager.inputMode, focusManager) }
    val startScreenOff: () -> Unit = {
        if (!screenOff && screenOffCountdown == 0) {
            focusReturn.save(inputModeManager.inputMode)
            // Real display sleep needs one of the two helpers (accessibility service or device
            // admin). Without either only a black page is possible, so ask the user first.
            if (!ScreenOff.ready(context)) {
                showScreenOffGuide = true
            } else {
                screenOffCountdown = SCREEN_OFF_SECONDS
            }
        }
    }
    val cancelScreenOffCountdown: () -> Unit = {
        if (screenOffCountdown > 0) {
            screenOffCountdown = 0
            screenOffSleep = false
            restoreOverlayFocus()
        }
    }
    val wakeFromScreenOff: () -> Unit = {
        if (screenOff) {
            screenOff = false
            screenOffSleep = false
            restoreOverlayFocus()
        }
    }
    // With real display sleep the wake key is consumed by the system, so learn about the wake
    // from ACTION_SCREEN_ON instead of the in-page key handler.
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(ctx: Context?, intent: Intent?) {
                if (intent?.action == Intent.ACTION_SCREEN_ON && screenOff && screenOffSleep) {
                    screenOff = false
                    screenOffSleep = false
                    restoreOverlayFocus()
                }
            }
        }
        val registered = runCatching {
            ContextCompat.registerReceiver(
                context,
                receiver,
                IntentFilter(Intent.ACTION_SCREEN_ON),
                ContextCompat.RECEIVER_EXPORTED,
            )
        }.isSuccess
        onDispose { if (registered) runCatching { context.unregisterReceiver(receiver) } }
    }
    // Once the user accepts the device-admin dialog (or turns the accessibility service on in
    // system settings) and returns here, skip the guide and go straight into the countdown
    // instead of asking them to tap again.
    LaunchedEffect(showScreenOffGuide) {
        if (!showScreenOffGuide) return@LaunchedEffect
        while (showScreenOffGuide && !ScreenOff.ready(context)) {
            delay(300)
        }
        if (showScreenOffGuide && ScreenOff.ready(context)) {
            showScreenOffGuide = false
            screenOffCountdown = SCREEN_OFF_SECONDS
        }
    }
    val openAccessibilitySettings: () -> Unit = {
        ScreenOff.openAccessibilitySettings(context)
    }
    val openQueue: () -> Unit = {
        focusReturn.save(inputModeManager.inputMode)
        showQueue = true
    }
    val openEffects: () -> Unit = {
        focusReturn.save(inputModeManager.inputMode)
        showEffects = true
    }
    val openAddToPlaylist: () -> Unit = {
        currentTrack?.let {
            focusReturn.save(inputModeManager.inputMode)
            addTargets = listOf(it)
        }
    }
    // Back closes the top-most in-page sheet instead of leaving the whole player page.
    BackHandler(enabled = addTargets != null || showEffects || showQueue) {
        when {
            addTargets != null -> addTargets = null
            showEffects -> showEffects = false
            showQueue -> showQueue = false
        }
        restoreOverlayFocus()
    }
    // Back cancels the countdown / stops screen-off instead of leaving the player page.
    BackHandler(enabled = screenOff || screenOffCountdown > 0) {
        if (screenOff) wakeFromScreenOff() else cancelScreenOffCountdown()
    }
    BackHandler(enabled = showScreenOffGuide) {
        showScreenOffGuide = false
        restoreOverlayFocus()
    }
    // Retry briefly: the first frames after switching layouts may still be laying out on a slow
    // TV, so the focus target might not be attached yet on the first attempt. Reset the stale
    // "still focused" flag before requesting so switching layouts always re-acquires focus.
    // Touch users never get a focus box: only keyboard / D-pad input may take focus here.
    LaunchedEffect(immersive, inputMode) {
        if (inputMode == InputMode.Touch) return@LaunchedEffect
        if (immersive) {
            immersiveFocused = false
            delay(150)
            repeat(15) {
                if (immersiveFocused) return@LaunchedEffect
                runCatching { immersiveFocus.requestFocus() }
                delay(120)
            }
        } else {
            controlsFocused = false
            delay(150)
            repeat(15) {
                if (controlsFocused) return@LaunchedEffect
                runCatching { playFocus.requestFocus() }
                delay(120)
            }
        }
    }
    // If the focused control disappears (e.g. 「重新搜索歌词」 while lyrics finish loading), pull
    // focus back to a stable control so the remote keeps driving the page and the idle timer works.
    // Skipped while an overlay is open (it owns focus) and in touch mode, where the page must not
    // pop a focus box onto the play button after an overlay closes.
    LaunchedEffect(
        immersive, controlsFocused, immersiveFocused, lyrics, hasTrack,
        showQueue, addTargets, createFor, showEffects, inputMode,
        screenOff, screenOffCountdown > 0, showScreenOffGuide,
    ) {
        if (showQueue || addTargets != null || createFor != null || showEffects || showScreenOffGuide) return@LaunchedEffect
        if (screenOff || screenOffCountdown > 0) return@LaunchedEffect
        if (inputMode == InputMode.Touch) return@LaunchedEffect
        delay(180)
        if (immersive) {
            if (!immersiveFocused) runCatching { immersiveFocus.requestFocus() }
        } else if (!controlsFocused && hasTrack) {
            runCatching { playFocus.requestFocus() }
        }
    }
    // Icon-only mode button: show the resulting mode as a short notice after each tap so the
    // current mode is still obvious without a text label.
    val onCycleMode = {
        val next = when {
            player.shuffle -> "顺序播放"
            player.repeatMode == Player.REPEAT_MODE_OFF -> "列表循环"
            player.repeatMode == Player.REPEAT_MODE_ALL -> "单曲循环"
            else -> "随机播放"
        }
        vm.cyclePlayMode()
        notice = next
    }
    val onToggleLike = {
        val track = currentTrack
        if (track != null) {
            val next = !liked
            optimisticLiked = next
            vm.toggleLike(track, notify = false)
            notice = if (next) "已添加到「我喜欢」" else "已取消喜欢"
        }
    }

    val onToggleAutoImmersive = {
        val next = !autoImmersive
        autoImmersive = next
        prefs.edit().putBoolean(PREF_AUTO_IMMERSIVE, next).apply()
        notice = if (next) "已开启自动全屏" else "已关闭自动全屏"
    }

    Box(
        Modifier.fillMaxSize().background(Ink)
            .pointerInput(Unit) {
                awaitPointerEventScope {
                    while (true) {
                        awaitPointerEvent(PointerEventPass.Initial)
                        idleTick++
                    }
                }
            }
            .onPreviewKeyEvent { ev ->
                // 息屏播放: any key cancels the countdown / wakes the screen, and is swallowed so it
                // does not also activate whatever control sits underneath (including its key-up).
                if (screenOff || screenOffCountdown > 0) {
                    if (ev.type == KeyEventType.KeyDown) {
                        swallowKeyUp = true
                        if (screenOff) wakeFromScreenOff() else cancelScreenOffCountdown()
                    }
                    return@onPreviewKeyEvent true
                }
                if (swallowKeyUp) {
                    if (ev.type == KeyEventType.KeyUp) swallowKeyUp = false
                    return@onPreviewKeyEvent true
                }
                if (ev.type == KeyEventType.KeyDown) idleTick++
                // Extra fallback for remotes: even if the full-screen surface lost focus, OK / Enter
                // anywhere on the page brings the controls back.
                if (immersive && ev.type == KeyEventType.KeyDown && (
                        ev.key == Key.DirectionCenter || ev.key == Key.Enter || ev.key == Key.NumPadEnter
                        )
                ) {
                    immersive = false
                    true
                } else {
                    false
                }
            },
    ) {
        // Kugou-style backdrop: colours sampled from the cover itself (vivid hue near the top,
        // falling off to a deep tinted black at the bottom) instead of displaying the cover image.
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    0.0f to palette.top,
                    0.42f to palette.mid,
                    1.0f to palette.bottom,
                ),
            ),
        )
        // Gentle top sheen + bottom scrim keep the top bar and the lyrics legible.
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    0.0f to Color.White.copy(alpha = 0.10f),
                    0.30f to Color.Transparent,
                    0.68f to Color.Transparent,
                    1.0f to Ink.copy(alpha = 0.55f),
                ),
            ),
        )

        BoxWithConstraints(
            Modifier.fillMaxSize().onFocusChanged {
                if (!immersive) controlsFocused = it.hasFocus
            },
        ) {
            val wide = maxWidth >= 760.dp
            if (immersive) {
                ImmersivePlayer(
                    player = player,
                    lyrics = lyrics,
                    lines = doc?.lines.orEmpty(),
                    synced = doc?.synced == true,
                    currentLine = currentLine,
                    cover = cover,
                    hasTrack = hasTrack,
                    listState = listState,
                    wide = wide,
                    playing = hasTrack && player.isPlaying,
                    onRetry = { retry++ },
                    focusRequester = immersiveFocus,
                    onImmersiveFocused = { immersiveFocused = it },
                    onShowControls = { immersive = false },
                    modifier = Modifier.fillMaxSize(),
                )
            } else if (wide) {
                WidePlayer(
                    player = player,
                    lyrics = lyrics,
                    lines = doc?.lines.orEmpty(),
                    synced = doc?.synced == true,
                    currentLine = currentLine,
                    cover = cover,
                    hasTrack = hasTrack,
                    listState = listState,
                    playFocus = playFocus,
                    onBack = onBack,
                    onOpenQueue = openQueue,
                    onCycleMode = onCycleMode,
                    onOpenEffects = openEffects,
                    effect = SoundEffects.find(effectId) ?: SoundEffects.OFF,
                    onAddToPlaylist = openAddToPlaylist,
                    liked = liked,
                    onToggleLike = onToggleLike,
                    onEnterImmersive = { immersive = true },
                    autoImmersive = autoImmersive,
                    onToggleAutoImmersive = onToggleAutoImmersive,
                    onStartScreenOff = startScreenOff,
                    onRetry = { retry++ },
                    onSwitchLyrics = { lyricsShift++ },
                    vm = vm,
                )
            } else {
                CompactPlayer(
                    player = player,
                    lyrics = lyrics,
                    lines = doc?.lines.orEmpty(),
                    synced = doc?.synced == true,
                    currentLine = currentLine,
                    cover = cover,
                    hasTrack = hasTrack,
                    listState = listState,
                    playFocus = playFocus,
                    onBack = onBack,
                    onOpenQueue = openQueue,
                    onCycleMode = onCycleMode,
                    onOpenEffects = openEffects,
                    effect = SoundEffects.find(effectId) ?: SoundEffects.OFF,
                    onAddToPlaylist = openAddToPlaylist,
                    liked = liked,
                    onToggleLike = onToggleLike,
                    onEnterImmersive = { immersive = true },
                    autoImmersive = autoImmersive,
                    onToggleAutoImmersive = onToggleAutoImmersive,
                    onStartScreenOff = startScreenOff,
                    onRetry = { retry++ },
                    onSwitchLyrics = { lyricsShift++ },
                    vm = vm,
                )
            }
        }

        if (showQueue) {
            QueueSheet(
                player = player,
                onClose = {
                    showQueue = false
                    restoreOverlayFocus()
                },
                onPlayIndex = { index ->
                    vm.playQueueIndex(index)
                    showQueue = false
                    restoreOverlayFocus()
                },
                onAdd = { track ->
                    focusReturn.save(inputModeManager.inputMode)
                    addTargets = listOf(track)
                },
            )
        }

        addTargets?.let { targets ->
            AddToPlaylistDialog(
                tracks = targets,
                liked = library.liked,
                playlists = userPlaylists,
                onDismiss = {
                    addTargets = null
                    restoreOverlayFocus()
                },
                onPick = { playlist ->
                    val single = targets.singleOrNull()
                    if (single != null) {
                        val exists = playlist.tracks.any { it.path == single.path }
                        notice = when {
                            exists -> "「${playlist.name}」里已经有这首歌了"
                            playlist.id == Playlist.ID_LIKED -> "已添加到「我喜欢」"
                            else -> "已添加到歌单「${playlist.name}」"
                        }
                        if (playlist.id == Playlist.ID_LIKED) {
                            vm.addTracksToPlaylist(playlist.id, targets)
                        } else {
                            vm.addTrackToPlaylist(playlist.id, single)
                        }
                    } else {
                        // Batch add reports its own result through vm.messages (shown as notice).
                        vm.addTracksToPlaylist(playlist.id, targets)
                    }
                    addTargets = null
                    restoreOverlayFocus()
                },
                onCreateNew = {
                    addTargets = null
                    createFor = targets
                },
            )
        }
        notice?.let { text ->
            Surface(
                shape = CircleShape,
                color = Surface2.copy(alpha = 0.96f),
                border = BorderStroke(1.dp, Amber.copy(alpha = 0.65f)),
                modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 126.dp),
            ) {
                Text(
                    text,
                    color = TextMain,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Medium,
                    modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
                )
            }
        }
        // 息屏播放 countdown prompt + black-screen guard: drawn last so it covers the page, and it
        // takes focus so remote keys land here. Any key / tap cancels the countdown or wakes up.
        if (screenOff || screenOffCountdown > 0) {
            Box(
                Modifier.fillMaxSize()
                    .background(if (screenOff) Color.Black else Color.Black.copy(alpha = 0.74f))
                    .focusRequester(screenGuardFocus)
                    // Plain focusable() (unlike clickable) also takes focus in touch mode, so a
                    // remote / keyboard key always has a focused target to wake the screen.
                    .focusable()
                    .pointerInput(screenOff) {
                        detectTapGestures {
                            if (screenOff) wakeFromScreenOff() else cancelScreenOffCountdown()
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                if (screenOffCountdown > 0) {
                    Surface(
                        shape = RoundedCornerShape(22.dp),
                        color = Surface1.copy(alpha = 0.98f),
                        border = BorderStroke(1.5.dp, Amber.copy(alpha = 0.85f)),
                    ) {
                        Column(
                            modifier = Modifier.padding(horizontal = 34.dp, vertical = 24.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                        ) {
                            Text(
                                text = "$screenOffCountdown",
                                color = Amber,
                                fontSize = 64.sp,
                                fontWeight = FontWeight.Bold,
                                lineHeight = 72.sp,
                            )
                            Spacer(Modifier.height(4.dp))
                            Text(
                                "秒后息屏播放",
                                color = TextMain,
                                fontSize = 22.sp,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Spacer(Modifier.height(10.dp))
                            Text(
                                "音乐继续播放 · 按任意键或点击屏幕取消",
                                color = TextDim,
                                fontSize = 14.sp,
                            )
                            Spacer(Modifier.height(4.dp))
                            Text(
                                "息屏后按任意键即可退出息屏",
                                color = TextDim,
                                fontSize = 14.sp,
                            )
                        }
                    }
                }
            }
        }
    }

    createFor?.let { targets ->
        CreatePlaylistDialog(
            onDismiss = {
                createFor = null
                restoreOverlayFocus()
            },
            onCreate = { name ->
                createFor = null
                restoreOverlayFocus()
                val single = targets.singleOrNull()
                vm.createPlaylist(name) { id ->
                    if (single != null) {
                        vm.addTrackToPlaylist(id, single)
                        notice = "已添加到新歌单「${name.trim()}」"
                    } else {
                        vm.addTracksToPlaylist(id, targets)
                    }
                }
            },
        )
    }

    if (showEffects) {
        EffectsDialog(
            currentId = effectId,
            onDismiss = {
                showEffects = false
                restoreOverlayFocus()
            },
            onPick = { id ->
                onSelectEffect(id)
                showEffects = false
                restoreOverlayFocus()
                notice = "音效：${SoundEffects.find(id)?.name ?: "原声"}"
            },
        )
    }

    if (showScreenOffGuide) {
        ScreenOffGuideDialog(
            onActivateAdmin = {
                // Keep the guide open while the system confirmation dialog is up: if the user
                // accepts, the polling effect closes it and starts the countdown; if they cancel,
                // the guide is still here with the other options.
                if (!ScreenOff.requestAdmin(context)) {
                    notice = "这台设备没有设备管理授权页，请试试「去开无障碍」或「仅黑屏播放」"
                }
            },
            onOpenSettings = {
                showScreenOffGuide = false
                restoreOverlayFocus()
                openAccessibilitySettings()
            },
            onFallback = {
                showScreenOffGuide = false
                screenOffCountdown = SCREEN_OFF_SECONDS
            },
            onDismiss = {
                showScreenOffGuide = false
                restoreOverlayFocus()
            },
        )
    }
}

@Composable
private fun WidePlayer(
    player: PlayerUiState,
    lyrics: LyricsState,
    lines: List<LyricLine>,
    synced: Boolean,
    currentLine: Int,
    cover: ImageBitmap?,
    hasTrack: Boolean,
    listState: LazyListState,
    playFocus: FocusRequester,
    onBack: () -> Unit,
    onOpenQueue: () -> Unit,
    onCycleMode: () -> Unit,
    onOpenEffects: () -> Unit,
    effect: SoundEffectPreset,
    onAddToPlaylist: () -> Unit,
    liked: Boolean,
    onToggleLike: () -> Unit,
    onEnterImmersive: () -> Unit,
    autoImmersive: Boolean,
    onToggleAutoImmersive: () -> Unit,
    onStartScreenOff: () -> Unit,
    onRetry: () -> Unit,
    onSwitchLyrics: () -> Unit,
    vm: PlayerViewModel,
) {
    Column(
        Modifier.fillMaxSize().padding(start = 36.dp, end = 32.dp, top = 18.dp, bottom = 16.dp)
            .clipToBounds(),
    ) {
        PlayerTopBar(
            hasTrack = hasTrack,
            queueSize = player.queue.size,
            liked = liked,
            onToggleLike = onToggleLike,
            onEnterImmersive = onEnterImmersive,
            autoImmersive = autoImmersive,
            onToggleAutoImmersive = onToggleAutoImmersive,
            onStartScreenOff = onStartScreenOff,
            onBack = onBack,
            onOpenQueue = onOpenQueue,
        )
        Spacer(Modifier.height(8.dp))
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val discSize = minOf(maxHeight * 0.92f, maxWidth * 0.34f).coerceIn(200.dp, 420.dp)
            Row(Modifier.fillMaxSize()) {
                Column(Modifier.weight(1f).fillMaxHeight()) {
                    TrackHeader(
                        player = player,
                        hasTrack = hasTrack,
                        lyrics = lyrics,
                        titleSize = 32,
                        onSwitchLyrics = onSwitchLyrics,
                    )
                    Spacer(Modifier.height(10.dp))
                    LyricsPanel(
                        lyrics = lyrics,
                        lines = lines,
                        synced = synced,
                        currentLine = currentLine,
                        hasTrack = hasTrack,
                        listState = listState,
                        onRetry = onRetry,
                        activeSize = 24,
                        idleSize = 18,
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                    )
                }
                Spacer(Modifier.width(20.dp))
                Box(
                    Modifier.width(discSize + 24.dp).fillMaxHeight(),
                    contentAlignment = Alignment.Center,
                ) {
                    VinylDisc(
                        cover = cover,
                        size = discSize,
                        playing = hasTrack && player.isPlaying,
                    )
                }
            }
        }
        // Progress + transport controls span the full page width, running under the disc all the
        // way to the right edge.
        Spacer(Modifier.height(6.dp))
        ProgressRow(player = player, vm = vm)
        Spacer(Modifier.height(8.dp))
        ControlsRow(
            player = player,
            vm = vm,
            playFocus = playFocus,
            onCycleMode = onCycleMode,
            onOpenEffects = onOpenEffects,
            effect = effect,
            onAddToPlaylist = onAddToPlaylist,
            hasTrack = hasTrack,
        )
    }
}

@Composable
private fun CompactPlayer(
    player: PlayerUiState,
    lyrics: LyricsState,
    lines: List<LyricLine>,
    synced: Boolean,
    currentLine: Int,
    cover: ImageBitmap?,
    hasTrack: Boolean,
    listState: LazyListState,
    playFocus: FocusRequester,
    onBack: () -> Unit,
    onOpenQueue: () -> Unit,
    onCycleMode: () -> Unit,
    onOpenEffects: () -> Unit,
    effect: SoundEffectPreset,
    onAddToPlaylist: () -> Unit,
    liked: Boolean,
    onToggleLike: () -> Unit,
    onEnterImmersive: () -> Unit,
    autoImmersive: Boolean,
    onToggleAutoImmersive: () -> Unit,
    onStartScreenOff: () -> Unit,
    onRetry: () -> Unit,
    onSwitchLyrics: () -> Unit,
    vm: PlayerViewModel,
) {
    Box(
        Modifier.fillMaxSize().padding(horizontal = 18.dp, vertical = 12.dp).clipToBounds(),
    ) {
        // Portrait / narrow layout: the album disc spins behind the lyrics as a translucent
        // backdrop, vertically and horizontally centred on the page instead of sitting above the
        // lyrics or hanging off the bottom edge (the header takes the full width).
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val backdropSize = maxWidth
            VinylDisc(
                cover = cover,
                size = backdropSize,
                playing = hasTrack && player.isPlaying,
                modifier = Modifier.align(Alignment.Center)
                    .graphicsLayer { alpha = 0.34f },
            )
        }
        Column(Modifier.fillMaxSize()) {
            PlayerTopBar(
                hasTrack = hasTrack,
                queueSize = player.queue.size,
                liked = liked,
                onToggleLike = onToggleLike,
                onEnterImmersive = onEnterImmersive,
                autoImmersive = autoImmersive,
                onToggleAutoImmersive = onToggleAutoImmersive,
                onStartScreenOff = onStartScreenOff,
                onBack = onBack,
                onOpenQueue = onOpenQueue,
                compact = true,
            )
            Spacer(Modifier.height(8.dp))
            TrackHeader(
                player = player,
                hasTrack = hasTrack,
                lyrics = lyrics,
                titleSize = 24,
                onSwitchLyrics = onSwitchLyrics,
            )
            Spacer(Modifier.height(8.dp))
            LyricsPanel(
                lyrics = lyrics,
                lines = lines,
                synced = synced,
                currentLine = currentLine,
                hasTrack = hasTrack,
                listState = listState,
                onRetry = onRetry,
                activeSize = 19,
                idleSize = 15,
                modifier = Modifier.weight(1f).fillMaxWidth(),
            )
            Spacer(Modifier.height(2.dp))
            ProgressRow(player = player, vm = vm, compact = true)
            Spacer(Modifier.height(2.dp))
            ControlsRow(
                player = player,
                vm = vm,
                playFocus = playFocus,
                onCycleMode = onCycleMode,
                onOpenEffects = onOpenEffects,
                effect = effect,
                onAddToPlaylist = onAddToPlaylist,
                hasTrack = hasTrack,
                compact = true,
            )
        }
    }
}

@Composable
private fun PlayerTopBar(
    hasTrack: Boolean,
    queueSize: Int,
    liked: Boolean,
    onToggleLike: () -> Unit,
    onEnterImmersive: () -> Unit,
    autoImmersive: Boolean,
    onToggleAutoImmersive: () -> Unit,
    onStartScreenOff: () -> Unit,
    onBack: () -> Unit,
    onOpenQueue: () -> Unit,
    compact: Boolean = false,
) {
    val tv = LocalTvMode.current
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        CircleButton(AppIcons.ChevronDown, "收起播放页", 46.dp, onBack)
        if (!compact) {
            Spacer(Modifier.width(12.dp))
            Text(
                "正在播放",
                color = TextMain.copy(alpha = 0.72f),
                fontSize = 15.sp,
                fontWeight = FontWeight.Medium,
            )
        }
        Spacer(Modifier.weight(1f))
        // 息屏播放 is a TV / projector-only action: sleep the device so the projector lamp turns off while music keeps playing.
        if (tv) {
            CircleButton(AppIcons.ScreenOff, "息屏播放", 46.dp, onStartScreenOff)
            Spacer(Modifier.width(10.dp))
        }
        AutoImmersiveSwitch(checked = autoImmersive, onToggle = onToggleAutoImmersive)
        Spacer(Modifier.width(10.dp))
        CircleButton(AppIcons.Fullscreen, "全屏歌词", 46.dp, onEnterImmersive)
        Spacer(Modifier.width(10.dp))
        LikeIconButton(liked = liked, enabled = hasTrack, size = 44.dp, onClick = onToggleLike)
        Spacer(Modifier.width(10.dp))
        CircleButton(
            icon = AppIcons.Playlist,
            description = if (queueSize > 0) "播放列表（$queueSize 首）" else "播放列表",
            size = 46.dp,
            onClick = onOpenQueue,
            enabled = hasTrack,
        )
    }
}

/**
 * Icon-only 「自动全屏」 toggle in the now-playing top bar: while on (amber), 15 s without any
 * remote key or touch automatically enters the full-screen lyrics mode. State is persisted in the
 * shared prefs.
 */
@Composable
private fun AutoImmersiveSwitch(checked: Boolean, onToggle: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onToggle,
        shape = CircleShape,
        color = when {
            focused -> FocusBg
            checked -> Amber.copy(alpha = 0.24f)
            else -> Color.Black.copy(alpha = 0.25f)
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> if (checked) TextMain else Amber
                checked -> Amber.copy(alpha = 0.75f)
                else -> Color.White.copy(alpha = 0.14f)
            },
        ),
        modifier = Modifier.size(46.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = AppIcons.AutoFullscreen,
                contentDescription = if (checked) "自动全屏（已开启）" else "自动全屏（已关闭）",
                tint = if (checked) Amber else TextMain.copy(alpha = 0.86f),
                modifier = Modifier.size(23.dp),
            )
        }
    }
}

@Composable
private fun TrackHeader(
    player: PlayerUiState,
    hasTrack: Boolean,
    lyrics: LyricsState,
    titleSize: Int,
    onSwitchLyrics: () -> Unit,
    showSwitch: Boolean = true,
) {
    Column {
        Text(
            if (hasTrack) player.title else "未在播放",
            color = if (hasTrack) TextMain else TextDim,
            fontSize = titleSize.sp,
            fontWeight = FontWeight.Bold,
            lineHeight = (titleSize + 8).sp,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(4.dp))
        val sub = buildString {
            append(player.artist.ifBlank { if (hasTrack) "未知艺人" else "选择一个歌单，开始播放" })
            if (player.album.isNotBlank()) append("  ·  ").append(player.album)
        }
        Text(
            sub,
            color = TextMain.copy(alpha = 0.62f),
            fontSize = 15.sp,
            lineHeight = 21.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (hasTrack) {
            Spacer(Modifier.height(8.dp))
            Row(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val isMedia = player.currentPath?.startsWith("content://") == true
                TagChip(if (isMedia) "媒体库歌曲" else "本地歌曲")
                when (lyrics) {
                    is LyricsState.Ready -> {
                        TagChip(lyrics.source)
                        // Right after the online-lyrics source chip: fetch the next provider.
                        if (showSwitch && lyrics.source.startsWith("在线歌词")) {
                            LyricsRefreshChip(onClick = onSwitchLyrics)
                        }
                    }
                    LyricsState.Loading -> TagChip("正在匹配歌词…")
                    is LyricsState.Missing -> TagChip("暂无歌词")
                    LyricsState.Idle -> Unit
                }
            }
        }
    }
}

/** 「更新」 chip shown after the online-lyrics source: switches to the next lyric provider. */
@Composable
private fun LyricsRefreshChip(onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(8.dp),
        color = if (focused) FocusBg else Color.White.copy(alpha = 0.07f),
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            if (focused) Amber else Color.White.copy(alpha = 0.10f),
        ),
        modifier = Modifier.height(28.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(
            Modifier.padding(horizontal = 8.dp),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                AppIcons.Refresh,
                contentDescription = "更新歌词源",
                tint = if (focused) Amber else TextMain.copy(alpha = 0.72f),
                modifier = Modifier.size(14.dp),
            )
        }
    }
}

@Composable
private fun TagChip(text: String) {
    Surface(
        shape = RoundedCornerShape(8.dp),
        color = Color.White.copy(alpha = 0.07f),
        border = BorderStroke(1.dp, Color.White.copy(alpha = 0.10f)),
    ) {
        Text(
            text,
            color = TextMain.copy(alpha = 0.72f),
            fontSize = 12.sp,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun VinylDisc(
    cover: ImageBitmap?,
    size: Dp,
    playing: Boolean,
    modifier: Modifier = Modifier,
) {
    // Frame-driven spin: the player position is only polled a few times per second, which made the
    // disc advance in visible steps; withFrameNanos gives a smooth vsync-paced rotation while
    // playing and freezes at the current angle when paused.
    var angle by remember { mutableFloatStateOf(0f) }
    LaunchedEffect(playing) {
        if (!playing) return@LaunchedEffect
        var last = withFrameNanos { it }
        while (true) {
            val now = withFrameNanos { it }
            val dtMs = (now - last) / 1_000_000f
            last = now
            angle = (angle + dtMs * (360f / 42000f)) % 360f
        }
    }
    Box(modifier.size(size), contentAlignment = Alignment.Center) {
        // The whole record — grooves, cover label and spindle hole — spins together, like Kugou.
        Box(
            Modifier.fillMaxSize().graphicsLayer { rotationZ = angle },
            contentAlignment = Alignment.Center,
        ) {
            Canvas(Modifier.fillMaxSize()) {
                val r = this.size.minDimension / 2f
                drawCircle(Color(0xFF070809), radius = r)
                drawCircle(Color(0xFF1F2226), radius = r * 0.992f, style = Stroke(width = r * 0.012f))
                for (i in 1..8) {
                    val rr = r * (0.60f + i * 0.044f)
                    if (rr < r * 0.975f) {
                        drawCircle(
                            color = Color.White.copy(alpha = 0.035f),
                            radius = rr,
                            style = Stroke(width = 1.1f),
                        )
                    }
                }
                drawArc(
                    color = Color.White.copy(alpha = 0.055f),
                    startAngle = -55f,
                    sweepAngle = 38f,
                    useCenter = true,
                )
                drawArc(
                    color = Color.White.copy(alpha = 0.035f),
                    startAngle = 125f,
                    sweepAngle = 38f,
                    useCenter = true,
                )
                drawCircle(Color(0xFF17191C), radius = r * 0.47f)
                drawCircle(Color.White.copy(alpha = 0.08f), radius = r * 0.465f, style = Stroke(1.5f))
            }
            if (cover != null) {
                Image(
                    bitmap = cover,
                    contentDescription = "专辑封面",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.size(size * 0.40f).clip(CircleShape),
                )
            } else {
                Box(
                    Modifier.size(size * 0.40f).clip(CircleShape).background(AmberSoft),
                    contentAlignment = Alignment.Center,
                ) {
                    Text(
                        "♪",
                        color = Amber,
                        fontSize = with(LocalDensity.current) { (size.value * 0.15f).sp },
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
            Box(
                Modifier.size(size * 0.048f).clip(CircleShape).background(Color(0xFF08090A)),
            )
        }
    }
}

@Composable
private fun ProgressRow(player: PlayerUiState, vm: PlayerViewModel, compact: Boolean = false) {
    SeekBar(
        positionMs = player.positionMs,
        durationMs = player.durationMs,
        currentPath = player.currentPath,
        onSeek = { vm.seekTo(it) },
        labelWidth = if (compact) 40.dp else 44.dp,
        timeColor = TextMain.copy(alpha = 0.62f),
        inactiveTrack = Color.White.copy(alpha = 0.18f),
        sliderHeight = if (compact) 24.dp else 28.dp,
    )
}

/**
 * Kugou-style full-screen lyrics mode: the song title / artist / album and the 本地歌曲 + 歌词来源
 * chips stay at the top, lyrics and the spinning album disc fill the rest. Tapping / clicking
 * anywhere (or pressing OK on a remote) calls [onShowControls] to bring the player controls back;
 * Back also exits.
 */
@Composable
private fun ImmersivePlayer(
    player: PlayerUiState,
    lyrics: LyricsState,
    lines: List<LyricLine>,
    synced: Boolean,
    currentLine: Int,
    cover: ImageBitmap?,
    hasTrack: Boolean,
    listState: LazyListState,
    wide: Boolean,
    playing: Boolean,
    onRetry: () -> Unit,
    focusRequester: FocusRequester,
    onImmersiveFocused: (Boolean) -> Unit,
    onShowControls: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var hintVisible by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        hintVisible = true
        delay(3200)
        hintVisible = false
    }
    val interaction = remember { MutableInteractionSource() }
    Box(
        modifier
            .focusRequester(focusRequester)
            .onFocusChanged { onImmersiveFocused(it.isFocused) }
            .onPreviewKeyEvent { ev ->
                if (ev.type == KeyEventType.KeyDown && (
                        ev.key == Key.DirectionCenter ||
                            ev.key == Key.Enter ||
                            ev.key == Key.NumPadEnter
                        )
                ) {
                    onShowControls()
                    true
                } else {
                    false
                }
            }
            .clickable(interactionSource = interaction, indication = null, onClick = onShowControls),
    ) {
        if (wide) {
            Column(Modifier.fillMaxSize().padding(start = 48.dp, end = 48.dp, top = 22.dp, bottom = 26.dp)) {
                TrackHeader(
                    player = player,
                    hasTrack = hasTrack,
                    lyrics = lyrics,
                    titleSize = 26,
                    onSwitchLyrics = {},
                    showSwitch = false,
                )
                Spacer(Modifier.height(10.dp))
                BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                    val discSize = minOf(maxHeight * 0.86f, maxWidth * 0.36f).coerceIn(200.dp, 480.dp)
                    Row(
                        Modifier.fillMaxSize(),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        LyricsPanel(
                            lyrics = lyrics,
                            lines = lines,
                            synced = synced,
                            currentLine = currentLine,
                            hasTrack = hasTrack,
                            listState = listState,
                            onRetry = onRetry,
                            activeSize = 32,
                            idleSize = 23,
                            modifier = Modifier.weight(1f).fillMaxHeight(),
                        )
                        Spacer(Modifier.width(40.dp))
                        VinylDisc(cover = cover, size = discSize, playing = playing)
                    }
                }
            }
        } else {
            // Portrait full-screen lyrics: the disc spins behind the lyrics, vertically and
            // horizontally centred like the regular play page (instead of hanging off the bottom).
            Box(Modifier.fillMaxSize()) {
                BoxWithConstraints(Modifier.fillMaxSize()) {
                    val backdropSize = maxWidth
                    VinylDisc(
                        cover = cover,
                        size = backdropSize,
                        playing = playing,
                        modifier = Modifier.align(Alignment.Center)
                            .graphicsLayer { alpha = 0.42f },
                    )
                }
                Column(Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 20.dp)) {
                    TrackHeader(
                        player = player,
                        hasTrack = hasTrack,
                        lyrics = lyrics,
                        titleSize = 21,
                        onSwitchLyrics = {},
                        showSwitch = false,
                    )
                    Spacer(Modifier.height(8.dp))
                    LyricsPanel(
                        lyrics = lyrics,
                        lines = lines,
                        synced = synced,
                        currentLine = currentLine,
                        hasTrack = hasTrack,
                        listState = listState,
                        onRetry = onRetry,
                        activeSize = 22,
                        idleSize = 17,
                        modifier = Modifier.weight(1f).fillMaxWidth(),
                    )
                }
            }
        }
        if (hintVisible) {
            Text(
                "点击页面或按确定键显示控制栏",
                color = Color.White.copy(alpha = 0.62f),
                fontSize = 13.sp,
                modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 22.dp),
            )
        }
    }
}

@Composable
private fun ControlsRow(
    player: PlayerUiState,
    vm: PlayerViewModel,
    playFocus: FocusRequester,
    onCycleMode: () -> Unit,
    onOpenEffects: () -> Unit,
    effect: SoundEffectPreset,
    onAddToPlaylist: () -> Unit,
    hasTrack: Boolean,
    compact: Boolean = false,
) {
    val sideSize = if (compact) 36.dp else 46.dp
    // Single row everywhere: effect pill on the left, transport perfectly centred on the page,
    // play mode + add-to-playlist grouped on the right. The two side columns share the leftover
    // width equally, so the transport stays dead centre no matter how wide the effect name is;
    // the pill only takes its own content width and ellipsizes when a narrow phone runs out of
    // room on its side.
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth(),
    ) {
        Box(
            modifier = Modifier.weight(1f),
            contentAlignment = Alignment.CenterStart,
        ) {
            EffectsPill(
                effect = effect,
                height = sideSize,
                compact = compact,
                onClick = onOpenEffects,
                modifier = Modifier.padding(end = if (compact) 2.dp else 10.dp),
            )
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            BigTransportButton(AppIcons.SkipPrevious, "上一首", if (compact) 40.dp else 50.dp, hasTrack, vm::skipPrevious)
            Spacer(Modifier.width(if (compact) 2.dp else 12.dp))
            PlayPauseBigButton(
                player = player,
                focusRequester = playFocus,
                size = if (compact) 48.dp else 64.dp,
                onClick = vm::togglePlayPause,
            )
            Spacer(Modifier.width(if (compact) 2.dp else 12.dp))
            BigTransportButton(AppIcons.SkipNext, "下一首", if (compact) 40.dp else 50.dp, hasTrack, vm::skipNext)
        }
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.End,
            modifier = Modifier.weight(1f).padding(start = if (compact) 2.dp else 10.dp),
        ) {
            PlayModeButton(player = player, size = sideSize, onClick = onCycleMode)
            Spacer(Modifier.width(if (compact) 2.dp else 8.dp))
            AddToPlaylistIconButton(enabled = hasTrack, size = sideSize, onClick = onAddToPlaylist)
        }
    }
}

@Composable
private fun CircleButton(
    icon: ImageVector,
    description: String,
    size: Dp,
    onClick: () -> Unit,
    enabled: Boolean = true,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        color = if (focused) FocusBg else Color.Black.copy(alpha = 0.25f),
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Color.White.copy(alpha = 0.14f)),
        modifier = Modifier.size(size).focusReturn().onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = description,
                tint = if (enabled) TextMain else TextDim.copy(alpha = 0.45f),
                modifier = Modifier.size(size * 0.52f),
            )
        }
    }
}

/**
 * Icon-only play-mode button (order / repeat-all / repeat-one / shuffle).
 * [glass] = true draws the translucent circle used on the expanded player backdrop;
 * false draws the flat pill used in the bottom player bar.
 */
@Composable
fun PlayModeButton(
    player: PlayerUiState,
    size: Dp,
    onClick: () -> Unit,
    glass: Boolean = true,
) {
    var focused by remember { mutableStateOf(false) }
    val icon: ImageVector
    val label: String
    when {
        player.shuffle -> {
            icon = AppIcons.Shuffle
            label = "随机播放"
        }
        player.repeatMode == Player.REPEAT_MODE_ONE -> {
            icon = AppIcons.RepeatOne
            label = "单曲循环"
        }
        player.repeatMode == Player.REPEAT_MODE_ALL -> {
            icon = AppIcons.Repeat
            label = "列表循环"
        }
        else -> {
            icon = AppIcons.OrderPlay
            label = "顺序播放"
        }
    }
    val active = player.shuffle || player.repeatMode != Player.REPEAT_MODE_OFF
    val shape = if (glass) CircleShape else RoundedCornerShape(12.dp)
    val bg = when {
        glass -> when {
            focused -> FocusBg
            active -> Amber.copy(alpha = 0.20f)
            else -> Color.White.copy(alpha = 0.06f)
        }
        else -> when {
            focused -> Surface2
            active -> AmberSoft
            else -> Color.Transparent
        }
    }
    val borderColor = when {
        focused -> if (active) TextMain else Amber
        active -> Amber.copy(alpha = if (glass) 0.70f else 0.7f)
        else -> if (glass) Color.White.copy(alpha = 0.14f) else Hairline
    }
    val tint = when {
        active -> Amber
        glass -> TextMain.copy(alpha = 0.82f)
        else -> TextDim
    }
    Surface(
        onClick = onClick,
        shape = shape,
        color = bg,
        border = BorderStroke(if (focused) 2.dp else 1.dp, borderColor),
        modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = "播放模式：$label",
                tint = tint,
                modifier = Modifier.size(size * 0.48f),
            )
        }
    }
}

/**
 * Pill-shaped "sound effect" button in the transport row: tuner glyph + the active effect's name
 * (原声 when off) so the user can tell at a glance which effect is applied; tapping opens the
 * effect chooser right on the player page.
 */
@Composable
private fun EffectsPill(
    effect: SoundEffectPreset,
    height: Dp,
    compact: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var focused by remember { mutableStateOf(false) }
    val active = effect.id != SoundEffects.OFF.id
    val tint = if (active) Amber else TextMain.copy(alpha = 0.82f)
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(percent = 50),
        color = when {
            focused -> FocusBg
            active -> Amber.copy(alpha = 0.20f)
            else -> Color.White.copy(alpha = 0.06f)
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> if (active) TextMain else Amber
                active -> Amber.copy(alpha = 0.70f)
                else -> Color.White.copy(alpha = 0.14f)
            },
        ),
        modifier = modifier.height(height).focusReturn().onFocusChanged { focused = it.isFocused },
    ) {
        Row(
            modifier = Modifier.padding(horizontal = if (compact) 7.dp else 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                imageVector = AppIcons.Tune,
                contentDescription = "音效：${effect.name}，点击更换",
                tint = tint,
                modifier = Modifier.size(if (compact) 14.dp else 18.dp),
            )
            Spacer(Modifier.width(if (compact) 3.dp else 6.dp))
            Text(
                effect.name,
                color = if (active) Amber else TextMain.copy(alpha = 0.86f),
                fontSize = if (compact) 11.sp else 13.sp,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                softWrap = false,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.widthIn(max = if (compact) 64.dp else 120.dp),
            )
        }
    }
}

/** Icon-only "like" button shown in the now-playing top bar; lights up when the track is liked. */
@Composable
private fun LikeIconButton(liked: Boolean, enabled: Boolean, size: Dp, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        color = when {
            focused -> FocusBg
            liked -> Amber.copy(alpha = 0.24f)
            else -> Color.Black.copy(alpha = 0.25f)
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> if (liked) TextMain else Amber
                liked -> Amber.copy(alpha = 0.75f)
                else -> Color.White.copy(alpha = 0.14f)
            },
        ),
        modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = if (liked) AppIcons.HeartFilled else AppIcons.Heart,
                contentDescription = when {
                    !enabled -> "喜欢"
                    liked -> "取消喜欢"
                    else -> "喜欢"
                },
                tint = when {
                    !enabled -> TextDim.copy(alpha = 0.45f)
                    liked -> Amber
                    else -> TextMain.copy(alpha = 0.86f)
                },
                modifier = Modifier.size(size * 0.50f),
            )
        }
    }
}

/** Icon-only "add to playlist" button. */
@Composable
private fun AddToPlaylistIconButton(enabled: Boolean, size: Dp, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        color = if (focused) FocusBg else Color.White.copy(alpha = 0.06f),
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            if (focused) Amber else Color.White.copy(alpha = 0.14f),
        ),
        modifier = Modifier.size(size).focusReturn().onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = AppIcons.PlaylistAdd,
                contentDescription = "添加到歌单",
                tint = if (enabled) TextMain.copy(alpha = 0.86f) else TextDim.copy(alpha = 0.45f),
                modifier = Modifier.size(size * 0.50f),
            )
        }
    }
}

@Composable
private fun PlayPauseBigButton(
    player: PlayerUiState,
    focusRequester: FocusRequester,
    size: Dp,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = Amber,
        border = if (focused) BorderStroke(3.dp, TextMain) else null,
        modifier = Modifier.size(size).focusRequester(focusRequester)
            .onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (player.buffering && player.playWhenReady) {
                CircularProgressIndicator(
                    modifier = Modifier.size(size * 0.42f),
                    color = OnAccent,
                    strokeWidth = 3.dp,
                )
            } else {
                Icon(
                    imageVector = if (player.isPlaying) AppIcons.Pause else AppIcons.Play,
                    contentDescription = if (player.isPlaying) "暂停" else "播放",
                    modifier = Modifier.size(size * 0.50f),
                    tint = OnAccent,
                )
            }
        }
    }
}

@Composable
private fun BigTransportButton(
    icon: androidx.compose.ui.graphics.vector.ImageVector,
    description: String,
    size: Dp,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        color = Color.Transparent,
        modifier = Modifier.size(size).focusRing(CircleShape),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                imageVector = icon,
                contentDescription = description,
                modifier = Modifier.size(size * 0.58f),
                tint = if (enabled) TextMain else TextDim.copy(alpha = 0.35f),
            )
        }
    }
}

/**
 * Smooth-scrolls the lyric list so the active line's top sits at [LYRICS_ANCHOR_FRACTION] of the
 * viewport height, keeping the playing line (and its centre) above the vertical middle even for
 * tall wrapped lines or at the very end of the song (the list carries a trailing spacer for that).
 */
private suspend fun keepActiveLineAboveMiddle(listState: LazyListState, lineIndex: Int) {
    val viewport = listState.layoutInfo.viewportSize.height
    if (viewport > 0) {
        // A negative scroll offset places the item below the viewport's top edge.
        val anchorPx = -(viewport * LYRICS_ANCHOR_FRACTION).toInt()
        runCatching { listState.animateScrollToItem(lineIndex, anchorPx) }
    } else {
        runCatching { listState.animateScrollToItem((lineIndex - 2).coerceAtLeast(0)) }
    }
}

@Composable
private fun LyricsPanel(
    lyrics: LyricsState,
    lines: List<LyricLine>,
    synced: Boolean,
    currentLine: Int,
    hasTrack: Boolean,
    listState: LazyListState,
    onRetry: () -> Unit,
    activeSize: Int,
    idleSize: Int,
    modifier: Modifier = Modifier,
) {
    Box(modifier.clipToBounds()) {
        when {
            !hasTrack -> CenterHint("播放歌曲后会在这里显示封面和歌词")
            lyrics is LyricsState.Loading -> Row(
                Modifier.align(Alignment.Center),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                CircularProgressIndicator(
                    color = Amber,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(10.dp))
                Text("正在搜索歌词（QQ音乐 / 酷狗 / 网易云 / LRCLIB）…", color = TextMain.copy(alpha = 0.66f), fontSize = 14.sp)
            }
            lyrics is LyricsState.Missing -> Column(
                Modifier.align(Alignment.Center).padding(horizontal = 8.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Text(
                    lyrics.message,
                    color = TextMain,
                    fontSize = 18.sp,
                    fontWeight = FontWeight.SemiBold,
                    lineHeight = 26.sp,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    "已同时搜索 QQ音乐、酷狗、网易云音乐与 LRCLIB；纯音乐、翻唱或冷门歌曲可能没有收录。音频同目录下放同名 .lrc / .krc 文件也可以显示本地歌词。",
                    color = TextMain.copy(alpha = 0.55f),
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(12.dp))
                var focused by remember { mutableStateOf(false) }
                Surface(
                    onClick = onRetry,
                    shape = RoundedCornerShape(12.dp),
                    color = if (focused) FocusBg else Color.White.copy(alpha = 0.08f),
                    border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Color.White.copy(alpha = 0.16f)),
                    modifier = Modifier.height(42.dp).onFocusChanged { focused = it.isFocused },
                ) {
                    Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
                        Text("重新搜索歌词", color = TextMain, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            lyrics is LyricsState.Ready && lines.isNotEmpty() -> {
                Column(Modifier.fillMaxSize()) {
                    if (!synced) {
                        Text(
                            "纯文本歌词（无时间轴）",
                            color = TextMain.copy(alpha = 0.50f),
                            fontSize = 12.sp,
                            modifier = Modifier.padding(bottom = 4.dp),
                        )
                    }
                    LazyColumn(
                        state = listState,
                        modifier = Modifier.fillMaxWidth().weight(1f),
                        contentPadding = PaddingValues(top = 4.dp, bottom = 18.dp),
                    ) {
                        itemsIndexed(lines) { index, line ->
                            val active = synced && index == currentLine
                            val passed = synced && currentLine >= 0 && index < currentLine
                            Text(
                                line.text.ifBlank { "♪" },
                                color = when {
                                    active -> AmberBright
                                    passed -> TextMain.copy(alpha = 0.42f)
                                    else -> TextMain.copy(alpha = 0.82f)
                                },
                                fontSize = if (active) activeSize.sp else idleSize.sp,
                                lineHeight = if (active) (activeSize + 12).sp else (idleSize + 11).sp,
                                fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                                modifier = Modifier.fillMaxWidth().padding(vertical = if (active) 7.dp else 5.dp),
                            )
                        }
                        if (synced) {
                            // Trailing spacer so even the very last line can scroll up to the
                            // anchor position (keeps the active line above the vertical middle).
                            item(key = "lyrics-tail-spacer") {
                                Spacer(Modifier.fillMaxWidth().fillParentMaxHeight(0.64f))
                            }
                        }
                    }
                }
            }
            else -> CenterHint("未找到这首歌的歌词")
        }
    }
}

@Composable
private fun CenterHint(text: String) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        Text(text, color = TextMain.copy(alpha = 0.55f), fontSize = 14.sp, textAlign = TextAlign.Center)
    }
}

// ------------------------------------------------------------------ queue sheet

@Composable
private fun QueueSheet(
    player: PlayerUiState,
    onClose: () -> Unit,
    onPlayIndex: (Int) -> Unit,
    onAdd: (Track) -> Unit,
) {
    val queue = player.queue
    val listState = rememberLazyListState()
    val closeFocus = remember { FocusRequester() }
    val inputMode = LocalInputModeManager.current.inputMode
    LaunchedEffect(Unit) {
        if (queue.isNotEmpty() && player.currentIndex >= 0) {
            runCatching { listState.scrollToItem((player.currentIndex - 2).coerceAtLeast(0)) }
        }
    }
    // Only keyboard / remote input takes focus: a touch tap must not leave a focus box behind.
    LaunchedEffect(inputMode) {
        if (inputMode != InputMode.Keyboard) return@LaunchedEffect
        delay(140)
        runCatching { closeFocus.requestFocus() }
    }
    Box(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.50f)))
        BoxWithConstraints(Modifier.fillMaxSize()) {
            val panelWidth = minOf(maxWidth * 0.90f, 430.dp)
            Surface(
                shape = RoundedCornerShape(topStart = 24.dp, bottomStart = 24.dp),
                color = Surface1.copy(alpha = 0.98f),
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.10f)),
                modifier = Modifier.align(Alignment.CenterEnd).fillMaxHeight().width(panelWidth),
            ) {
                Column(Modifier.fillMaxSize()) {
                    Row(
                        Modifier.fillMaxWidth().padding(start = 20.dp, end = 14.dp, top = 16.dp, bottom = 12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                "播放列表",
                                color = TextMain,
                                fontSize = 22.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                "${queue.size} 首 · 点击歌曲即可播放",
                                color = TextMain.copy(alpha = 0.55f),
                                fontSize = 12.sp,
                            )
                        }
                        var focused by remember { mutableStateOf(false) }
                        Surface(
                            onClick = onClose,
                            shape = CircleShape,
                            color = if (focused) FocusBg else Color.White.copy(alpha = 0.07f),
                            border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Color.White.copy(alpha = 0.12f)),
                            modifier = Modifier.size(40.dp).focusRequester(closeFocus)
                                .onFocusChanged { focused = it.isFocused },
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Text("×", color = TextMain, fontSize = 24.sp, lineHeight = 24.sp)
                            }
                        }
                    }
                    HorizontalDivider(color = Color.White.copy(alpha = 0.08f))
                    if (queue.isEmpty()) {
                        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                            Text("播放列表是空的", color = TextMain.copy(alpha = 0.55f), fontSize = 14.sp)
                        }
                    } else {
                        LazyColumn(
                            state = listState,
                            modifier = Modifier.fillMaxSize(),
                            contentPadding = PaddingValues(vertical = 6.dp),
                        ) {
                            itemsIndexed(queue, key = { index, t -> "$index|${t.path}" }) { index, track ->
                                QueueRow(
                                    index = index,
                                    track = track,
                                    active = index == player.currentIndex,
                                    onPlay = { onPlayIndex(index) },
                                    onAdd = { onAdd(track) },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun QueueRow(
    index: Int,
    track: Track,
    active: Boolean,
    onPlay: () -> Unit,
    onAdd: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().height(64.dp)
            .background(if (active) Amber.copy(alpha = 0.12f) else Color.Transparent)
            .padding(start = 14.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.width(34.dp), contentAlignment = Alignment.CenterStart) {
            Text(
                if (active) "♫" else "${index + 1}",
                color = if (active) Amber else TextMain.copy(alpha = 0.45f),
                fontSize = if (active) 17.sp else 13.sp,
                fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
            )
        }
        var rowFocused by remember { mutableStateOf(false) }
        Surface(
            onClick = onPlay,
            shape = RoundedCornerShape(10.dp),
            color = if (rowFocused) FocusBg else Color.Transparent,
            border = if (rowFocused) BorderStroke(2.dp, Amber) else null,
            modifier = Modifier.weight(1f).height(54.dp).onFocusChanged { rowFocused = it.isFocused },
        ) {
            Column(Modifier.padding(horizontal = 8.dp), verticalArrangement = Arrangement.Center) {
                Text(
                    track.displayTitle,
                    color = if (active) Amber else TextMain,
                    fontSize = 15.sp,
                    fontWeight = if (active) FontWeight.SemiBold else FontWeight.Normal,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    track.displayArtist,
                    color = TextMain.copy(alpha = 0.52f),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Spacer(Modifier.width(6.dp))
        var addFocused by remember { mutableStateOf(false) }
        Surface(
            onClick = onAdd,
            shape = CircleShape,
            color = if (addFocused) FocusBg else Color.Transparent,
            border = BorderStroke(
                if (addFocused) 2.dp else 1.dp,
                if (addFocused) Amber else Color.White.copy(alpha = 0.20f),
            ),
            modifier = Modifier.size(36.dp).focusReturn().onFocusChanged { addFocused = it.isFocused },
        ) {
            Box(contentAlignment = Alignment.Center) {
                Text("+", color = TextMain, fontSize = 20.sp, lineHeight = 20.sp)
            }
        }
    }
}

// ------------------------------------------------------------------ add to playlist sheet

@Composable
internal fun AddToPlaylistDialog(
    tracks: List<Track>,
    liked: Playlist,
    playlists: List<Playlist>,
    onDismiss: () -> Unit,
    onPick: (Playlist) -> Unit,
    onCreateNew: () -> Unit,
) {
    val firstFocus = remember { FocusRequester() }
    val entries = remember(liked, playlists) { listOf(liked) + playlists }
    val inputMode = LocalInputModeManager.current.inputMode
    LaunchedEffect(entries.size, inputMode) {
        if (inputMode != InputMode.Keyboard) return@LaunchedEffect
        delay(140)
        runCatching { firstFocus.requestFocus() }
    }
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.55f)),
        contentAlignment = Alignment.Center,
    ) {
        BoxWithConstraints {
            val dialogWidth = minOf(maxWidth * 0.86f, 440.dp)
            Surface(
                shape = RoundedCornerShape(22.dp),
                color = Surface1,
                border = BorderStroke(1.dp, Color.White.copy(alpha = 0.12f)),
                modifier = Modifier.width(dialogWidth),
            ) {
                Column(Modifier.padding(18.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text(
                                "选择歌单",
                                color = TextMain,
                                fontSize = 21.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                if (tracks.size == 1) "把「${tracks.first().displayTitle}」添加到…"
                                else "把这 ${tracks.size} 首歌曲添加到…",
                                color = TextMain.copy(alpha = 0.55f),
                                fontSize = 12.sp,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        var focused by remember { mutableStateOf(false) }
                        Surface(
                            onClick = onDismiss,
                            shape = CircleShape,
                            color = if (focused) FocusBg else Color.White.copy(alpha = 0.06f),
                            modifier = Modifier.size(38.dp).onFocusChanged { focused = it.isFocused },
                        ) {
                            Box(contentAlignment = Alignment.Center) {
                                Text("×", color = TextMain, fontSize = 22.sp, lineHeight = 22.sp)
                            }
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    LazyColumn(
                        modifier = Modifier.fillMaxWidth().heightIn(max = 330.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        itemsIndexed(entries, key = { _, p -> p.id }) { index, playlist ->
                            val isLiked = playlist.id == Playlist.ID_LIKED
                            var focused by remember { mutableStateOf(false) }
                            Surface(
                                onClick = { onPick(playlist) },
                                shape = RoundedCornerShape(14.dp),
                                color = if (focused) FocusBg else Surface2,
                                border = BorderStroke(
                                    if (focused) 2.dp else 1.dp,
                                    if (focused) Amber else Color.White.copy(alpha = 0.08f),
                                ),
                                modifier = Modifier.fillMaxWidth().height(64.dp)
                                    .then(if (index == 0) Modifier.focusRequester(firstFocus) else Modifier)
                                    .onFocusChanged { focused = it.isFocused },
                            ) {
                                Row(
                                    Modifier.fillMaxWidth().padding(horizontal = 12.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                ) {
                                    Box(
                                        Modifier.size(42.dp).clip(RoundedCornerShape(12.dp))
                                            .background(AmberSoft),
                                        contentAlignment = Alignment.Center,
                                    ) {
                                        if (isLiked) {
                                            Icon(
                                                imageVector = AppIcons.HeartFilled,
                                                contentDescription = null,
                                                tint = Amber,
                                                modifier = Modifier.size(21.dp),
                                            )
                                        } else {
                                            Text("♫", color = Amber, fontSize = 19.sp, fontWeight = FontWeight.Bold)
                                        }
                                    }
                                    Spacer(Modifier.width(12.dp))
                                    Column(Modifier.weight(1f)) {
                                        Text(
                                            playlist.name,
                                            color = TextMain,
                                            fontSize = 16.sp,
                                            fontWeight = FontWeight.SemiBold,
                                            maxLines = 1,
                                            overflow = TextOverflow.Ellipsis,
                                        )
                                        Text(
                                            if (isLiked) "收藏的歌曲 · ${playlist.tracks.size} 首"
                                            else "${playlist.tracks.size} 首",
                                            color = TextMain.copy(alpha = 0.55f),
                                            fontSize = 12.sp,
                                        )
                                    }
                                    Text("添加", color = Amber, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                                }
                            }
                        }
                        if (playlists.isEmpty()) {
                            item(key = "__no_playlist__") {
                                Text(
                                    "还没有自建歌单，可点下方「新建歌单并添加」",
                                    color = TextMain.copy(alpha = 0.55f),
                                    fontSize = 13.sp,
                                    textAlign = TextAlign.Center,
                                    modifier = Modifier.fillMaxWidth().padding(vertical = 12.dp),
                                )
                            }
                        }
                    }
                    Spacer(Modifier.height(12.dp))
                    var createFocused by remember { mutableStateOf(false) }
                    Surface(
                        onClick = onCreateNew,
                        shape = RoundedCornerShape(14.dp),
                        color = if (createFocused) FocusBg else Amber.copy(alpha = 0.14f),
                        border = BorderStroke(
                            if (createFocused) 2.dp else 1.dp,
                            if (createFocused) Amber else Amber.copy(alpha = 0.45f),
                        ),
                        modifier = Modifier.fillMaxWidth().height(46.dp)
                            .onFocusChanged { createFocused = it.isFocused },
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Text("＋ 新建歌单并添加", color = AmberBright, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                        }
                    }
                }
            }
        }
    }
}

// ------------------------------------------------------------------ sound effect chooser

@Composable
private fun EffectsDialog(
    currentId: String,
    onDismiss: () -> Unit,
    onPick: (String) -> Unit,
) {
    val current = SoundEffects.find(currentId) ?: SoundEffects.OFF
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }
    val inputMode = LocalInputModeManager.current.inputMode
    LaunchedEffect(inputMode) {
        if (inputMode != InputMode.Keyboard) return@LaunchedEffect
        delay(160)
        runCatching { firstFocus.requestFocus() }
    }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.62f)),
        contentAlignment = Alignment.Center,
    ) {
        val maxPanelHeight = maxHeight * 0.88f
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = Surface1,
            border = BorderStroke(1.dp, Color.White.copy(alpha = 0.10f)),
            modifier = Modifier
                .fillMaxWidth(0.92f)
                .widthIn(max = 760.dp)
                .heightIn(max = maxPanelHeight),
        ) {
            Column(Modifier.padding(start = 20.dp, end = 20.dp, top = 16.dp, bottom = 14.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    // Amber emblem mirroring the desktop 音效 panel header (3D 丽音 glyph).
                    Surface(
                        shape = RoundedCornerShape(12.dp),
                        color = Amber.copy(alpha = 0.16f),
                        border = BorderStroke(1.dp, Amber.copy(alpha = 0.30f)),
                        modifier = Modifier.size(42.dp),
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            FxGlyph(id = "3d_plus", size = 26.dp)
                        }
                    }
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text(
                            "选择音效",
                            color = TextMain,
                            fontSize = 20.sp,
                            fontWeight = FontWeight.Bold,
                        )
                        Text(
                            "当前：${current.name} · ${current.desc}",
                            color = TextMain.copy(alpha = 0.58f),
                            fontSize = 12.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    TextButton(onClick = onDismiss) {
                        Text("关闭", color = TextMain.copy(alpha = 0.80f), fontSize = 14.sp)
                    }
                }
                Spacer(Modifier.height(8.dp))
                Column(
                    Modifier.fillMaxWidth().weight(1f, fill = false)
                        .verticalScroll(scrollState).tvDpadScroll(scrollState),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    SoundEffects.all.chunked(2).forEachIndexed { rowIndex, row ->
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            row.forEachIndexed { colIndex, fx ->
                                val isFirst = rowIndex == 0 && colIndex == 0
                                EffectOption(
                                    fx = fx,
                                    selected = fx.id == current.id,
                                    modifier = Modifier.weight(1f).then(
                                        if (isFirst) Modifier.focusRequester(firstFocus) else Modifier,
                                    ),
                                    onClick = { onPick(fx.id) },
                                )
                            }
                            if (row.size == 1) Spacer(Modifier.weight(1f))
                        }
                    }
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "音效由应用内 DSP 实时处理（与桌面版同一套算法），不依赖系统音效组件，选择后立即生效。",
                        color = TextMain.copy(alpha = 0.45f),
                        fontSize = 11.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun EffectOption(
    fx: SoundEffectPreset,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = when {
            focused -> FocusBg
            selected -> Amber.copy(alpha = 0.16f)
            else -> Color.White.copy(alpha = 0.05f)
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> Amber
                selected -> Amber.copy(alpha = 0.65f)
                else -> Color.White.copy(alpha = 0.10f)
            },
        ),
        modifier = modifier.height(66.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Row(
            Modifier.padding(horizontal = 10.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FxGlyph(
                id = fx.id,
                size = 30.dp,
                // 原声单色图标统一用金色着色，与其他预设图标一致。
                tint = Amber.copy(alpha = if (selected) 1f else 0.78f),
            )
            Spacer(Modifier.width(8.dp))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        fx.name,
                        color = if (selected) Amber else TextMain,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        modifier = Modifier.weight(1f, fill = false),
                    )
                    if (selected) {
                        Spacer(Modifier.width(6.dp))
                        Icon(
                            imageVector = AppIcons.Check,
                            contentDescription = "当前音效",
                            tint = Amber,
                            modifier = Modifier.size(14.dp),
                        )
                    }
                }
                Spacer(Modifier.height(2.dp))
                Text(
                    fx.desc,
                    color = TextMain.copy(alpha = 0.55f),
                    fontSize = 11.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

// ------------------------------------------------------------------ helpers

/** Idle time on the now-playing page before it automatically enters full-screen lyrics mode. */
private const val AUTO_IMMERSIVE_MS = 15_000L

/** Shared-preferences flag for the 「自动全屏」 switch on the now-playing page (default on). */
private const val PREF_AUTO_IMMERSIVE = "auto_immersive_fullscreen"

/** 息屏播放 countdown length (seconds) and the tick between two countdown numbers. */
private const val SCREEN_OFF_SECONDS = 5
private const val SCREEN_OFF_COUNTDOWN_MS = 1_000L

/** Finds the hosting Activity from a possibly-wrapped Compose context. */
private tailrec fun Context.findActivity(): Activity? = when (this) {
    is Activity -> this
    is ContextWrapper -> baseContext.findActivity()
    else -> null
}

/** The playing lyric line is anchored at this fraction of the lyrics viewport's height. */
private const val LYRICS_ANCHOR_FRACTION = 0.36f

/** Pause auto-follow after a manual lyric scroll (drag / fling) before snapping back. */
private const val MANUAL_SCROLL_HOLD_MS = 6000L

private data class CoverPalette(val top: Color, val mid: Color, val bottom: Color)

private val DefaultPalette = CoverPalette(
    top = Color(0xFF6B3F22),
    mid = Color(0xFF35210F),
    bottom = Color(0xFF120C08),
)

/** Picks a vivid cover colour (saturation-weighted hue mean) and builds a Kugou-style wash. */
private fun coverPalette(bitmap: ImageBitmap): CoverPalette {
    val bmp = runCatching { bitmap.asAndroidBitmap() }.getOrNull() ?: return DefaultPalette
    val stepX = maxOf(1, bmp.width / 24)
    val stepY = maxOf(1, bmp.height / 24)
    var sumX = 0.0
    var sumY = 0.0
    var sumS = 0.0
    var sumV = 0.0
    var weight = 0.0
    var y = stepY / 2
    while (y < bmp.height) {
        var x = stepX / 2
        while (x < bmp.width) {
            val px = bmp.getPixel(x, y)
            if (((px ushr 24) and 0xFF) > 32) {
                val r = ((px shr 16) and 0xFF) / 255f
                val g = ((px shr 8) and 0xFF) / 255f
                val b = (px and 0xFF) / 255f
                val max = maxOf(r, g, b)
                val min = minOf(r, g, b)
                val v = max
                val s = if (max > 0f) (max - min) / max else 0f
                // Ignore near-black and near-grey pixels: they carry no usable hue.
                if (v >= 0.18f && s >= 0.12f) {
                    val delta = max - min
                    val h = when (max) {
                        r -> 60f * (((g - b) / delta) % 6f)
                        g -> 60f * (((b - r) / delta) + 2f)
                        else -> 60f * (((r - g) / delta) + 4f)
                    }
                    val w = s * v
                    val rad = h * PI / 180.0
                    sumX += w * cos(rad)
                    sumY += w * sin(rad)
                    sumS += s * w
                    sumV += v * w
                    weight += w
                }
            }
            x += stepX
        }
        y += stepY
    }
    if (weight <= 0.0) {
        // Fallback: derive a dull hue from the plain average of the cover.
        val avg = averageRgb(bmp) ?: return DefaultPalette
        return buildPalette(
            hue = avg.first,
            sat = avg.second,
            value = avg.third,
        )
    }
    var hue = atan2(sumY, sumX) * 180.0 / PI
    if (hue < 0) hue += 360.0
    return buildPalette(
        hue = hue.toFloat(),
        sat = (sumS / weight).toFloat(),
        value = (sumV / weight).toFloat(),
    )
}

private fun buildPalette(hue: Float, sat: Float, value: Float): CoverPalette {
    val topSat = sat.coerceIn(0.32f, 0.80f)
    val topVal = (value * 0.85f + 0.16f).coerceIn(0.42f, 0.84f)
    val midVal = (value * 0.52f).coerceIn(0.22f, 0.46f)
    val bottomVal = 0.09f
    return CoverPalette(
        top = hsvToColor(hue, topSat, topVal),
        mid = hsvToColor(hue, (topSat * 0.92f).coerceIn(0.28f, 0.78f), midVal),
        bottom = hsvToColor(hue, (topSat * 0.75f).coerceIn(0.20f, 0.62f), bottomVal),
    )
}

private fun averageRgb(bmp: android.graphics.Bitmap): Triple<Float, Float, Float>? {
    val stepX = maxOf(1, bmp.width / 16)
    val stepY = maxOf(1, bmp.height / 16)
    var r = 0.0
    var g = 0.0
    var b = 0.0
    var n = 0L
    var y = stepY / 2
    while (y < bmp.height) {
        var x = stepX / 2
        while (x < bmp.width) {
            val px = bmp.getPixel(x, y)
            if (((px ushr 24) and 0xFF) > 32) {
                r += ((px shr 16) and 0xFF) / 255.0
                g += ((px shr 8) and 0xFF) / 255.0
                b += (px and 0xFF) / 255.0
                n++
            }
            x += stepX
        }
        y += stepY
    }
    if (n == 0L) return null
    val rf = (r / n).toFloat()
    val gf = (g / n).toFloat()
    val bf = (b / n).toFloat()
    val max = maxOf(rf, gf, bf)
    val min = minOf(rf, gf, bf)
    val delta = max - min
    val s = if (max > 0f) delta / max else 0f
    val h = when {
        delta == 0f -> 28f
        max == rf -> 60f * (((gf - bf) / delta) % 6f)
        max == gf -> 60f * (((bf - rf) / delta) + 2f)
        else -> 60f * (((rf - gf) / delta) + 4f)
    }.let { if (it < 0f) it + 360f else it }
    return Triple(h, s, max)
}

private fun hsvToColor(hue: Float, sat: Float, value: Float): Color {
    val h = ((hue % 360f) + 360f) % 360f
    val c = value * sat
    val hp = h / 60f
    val x = c * (1f - abs(hp % 2f - 1f))
    val m = value - c
    val (r1, g1, b1) = when (hp.toInt()) {
        0 -> Triple(c, x, 0f)
        1 -> Triple(x, c, 0f)
        2 -> Triple(0f, c, x)
        3 -> Triple(0f, x, c)
        4 -> Triple(x, 0f, c)
        else -> Triple(c, 0f, x)
    }
    return Color((r1 + m).coerceIn(0f, 1f), (g1 + m).coerceIn(0f, 1f), (b1 + m).coerceIn(0f, 1f), 1f)
}

/**
 * One-time setup hint shown on TVs / projectors the first time 「息屏播放」 is used before the
 * helper accessibility service is enabled: a black page alone does not turn the projector lamp
 * off. Offers jumping to system accessibility settings, or continuing with the old black-only mode.
 */
@Composable
private fun ScreenOffGuideDialog(
    onActivateAdmin: () -> Unit,
    onOpenSettings: () -> Unit,
    onFallback: () -> Unit,
    onDismiss: () -> Unit,
) {
    val inputMode = LocalInputModeManager.current.inputMode
    val primaryFocus = remember { FocusRequester() }
    LaunchedEffect(inputMode) {
        if (inputMode != InputMode.Keyboard) return@LaunchedEffect
        delay(160)
        runCatching { primaryFocus.requestFocus() }
    }
    Box(
        Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.66f)),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = Surface1,
            border = BorderStroke(1.dp, Color.White.copy(alpha = 0.10f)),
            modifier = Modifier.fillMaxWidth(0.86f).widthIn(max = 700.dp),
        ) {
            Column(Modifier.padding(horizontal = 26.dp, vertical = 22.dp)) {
                Text("让投影真正息屏", color = TextMain, fontSize = 21.sp, fontWeight = FontWeight.Bold)
                Spacer(Modifier.height(10.dp))
                Text(
                    "只显示黑屏时，投影光源还会继续发光。授权「设备管理」后，息屏播放会让设备真正休眠：投影关闭光源，音乐继续播放，按任意键即可唤醒回到播放页。",
                    color = TextMain.copy(alpha = 0.82f),
                    fontSize = 15.sp,
                    lineHeight = 22.sp,
                )
                Spacer(Modifier.height(10.dp))
                Text(
                    "只需授权一次，本应用仅使用「强制锁屏」权限，不改密码、不抹除数据。\n系统里找不到无障碍入口时，用「激活并息屏」即可；能找到时也可以走「去开无障碍」。",
                    color = TextDim,
                    fontSize = 13.sp,
                    lineHeight = 19.sp,
                )
                Spacer(Modifier.height(18.dp))
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.End,
                ) {
                    TextButton(onClick = onDismiss) {
                        Text("取消", color = TextDim, fontSize = 14.sp)
                    }
                    TextButton(onClick = onFallback) {
                        Text("仅黑屏播放", color = TextDim, fontSize = 14.sp)
                    }
                    Spacer(Modifier.width(4.dp))
                    Surface(
                        onClick = onOpenSettings,
                        shape = RoundedCornerShape(12.dp),
                        color = Surface2,
                        border = BorderStroke(1.dp, Hairline),
                        modifier = Modifier.focusRing(RoundedCornerShape(12.dp), color = Amber),
                    ) {
                        Text(
                            "去开无障碍",
                            color = TextMain,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                        )
                    }
                    Spacer(Modifier.width(10.dp))
                    Surface(
                        onClick = onActivateAdmin,
                        shape = RoundedCornerShape(12.dp),
                        color = Amber,
                        modifier = Modifier.focusRequester(primaryFocus)
                            .focusRing(RoundedCornerShape(12.dp), color = AmberBright),
                    ) {
                        Text(
                            "激活并息屏",
                            color = OnAccent,
                            fontSize = 14.sp,
                            fontWeight = FontWeight.SemiBold,
                            modifier = Modifier.padding(horizontal = 20.dp, vertical = 10.dp),
                        )
                    }
                }
            }
        }
    }
}
