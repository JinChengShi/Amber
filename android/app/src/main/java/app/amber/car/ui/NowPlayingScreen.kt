package app.amber.car.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.blur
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
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.media3.common.Player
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
fun NowPlayingScreen(player: PlayerUiState, vm: PlayerViewModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val library by vm.library.collectAsStateWithLifecycle()
    val userPlaylists = library.playlists.filter { it.kind == PlaylistKind.USER }
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    val path = player.currentPath
    val currentTrack = player.queue.getOrNull(player.currentIndex)
        ?: if (hasTrack) Track(path.orEmpty(), player.title, player.artist, player.album, player.durationMs) else null

    val cover by produceState<ImageBitmap?>(initialValue = null, path) {
        value = if (path.isNullOrBlank()) null else withContext(Dispatchers.IO) {
            CoverArt.load(context, path)?.asImageBitmap()
        }
    }
    var tint by remember { mutableStateOf(Color(0xFF3A2A1E)) }
    LaunchedEffect(cover) {
        val bmp = cover
        tint = if (bmp != null) withContext(Dispatchers.Default) { averageColor(bmp) } else Color(0xFF3A2A1E)
    }

    val trackKey = listOf(
        path.orEmpty(), player.title, player.artist, player.album, player.durationMs.toString(),
    ).joinToString("|")
    var lyrics by remember(trackKey) { mutableStateOf<LyricsState>(LyricsState.Idle) }
    var retry by remember(trackKey) { mutableStateOf(0) }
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
            )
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
    LaunchedEffect(trackKey, doc) {
        if (doc != null) runCatching { listState.scrollToItem(0) }
    }
    LaunchedEffect(listState) {
        snapshotFlow { listState.isScrollInProgress }.collect { scrolling ->
            if (scrolling) holdUntil = System.currentTimeMillis() + 6000L
        }
    }
    LaunchedEffect(currentLine, doc) {
        if (doc?.synced == true && currentLine >= 0 && System.currentTimeMillis() >= holdUntil) {
            runCatching { listState.animateScrollToItem((currentLine - 2).coerceAtLeast(0)) }
        }
    }

    var showQueue by remember { mutableStateOf(false) }
    var addTarget by remember { mutableStateOf<Track?>(null) }
    var createFor by remember { mutableStateOf<Track?>(null) }
    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(notice) {
        if (notice != null) {
            delay(2200)
            notice = null
        }
    }

    BackHandler(enabled = createFor != null) { createFor = null }
    BackHandler(enabled = createFor == null && addTarget != null) { addTarget = null }
    BackHandler(enabled = createFor == null && addTarget == null && showQueue) { showQueue = false }

    val playFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        delay(220)
        runCatching { playFocus.requestFocus() }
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

    Box(Modifier.fillMaxSize().background(Ink)) {
        // Dynamic backdrop: colour wash from the cover + enlarged blurred copy + dark gradient.
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    listOf(
                        mix(tint, Color.Black, 0.50f),
                        mix(tint, Ink, 0.72f),
                        Ink,
                    ),
                ),
            ),
        )
        if (cover != null) {
            Image(
                bitmap = cover!!,
                contentDescription = null,
                contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize().blur(56.dp).graphicsLayer { alpha = 0.30f },
            )
        }
        Box(
            Modifier.fillMaxSize().background(
                Brush.verticalGradient(
                    listOf(
                        Color.Black.copy(alpha = 0.18f),
                        Ink.copy(alpha = 0.62f),
                        Ink.copy(alpha = 0.88f),
                    ),
                ),
            ),
        )

        BoxWithConstraints(Modifier.fillMaxSize()) {
            val wide = maxWidth >= 760.dp
            if (wide) {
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
                    onOpenQueue = { showQueue = true },
                    onCycleMode = onCycleMode,
                    onAddToPlaylist = { currentTrack?.let { addTarget = it } },
                    onRetry = { retry++ },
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
                    onOpenQueue = { showQueue = true },
                    onCycleMode = onCycleMode,
                    onAddToPlaylist = { currentTrack?.let { addTarget = it } },
                    onRetry = { retry++ },
                    vm = vm,
                )
            }
        }

        if (showQueue) {
            QueueSheet(
                player = player,
                onClose = { showQueue = false },
                onPlayIndex = { index ->
                    vm.playQueueIndex(index)
                    showQueue = false
                },
                onAdd = { addTarget = it },
            )
        }

        addTarget?.let { target ->
            AddToPlaylistDialog(
                track = target,
                playlists = userPlaylists,
                onDismiss = { addTarget = null },
                onPick = { playlist ->
                    val exists = playlist.tracks.any { it.path == target.path }
                    notice = if (exists) "「${playlist.name}」里已经有这首歌了"
                    else "已添加到歌单「${playlist.name}」"
                    vm.addTrackToPlaylist(playlist.id, target)
                    addTarget = null
                },
                onCreateNew = {
                    addTarget = null
                    createFor = target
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
    }

    createFor?.let { target ->
        CreatePlaylistDialog(
            onDismiss = { createFor = null },
            onCreate = { name ->
                createFor = null
                vm.createPlaylist(name) { id ->
                    vm.addTrackToPlaylist(id, target)
                    notice = "已添加到新歌单「${name.trim()}」"
                }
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
    onAddToPlaylist: () -> Unit,
    onRetry: () -> Unit,
    vm: PlayerViewModel,
) {
    Column(
        Modifier.fillMaxSize().padding(start = 36.dp, end = 32.dp, top = 18.dp, bottom = 16.dp)
            .clipToBounds(),
    ) {
        PlayerTopBar(
            hasTrack = hasTrack,
            queueSize = player.queue.size,
            onBack = onBack,
            onOpenQueue = onOpenQueue,
        )
        Spacer(Modifier.height(8.dp))
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val discSize = minOf(maxHeight * 0.82f, maxWidth * 0.34f).coerceIn(200.dp, 420.dp)
            val rotation = if (hasTrack) ((player.positionMs % 42000L) / 42000f) * 360f else 0f
            Row(Modifier.fillMaxSize()) {
                Column(Modifier.weight(1f).fillMaxHeight()) {
                    TrackHeader(
                        player = player,
                        hasTrack = hasTrack,
                        lyrics = lyrics,
                        titleSize = 32,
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
                    Spacer(Modifier.height(6.dp))
                    ProgressRow(player = player, vm = vm)
                    Spacer(Modifier.height(8.dp))
                    ControlsRow(
                        player = player,
                        vm = vm,
                        playFocus = playFocus,
                        onCycleMode = onCycleMode,
                        onAddToPlaylist = onAddToPlaylist,
                        hasTrack = hasTrack,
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
                        rotationDeg = rotation,
                    )
                }
            }
        }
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
    onAddToPlaylist: () -> Unit,
    onRetry: () -> Unit,
    vm: PlayerViewModel,
) {
    Column(
        Modifier.fillMaxSize().padding(horizontal = 18.dp, vertical = 12.dp).clipToBounds(),
    ) {
        PlayerTopBar(
            hasTrack = hasTrack,
            queueSize = player.queue.size,
            onBack = onBack,
            onOpenQueue = onOpenQueue,
        )
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                TrackHeader(
                    player = player,
                    hasTrack = hasTrack,
                    lyrics = lyrics,
                    titleSize = 24,
                )
            }
            Spacer(Modifier.width(10.dp))
            val rotation = if (hasTrack) ((player.positionMs % 42000L) / 42000f) * 360f else 0f
            VinylDisc(cover = cover, size = 124.dp, rotationDeg = rotation)
        }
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
        Spacer(Modifier.height(4.dp))
        ProgressRow(player = player, vm = vm)
        Spacer(Modifier.height(4.dp))
        ControlsRow(
            player = player,
            vm = vm,
            playFocus = playFocus,
            onCycleMode = onCycleMode,
            onAddToPlaylist = onAddToPlaylist,
            hasTrack = hasTrack,
            compact = true,
        )
    }
}

@Composable
private fun PlayerTopBar(
    hasTrack: Boolean,
    queueSize: Int,
    onBack: () -> Unit,
    onOpenQueue: () -> Unit,
) {
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        CircleButton("←", "返回", 46.dp, onBack)
        Spacer(Modifier.width(12.dp))
        Text(
            "正在播放",
            color = TextMain.copy(alpha = 0.72f),
            fontSize = 15.sp,
            fontWeight = FontWeight.Medium,
        )
        Spacer(Modifier.weight(1f))
        var focused by remember { mutableStateOf(false) }
        Surface(
            onClick = onOpenQueue,
            enabled = hasTrack,
            shape = RoundedCornerShape(22.dp),
            color = if (focused) FocusBg else Color.Black.copy(alpha = 0.25f),
            border = BorderStroke(1.dp, if (focused) Amber else Color.White.copy(alpha = 0.14f)),
            modifier = Modifier.height(44.dp).onFocusChanged { focused = it.isFocused },
        ) {
            Row(
                Modifier.padding(horizontal = 16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("≡", color = if (hasTrack) TextMain else TextDim, fontSize = 19.sp)
                Spacer(Modifier.width(8.dp))
                Text(
                    if (queueSize > 0) "播放列表 $queueSize" else "播放列表",
                    color = if (hasTrack) TextMain else TextDim,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.Medium,
                )
            }
        }
    }
}

@Composable
private fun TrackHeader(
    player: PlayerUiState,
    hasTrack: Boolean,
    lyrics: LyricsState,
    titleSize: Int,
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
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                val isMedia = player.currentPath?.startsWith("content://") == true
                TagChip(if (isMedia) "媒体库歌曲" else "本地歌曲")
                when (lyrics) {
                    is LyricsState.Ready -> TagChip(lyrics.source)
                    LyricsState.Loading -> TagChip("正在匹配歌词…")
                    is LyricsState.Missing -> TagChip("暂无歌词")
                    LyricsState.Idle -> Unit
                }
            }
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
private fun VinylDisc(cover: ImageBitmap?, size: Dp, rotationDeg: Float) {
    Box(Modifier.size(size), contentAlignment = Alignment.Center) {
        Canvas(
            Modifier.fillMaxSize().graphicsLayer { rotationZ = rotationDeg },
        ) {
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

@Composable
private fun ProgressRow(player: PlayerUiState, vm: PlayerViewModel) {
    var dragMs by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(player.currentPath) { dragMs = null }
    val dur = player.durationMs.coerceAtLeast(0L)
    val shownPos = (dragMs?.toLong() ?: player.positionMs).coerceIn(0L, if (dur > 0) dur else 0L)
    Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
        Text(
            formatTime(shownPos),
            fontSize = 12.sp,
            color = TextMain.copy(alpha = 0.62f),
            modifier = Modifier.width(44.dp),
        )
        val sliderValue = if (dur > 0) {
            (dragMs ?: player.positionMs.toFloat()).coerceIn(0f, dur.toFloat())
        } else {
            0f
        }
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
            modifier = Modifier.weight(1f).height(28.dp).focusRing(RoundedCornerShape(12.dp)),
            colors = SliderDefaults.colors(
                thumbColor = Amber,
                activeTrackColor = Amber,
                inactiveTrackColor = Color.White.copy(alpha = 0.18f),
                disabledThumbColor = Amber.copy(alpha = 0.4f),
                disabledActiveTrackColor = Amber.copy(alpha = 0.3f),
                disabledInactiveTrackColor = Color.White.copy(alpha = 0.10f),
            ),
        )
        Text(
            formatTime(dur),
            fontSize = 12.sp,
            color = TextMain.copy(alpha = 0.62f),
            textAlign = TextAlign.End,
            modifier = Modifier.width(44.dp),
        )
    }
}

@Composable
private fun ControlsRow(
    player: PlayerUiState,
    vm: PlayerViewModel,
    playFocus: FocusRequester,
    onCycleMode: () -> Unit,
    onAddToPlaylist: () -> Unit,
    hasTrack: Boolean,
    compact: Boolean = false,
) {
    val sideSize = if (compact) 42.dp else 46.dp
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.fillMaxWidth(),
    ) {
        PlayModeButton(player = player, size = sideSize, onClick = onCycleMode)
        Spacer(Modifier.weight(1f))
        BigTransportButton(AppIcons.SkipPrevious, "上一首", if (compact) 46.dp else 50.dp, hasTrack, vm::skipPrevious)
        Spacer(Modifier.width(if (compact) 8.dp else 12.dp))
        PlayPauseBigButton(
            player = player,
            focusRequester = playFocus,
            size = if (compact) 56.dp else 64.dp,
            onClick = vm::togglePlayPause,
        )
        Spacer(Modifier.width(if (compact) 8.dp else 12.dp))
        BigTransportButton(AppIcons.SkipNext, "下一首", if (compact) 46.dp else 50.dp, hasTrack, vm::skipNext)
        Spacer(Modifier.weight(1f))
        AddToPlaylistIconButton(enabled = hasTrack, size = sideSize, onClick = onAddToPlaylist)
    }
}

@Composable
private fun CircleButton(label: String, description: String, size: Dp, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = if (focused) FocusBg else Color.Black.copy(alpha = 0.25f),
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Color.White.copy(alpha = 0.14f)),
        modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(label, color = TextMain, fontSize = 24.sp, lineHeight = 26.sp)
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
        modifier = Modifier.size(size).onFocusChanged { focused = it.isFocused },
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
    LaunchedEffect(Unit) {
        if (queue.isNotEmpty() && player.currentIndex >= 0) {
            runCatching { listState.scrollToItem((player.currentIndex - 2).coerceAtLeast(0)) }
        }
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
                    track.title,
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
            modifier = Modifier.size(36.dp).onFocusChanged { addFocused = it.isFocused },
        ) {
            Box(contentAlignment = Alignment.Center) {
                Text("+", color = TextMain, fontSize = 20.sp, lineHeight = 20.sp)
            }
        }
    }
}

// ------------------------------------------------------------------ add to playlist sheet

@Composable
private fun AddToPlaylistDialog(
    track: Track,
    playlists: List<Playlist>,
    onDismiss: () -> Unit,
    onPick: (Playlist) -> Unit,
    onCreateNew: () -> Unit,
) {
    val firstFocus = remember { FocusRequester() }
    LaunchedEffect(playlists.size) {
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
                                "把「${track.title}」添加到…",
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
                    if (playlists.isEmpty()) {
                        Box(
                            Modifier.fillMaxWidth().height(110.dp),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text(
                                "还没有自建歌单\n点下方按钮新建一个并添加这首歌",
                                color = TextMain.copy(alpha = 0.55f),
                                fontSize = 13.sp,
                                lineHeight = 20.sp,
                                textAlign = TextAlign.Center,
                            )
                        }
                    } else {
                        LazyColumn(
                            modifier = Modifier.fillMaxWidth().heightIn(max = 330.dp),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            itemsIndexed(playlists, key = { _, p -> p.id }) { index, playlist ->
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
                                            Text("♫", color = Amber, fontSize = 19.sp, fontWeight = FontWeight.Bold)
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
                                                "${playlist.tracks.size} 首",
                                                color = TextMain.copy(alpha = 0.55f),
                                                fontSize = 12.sp,
                                            )
                                        }
                                        Text("添加", color = Amber, fontSize = 13.sp, fontWeight = FontWeight.Medium)
                                    }
                                }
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

// ------------------------------------------------------------------ helpers

private fun mix(a: Color, b: Color, fraction: Float): Color = Color(
    red = a.red + (b.red - a.red) * fraction,
    green = a.green + (b.green - a.green) * fraction,
    blue = a.blue + (b.blue - a.blue) * fraction,
    alpha = 1f,
)

private fun averageColor(bitmap: ImageBitmap): Color {
    val bmp = runCatching { bitmap.asAndroidBitmap() }.getOrNull() ?: return Color(0xFF3A2A1E)
    val stepX = maxOf(1, bmp.width / 16)
    val stepY = maxOf(1, bmp.height / 16)
    var r = 0L
    var g = 0L
    var b = 0L
    var n = 0L
    var y = stepY / 2
    while (y < bmp.height) {
        var x = stepX / 2
        while (x < bmp.width) {
            val px = bmp.getPixel(x, y)
            val alpha = (px ushr 24) and 0xFF
            if (alpha > 32) {
                r += (px shr 16) and 0xFF
                g += (px shr 8) and 0xFF
                b += px and 0xFF
                n++
            }
            x += stepX
        }
        y += stepY
    }
    if (n == 0L) return Color(0xFF3A2A1E)
    return Color(
        red = (r / n).toFloat() / 255f,
        green = (g / n).toFloat() / 255f,
        blue = (b / n).toFloat() / 255f,
        alpha = 1f,
    )
}
