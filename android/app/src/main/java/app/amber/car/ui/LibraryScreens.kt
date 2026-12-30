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
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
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
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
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
import app.amber.car.data.Track
import kotlinx.coroutines.delay

internal const val LOCAL_TAB_SONGS = "songs"
internal const val LOCAL_TAB_ARTISTS = "artists"
internal const val LOCAL_TAB_ALBUMS = "albums"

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
    val focus = fieldFocus ?: remember { FocusRequester() }
    val shieldFocus = remember { FocusRequester() }
    LaunchedEffect(tv, active) {
        if (tv && active) {
            delay(60)
            runCatching { focus.requestFocus() }
        }
    }
    Row(
        modifier.fillMaxWidth().padding(vertical = 2.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.weight(1f).height(52.dp)) {
            OutlinedTextField(
                value = query,
                onValueChange = onQueryChange,
                placeholder = {
                    Text(
                        if (tv) "$placeholder（按确定键输入）" else placeholder,
                        color = TextDim.copy(alpha = 0.8f),
                        fontSize = 14.sp,
                    )
                },
                leadingIcon = {
                    Icon(
                        AppIcons.Search,
                        contentDescription = null,
                        tint = TextDim,
                        modifier = Modifier.size(18.dp),
                    )
                },
                singleLine = true,
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.fillMaxSize()
                    .focusProperties { canFocus = !tv || active }
                    .focusRequester(focus)
                    .onFocusChanged { if (tv && !it.isFocused && active) active = false }
                    .then(
                        if (onLeaveField != null) {
                            Modifier.tvLeaveFieldOnDown(tv) { onLeaveField() }
                        } else {
                            Modifier
                        },
                    ),
            )
            if (tv && !active) {
                Surface(
                    onClick = { active = true },
                    shape = RoundedCornerShape(14.dp),
                    color = Color.Transparent,
                    border = if (shieldFocused) BorderStroke(2.dp, Amber) else null,
                    modifier = Modifier.matchParentSize()
                        .focusRequester(shieldFocus)
                        .onFocusChanged { shieldFocused = it.isFocused },
                ) {}
            }
        }
    }
}

/** 本地音乐 switcher: 歌曲 / 艺人 / 专辑. */
@Composable
internal fun LocalModeTabs(
    mode: String,
    trackCount: Int,
    artistCount: Int,
    albumCount: Int,
    onSelect: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Row(
        modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        LocalTabPill("歌曲 $trackCount", mode == LOCAL_TAB_SONGS) { onSelect(LOCAL_TAB_SONGS) }
        LocalTabPill("艺人 $artistCount", mode == LOCAL_TAB_ARTISTS) { onSelect(LOCAL_TAB_ARTISTS) }
        LocalTabPill("专辑 $albumCount", mode == LOCAL_TAB_ALBUMS) { onSelect(LOCAL_TAB_ALBUMS) }
    }
}

@Composable
private fun LocalTabPill(label: String, selected: Boolean, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Surface(
        onClick = onClick,
        shape = shape,
        color = when {
            selected -> Amber.copy(alpha = 0.18f)
            focused -> FocusBg
            else -> Surface2
        },
        border = BorderStroke(
            if (focused) 2.dp else 1.dp,
            when {
                focused -> Amber
                selected -> Amber.copy(alpha = 0.75f)
                else -> Hairline
            },
        ),
        modifier = Modifier.onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 16.dp, vertical = 10.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 15.sp,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                color = if (selected) Amber else TextMain,
            )
        }
    }
}

@Composable
private fun GridHeader(
    title: String,
    subtitle: String,
    onBack: () -> Unit,
    backFocus: FocusRequester,
) {
    Row(
        Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        HubBackButton(onBack, backFocus)
        Spacer(Modifier.width(4.dp))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleLarge, color = TextMain)
            Text(
                subtitle,
                color = TextDim,
                fontSize = 13.sp,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

/** 本地音乐 · 目录: every folder on storage that directly contains audio files. */
@Composable
fun DirectoryScreen(
    directories: List<DirectoryGroup>,
    totalTracks: Int,
    onBack: () -> Unit,
    onOpen: (DirectoryGroup) -> Unit,
) {
    val tv = LocalTvMode.current
    val backFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(200)
            runCatching { backFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        GridHeader(
            title = "目录",
            subtitle = "${directories.size} 个目录有音频文件 · 共 $totalTracks 首",
            onBack = onBack,
            backFocus = backFocus,
        )
        if (directories.isEmpty()) {
            GridEmpty("曲库里还没有歌曲，先去「本地音乐」重新扫描")
        } else {
            LazyColumn(
                modifier = Modifier.weight(1f).fillMaxWidth(),
                contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
            ) {
                listItemsIndexed(directories, key = { _, d -> d.path }) { _, dir ->
                    DirectoryRow(
                        group = dir,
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
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(14.dp)
    Row(
        modifier = Modifier.fillMaxWidth()
            .padding(vertical = 4.dp)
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

/** 本地音乐 · 艺人: a grid of artist cards whose photos are looked up online automatically. */
@Composable
fun ArtistGridScreen(
    artists: List<ArtistGroup>,
    totalTracks: Int,
    query: String,
    onQueryChange: (String) -> Unit,
    onBack: () -> Unit,
    onOpen: (ArtistGroup) -> Unit,
    tabs: @Composable () -> Unit,
) {
    val tv = LocalTvMode.current
    val backFocus = remember { FocusRequester() }
    val firstCardFocus = remember { FocusRequester() }
    val filtered = remember(artists, query) {
        if (query.isBlank()) artists else artists.filter { LibraryGroups.artistMatches(it, query) }
    }
    LaunchedEffect(Unit) {
        if (tv) {
            delay(200)
            runCatching { backFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        GridHeader(
            title = "艺人",
            subtitle = "${artists.size} 位艺人 · $totalTracks 首 · 自动联网匹配照片",
            onBack = onBack,
            backFocus = backFocus,
        )
        tabs()
        ListSearchBar(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索艺人",
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
            onLeaveField = { runCatching { firstCardFocus.requestFocus() } },
        )
        val q = query.trim()
        if (q.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 位艺人 / 共 ${artists.size} 位",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 2.dp),
            )
        }
        if (artists.isEmpty()) {
            GridEmpty("曲库里还没有歌曲，先去「本地音乐」重新扫描")
        } else if (filtered.isEmpty()) {
            GridEmpty("没有找到匹配「$q」的艺人")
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
    tabs: @Composable () -> Unit,
) {
    val tv = LocalTvMode.current
    val backFocus = remember { FocusRequester() }
    val firstCardFocus = remember { FocusRequester() }
    val filtered = remember(albums, query) {
        if (query.isBlank()) albums else albums.filter { LibraryGroups.albumMatches(it, query) }
    }
    LaunchedEffect(Unit) {
        if (tv) {
            delay(200)
            runCatching { backFocus.requestFocus() }
        }
    }
    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        GridHeader(
            title = "专辑",
            subtitle = "${albums.size} 张专辑 · $totalTracks 首",
            onBack = onBack,
            backFocus = backFocus,
        )
        tabs()
        ListSearchBar(
            query = query,
            onQueryChange = onQueryChange,
            placeholder = "搜索专辑或艺人",
            modifier = Modifier.padding(horizontal = 20.dp, vertical = 4.dp),
            onLeaveField = { runCatching { firstCardFocus.requestFocus() } },
        )
        val q = query.trim()
        if (q.isNotEmpty()) {
            Text(
                "匹配 ${filtered.size} 张专辑 / 共 ${albums.size} 张",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 2.dp),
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
