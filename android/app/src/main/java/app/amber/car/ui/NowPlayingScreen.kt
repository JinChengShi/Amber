package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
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
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.media3.common.Player
import app.amber.car.data.CoverArt
import app.amber.car.data.formatTime
import app.amber.car.lyrics.LyricLine
import app.amber.car.lyrics.LyricsRepository
import app.amber.car.lyrics.LyricsState
import app.amber.car.playback.PlayerUiState
import app.amber.car.playback.PlayerViewModel
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Expanded 「正在播放」 page: large cover art, transport controls and a synced lyrics panel with
 * online lookup (LRCLIB) plus local `.lrc` support. Opened by clicking the mini player bar.
 */
@Composable
fun NowPlayingScreen(player: PlayerUiState, vm: PlayerViewModel, onBack: () -> Unit) {
    val context = LocalContext.current
    val tv = LocalTvMode.current
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    val path = player.currentPath

    val cover by produceState<ImageBitmap?>(initialValue = null, path) {
        value = if (path.isNullOrBlank()) null else withContext(Dispatchers.IO) {
            CoverArt.load(context, path)?.asImageBitmap()
        }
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

    val playFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(220)
            runCatching { playFocus.requestFocus() }
        }
    }

    Column(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)
            .tvDpadLazyScroll(listState),
    ) {
        // Header
        Row(
            Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 14.dp, bottom = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Surface(
                onClick = onBack,
                shape = CircleShape,
                color = Surface2,
                modifier = Modifier.size(52.dp).focusRing(CircleShape),
            ) {
                Box(contentAlignment = Alignment.Center) {
                    Text("←", color = TextMain, fontSize = 26.sp, lineHeight = 30.sp)
                }
            }
            Spacer(Modifier.width(16.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    "正在播放",
                    style = MaterialTheme.typography.titleLarge,
                    color = TextMain,
                    lineHeight = 30.sp,
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    if (hasTrack) "封面与歌词 · 在线歌词自动匹配" else "从歌单里选一首歌开始播放",
                    color = TextDim,
                    fontSize = 14.sp,
                    lineHeight = 20.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(color = Hairline)

        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val wide = maxWidth >= 720.dp
            val boxW = maxWidth
            val boxH = maxHeight
            if (wide) {
                Row(Modifier.fillMaxSize().padding(horizontal = 24.dp, vertical = 14.dp)) {
                    val coverSize = maxOf(120.dp, minOf(340.dp, boxH * 0.46f, boxW * 0.28f))
                    PlayerSide(
                        player = player,
                        cover = cover,
                        coverSize = coverSize,
                        vm = vm,
                        playFocus = playFocus,
                        modifier = Modifier.width(380.dp).fillMaxHeight(),
                    )
                    Spacer(Modifier.width(24.dp))
                    Surface(
                        shape = RoundedCornerShape(18.dp),
                        color = Surface1,
                        border = BorderStroke(1.dp, Hairline),
                        modifier = Modifier.weight(1f).fillMaxHeight(),
                    ) {
                        LyricsPanel(
                            lyrics = lyrics,
                            lines = doc?.lines.orEmpty(),
                            synced = doc?.synced == true,
                            currentLine = currentLine,
                            hasTrack = hasTrack,
                            listState = listState,
                            onRetry = { retry++ },
                            modifier = Modifier.fillMaxSize(),
                        )
                    }
                }
            } else {
                Column(Modifier.fillMaxSize().padding(horizontal = 20.dp, vertical = 10.dp)) {
                    val coverSize = maxOf(96.dp, minOf(190.dp, boxH * 0.30f))
                    PlayerSide(
                        player = player,
                        cover = cover,
                        coverSize = coverSize,
                        vm = vm,
                        playFocus = playFocus,
                        modifier = Modifier.fillMaxWidth(),
                    )
                    Spacer(Modifier.height(10.dp))
                    Surface(
                        shape = RoundedCornerShape(16.dp),
                        color = Surface1,
                        border = BorderStroke(1.dp, Hairline),
                        modifier = Modifier.fillMaxWidth().weight(1f),
                    ) {
                        LyricsPanel(
                            lyrics = lyrics,
                            lines = doc?.lines.orEmpty(),
                            synced = doc?.synced == true,
                            currentLine = currentLine,
                            hasTrack = hasTrack,
                            listState = listState,
                            onRetry = { retry++ },
                            modifier = Modifier.fillMaxSize(),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun PlayerSide(
    player: PlayerUiState,
    cover: ImageBitmap?,
    coverSize: Dp,
    vm: PlayerViewModel,
    playFocus: FocusRequester,
    modifier: Modifier = Modifier,
) {
    val hasTrack = player.hasQueue && player.title.isNotBlank()
    var dragMs by remember { mutableStateOf<Float?>(null) }
    LaunchedEffect(player.currentPath) { dragMs = null }
    val density = LocalDensity.current

    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Surface(
            shape = RoundedCornerShape(22.dp),
            color = AmberSoft,
            border = BorderStroke(1.dp, Hairline),
            modifier = Modifier.size(coverSize),
        ) {
            if (cover != null) {
                Image(
                    bitmap = cover,
                    contentDescription = "专辑封面",
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize().clip(RoundedCornerShape(22.dp)),
                )
            } else {
                Box(contentAlignment = Alignment.Center) {
                    Text(
                        "♪",
                        color = Amber.copy(alpha = 0.85f),
                        fontSize = with(density) { (coverSize.value * 0.36f).sp },
                        fontWeight = FontWeight.Bold,
                    )
                }
            }
        }
        Spacer(Modifier.height(14.dp))
        Text(
            if (hasTrack) player.title else "未在播放",
            style = MaterialTheme.typography.titleLarge,
            color = if (hasTrack) TextMain else TextDim,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            lineHeight = 28.sp,
        )
        Spacer(Modifier.height(4.dp))
        val sub = buildString {
            append(player.artist.ifBlank { if (hasTrack) "未知艺人" else "选择一个歌单，开始播放" })
            if (player.album.isNotBlank()) append(" · ").append(player.album)
        }
        Text(
            sub,
            color = TextDim,
            fontSize = 14.sp,
            lineHeight = 20.sp,
            textAlign = TextAlign.Center,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(12.dp))

        // Progress
        val dur = player.durationMs.coerceAtLeast(0L)
        val shownPos = (dragMs?.toLong() ?: player.positionMs).coerceIn(0L, if (dur > 0) dur else 0L)
        Row(verticalAlignment = Alignment.CenterVertically, modifier = Modifier.fillMaxWidth()) {
            Text(
                formatTime(shownPos),
                fontSize = 12.sp,
                color = TextDim,
                modifier = Modifier.width(46.dp),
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
                modifier = Modifier.weight(1f).height(32.dp).focusRing(RoundedCornerShape(12.dp)),
                colors = SliderDefaults.colors(
                    thumbColor = Amber,
                    activeTrackColor = Amber,
                    inactiveTrackColor = Hairline,
                    disabledThumbColor = Amber.copy(alpha = 0.4f),
                    disabledActiveTrackColor = Amber.copy(alpha = 0.3f),
                    disabledInactiveTrackColor = Hairline.copy(alpha = 0.6f),
                ),
            )
            Text(
                formatTime(dur),
                fontSize = 12.sp,
                color = TextDim,
                textAlign = TextAlign.End,
                modifier = Modifier.width(46.dp),
            )
        }
        Spacer(Modifier.height(6.dp))

        // Transport controls
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
            modifier = Modifier.fillMaxWidth(),
        ) {
            val modeLabel = when {
                player.shuffle -> "随机播放"
                player.repeatMode == Player.REPEAT_MODE_ONE -> "单曲循环"
                player.repeatMode == Player.REPEAT_MODE_ALL -> "列表循环"
                else -> "顺序播放"
            }
            ModeChip(
                label = modeLabel,
                active = player.shuffle || player.repeatMode != Player.REPEAT_MODE_OFF,
                onClick = vm::cyclePlayMode,
            )
            Spacer(Modifier.width(10.dp))
            BigTransportButton(AppIcons.SkipPrevious, "上一首", 52.dp, hasTrack, vm::skipPrevious)
            Spacer(Modifier.width(8.dp))
            PlayPauseBigButton(
                player = player,
                focusRequester = playFocus,
                onClick = vm::togglePlayPause,
            )
            Spacer(Modifier.width(8.dp))
            BigTransportButton(AppIcons.SkipNext, "下一首", 52.dp, hasTrack, vm::skipNext)
        }
    }
}

@Composable
private fun ModeChip(label: String, active: Boolean, onClick: () -> Unit) {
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
        modifier = Modifier.height(42.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 10.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 12.sp,
                fontWeight = FontWeight.Medium,
                color = if (active) Amber else TextDim,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun PlayPauseBigButton(
    player: PlayerUiState,
    focusRequester: FocusRequester,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = CircleShape,
        color = Amber,
        border = if (focused) BorderStroke(3.dp, TextMain) else null,
        modifier = Modifier.size(64.dp).focusRequester(focusRequester)
            .onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            if (player.buffering && player.playWhenReady) {
                CircularProgressIndicator(
                    modifier = Modifier.size(26.dp),
                    color = OnAccent,
                    strokeWidth = 3.dp,
                )
            } else {
                Icon(
                    imageVector = if (player.isPlaying) AppIcons.Pause else AppIcons.Play,
                    contentDescription = if (player.isPlaying) "暂停" else "播放",
                    modifier = Modifier.size(32.dp),
                    tint = OnAccent,
                )
            }
        }
    }
}

@Composable
private fun BigTransportButton(
    icon: ImageVector,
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
                modifier = Modifier.size(30.dp),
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
    listState: androidx.compose.foundation.lazy.LazyListState,
    onRetry: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier.padding(horizontal = 20.dp, vertical = 16.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(
                "歌词",
                style = MaterialTheme.typography.titleMedium,
                color = TextMain,
                lineHeight = 26.sp,
            )
            Spacer(Modifier.width(10.dp))
            val badge = when (lyrics) {
                is LyricsState.Ready -> lyrics.source
                LyricsState.Loading -> "正在搜索在线歌词…"
                is LyricsState.Missing -> "在线歌词未找到"
                LyricsState.Idle -> if (hasTrack) "" else "暂无播放"
            }
            if (badge.isNotBlank()) {
                Text(
                    badge,
                    color = TextDim,
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Spacer(Modifier.height(10.dp))
        when {
            !hasTrack -> CenterHint("播放歌曲后会在这里显示封面和歌词")
            lyrics is LyricsState.Loading -> Row(verticalAlignment = Alignment.CenterVertically) {
                CircularProgressIndicator(
                    color = Amber,
                    strokeWidth = 2.dp,
                    modifier = Modifier.size(20.dp),
                )
                Spacer(Modifier.width(10.dp))
                Text("正在获取在线歌词…", color = TextDim, fontSize = 14.sp)
            }
            lyrics is LyricsState.Missing -> Column(
                Modifier.fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                Spacer(Modifier.height(20.dp))
                Text(
                    lyrics.message,
                    color = TextMain,
                    fontSize = 15.sp,
                    lineHeight = 22.sp,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    "歌词来自在线歌词库（LRCLIB），需要联网；纯音乐、翻唱或冷门歌曲可能没有收录。音频同目录下放同名 .lrc 文件也可以显示本地歌词。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                    textAlign = TextAlign.Center,
                )
                Spacer(Modifier.height(14.dp))
                Surface(
                    onClick = onRetry,
                    shape = RoundedCornerShape(12.dp),
                    color = Surface2,
                    border = BorderStroke(1.dp, Hairline),
                    modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
                ) {
                    Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
                        Text("重新搜索歌词", color = TextMain, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
            lyrics is LyricsState.Ready && lines.isNotEmpty() -> {
                if (!synced) {
                    Text(
                        "纯文本歌词（无时间轴）",
                        color = TextDim,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(bottom = 6.dp),
                    )
                }
                LazyColumn(
                    state = listState,
                    modifier = Modifier.fillMaxWidth().weight(1f),
                    contentPadding = PaddingValues(bottom = 24.dp),
                ) {
                    itemsIndexed(lines) { index, line ->
                        val active = synced && index == currentLine
                        val passed = synced && currentLine >= 0 && index < currentLine
                        Text(
                            line.text.ifBlank { "♪" },
                            color = when {
                                active -> Amber
                                passed -> TextDim.copy(alpha = 0.75f)
                                else -> TextMain
                            },
                            fontSize = if (active) 19.sp else 16.sp,
                            lineHeight = if (active) 28.sp else 26.sp,
                            fontWeight = if (active) FontWeight.Bold else FontWeight.Normal,
                            modifier = Modifier.fillMaxWidth().padding(vertical = 6.dp),
                        )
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
        Text(text, color = TextDim, fontSize = 14.sp, textAlign = TextAlign.Center)
    }
}
