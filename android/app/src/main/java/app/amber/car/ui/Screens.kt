package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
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
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import app.amber.car.R
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.Track
import app.amber.car.data.formatTime
import app.amber.car.data.formatTotalDuration
import app.amber.car.playback.PlayerUiState

@Composable
fun PermissionScreen(
    supportsRestricted: Boolean,
    onRequestAllFiles: () -> Unit,
    onRestricted: () -> Unit,
    onRecheck: () -> Unit,
) {
    val tv = LocalTvMode.current
    val primaryFocus = remember { FocusRequester() }
    val scrollState = rememberScrollState()
    // On Android TV the all-files screen is usually missing, so restricted mode leads there.
    val tvFirst = supportsRestricted && tv
    LaunchedEffect(tv, supportsRestricted) {
        if (tv) {
            delay(200)
            runCatching { primaryFocus.requestFocus() }
        }
    }
    BoxWithConstraints(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background),
    ) {
        val viewportHeight = maxHeight
        Column(
            Modifier.fillMaxWidth()
                .verticalScroll(scrollState)
                .tvDpadScroll(scrollState)
                .heightIn(min = viewportHeight)
                .padding(horizontal = 32.dp, vertical = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.Center,
        ) {
            Image(painterResource(R.mipmap.ic_launcher), contentDescription = null, modifier = Modifier.size(56.dp))
            Spacer(Modifier.height(8.dp))
            Text("琥珀 Amber · 车机 / 电视版", style = MaterialTheme.typography.headlineSmall, color = TextMain)
            Spacer(Modifier.height(2.dp))
            Text("把歌单放进电视、投影或车上，稳定地放歌", color = TextDim, fontSize = 16.sp)
            Spacer(Modifier.height(12.dp))
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = Surface1,
                border = BorderStroke(1.dp, Hairline),
                modifier = Modifier.widthIn(max = 680.dp),
            ) {
                Column(Modifier.padding(20.dp)) {
                    Text("需要文件访问权限", style = MaterialTheme.typography.titleMedium, color = Amber)
                    Spacer(Modifier.height(8.dp))
                    Text(
                        if (tvFirst) {
                            "读取本机与 U 盘里的音乐。许可证完全离线校验；只有在线歌词需要联网，不上传本地文件。"
                        } else {
                            "读取本机、U 盘与存储卡里的音频和歌单（.m3u / .m3u8）。许可证完全离线校验；只有在线歌词需要联网，不上传本地文件。"
                        },
                        color = TextMain,
                        fontSize = 16.sp,
                        lineHeight = 23.sp,
                    )
                    Spacer(Modifier.height(8.dp))
                    Text(
                        when {
                            !supportsRestricted -> "在系统弹窗中允许访问存储即可开始。"
                            tvFirst -> "电视 / 投影请选「使用电视模式继续」：读取系统媒体库里的歌曲，歌单点「导入歌单」选择 .m3u8 文件。"
                            else -> "「授予全部文件权限」可自动发现本机与 U 盘里的歌曲和歌单；若系统没有这个开关（部分电视 / 投影），可选「受限模式」。"
                        },
                        color = TextDim,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                    )
                }
            }
            Spacer(Modifier.height(12.dp))
            if (!supportsRestricted) {
                Button(
                    onClick = onRequestAllFiles,
                    modifier = Modifier
                        .height(56.dp)
                        .widthIn(min = 280.dp)
                        .focusRequester(primaryFocus)
                        .focusRing(RoundedCornerShape(16.dp), color = TextMain),
                    shape = RoundedCornerShape(16.dp),
                ) {
                    Text("授予文件访问权限", fontSize = 18.sp)
                }
                Spacer(Modifier.height(6.dp))
                TextButton(
                    onClick = onRecheck,
                    modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
                ) {
                    Text("已完成授权，重新检查", fontSize = 16.sp, color = TextDim)
                }
            } else {
                Button(
                    onClick = if (tvFirst) onRestricted else onRequestAllFiles,
                    modifier = Modifier
                        .height(54.dp)
                        .widthIn(min = 280.dp)
                        .focusRequester(primaryFocus)
                        .focusRing(RoundedCornerShape(16.dp), color = TextMain),
                    shape = RoundedCornerShape(16.dp),
                ) {
                    Text(
                        if (tvFirst) "使用电视模式继续" else "授予全部文件权限",
                        fontSize = 18.sp,
                    )
                }
                Spacer(Modifier.height(8.dp))
                val secondaryAction = if (tvFirst) onRequestAllFiles else onRestricted
                val secondaryLabel = if (tvFirst) "尝试授予全部文件权限" else "使用受限模式（电视 / 投影）"
                Surface(
                    onClick = secondaryAction,
                    shape = RoundedCornerShape(16.dp),
                    color = Surface2,
                    border = BorderStroke(1.dp, Hairline),
                    modifier = Modifier.height(48.dp).focusRing(RoundedCornerShape(16.dp)),
                ) {
                    Box(Modifier.padding(horizontal = 22.dp), contentAlignment = Alignment.Center) {
                        Text(secondaryLabel, fontSize = 16.sp, color = TextMain)
                    }
                }
                if (!tv) {
                    Spacer(Modifier.height(4.dp))
                    TextButton(
                        onClick = onRecheck,
                        modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
                    ) {
                        Text("已完成授权，重新检查", fontSize = 15.sp, color = TextDim)
                    }
                }
            }
        }
    }
}

@Composable
fun ScanScreen(message: String) {
    Box(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background),
        contentAlignment = Alignment.Center,
    ) {
        Column(horizontalAlignment = Alignment.CenterHorizontally) {
            CircularProgressIndicator(color = Amber, strokeWidth = 4.dp, modifier = Modifier.size(52.dp))
            Spacer(Modifier.height(22.dp))
            Text("正在整理曲库…", style = MaterialTheme.typography.titleLarge, color = TextMain)
            Spacer(Modifier.height(8.dp))
            Text(
                message.ifBlank { "扫描本机与 U 盘中的歌曲和歌单" },
                color = TextDim,
                fontSize = 15.sp,
            )
        }
    }
}

/** Vivid Kugou-style gradient cards used on the home page. */
private val HomeCardPalette: List<Pair<Color, Color>> = listOf(
    Color(0xFFF2545B) to Color(0xFFFF8A5B), // 珊瑚红
    Color(0xFF3F8CFF) to Color(0xFF38C6F4), // 晴空蓝
    Color(0xFF8B5CF6) to Color(0xFFC471F5), // 葡萄紫
    Color(0xFF5B6CFF) to Color(0xFF8E9BFF), // 靛蓝
    Color(0xFF1FB86B) to Color(0xFF7BE495), // 青草绿
    Color(0xFFFF9F43) to Color(0xFFFFD166), // 暖阳橙
    Color(0xFF12B5A5) to Color(0xFF5EEAD4), // 薄荷青
)

private data class HomeAction(
    val title: String,
    val subtitle: String,
    val icon: ImageVector,
    val tint: Color,
    val enabled: Boolean = true,
    val onClick: () -> Unit,
)

/**
 * Home page (left column on wide screens, full page on phones / portrait): a Kugou-style
 * "我的" card layout — a grid of coloured music cards (全部歌曲 / 新建歌单 / 每个歌单) followed by
 * a grid of "更多操作" cards (重新扫描 / 导入歌单 / 音效·皮肤 / 存储与扫描 / 授权激活).
 */
@Composable
fun Sidebar(
    playlists: List<Playlist>,
    selectedId: String?,
    player: PlayerUiState,
    loading: Boolean,
    onSelect: (String) -> Unit,
    onCreate: () -> Unit,
    onRescan: () -> Unit,
    onOpenSettings: () -> Unit,
    onImport: (() -> Unit)? = null,
    proUnlocked: Boolean = false,
    onOpenStorage: (() -> Unit)? = null,
    onOpenLicense: (() -> Unit)? = null,
    licenseLabel: String? = null,
    modifier: Modifier = Modifier,
) {
    val tv = LocalTvMode.current
    val initialFocus = remember { FocusRequester() }
    var initialFocusDone by rememberSaveable { mutableStateOf(false) }
    val selectedExists = selectedId != null && playlists.any { it.id == selectedId }
    // On TV / projectors, land D-pad focus on the selected card as soon as the library exists.
    LaunchedEffect(tv, playlists.size, selectedId) {
        if (tv && !initialFocusDone && selectedExists) {
            delay(200)
            runCatching { initialFocus.requestFocus() }
            initialFocusDone = true
        }
    }
    val allPlaylist = playlists.firstOrNull { it.id == Playlist.ID_ALL }
    val playlistRows = playlists.filter { it.id != Playlist.ID_ALL }.chunked(2)
    val actions = buildList {
        add(
            HomeAction(
                title = "重新扫描",
                subtitle = if (loading) "正在扫描…" else "扫描本机与 U 盘",
                icon = AppIcons.Refresh,
                tint = Amber,
                enabled = !loading,
                onClick = onRescan,
            ),
        )
        if (onImport != null) {
            add(
                HomeAction(
                    title = "导入歌单",
                    subtitle = if (proUnlocked) "从 .m3u8 导入" else "专业版功能",
                    icon = AppIcons.Import,
                    tint = Color(0xFF3F8CFF),
                    onClick = onImport,
                ),
            )
        }
        add(
            HomeAction(
                title = "音效 · 皮肤",
                subtitle = "15 种音效 · 6 套皮肤",
                icon = AppIcons.Tune,
                tint = Color(0xFF8B5CF6),
                onClick = onOpenSettings,
            ),
        )
        if (onOpenStorage != null) {
            add(
                HomeAction(
                    title = "存储与扫描",
                    subtitle = "U 盘 · 权限 · 诊断",
                    icon = AppIcons.Storage,
                    tint = Color(0xFF1FB86B),
                    onClick = onOpenStorage,
                ),
            )
        }
        if (onOpenLicense != null) {
            add(
                HomeAction(
                    title = "授权激活",
                    subtitle = licenseLabel?.substringAfter(" · ", "本地激活") ?: "本地激活",
                    icon = AppIcons.Key,
                    tint = Color(0xFFFF9F43),
                    onClick = onOpenLicense,
                ),
            )
        }
    }
    val actionRows = actions.chunked(2)

    LazyColumn(
        modifier = modifier.background(MaterialTheme.colorScheme.background),
        contentPadding = PaddingValues(bottom = 16.dp),
    ) {
        item(key = "header") {
            Row(
                Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 14.dp, bottom = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Image(
                    painterResource(R.mipmap.ic_launcher),
                    contentDescription = null,
                    modifier = Modifier.size(42.dp),
                )
                Spacer(Modifier.width(12.dp))
                Column {
                    Text("琥珀 Amber", style = MaterialTheme.typography.titleLarge, color = TextMain)
                    Text("车机 · 电视 · 投影", color = Amber, fontSize = 12.sp, letterSpacing = 1.sp)
                }
            }
        }
        item(key = "music_head") {
            HomeSectionHeader(
                title = "我的音乐",
                trailing = "共 ${allPlaylist?.tracks?.size ?: 0} 首",
            )
        }
        item(key = "music_fixed") {
            Row(
                Modifier.fillMaxWidth().padding(horizontal = 16.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                HomeMusicCard(
                    title = "全部歌曲",
                    subtitle = "${allPlaylist?.tracks?.size ?: 0} 首",
                    icon = AppIcons.MusicNote,
                    colors = listOf(Color(0xFFF2545B), Color(0xFFFF8A5B)),
                    textColor = Color.White,
                    selected = selectedId == Playlist.ID_ALL,
                    playing = player.queuePlaylistId == Playlist.ID_ALL && player.isPlaying,
                    onClick = { onSelect(Playlist.ID_ALL) },
                    focusRequester = if (selectedId == Playlist.ID_ALL) initialFocus else null,
                    modifier = Modifier.weight(1f),
                )
                HomeMusicCard(
                    title = "新建歌单",
                    subtitle = "创建自己的歌单",
                    icon = AppIcons.Plus,
                    colors = listOf(Amber, AmberBright),
                    textColor = OnAccent,
                    selected = false,
                    playing = false,
                    onClick = onCreate,
                    modifier = Modifier.weight(1f),
                )
            }
        }
        itemsIndexed(
            playlistRows,
            key = { _, row -> row.joinToString("|") { it.id } },
        ) { rowIndex, row ->
            Row(
                Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                row.forEachIndexed { column, p ->
                    val (c1, c2) = HomeCardPalette[(rowIndex * 2 + column + 1) % HomeCardPalette.size]
                    HomeMusicCard(
                        title = p.name,
                        subtitle = "${p.tracks.size} 首 · " + when (p.kind) {
                            PlaylistKind.USER -> "自建歌单"
                            PlaylistKind.M3U -> "U 盘歌单"
                            else -> "歌单"
                        },
                        icon = if (p.kind == PlaylistKind.M3U) AppIcons.Folder else AppIcons.Playlist,
                        colors = listOf(c1, c2),
                        textColor = Color.White,
                        selected = p.id == selectedId,
                        playing = p.id == player.queuePlaylistId && player.isPlaying,
                        onClick = { onSelect(p.id) },
                        focusRequester = if (p.id == selectedId) initialFocus else null,
                        modifier = Modifier.weight(1f),
                    )
                }
                if (row.size == 1) Spacer(Modifier.weight(1f))
            }
        }
        item(key = "actions_head") {
            HomeSectionHeader(title = "更多操作")
        }
        itemsIndexed(
            actionRows,
            key = { _, row -> row.joinToString("|") { it.title } },
        ) { _, row ->
            Row(
                Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                row.forEach { a ->
                    HomeActionCard(
                        title = a.title,
                        subtitle = a.subtitle,
                        icon = a.icon,
                        tint = a.tint,
                        enabled = a.enabled,
                        onClick = a.onClick,
                        modifier = Modifier.weight(1f),
                    )
                }
                if (row.size == 1) Spacer(Modifier.weight(1f))
            }
        }
        if (loading) {
            item(key = "loading") {
                Row(
                    Modifier.padding(horizontal = 20.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    CircularProgressIndicator(color = Amber, strokeWidth = 2.dp, modifier = Modifier.size(18.dp))
                    Spacer(Modifier.width(10.dp))
                    Text("正在扫描存储…", color = TextDim, fontSize = 13.sp)
                }
            }
        }
    }
}

@Composable
private fun HomeSectionHeader(title: String, trailing: String? = null) {
    Row(
        Modifier.fillMaxWidth().padding(start = 18.dp, end = 18.dp, top = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text(title, color = TextMain, fontSize = 17.sp, fontWeight = FontWeight.Bold)
        Spacer(Modifier.weight(1f))
        if (trailing != null) {
            Text(trailing, color = TextDim, fontSize = 12.sp)
        }
    }
}

@Composable
private fun HomeMusicCard(
    title: String,
    subtitle: String,
    icon: ImageVector,
    colors: List<Color>,
    textColor: Color,
    selected: Boolean,
    playing: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier = modifier
            .height(106.dp)
            .clip(shape)
            .background(Brush.linearGradient(colors))
            .border(
                width = when {
                    focused -> 3.dp
                    selected -> 2.dp
                    else -> 1.dp
                },
                color = when {
                    focused -> TextMain
                    selected -> Color.White.copy(alpha = 0.92f)
                    else -> Color.White.copy(alpha = 0.10f)
                },
                shape = shape,
            )
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .onFocusChanged { focused = it.isFocused }
            .clickable(onClick = onClick),
    ) {
        // Decorative translucent blobs (like the Kugou card corner motif).
        Box(
            Modifier.align(Alignment.BottomEnd).offset(x = 26.dp, y = 30.dp).size(92.dp)
                .clip(CircleShape).background(Color.White.copy(alpha = 0.14f)),
        )
        Box(
            Modifier.align(Alignment.TopEnd).offset(x = 12.dp, y = (-28).dp).size(60.dp)
                .clip(CircleShape).background(Color.White.copy(alpha = 0.08f)),
        )
        Column(Modifier.fillMaxSize().padding(12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.size(28.dp).clip(RoundedCornerShape(9.dp))
                        .background(Color.White.copy(alpha = 0.22f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icon, contentDescription = null, tint = textColor, modifier = Modifier.size(16.dp))
                }
                Spacer(Modifier.weight(1f))
                if (selected || playing) {
                    Box(
                        Modifier.size(22.dp).clip(CircleShape)
                            .background(Color.White.copy(alpha = 0.26f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            if (playing) AppIcons.Play else AppIcons.Check,
                            contentDescription = if (playing) "正在播放" else "当前选中",
                            tint = textColor,
                            modifier = Modifier.size(12.dp),
                        )
                    }
                }
            }
            Spacer(Modifier.weight(1f))
            Text(
                title,
                color = textColor,
                fontSize = 15.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                subtitle,
                color = textColor.copy(alpha = 0.84f),
                fontSize = 11.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun HomeActionCard(
    title: String,
    subtitle: String,
    icon: ImageVector,
    tint: Color,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = modifier
            .height(106.dp)
            .clip(shape)
            .background(if (focused) FocusBg else Surface1)
            .border(
                width = if (focused) 2.dp else 1.dp,
                color = if (focused) Amber else Hairline,
                shape = shape,
            )
            .onFocusChanged { focused = it.isFocused }
            .clickable(enabled = enabled, onClick = onClick)
            .padding(12.dp),
    ) {
        Box(
            Modifier.size(32.dp).clip(CircleShape)
                .background(tint.copy(alpha = if (enabled) 0.18f else 0.08f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                icon,
                contentDescription = null,
                tint = if (enabled) tint else TextDim.copy(alpha = 0.45f),
                modifier = Modifier.size(17.dp),
            )
        }
        Spacer(Modifier.weight(1f))
        Text(
            title,
            color = if (enabled) TextMain else TextDim,
            fontSize = 14.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(2.dp))
        Text(
            subtitle,
            color = TextDim,
            fontSize = 11.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DetailPane(
    playlist: Playlist,
    player: PlayerUiState,
    showBack: Boolean,
    onBack: () -> Unit,
    onPlayAll: () -> Unit,
    onShuffle: () -> Unit,
    onPlayIndex: (Int) -> Unit,
    onRescan: () -> Unit,
    onEditTracks: (() -> Unit)? = null,
    onRename: (() -> Unit)? = null,
    onDelete: (() -> Unit)? = null,
    onExport: (() -> Unit)? = null,
    proUnlocked: Boolean = false,
    restricted: Boolean = false,
    manualFolders: Boolean = false,
    scannedRoots: List<String> = emptyList(),
    onPickUsbFolder: (() -> Unit)? = null,
    onOpenStorage: (() -> Unit)? = null,
    modifier: Modifier = Modifier,
) {
    Column(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 24.dp, top = 16.dp, bottom = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (showBack) {
                    IconButton(onClick = onBack, modifier = Modifier.size(48.dp).focusRing(CircleShape)) {
                        Text("←", color = TextMain, fontSize = 26.sp)
                    }
                    Spacer(Modifier.width(4.dp))
                }
                Column(Modifier.weight(1f)) {
                    Text(
                        playlist.name,
                        style = MaterialTheme.typography.headlineSmall,
                        color = TextMain,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        playlistMeta(playlist),
                        color = TextDim,
                        fontSize = 14.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            Spacer(Modifier.height(14.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(
                    onClick = onPlayAll,
                    enabled = playlist.tracks.isNotEmpty(),
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.height(50.dp).focusRing(RoundedCornerShape(14.dp), color = TextMain),
                    contentPadding = PaddingValues(horizontal = 20.dp),
                ) {
                    Icon(AppIcons.Play, contentDescription = null, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("播放全部", fontSize = 16.sp)
                }
                SoftButton("随机播放", onClick = onShuffle, enabled = playlist.tracks.isNotEmpty())
                if (onExport != null && playlist.tracks.isNotEmpty()) {
                    SoftButton(
                        if (proUnlocked) "导出歌单" else "导出歌单 · 专业版",
                        onClick = onExport,
                    )
                }
                when (playlist.kind) {
                    PlaylistKind.USER -> {
                        if (onEditTracks != null) SoftButton("选择歌曲", onClick = onEditTracks)
                        if (onRename != null) SoftButton("改名", onClick = onRename)
                        if (onDelete != null) SoftButton("删除", onClick = onDelete, danger = true)
                    }
                    PlaylistKind.M3U -> {
                        SoftButton("重新扫描", onClick = onRescan)
                        if (onDelete != null) SoftButton("删除", onClick = onDelete, danger = true)
                    }
                    else -> SoftButton("重新扫描", onClick = onRescan)
                }
            }
        }
        HorizontalDivider(color = Hairline)

        if (playlist.tracks.isEmpty()) {
            Column(
                Modifier.fillMaxSize().padding(32.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text("♪", color = Amber.copy(alpha = 0.7f), fontSize = 42.sp)
                Spacer(Modifier.height(10.dp))
                Text(
                    when {
                        playlist.kind == PlaylistKind.USER -> "这个歌单还没有歌曲"
                        playlist.kind == PlaylistKind.M3U -> "这个 U 盘歌单里没有可播放的歌曲"
                        else -> "还没有发现歌曲"
                    },
                    style = MaterialTheme.typography.titleMedium,
                    color = TextMain,
                )
                Spacer(Modifier.height(8.dp))
                Text(
                    when {
                        playlist.kind == PlaylistKind.USER -> "点「选择歌曲」把喜欢的歌加进来。"
                        playlist.missingCount > 0 -> "歌单里有 ${playlist.missingCount} 首歌曲的文件在存储中找不到，可能已被移动或 U 盘未插入。"
                        restricted -> "把歌曲拷入本机或 U 盘的 Music 等文件夹后点「重新扫描」；如果还是找不到 U 盘，点「选择 U 盘文件夹」授权 U 盘目录，或到「存储与扫描」查看诊断。"
                        else -> "把音乐文件和 playlist.m3u8 歌单放到 U 盘或本机，然后点「重新扫描」；U 盘没被识别时可点「选择 U 盘文件夹」手动授权 U 盘目录。"
                    } + if (manualFolders && playlist.kind == PlaylistKind.ALL) {
                        " 当前只扫描手动选择的文件夹，其他目录的歌曲不会显示；可在「存储与扫描」里清除已选文件夹恢复自动扫描。"
                    } else "",
                    color = TextDim,
                    fontSize = 14.sp,
                    textAlign = TextAlign.Center,
                )
                if (playlist.kind == PlaylistKind.ALL) {
                    Spacer(Modifier.height(10.dp))
                    Text(
                        if (scannedRoots.isEmpty()) {
                            if (manualFolders) {
                                "已手动选择文件夹，当前只显示所选文件夹里的歌曲；可在「存储与扫描」继续选择或清除已选文件夹。"
                            } else if (restricted) {
                                "当前是受限模式，未能列出存储目录；可点「扫描诊断」查看权限与挂载情况。"
                            } else {
                                "未找到可读取的存储位置，请在系统设置中授予「全部文件访问权限」后重新扫描。"
                            }
                        } else {
                            "已检查 ${scannedRoots.size} 个存储位置：\n" +
                                scannedRoots.take(4).joinToString("\n") +
                                if (scannedRoots.size > 4) "\n…" else ""
                        },
                        color = TextDim.copy(alpha = 0.75f),
                        fontSize = 12.sp,
                        lineHeight = 17.sp,
                        textAlign = TextAlign.Center,
                    )
                }
                Spacer(Modifier.height(18.dp))
                when (playlist.kind) {
                    PlaylistKind.USER -> if (onEditTracks != null) {
                        SoftButton("选择歌曲", onClick = onEditTracks)
                    }
                    PlaylistKind.ALL -> {
                        SoftButton("重新扫描", onClick = onRescan)
                        if (onPickUsbFolder != null) {
                            Spacer(Modifier.height(8.dp))
                            SoftButton("选择 U 盘文件夹", onClick = onPickUsbFolder)
                        }
                        if (onOpenStorage != null) {
                            Spacer(Modifier.height(8.dp))
                            SoftButton("扫描诊断", onClick = onOpenStorage)
                        }
                    }
                    else -> SoftButton("重新扫描", onClick = onRescan)
                }
            }
        } else {
            if (playlist.missingCount > 0) {
                Text(
                    "有 ${playlist.missingCount} 首歌曲的文件找不到，已自动跳过",
                    color = Amber.copy(alpha = 0.85f),
                    fontSize = 13.sp,
                    modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
                )
            }
            val currentIndex = if (player.queuePlaylistId == playlist.id) player.currentIndex else -1
            LazyColumn(
                Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(vertical = 4.dp),
            ) {
                itemsIndexed(
                    playlist.tracks,
                    key = { index, t -> "$index|${t.path}" },
                ) { index, track ->
                    TrackRow(
                        index = index,
                        track = track,
                        current = index == currentIndex,
                        onClick = { onPlayIndex(index) },
                    )
                }
            }
        }
    }
}

@Composable
private fun SoftButton(
    label: String,
    onClick: () -> Unit,
    enabled: Boolean = true,
    danger: Boolean = false,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = if (focused) FocusBg else Surface2,
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> if (danger) Color(0xFFFF8A8A) else Amber
                danger -> Color(0xFF5B2A2A)
                else -> Hairline
            },
        ),
        modifier = Modifier.height(50.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = when {
                    !enabled -> TextDim.copy(alpha = 0.5f)
                    danger -> Color(0xFFFF8A8A)
                    else -> TextMain
                },
            )
        }
    }
}

@Composable
private fun TrackRow(index: Int, track: Track, current: Boolean, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    Column(Modifier.fillMaxWidth().background(if (focused) FocusBg else Color.Transparent)) {
        Row(
            Modifier.fillMaxWidth().height(64.dp)
                .onFocusChanged { focused = it.isFocused }
                .then(if (focused) Modifier.border(2.dp, Amber, shape) else Modifier)
                .background(if (current) Amber.copy(alpha = 0.09f) else Color.Transparent)
                .clickable(onClick = onClick)
                .padding(horizontal = 24.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(Modifier.width(40.dp), contentAlignment = Alignment.CenterStart) {
                if (current) {
                    Icon(AppIcons.Play, contentDescription = "正在播放", tint = Amber, modifier = Modifier.size(16.dp))
                } else {
                    Text("${index + 1}", color = TextDim, fontSize = 14.sp)
                }
            }
            Column(Modifier.weight(1f)) {
                Text(
                    track.title,
                    fontSize = 17.sp,
                    fontWeight = if (current) FontWeight.SemiBold else FontWeight.Medium,
                    color = if (current) Amber else TextMain,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    track.displayArtist,
                    fontSize = 13.sp,
                    color = TextDim,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(12.dp))
            Text(
                if (track.durationMs > 0) formatTime(track.durationMs) else "",
                color = TextDim,
                fontSize = 13.sp,
            )
        }
        HorizontalDivider(
            Modifier.padding(start = 64.dp, end = 24.dp),
            color = Hairline.copy(alpha = 0.55f),
        )
    }
}

private fun playlistMeta(p: Playlist): String {
    val parts = ArrayList<String>()
    parts.add(
        p.subtitle.ifBlank {
            when (p.kind) {
                PlaylistKind.ALL -> "本机与 U 盘"
                PlaylistKind.USER -> "自建歌单"
                PlaylistKind.M3U -> "U 盘歌单"
            }
        },
    )
    parts.add("${p.tracks.size} 首")
    val dur = p.totalDurationMs
    if (dur > 0) parts.add(formatTotalDuration(dur))
    return parts.joinToString(" · ")
}

/** Full-screen multi-select picker used to add/remove songs of a user-created playlist. */
@Composable
fun TrackPickerScreen(
    playlist: Playlist,
    allTracks: List<Track>,
    onBack: () -> Unit,
    onSave: (List<Track>) -> Unit,
) {
    var selected by remember(playlist.id) {
        mutableStateOf(playlist.tracks.map { it.path }.toSet())
    }
    var query by remember { mutableStateOf("") }
    val tv = LocalTvMode.current
    var searchActive by remember { mutableStateOf(false) }
    val searchFocus = remember { FocusRequester() }
    val searchBtnFocus = remember { FocusRequester() }
    val firstTrackFocus = remember { FocusRequester() }
    val doneFocus = remember { FocusRequester() }
    val filtered = remember(query, allTracks) {
        val q = query.trim()
        if (q.isEmpty()) allTracks
        else allTracks.filter {
            it.title.contains(q, ignoreCase = true) || it.artist.contains(q, ignoreCase = true)
        }
    }
    val allFilteredSelected = filtered.isNotEmpty() && filtered.all { it.path in selected }
    // On a remote, D-pad down from the header/search box should land in the song list. The search
    // field is only focusable (and thus only opens the TV keyboard) after tapping 「搜索」.
    val focusList: () -> Unit = {
        runCatching { if (filtered.isNotEmpty()) firstTrackFocus.requestFocus() else doneFocus.requestFocus() }
    }
    LaunchedEffect(tv, playlist.id) {
        if (tv) {
            delay(220)
            focusList()
        }
    }
    LaunchedEffect(tv, searchActive) {
        if (tv && searchActive) {
            delay(60)
            runCatching { searchFocus.requestFocus() }
        }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp)
                .then(
                    if (tv) Modifier.onPreviewKeyEvent { event ->
                        if (event.type == KeyEventType.KeyDown && event.key == Key.DirectionDown) {
                            focusList()
                            true
                        } else {
                            false
                        }
                    } else Modifier,
                ),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp).focusRing(CircleShape)) {
                Text("←", color = TextMain, fontSize = 26.sp)
            }
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("选择歌曲", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text("加入歌单「${playlist.name}」", color = TextDim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            if (tv) {
                val clearable = !searchActive && query.isNotBlank()
                TextButton(
                    onClick = {
                        if (clearable) {
                            query = ""
                        } else {
                            searchActive = true
                        }
                    },
                    modifier = Modifier.focusRequester(searchBtnFocus).padding(end = 2.dp).focusRing(RoundedCornerShape(12.dp)),
                ) {
                    Text(if (clearable) "清除搜索" else "搜索", color = TextMain, fontSize = 15.sp)
                }
            }
            TextButton(
                onClick = {
                    val paths = filtered.map { it.path }.toSet()
                    selected = if (allFilteredSelected) selected - paths else selected + paths
                },
                enabled = filtered.isNotEmpty(),
                modifier = Modifier.padding(end = 2.dp).focusRing(RoundedCornerShape(12.dp)),
            ) {
                Text(
                    if (allFilteredSelected) "取消全选" else "全选",
                    color = if (filtered.isNotEmpty()) Amber else TextDim.copy(alpha = 0.5f),
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                )
            }
            Button(
                onClick = { onSave(allTracks.filter { it.path in selected }) },
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.height(48.dp).focusRequester(doneFocus).focusRing(RoundedCornerShape(14.dp), color = TextMain),
                contentPadding = PaddingValues(horizontal = 18.dp),
            ) {
                Text("完成 (${selected.size})", fontSize = 15.sp)
            }
        }
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text(if (tv) "搜索歌名或艺人（选择「搜索」后输入）" else "搜索歌名或艺人") },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp).height(54.dp)
                .focusProperties { canFocus = !tv || searchActive }
                .focusRequester(searchFocus)
                .onFocusChanged { if (tv && !it.isFocused && searchActive) searchActive = false }
                .tvLeaveFieldOnDown(tv) { focusList() },
        )
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 22.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                "已选 ${selected.size} 首 · 当前列表 ${filtered.size} 首",
                color = TextDim,
                fontSize = 12.sp,
            )
            Spacer(Modifier.weight(1f))
            if (filtered.isNotEmpty()) {
                Text(
                    if (allFilteredSelected) "再点「取消全选」可清空当前列表勾选" else "点右上角「全选」一次勾选当前列表",
                    color = TextDim.copy(alpha = 0.8f),
                    fontSize = 12.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        Spacer(Modifier.height(4.dp))
        if (filtered.isEmpty()) {
            Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                Text(
                    if (allTracks.isEmpty()) "曲库里还没有歌曲，请返回并重新扫描存储" else "没有匹配的歌曲",
                    color = TextDim,
                    fontSize = 15.sp,
                )
            }
        } else {
            LazyColumn(Modifier.weight(1f).fillMaxWidth()) {
                itemsIndexed(filtered, key = { _, it -> it.path }) { index, track ->
                    val checked = track.path in selected
                    var rowFocused by remember { mutableStateOf(false) }
                    Row(
                        Modifier.fillMaxWidth().height(60.dp)
                            .padding(horizontal = 14.dp, vertical = 3.dp)
                            .then(if (index == 0) Modifier.focusRequester(firstTrackFocus) else Modifier)
                            .then(
                                if (tv && index == 0) Modifier.onPreviewKeyEvent { event ->
                                    if (event.type == KeyEventType.KeyDown && event.key == Key.DirectionUp) {
                                        runCatching { searchBtnFocus.requestFocus() }
                                        true
                                    } else {
                                        false
                                    }
                                } else Modifier,
                            )
                            .onFocusChanged { rowFocused = it.isFocused }
                            .then(if (rowFocused) Modifier.border(2.dp, Amber, RoundedCornerShape(12.dp)) else Modifier)
                            .background(
                                when {
                                    rowFocused -> FocusBg
                                    checked -> Amber.copy(alpha = 0.10f)
                                    else -> Color.Transparent
                                },
                                RoundedCornerShape(12.dp),
                            )
                            .clickable {
                                selected = if (checked) selected - track.path else selected + track.path
                            }
                            .padding(horizontal = 10.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(
                            checked = checked,
                            onCheckedChange = null,
                            colors = CheckboxDefaults.colors(
                                checkedColor = Amber,
                                uncheckedColor = TextDim.copy(alpha = 0.7f),
                                checkmarkColor = OnAccent,
                            ),
                        )
                        Spacer(Modifier.width(10.dp))
                        Column(Modifier.weight(1f)) {
                            Text(
                                track.title,
                                fontSize = 16.sp,
                                color = if (checked) TextMain else TextDim,
                                fontWeight = if (checked) FontWeight.SemiBold else FontWeight.Normal,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                            Text(
                                track.displayArtist,
                                fontSize = 12.sp,
                                color = TextDim,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        Text(
                            if (track.durationMs > 0) formatTime(track.durationMs) else "",
                            color = TextDim,
                            fontSize = 12.sp,
                        )
                    }
                    HorizontalDivider(Modifier.padding(start = 56.dp, end = 16.dp), color = Hairline.copy(alpha = 0.5f))
                }
            }
            Text(
                "勾选的歌曲按曲库顺序保存；取消勾选即从歌单移除；右上角「全选」可一次勾选当前列表",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
            )
        }
    }
}

@Composable
private fun DialogTextButton(
    label: String,
    color: Color,
    enabled: Boolean = true,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    TextButton(
        onClick = onClick,
        enabled = enabled,
        modifier = modifier.focusRing(RoundedCornerShape(12.dp)),
    ) { Text(label, color = color) }
}

@Composable
fun CreatePlaylistDialog(onDismiss: () -> Unit, onCreate: (String) -> Unit) {
    var name by remember { mutableStateOf("") }
    val tv = LocalTvMode.current
    val fieldFocus = remember { FocusRequester() }
    val confirmFocus = remember { FocusRequester() }
    val cancelFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(250)
            runCatching { fieldFocus.requestFocus() }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface1,
        title = { Text("新建歌单", color = TextMain) },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("歌单名称") },
                singleLine = true,
                modifier = Modifier.focusRequester(fieldFocus).tvLeaveFieldOnDown(tv) {
                    // Single-line text fields swallow D-pad down for cursor movement; on a remote
                    // we want it to jump to the dialog actions instead.
                    runCatching { if (name.isNotBlank()) confirmFocus.requestFocus() else cancelFocus.requestFocus() }
                },
            )
        },
        confirmButton = {
            DialogTextButton(
                label = "创建",
                color = Amber,
                enabled = name.isNotBlank(),
                modifier = Modifier.focusRequester(confirmFocus),
            ) {
                onCreate(name.trim())
            }
        },
        dismissButton = {
            DialogTextButton(
                label = "取消",
                color = TextDim,
                modifier = Modifier.focusRequester(cancelFocus),
                onClick = onDismiss,
            )
        },
    )
}

@Composable
fun RenamePlaylistDialog(initial: String, onDismiss: () -> Unit, onRename: (String) -> Unit) {
    var name by remember { mutableStateOf(initial) }
    val tv = LocalTvMode.current
    val fieldFocus = remember { FocusRequester() }
    val confirmFocus = remember { FocusRequester() }
    val cancelFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(250)
            runCatching { fieldFocus.requestFocus() }
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface1,
        title = { Text("歌单改名", color = TextMain) },
        text = {
            OutlinedTextField(
                value = name,
                onValueChange = { name = it },
                label = { Text("歌单名称") },
                singleLine = true,
                modifier = Modifier.focusRequester(fieldFocus).tvLeaveFieldOnDown(tv) {
                    runCatching { if (name.isNotBlank()) confirmFocus.requestFocus() else cancelFocus.requestFocus() }
                },
            )
        },
        confirmButton = {
            DialogTextButton(
                label = "保存",
                color = Amber,
                enabled = name.isNotBlank(),
                modifier = Modifier.focusRequester(confirmFocus),
            ) {
                onRename(name.trim())
            }
        },
        dismissButton = {
            DialogTextButton(
                label = "取消",
                color = TextDim,
                modifier = Modifier.focusRequester(cancelFocus),
                onClick = onDismiss,
            )
        },
    )
}

/** On TV, lets D-pad down leave a single-line text field and land on a dialog action. */
private fun Modifier.tvLeaveFieldOnDown(tv: Boolean, onDown: () -> Unit): Modifier =
    if (!tv) this else this.onPreviewKeyEvent { event ->
        if (event.type == KeyEventType.KeyDown && event.key == Key.DirectionDown) {
            onDown()
            true
        } else {
            false
        }
    }

@Composable
fun DeletePlaylistDialog(name: String, onDismiss: () -> Unit, onDelete: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        containerColor = Surface1,
        title = { Text("删除歌单", color = TextMain) },
        text = {
            Text(
                "确定删除歌单「$name」？只会移除歌单，不会删除 U 盘或本机里的音频文件。",
                color = TextDim,
                fontSize = 15.sp,
                lineHeight = 22.sp,
            )
        },
        confirmButton = {
            DialogTextButton("删除", color = Color(0xFFFF8A8A), onClick = onDelete)
        },
        dismissButton = {
            DialogTextButton("取消", color = TextDim, onClick = onDismiss)
        },
    )
}

/** Small amber dot used in list placeholders. */
@Composable
fun AmberDot(size: Int = 8) {
    Box(Modifier.size(size.dp).clip(CircleShape).background(Amber))
}
