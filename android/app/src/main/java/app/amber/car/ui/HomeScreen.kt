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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.R
import app.amber.car.data.LibraryState
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.playback.PlayerUiState
import app.amber.car.playback.SoundEffects
import kotlinx.coroutines.delay

private data class HomeMusicSpec(
    val title: String,
    val subtitle: String,
    val icon: ImageVector,
    val colors: List<Color>,
    val playing: Boolean = false,
    val onClick: () -> Unit,
)

/**
 * Home page: a Kugou-style "我的" card grid with exactly six entries —
 * 我喜欢 / 最近播放 / 歌单 / 本地音乐 (colored music cards) and 设置 / 授权激活 (utility cards).
 * Every card opens its own full page; the song list is never shown inline on the home page.
 */
@Composable
fun HomeScreen(
    lib: LibraryState,
    player: PlayerUiState,
    licenseShort: String,
    onOpenLiked: () -> Unit,
    onOpenRecent: () -> Unit,
    onOpenPlaylists: () -> Unit,
    onOpenLocal: () -> Unit,
    onOpenSettings: () -> Unit,
    onOpenLicense: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val tv = LocalTvMode.current
    val initialFocus = remember { FocusRequester() }
    var initialFocusDone by remember { mutableStateOf(false) }
    LaunchedEffect(tv) {
        if (tv && !initialFocusDone) {
            delay(200)
            runCatching { initialFocus.requestFocus() }
            initialFocusDone = true
        }
    }
    val playlistCount = lib.playlists.count { it.id != Playlist.ID_ALL }
    val musicCards = listOf(
        HomeMusicSpec(
            title = "我喜欢",
            subtitle = "${lib.liked.tracks.size} 首 · 收藏的歌曲",
            icon = AppIcons.HeartFilled,
            colors = listOf(Color(0xFFF2545B), Color(0xFFFF8A5B)),
            playing = player.isPlaying && player.queuePlaylistId == Playlist.ID_LIKED,
            onClick = onOpenLiked,
        ),
        HomeMusicSpec(
            title = "最近播放",
            subtitle = "${lib.recent.tracks.size} 首 · 最近听过",
            icon = AppIcons.Clock,
            colors = listOf(Color(0xFF3F8CFF), Color(0xFF38C6F4)),
            playing = player.isPlaying && player.queuePlaylistId == Playlist.ID_RECENT,
            onClick = onOpenRecent,
        ),
        HomeMusicSpec(
            title = "歌单",
            subtitle = "$playlistCount 个歌单 · 自建与导入",
            icon = AppIcons.Playlist,
            colors = listOf(Color(0xFF8B5CF6), Color(0xFFC471F5)),
            playing = player.isPlaying && (player.queuePlaylistId?.startsWith("user:") == true ||
                player.queuePlaylistId?.startsWith(Playlist.M3U_PREFIX) == true),
            onClick = onOpenPlaylists,
        ),
        HomeMusicSpec(
            title = "本地音乐",
            subtitle = "${lib.allTracks.size} 首 · 本机与 U 盘",
            icon = AppIcons.MusicNote,
            colors = listOf(Color(0xFF1FB86B), Color(0xFF7BE495)),
            playing = player.isPlaying && player.queuePlaylistId == Playlist.ID_ALL,
            onClick = onOpenLocal,
        ),
    )
    val actions = listOf(
        HomeActionSpec(
            title = "设置",
            subtitle = "音效 · 皮肤 · 关于",
            icon = AppIcons.Settings,
            tint = Color(0xFF7C9CF2),
            onClick = onOpenSettings,
        ),
        HomeActionSpec(
            title = "授权激活",
            subtitle = licenseShort.ifBlank { "本地激活" },
            icon = AppIcons.Key,
            tint = Color(0xFFFF9F43),
            onClick = onOpenLicense,
        ),
    )

    BoxWithConstraints(modifier.fillMaxSize()) {
        val columns = if (maxWidth >= 720.dp) 4 else 2
        val musicRows = musicCards.chunked(columns)
        val actionRows = actions.chunked(columns)
        LazyColumn(
            modifier = Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background),
            contentPadding = PaddingValues(bottom = 16.dp),
        ) {
            item(key = "header") {
                Row(
                    Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 12.dp, bottom = 0.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Image(
                        painterResource(R.mipmap.ic_launcher),
                        contentDescription = null,
                        modifier = Modifier.size(42.dp),
                    )
                    Spacer(Modifier.width(12.dp))
                    Column(Modifier.weight(1f)) {
                        Text("琥珀 Amber", style = MaterialTheme.typography.titleLarge, color = TextMain)
                        Text("车机 · 电视 · 投影", color = Amber, fontSize = 12.sp, letterSpacing = 1.sp)
                    }
                }
            }
            item(key = "music_head") {
                HomeSectionHeader("我的音乐", "共 ${lib.allTracks.size} 首")
            }
            itemsIndexed(
                musicRows,
                key = { _, row -> row.joinToString("|") { it.title } },
            ) { rowIndex, row ->
                Row(
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 10.dp),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    row.forEachIndexed { index, spec ->
                        HomeMusicCard(
                            title = spec.title,
                            subtitle = spec.subtitle,
                            icon = spec.icon,
                            colors = spec.colors,
                            playing = spec.playing,
                            onClick = spec.onClick,
                            focusRequester = if (rowIndex == 0 && index == 0) initialFocus else null,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
            item(key = "more_head") {
                HomeSectionHeader("更多")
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
                            onClick = a.onClick,
                            modifier = Modifier.weight(1f),
                        )
                    }
                    repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
                }
            }
        }
    }
}

private data class HomeActionSpec(
    val title: String,
    val subtitle: String,
    val icon: ImageVector,
    val tint: Color,
    val onClick: () -> Unit,
)

@Composable
private fun HomeSectionHeader(title: String, trailing: String? = null) {
    Row(
        Modifier.fillMaxWidth().padding(start = 20.dp, end = 20.dp, top = 10.dp),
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
    playing: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(18.dp)
    Box(
        modifier = modifier
            .height(116.dp)
            .clip(shape)
            .background(Brush.linearGradient(colors))
            .border(
                width = if (focused) 3.dp else 1.dp,
                color = if (focused) TextMain else Color.White.copy(alpha = 0.10f),
                shape = shape,
            )
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .onFocusChanged { focused = it.isFocused }
            .clickable(onClick = onClick),
    ) {
        Box(
            Modifier.align(Alignment.BottomEnd).offset(x = 26.dp, y = 32.dp).size(96.dp)
                .clip(CircleShape).background(Color.White.copy(alpha = 0.14f)),
        )
        Box(
            Modifier.align(Alignment.TopEnd).offset(x = 14.dp, y = (-28).dp).size(64.dp)
                .clip(CircleShape).background(Color.White.copy(alpha = 0.08f)),
        )
        Column(Modifier.fillMaxSize().padding(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box(
                    Modifier.size(32.dp).clip(RoundedCornerShape(10.dp))
                        .background(Color.White.copy(alpha = 0.22f)),
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(icon, contentDescription = null, tint = Color.White, modifier = Modifier.size(18.dp))
                }
                Spacer(Modifier.weight(1f))
                if (playing) {
                    Box(
                        Modifier.size(24.dp).clip(CircleShape)
                            .background(Color.White.copy(alpha = 0.26f)),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            AppIcons.Play,
                            contentDescription = "正在播放",
                            tint = Color.White,
                            modifier = Modifier.size(12.dp),
                        )
                    }
                }
            }
            Spacer(Modifier.weight(1f))
            Text(
                title,
                color = Color.White,
                fontSize = 17.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                subtitle,
                color = Color.White.copy(alpha = 0.86f),
                fontSize = 12.sp,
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
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(16.dp)
    Column(
        modifier = modifier
            .height(108.dp)
            .clip(shape)
            .background(if (focused) FocusBg else Surface1)
            .border(
                width = if (focused) 2.dp else 1.dp,
                color = if (focused) Amber else Hairline,
                shape = shape,
            )
            .onFocusChanged { focused = it.isFocused }
            .clickable(onClick = onClick)
            .padding(14.dp),
    ) {
        Box(
            Modifier.size(34.dp).clip(CircleShape).background(tint.copy(alpha = 0.18f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(19.dp))
        }
        Spacer(Modifier.weight(1f))
        Text(
            title,
            color = TextMain,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        Spacer(Modifier.height(2.dp))
        Text(
            subtitle,
            color = TextDim,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

/** Shared back button for second-level pages so TV / remote users see a consistent target. */
@Composable
internal fun HubBackButton(onBack: () -> Unit, focusRequester: FocusRequester? = null) {
    IconButton(
        onClick = onBack,
        modifier = Modifier
            .size(48.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .focusRing(CircleShape),
    ) {
        Text("←", color = TextMain, fontSize = 26.sp)
    }
}

/** Pill-shaped secondary button used on the hub pages. */
@Composable
internal fun HubPillButton(
    label: String,
    onClick: () -> Unit,
    accent: Color = TextMain,
    modifier: Modifier = Modifier,
    focusRequester: FocusRequester? = null,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (focused) FocusBg else Surface2,
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Hairline),
        modifier = modifier
            .height(48.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = accent)
        }
    }
}

/**
 * 歌单 second-level page: lists self-created and U-disk / imported playlists, with 新建歌单 and
 * 导入歌单 actions at the top and a per-playlist 导出 button. Tapping a row opens its song list.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PlaylistHubScreen(
    playlists: List<Playlist>,
    player: PlayerUiState,
    proUnlocked: Boolean,
    onBack: () -> Unit,
    onCreate: () -> Unit,
    onImport: () -> Unit,
    onOpen: (String) -> Unit,
    onExport: (Playlist) -> Unit,
) {
    val tv = LocalTvMode.current
    val firstFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        if (tv) {
            delay(200)
            runCatching { firstFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HubBackButton(onBack, firstFocus)
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("歌单", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    "${playlists.size} 个歌单 · 自建与导入",
                    color = TextDim,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        FlowRow(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(
                onClick = onCreate,
                shape = RoundedCornerShape(14.dp),
                contentPadding = PaddingValues(horizontal = 18.dp),
                modifier = Modifier.height(48.dp).focusRing(RoundedCornerShape(14.dp), color = TextMain),
            ) {
                Icon(AppIcons.Plus, contentDescription = null, modifier = Modifier.size(18.dp))
                Spacer(Modifier.width(6.dp))
                Text("新建歌单", fontSize = 15.sp)
            }
            HubPillButton(
                label = if (proUnlocked) "导入歌单" else "导入歌单 · 专业版",
                accent = if (proUnlocked) TextMain else Amber,
                onClick = onImport,
            )
        }
        HorizontalDivider(color = Hairline)
        if (playlists.isEmpty()) {
            Column(
                Modifier.fillMaxSize().padding(32.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Icon(
                    AppIcons.Playlist,
                    contentDescription = null,
                    tint = Amber.copy(alpha = 0.7f),
                    modifier = Modifier.size(48.dp),
                )
                Spacer(Modifier.height(12.dp))
                Text("还没有歌单", style = MaterialTheme.typography.titleMedium, color = TextMain)
                Spacer(Modifier.height(8.dp))
                Text(
                    "点「新建歌单」创建自己的歌单，或点「导入歌单」从 .m3u8 文件导入（专业版功能）。",
                    color = TextDim,
                    fontSize = 14.sp,
                    textAlign = TextAlign.Center,
                )
            }
        } else {
            LazyColumn(
                Modifier.fillMaxSize(),
                contentPadding = PaddingValues(vertical = 6.dp, horizontal = 8.dp),
            ) {
                items(playlists, key = { it.id }) { p ->
                    PlaylistHubRow(
                        playlist = p,
                        playing = player.isPlaying && player.queuePlaylistId == p.id,
                        current = player.queuePlaylistId == p.id,
                        onOpen = { onOpen(p.id) },
                        onExport = if (p.tracks.isNotEmpty()) ({ onExport(p) }) else null,
                    )
                }
            }
        }
    }
}

@Composable
private fun PlaylistHubRow(
    playlist: Playlist,
    playing: Boolean,
    current: Boolean,
    onOpen: () -> Unit,
    onExport: (() -> Unit)?,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier.fillMaxWidth().heightIn(min = 74.dp)
            .padding(vertical = 3.dp)
            .clip(shape)
            .background(
                when {
                    focused -> FocusBg
                    current -> Amber.copy(alpha = 0.09f)
                    else -> Color.Transparent
                },
            )
            .border(
                if (focused) 2.dp else 0.dp,
                if (focused) Amber else Color.Transparent,
                shape,
            )
            .onFocusChanged { focused = it.isFocused }
            .clickable(onClick = onOpen)
            .padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(44.dp).clip(RoundedCornerShape(12.dp))
                .background(if (playlist.kind == PlaylistKind.M3U) Color(0xFF3F8CFF).copy(alpha = 0.18f) else Amber.copy(alpha = 0.16f)),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (playlist.kind == PlaylistKind.M3U) AppIcons.Folder else AppIcons.Playlist,
                contentDescription = null,
                tint = if (playlist.kind == PlaylistKind.M3U) Color(0xFF6FB1FF) else Amber,
                modifier = Modifier.size(22.dp),
            )
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                playlist.name,
                fontSize = 17.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (current) Amber else TextMain,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                buildString {
                    append("${playlist.tracks.size} 首")
                    append(" · ")
                    append(
                        when {
                            playlist.kind == PlaylistKind.USER -> "自建歌单"
                            playlist.imported -> "已导入歌单"
                            else -> "U 盘歌单"
                        },
                    )
                    if (playlist.missingCount > 0) append(" · 缺失 ${playlist.missingCount} 首")
                },
                color = TextDim,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (playing) {
            Icon(
                AppIcons.Play,
                contentDescription = "正在播放",
                tint = Amber,
                modifier = Modifier.size(16.dp),
            )
            Spacer(Modifier.width(4.dp))
        }
        if (onExport != null) {
            IconButton(
                onClick = onExport,
                modifier = Modifier.size(46.dp).focusRing(CircleShape),
            ) {
                Icon(
                    AppIcons.Export,
                    contentDescription = "导出歌单",
                    tint = TextDim,
                    modifier = Modifier.size(21.dp),
                )
            }
        }
    }
}

/**
 * 设置 second-level page: entry to 「音效与皮肤」 plus an about card. Selecting a setting
 * immediately persists and applies it, like the desktop app.
 */
@Composable
fun SettingsHubScreen(
    skinId: String,
    effectId: String,
    onOpenSoundSkin: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val versionName = remember(context) {
        runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull().orEmpty()
    }
    val activeFx = SoundEffects.find(effectId) ?: SoundEffects.OFF
    val activeSkin = AmberSkins.firstOrNull { it.id == skinId } ?: AmberSkins[0]
    val tv = LocalTvMode.current
    val firstFocus = remember { FocusRequester() }
    val scrollState = rememberScrollState()
    LaunchedEffect(Unit) {
        if (tv) {
            delay(200)
            runCatching { firstFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HubBackButton(onBack)
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("设置", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    "音效、皮肤与关于",
                    color = TextDim,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(color = Hairline)
        Column(
            Modifier.weight(1f).fillMaxWidth()
                .verticalScroll(scrollState)
                .tvDpadScroll(scrollState)
                .padding(horizontal = 20.dp, vertical = 16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            SettingsEntryRow(
                title = "音效与皮肤",
                subtitle = "音效：${activeFx.name} · 皮肤：${activeSkin.name}",
                hint = "15 种音效 · 6 套皮肤",
                icon = AppIcons.Tune,
                tint = Color(0xFF8B5CF6),
                onClick = onOpenSoundSkin,
                focusRequester = firstFocus,
            )
            SettingsAboutCard(
                versionName = versionName.ifBlank { "0.4.0" },
            )
        }
    }
}

@Composable
private fun SettingsEntryRow(
    title: String,
    subtitle: String,
    hint: String,
    icon: ImageVector,
    tint: Color,
    onClick: () -> Unit,
    focusRequester: FocusRequester? = null,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(16.dp)
    Surface(
        onClick = onClick,
        shape = shape,
        color = if (focused) FocusBg else Surface1,
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Hairline),
        modifier = Modifier.fillMaxWidth().heightIn(min = 82.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .onFocusChanged { focused = it.isFocused },
    ) {
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(tint.copy(alpha = 0.18f)),
                contentAlignment = Alignment.Center,
            ) {
                Icon(icon, contentDescription = null, tint = tint, modifier = Modifier.size(22.dp))
            }
            Spacer(Modifier.width(14.dp))
            Column(Modifier.weight(1f)) {
                Text(title, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = TextMain)
                Spacer(Modifier.height(3.dp))
                Text(subtitle, fontSize = 13.sp, color = TextDim, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Spacer(Modifier.width(10.dp))
            Column(horizontalAlignment = Alignment.End) {
                Text(hint, fontSize = 12.sp, color = TextDim, maxLines = 1)
                Spacer(Modifier.height(2.dp))
                Text("›", fontSize = 20.sp, color = TextDim)
            }
        }
    }
}

@Composable
private fun SettingsAboutCard(versionName: String) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth().widthIn(max = 760.dp),
    ) {
        Column(Modifier.padding(horizontal = 16.dp, vertical = 14.dp)) {
            Text("关于 Amber", fontSize = 17.sp, fontWeight = FontWeight.SemiBold, color = TextMain)
            Spacer(Modifier.height(6.dp))
            Text(
                "琥珀 Amber · 车机 / 电视 / 投影本地音乐播放器",
                fontSize = 13.sp,
                color = TextDim,
                lineHeight = 19.sp,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                "版本 $versionName · 曲库、歌单与喜欢记录只保存在本机；许可证完全离线校验。",
                fontSize = 13.sp,
                color = TextDim,
                lineHeight = 19.sp,
            )
        }
    }
}
