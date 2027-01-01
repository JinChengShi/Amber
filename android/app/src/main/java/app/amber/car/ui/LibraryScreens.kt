package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.itemsIndexed
import androidx.compose.foundation.lazy.itemsIndexed as listItemsIndexed
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.data.AlbumGroup
import app.amber.car.data.ArtistGroup
import app.amber.car.data.ArtistImages
import app.amber.car.data.CoverArt
import app.amber.car.data.DirectoryGroup
import app.amber.car.data.LibraryGroups
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.Track
import kotlinx.coroutines.delay

internal const val LOCAL_TAB_SONGS = "songs"
internal const val LOCAL_TAB_PLAYLISTS = "playlists"
internal const val LOCAL_TAB_ARTISTS = "artists"
internal const val LOCAL_TAB_ALBUMS = "albums"
internal const val LOCAL_TAB_DIRS = "dirs"

/** Counts shown after each 「本地音乐」 tab label (单曲 52 / 歌单 3 / 歌手 42 …). */
data class LocalTabCounts(
    val songs: Int = 0,
    val playlists: Int = 0,
    val artists: Int = 0,
    val albums: Int = 0,
    val dirs: Int = 0,
)

/**
 * Search field shown above the song / artist / album lists. On a TV remote a single-line text
 * field would grab the D-pad and pop the keyboard as soon as it receives focus, so on TV a
 * transparent shield sits on top of the field while it is idle: D-pad focus lands on the whole
 * bar, pressing OK enters the field (keyboard opens), and leaving the field (e.g. pressing down
 * to the list) puts the shield back.
 */
@Composable
internal fun ListSearchBar(
    query: String,
    onQueryChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    onLeaveField: (() -> Unit)? = null,
    fieldFocus: FocusRequester? = null,
) {
    val tv = LocalTvMode.current
    var active by remember { mutableStateOf(!tv) }
    var shieldFocused by remember { mutableStateOf(false) }
    var fieldFocused by remember { mutableStateOf(false) }
    val focus = fieldFocus ?: remember { FocusRequester() }
    val shieldFocus = remember { FocusRequester() }
    LaunchedEffect(tv, active) {
        if (tv && active) {
            delay(60)
            runCatching { focus.requestFocus() }
        }
    }
    val shape = RoundedCornerShape(12.dp)
    Box(modifier.fillMaxWidth().height(40.dp), contentAlignment = Alignment.CenterStart) {
        Surface(
            shape = shape,
            color = Surface1,
            border = BorderStroke(1.dp, if (fieldFocused || shieldFocused) Amber else Hairline),
            modifier = Modifier.fillMaxSize(),
        ) {
            Row(
                Modifier.fillMaxSize().padding(horizontal = 10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(
                    AppIcons.Search,
                    contentDescription = null,
                    tint = TextDim,
                    modifier = Modifier.size(16.dp),
                )
                Spacer(Modifier.width(6.dp))
                Box(Modifier.weight(1f), contentAlignment = Alignment.CenterStart) {
                    if (query.isEmpty()) {
                        Text(
                            if (tv) "$placeholder（按确定键输入）" else placeholder,
                            color = TextDim.copy(alpha = 0.8f),
                            fontSize = 13.sp,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    BasicTextField(
                        value = query,
                        onValueChange = onQueryChange,
                        singleLine = true,
                        textStyle = TextStyle(color = TextMain, fontSize = 14.sp),
                        cursorBrush = SolidColor(Amber),
                        modifier = Modifier.fillMaxWidth()
                            .focusProperties { canFocus = !tv || active }
                            .focusRequester(focus)
                            .onFocusChanged {
                                fieldFocused = it.isFocused
                                if (tv && !it.isFocused && active) active = false
                            }
                            .then(
                                if (onLeaveField != null) {
                                    Modifier.tvLeaveFieldOnDown(tv) { onLeaveField() }
                                } else {
                                    Modifier
                                },
                            ),
                    )
                }
            }
        }
        if (tv && !active) {
            Surface(
                onClick = { active = true },
                shape = shape,
                color = Color.Transparent,
                border = if (shieldFocused) BorderStroke(2.dp, Amber) else null,
                modifier = Modifier.matchParentSize()
                    .focusRequester(shieldFocus)
                    .onFocusChanged { shieldFocused = it.isFocused },
            ) {}
        }
    }
}

/** 「本地音乐」 switcher: 单曲 / 歌单 / 歌手 / 专辑 / 目录 in one compact row (KuGou style). */
@Composable
internal fun LocalModeTabs(
    mode: String,
    counts: LocalTabCounts,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LocalTabItem("单曲", counts.songs, mode == LOCAL_TAB_SONGS, LOCAL_TAB_SONGS) { onSelect(LOCAL_TAB_SONGS) }
        LocalTabItem("歌单", counts.playlists, mode == LOCAL_TAB_PLAYLISTS, LOCAL_TAB_PLAYLISTS) { onSelect(LOCAL_TAB_PLAYLISTS) }
        LocalTabItem("歌手", counts.artists, mode == LOCAL_TAB_ARTISTS, LOCAL_TAB_ARTISTS) { onSelect(LOCAL_TAB_ARTISTS) }
        LocalTabItem("专辑", counts.albums, mode == LOCAL_TAB_ALBUMS, LOCAL_TAB_ALBUMS) { onSelect(LOCAL_TAB_ALBUMS) }
        LocalTabItem("目录", counts.dirs, mode == LOCAL_TAB_DIRS, LOCAL_TAB_DIRS) { onSelect(LOCAL_TAB_DIRS) }
    }
}

@Composable
private fun LocalTabItem(
    label: String,
    count: Int,
    selected: Boolean,
    tabKey: String,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    Column(
        horizontalAlignment = Alignment.CenterHorizontally,
        modifier = Modifier
            .clip(shape)
            .background(if (focused) FocusBg else Color.Transparent)
            .then(if (focused) Modifier.border(2.dp, Amber, shape) else Modifier)
            .focusReturn("local-tab:$tabKey")
            .onFocusChanged { focused = it.isFocused }
            .clickable(onClick = onClick)
            .padding(horizontal = 4.dp, vertical = 4.dp),
    ) {
        Row(verticalAlignment = Alignment.Bottom) {
            Text(
                label,
                fontSize = 13.5.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Normal,
                color = if (selected) Amber else TextMain.copy(alpha = 0.72f),
                maxLines = 1,
                modifier = Modifier.alignByBaseline(),
            )
            Spacer(Modifier.width(2.dp))
            Text(
                "$count",
                fontSize = 10.sp,
                color = if (selected) Amber.copy(alpha = 0.85f) else TextDim.copy(alpha = 0.75f),
                maxLines = 1,
                modifier = Modifier.alignByBaseline(),
            )
        }
        Spacer(Modifier.height(3.dp))
        Box(
            Modifier.width(18.dp).height(2.dp).clip(RoundedCornerShape(1.dp))
                .background(if (selected) Amber else Color.Transparent),
        )
    }
}

/**
 * Shared header of every 「本地音乐」 tab: back button, compact title with a one-line summary and
 * the 单曲 / 歌单 / 歌手 / 专辑 / 目录 tab row right underneath.
 */
@Composable
internal fun LocalPageHeader(
    subtitle: String,
    mode: String,
    counts: LocalTabCounts,
    onBack: () -> Unit,
    onSelectTab: (String) -> Unit,
) {
    val tv = LocalTvMode.current
    val backFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(200)
            runCatching { backFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxWidth()) {
        Row(
            Modifier.fillMaxWidth().padding(start = 10.dp, end = 16.dp, top = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(
                onClick = onBack,
                modifier = Modifier.size(40.dp).focusRequester(backFocus).focusRing(CircleShape),
            ) {
                Text("←", color = TextMain, fontSize = 23.sp)
            }
            Spacer(Modifier.width(2.dp))
            Text(
                "本地音乐",
                color = TextMain,
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
            )
            Spacer(Modifier.width(10.dp))
            Text(
                subtitle,
                color = TextDim,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
        }
        LocalModeTabs(
            mode = mode,
            counts = counts,
            onSelect = onSelectTab,
            modifier = Modifier.padding(start = 12.dp, end = 12.dp, top = 2.dp),
        )
    }
}

/** Icon-only round button used on the compact 「本地音乐」 action row (全选 / 重新扫描 / 存储与扫描). */
@Composable
internal fun LocalActionIcon(
    icon: ImageVector,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = CircleShape,
        color = if (focused) FocusBg else Color.Transparent,
        border = if (focused) BorderStroke(2.dp, Amber) else null,
        modifier = modifier.size(38.dp).focusReturn().onFocusChanged { focused = it.isFocused },
    ) {
        Box(contentAlignment = Alignment.Center) {
            Icon(
                icon,
                contentDescription = description,
                tint = if (enabled) TextDim else TextDim.copy(alpha = 0.35f),
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

/**
 * Amber 「播放全部」 pill shown on the compact 「本地音乐」 action row. It always keeps its label
 * (also on phones) with compact padding and single-line text so the button never clips or turns
 * into an unlabelled circle, while still leaving room for the search box on a 360dp-wide phone.
 */
@Composable
internal fun LocalPlayAllButton(
    onClick: () -> Unit,
    enabled: Boolean,
    modifier: Modifier = Modifier,
) {
    val shape = RoundedCornerShape(18.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = if (enabled) Amber else Amber.copy(alpha = 0.42f),
        modifier = modifier.height(36.dp).focusReturn().focusRing(shape, color = TextMain),
    ) {
        Row(
            Modifier.padding(start = 10.dp, end = 11.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Icon(
                AppIcons.Play,
                contentDescription = null,
                tint = OnAccent,
                modifier = Modifier.size(13.dp),
            )
            Spacer(Modifier.width(4.dp))
            Text(
                "播放全部",
                color = OnAccent,
                fontSize = 12.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                softWrap = false,
            )
        }
    }
}

/** Small pill button used while multi-selecting songs (全选 / 添加到歌单 / 取消). */
@Composable
internal fun CompactChip(
    label: String,
    enabled: Boolean = true,
    primary: Boolean = false,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    val shape = RoundedCornerShape(12.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = when {
            !enabled -> Surface2.copy(alpha = 0.45f)
            primary -> Amber
            else -> Surface2
        },
        border = if (enabled && primary) null else BorderStroke(1.dp, Hairline),
        modifier = modifier.height(36.dp).focusReturn().focusRing(shape, color = TextMain),
    ) {
        Box(Modifier.padding(horizontal = 12.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                color = when {
                    !enabled -> TextDim.copy(alpha = 0.5f)
                    primary -> OnAccent
                    else -> TextMain
                },
                maxLines = 1,
            )
        }
    }
}

/** Search box + 重新扫描 icon sharing one row, used under the tabs of 歌单 / 歌手 / 专辑 / 目录. */
@Composable
private fun LocalSearchRow(
    query: String,
    onQueryChange: (String) -> Unit,
    placeholder: String,
    onRescan: () -> Unit,
    onLeaveField: () -> Unit,
) {
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        ListSearchBar(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = placeholder,
            modifier = Modifier.weight(1f),
            onLeaveField = onLeaveField,
        )
        Spacer(Modifier.width(2.dp))
        LocalActionIcon(AppIcons.Refresh, "重新扫描", onRescan)
    }
}

/** 本地音乐 · 目录: every folder on storage that directly contains audio files. */
@Composable
fun DirectoryScreen(
    directories: List<DirectoryGroup>,
    totalTracks: Int,
    query: String,
    onQueryChange: (String) -> Unit,
    onBack: () -> Unit,
    onOpen: (DirectoryGroup) -> Unit,
    onRescan: () -> Unit,
    mode: String,
    counts: LocalTabCounts,
    onSelectTab: (String) -> Unit,
) {
    val tv = LocalTvMode.current
    val firstRowFocus = remember { FocusRequester() }
    val filtered = remember(directories, query) {
        val q = query.trim()
        if (q.isEmpty()) directories
        else directories.filter {
            it.name.contains(q, ignoreCase = true) || it.displayPath.contains(q, ignoreCase = true)
        }
    }
    val q = query.trim()
    LaunchedEffect(tv) {
        if (tv) {
            delay(220)
            runCatching { if (filtered.isNotEmpty()) firstRowFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        LocalPageHeader(
            subtitle = "${directories.size} 个目录 · $totalTracks 首",
            mode = mode,
            counts = counts,
            onBack = onBack,
            onSelectTab = onSelectTab,
        )
        LocalSearchRow(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索目录",
            onRescan = onRescan,
            onLeaveField = { runCatching { if (filtered.isNotEmpty()) firstRowFocus.requestFocus() } },
        )
        if (q.isNotEmpty() && directories.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 个目录 / 共 ${directories.size} 个",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 2.dp),
            )
        }
        if (directories.isEmpty()) {
            GridEmpty("曲库里还没有歌曲，先去「本地音乐」重新扫描")
        } else if (filtered.isEmpty()) {
            GridEmpty("没有找到匹配「$q」的目录")
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
            ) {
                listItemsIndexed(filtered, key = { _, d -> d.path }) { index, dir ->
                    DirectoryRow(
                        group = dir,
                        focusRequester = if (index == 0) firstRowFocus else null,
                        onClick = { onOpen(dir) },
                    )
                }
            }
        }
    }
}

@Composable
private fun DirectoryRow(
    group: DirectoryGroup,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = Modifier.fillMaxWidth()
            .padding(vertical = 4.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .focusReturn("dir:${group.path}")
            .onFocusChanged { focused = it.isFocused }
            .clip(shape)
            .background(if (focused) FocusBg else Surface1)
            .border(
                if (focused) 2.dp else 1.dp,
                if (focused) Amber else Hairline,
                shape,
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(46.dp).clip(RoundedCornerShape(12.dp)).background(AmberSoft),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                AppIcons.Folder,
                contentDescription = null,
                tint = Amber,
                modifier = Modifier.size(24.dp),
            )
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(
                group.name,
                color = if (focused) Amber else TextMain,
                fontSize = 17.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                "${group.displayPath} · ${group.tracks.size} 首",
                color = TextDim,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(8.dp))
        Text("›", color = TextDim, fontSize = 22.sp)
    }
}

/** 本地音乐 · 歌单: self-created playlists and local .m3u / .m3u8 playlists found on storage. */
@Composable
fun LocalPlaylistListScreen(
    playlists: List<Playlist>,
    query: String,
    onQueryChange: (String) -> Unit,
    onBack: () -> Unit,
    onOpen: (Playlist) -> Unit,
    onRescan: () -> Unit,
    mode: String,
    counts: LocalTabCounts,
    onSelectTab: (String) -> Unit,
) {
    val tv = LocalTvMode.current
    val firstRowFocus = remember { FocusRequester() }
    val filtered = remember(playlists, query) {
        val q = query.trim()
        if (q.isEmpty()) playlists
        else playlists.filter {
            it.name.contains(q, ignoreCase = true) ||
                it.tracks.any { t -> t.displayTitle.contains(q, ignoreCase = true) || t.artist.contains(q, ignoreCase = true) }
        }
    }
    val q = query.trim()
    LaunchedEffect(tv) {
        if (tv) {
            delay(220)
            runCatching { if (filtered.isNotEmpty()) firstRowFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        LocalPageHeader(
            subtitle = "${playlists.size} 个歌单",
            mode = mode,
            counts = counts,
            onBack = onBack,
            onSelectTab = onSelectTab,
        )
        LocalSearchRow(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索歌单",
            onRescan = onRescan,
            onLeaveField = { runCatching { if (filtered.isNotEmpty()) firstRowFocus.requestFocus() } },
        )
        if (q.isNotEmpty() && playlists.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 个歌单 / 共 ${playlists.size} 个",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 2.dp),
            )
        }
        if (playlists.isEmpty()) {
            GridEmpty("还没有歌单\n到首页「歌单」新建，或把 .m3u8 歌单文件放到 U 盘 / 本机后重新扫描")
        } else if (filtered.isEmpty()) {
            GridEmpty("没有找到匹配「$q」的歌单")
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
            ) {
                listItemsIndexed(filtered, key = { _, p -> p.id }) { index, playlist ->
                    LocalPlaylistRow(
                        playlist = playlist,
                        focusRequester = if (index == 0) firstRowFocus else null,
                        onClick = { onOpen(playlist) },
                    )
                }
            }
        }
    }
}

@Composable
private fun LocalPlaylistRow(
    playlist: Playlist,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = Modifier.fillMaxWidth()
            .padding(vertical = 4.dp)
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .focusReturn("local-playlist:${playlist.id}")
            .onFocusChanged { focused = it.isFocused }
            .clip(shape)
            .background(if (focused) FocusBg else Surface1)
            .border(
                if (focused) 2.dp else 1.dp,
                if (focused) Amber else Hairline,
                shape,
            )
            .clickable(onClick = onClick)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(
            Modifier.size(42.dp).clip(RoundedCornerShape(10.dp)).background(AmberSoft),
            contentAlignment = Alignment.Center,
        ) {
            Icon(
                if (playlist.kind == PlaylistKind.M3U) AppIcons.Playlist else AppIcons.MusicNote,
                contentDescription = null,
                tint = Amber,
                modifier = Modifier.size(20.dp),
            )
        }
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(
                playlist.name,
                color = if (focused) Amber else TextMain,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(2.dp))
            Text(
                playlistMeta(playlist),
                color = TextDim,
                fontSize = 12.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        Spacer(Modifier.width(8.dp))
        Text("›", color = TextDim, fontSize = 20.sp)
    }
}

/** 本地音乐 · 歌手: a grid of artist cards whose photos are looked up online automatically. */
@Composable
fun ArtistGridScreen(
    artists: List<ArtistGroup>,
    totalTracks: Int,
    query: String,
    onQueryChange: (String) -> Unit,
    onBack: () -> Unit,
    onOpen: (ArtistGroup) -> Unit,
    onRescan: () -> Unit,
    mode: String,
    counts: LocalTabCounts,
    onSelectTab: (String) -> Unit,
) {
    val tv = LocalTvMode.current
    val firstCardFocus = remember { FocusRequester() }
    val filtered = remember(artists, query) {
        if (query.isBlank()) artists else artists.filter { LibraryGroups.artistMatches(it, query) }
    }
    val q = query.trim()
    LaunchedEffect(tv) {
        if (tv) {
            delay(220)
            runCatching { if (filtered.isNotEmpty()) firstCardFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        LocalPageHeader(
            subtitle = "${artists.size} 位歌手 · $totalTracks 首",
            mode = mode,
            counts = counts,
            onBack = onBack,
            onSelectTab = onSelectTab,
        )
        LocalSearchRow(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索歌手",
            onRescan = onRescan,
            onLeaveField = { runCatching { if (filtered.isNotEmpty()) firstCardFocus.requestFocus() } },
        )
        if (q.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 位歌手 / 共 ${artists.size} 位",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 2.dp),
            )
        }
        if (artists.isEmpty()) {
            GridEmpty("曲库里还没有歌曲，先去「本地音乐」重新扫描")
        } else if (filtered.isEmpty()) {
            GridEmpty("没有找到匹配「$q」的歌手")
        } else {
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val columns = (maxWidth / 132.dp).toInt().coerceIn(2, 8)
                LazyVerticalGrid(
                    columns = GridCells.Fixed(columns),
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(filtered, key = { _, a -> a.key }) { index, artist ->
                        ArtistCard(
                            artist = artist,
                            focusRequester = if (index == 0) firstCardFocus else null,
                            onClick = { onOpen(artist) },
                        )
                    }
                }
            }
        }
    }
}

/** 本地音乐 · 专辑: a grid of album cards using the embedded cover art. */
@Composable
fun AlbumGridScreen(
    albums: List<AlbumGroup>,
    totalTracks: Int,
    query: String,
    onQueryChange: (String) -> Unit,
    onBack: () -> Unit,
    onOpen: (AlbumGroup) -> Unit,
    onRescan: () -> Unit,
    mode: String,
    counts: LocalTabCounts,
    onSelectTab: (String) -> Unit,
) {
    val tv = LocalTvMode.current
    val firstCardFocus = remember { FocusRequester() }
    val filtered = remember(albums, query) {
        if (query.isBlank()) albums else albums.filter { LibraryGroups.albumMatches(it, query) }
    }
    val q = query.trim()
    LaunchedEffect(tv) {
        if (tv) {
            delay(220)
            runCatching { if (filtered.isNotEmpty()) firstCardFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        LocalPageHeader(
            subtitle = "${albums.size} 张专辑 · $totalTracks 首",
            mode = mode,
            counts = counts,
            onBack = onBack,
            onSelectTab = onSelectTab,
        )
        LocalSearchRow(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索专辑或歌手",
            onRescan = onRescan,
            onLeaveField = { runCatching { if (filtered.isNotEmpty()) firstCardFocus.requestFocus() } },
        )
        if (q.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 张专辑 / 共 ${albums.size} 张",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 2.dp),
            )
        }
        if (albums.isEmpty()) {
            GridEmpty("曲库里还没有歌曲，先去「本地音乐」重新扫描")
        } else if (filtered.isEmpty()) {
            GridEmpty("没有找到匹配「$q」的专辑")
        } else {
            BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
                val columns = (maxWidth / 132.dp).toInt().coerceIn(2, 8)
                LazyVerticalGrid(
                    columns = GridCells.Fixed(columns),
                    modifier = Modifier.fillMaxSize(),
                    contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 4.dp, bottom = 14.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    itemsIndexed(filtered, key = { _, a -> a.key }) { index, album ->
                        AlbumCard(
                            album = album,
                            focusRequester = if (index == 0) firstCardFocus else null,
                            onClick = { onOpen(album) },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun GridEmpty(message: String) {
    Box(
        Modifier.fillMaxSize().padding(32.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(message, color = TextDim, fontSize = 15.sp, textAlign = TextAlign.Center)
    }
}

@Composable
private fun ArtistCard(
    artist: ArtistGroup,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val photo = rememberArtistPhoto(artist.name)
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier = Modifier.fillMaxWidth()
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .focusReturn("artist:${artist.key}")
            .onFocusChanged { focused = it.isFocused }
            .clip(shape)
            .background(if (focused) FocusBg else Color.Transparent)
            .border(
                if (focused) 2.dp else 1.dp,
                if (focused) Amber else Color.Transparent,
                shape,
            )
            .clickable(onClick = onClick)
            .padding(8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(16.dp))
                .background(Surface2),
            contentAlignment = Alignment.Center,
        ) {
            if (photo != null) {
                Image(
                    bitmap = photo,
                    contentDescription = artist.name,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                ArtistFallback(artist.name)
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(
            artist.name,
            color = if (focused) Amber else TextMain,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(2.dp))
        Text(
            "${artist.tracks.size} 首",
            color = TextDim,
            fontSize = 12.sp,
            maxLines = 1,
        )
    }
}

@Composable
private fun AlbumCard(
    album: AlbumGroup,
    focusRequester: FocusRequester?,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val cover = rememberAlbumCover(album.key, album.tracks)
    val shape = RoundedCornerShape(18.dp)
    Column(
        modifier = Modifier.fillMaxWidth()
            .then(if (focusRequester != null) Modifier.focusRequester(focusRequester) else Modifier)
            .focusReturn("album:${album.key}")
            .onFocusChanged { focused = it.isFocused }
            .clip(shape)
            .background(if (focused) FocusBg else Color.Transparent)
            .border(
                if (focused) 2.dp else 1.dp,
                if (focused) Amber else Color.Transparent,
                shape,
            )
            .clickable(onClick = onClick)
            .padding(8.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier.fillMaxWidth().aspectRatio(1f).clip(RoundedCornerShape(16.dp))
                .background(Surface2),
            contentAlignment = Alignment.Center,
        ) {
            if (cover != null) {
                Image(
                    bitmap = cover,
                    contentDescription = album.name,
                    contentScale = ContentScale.Crop,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
                    Icon(
                        AppIcons.Album,
                        contentDescription = null,
                        tint = TextDim.copy(alpha = 0.75f),
                        modifier = Modifier.fillMaxSize(0.40f),
                    )
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Text(
            album.name,
            color = if (focused) Amber else TextMain,
            fontSize = 15.sp,
            fontWeight = FontWeight.SemiBold,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
        Spacer(Modifier.height(2.dp))
        Text(
            buildString {
                if (album.artist.isNotBlank()) {
                    append(album.artist)
                    append(" · ")
                }
                append("${album.tracks.size} 首")
            },
            color = TextDim,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun ArtistFallback(name: String) {
    Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) {
        if (LibraryGroups.isUnknownArtistName(name)) {
            Icon(
                AppIcons.Artist,
                contentDescription = null,
                tint = TextDim.copy(alpha = 0.75f),
                modifier = Modifier.fillMaxSize(0.42f),
            )
        } else {
            Box(
                Modifier.fillMaxSize(0.56f).clip(CircleShape).background(
                    Brush.linearGradient(
                        listOf(Amber.copy(alpha = 0.42f), Amber.copy(alpha = 0.14f)),
                    ),
                ),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    name.trim().take(1).uppercase(),
                    color = TextMain,
                    fontSize = 26.sp,
                    fontWeight = FontWeight.Bold,
                )
            }
        }
    }
}

/** Artist photo from the disk/memory cache; null while loading or when no photo was found. */
@Composable
private fun rememberArtistPhoto(artist: String): ImageBitmap? {
    val context = LocalContext.current
    val bitmap by produceState<ImageBitmap?>(
        initialValue = ArtistImages.memoryCached(artist)?.asImageBitmap(),
        artist,
    ) {
        value = ArtistImages.load(context, artist)?.asImageBitmap()
    }
    return bitmap
}

/**
 * Embedded cover art of an album, trying a few tracks until one has a picture. The grid only
 * needs a small thumbnail: decoding is done on CoverArt's two background lanes and backed by the
 * disk thumbnail cache, so scrolling never blocks playback or re-parses audio files.
 */
@Composable
private fun rememberAlbumCover(albumKey: String, tracks: List<Track>): ImageBitmap? {
    val context = LocalContext.current
    val cacheKey = "album:$albumKey"
    val paths = remember(tracks) { tracks.take(4).map { it.path } }
    val bitmap by produceState<ImageBitmap?>(
        initialValue = CoverArt.memoryCached(cacheKey, CoverArt.GRID_PX)?.asImageBitmap(),
        cacheKey,
        paths,
    ) {
        value = CoverArt.load(context, cacheKey, paths, CoverArt.GRID_PX)?.asImageBitmap()
    }
    return bitmap
}
