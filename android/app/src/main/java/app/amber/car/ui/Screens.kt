package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.R
import app.amber.car.data.Playlist
import app.amber.car.data.PlaylistKind
import app.amber.car.data.Track
import app.amber.car.data.formatTime
import app.amber.car.data.formatTotalDuration
import app.amber.car.playback.PlayerUiState

@Composable
fun PermissionScreen(onRequest: () -> Unit, onRecheck: () -> Unit) {
    Box(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).padding(32.dp),
        contentAlignment = Alignment.Center,
    ) {
        Column(
            horizontalAlignment = Alignment.CenterHorizontally,
            modifier = Modifier.widthIn(max = 640.dp),
        ) {
            Image(painterResource(R.mipmap.ic_launcher), contentDescription = null, modifier = Modifier.size(84.dp))
            Spacer(Modifier.height(22.dp))
            Text("琥珀 Amber · 车机版", style = MaterialTheme.typography.headlineSmall, color = TextMain)
            Spacer(Modifier.height(8.dp))
            Text("只做一件事：把歌单放在车上，稳定地放歌", color = TextDim, fontSize = 16.sp)
            Spacer(Modifier.height(28.dp))
            Surface(
                shape = RoundedCornerShape(20.dp),
                color = Surface1,
                border = BorderStroke(1.dp, Hairline),
            ) {
                Column(Modifier.padding(24.dp)) {
                    Text("需要文件访问权限", style = MaterialTheme.typography.titleMedium, color = Amber)
                    Spacer(Modifier.height(10.dp))
                    Text(
                        "用于读取本机和 U 盘里的音频文件与歌单（.m3u / .m3u8）。\n" +
                            "应用完全离线，不联网、不上传任何文件，也不会修改或删除你的音乐。",
                        color = TextMain,
                        fontSize = 16.sp,
                        lineHeight = 24.sp,
                    )
                    Spacer(Modifier.height(12.dp))
                    Text(
                        "Android 11 及以上：在系统页面打开「允许管理所有文件」，返回后自动继续。",
                        color = TextDim,
                        fontSize = 14.sp,
                        lineHeight = 21.sp,
                    )
                }
            }
            Spacer(Modifier.height(28.dp))
            Button(
                onClick = onRequest,
                modifier = Modifier.height(60.dp).widthIn(min = 280.dp),
                shape = RoundedCornerShape(16.dp),
            ) {
                Text("去授权 / 打开设置", fontSize = 18.sp)
            }
            Spacer(Modifier.height(10.dp))
            TextButton(onClick = onRecheck, modifier = Modifier.height(52.dp)) {
                Text("已完成授权，重新检查", fontSize = 16.sp, color = TextDim)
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

@Composable
fun Sidebar(
    playlists: List<Playlist>,
    selectedId: String?,
    player: PlayerUiState,
    loading: Boolean,
    onSelect: (String) -> Unit,
    onCreate: () -> Unit,
    onRescan: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier.background(MaterialTheme.colorScheme.background).padding(top = 16.dp)) {
        Row(Modifier.padding(horizontal = 20.dp), verticalAlignment = Alignment.CenterVertically) {
            Image(painterResource(R.mipmap.ic_launcher), contentDescription = null, modifier = Modifier.size(42.dp))
            Spacer(Modifier.width(12.dp))
            Column {
                Text("琥珀 Amber", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text("车机版 · 歌单播放", color = Amber, fontSize = 12.sp, letterSpacing = 1.sp)
            }
        }
        Spacer(Modifier.height(16.dp))
        Row(
            Modifier.padding(horizontal = 14.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            SidebarAction(
                label = "新建歌单",
                primary = true,
                onClick = onCreate,
                modifier = Modifier.weight(1f),
            )
            SidebarAction(
                label = if (loading) "扫描中…" else "重新扫描",
                enabled = !loading,
                onClick = onRescan,
                modifier = Modifier.weight(1f),
            )
        }
        Spacer(Modifier.height(16.dp))
        Row(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("我的歌单", color = TextDim, fontSize = 12.sp, letterSpacing = 1.2.sp)
            Spacer(Modifier.weight(1f))
            Text("${playlists.size} 个", color = TextDim, fontSize = 12.sp)
        }
        Spacer(Modifier.height(6.dp))
        LazyColumn(
            Modifier.weight(1f).fillMaxWidth(),
            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            items(playlists, key = { it.id }) { p ->
                SidebarPlaylistRow(
                    playlist = p,
                    selected = p.id == selectedId,
                    playing = p.id == player.queuePlaylistId && player.isPlaying,
                    onClick = { onSelect(p.id) },
                )
            }
            if (loading) {
                item {
                    Row(
                        Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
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
}

@Composable
private fun SidebarAction(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    enabled: Boolean = true,
) {
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(12.dp),
        color = if (primary) Amber else Surface2,
        border = if (primary) null else BorderStroke(1.dp, Hairline),
        modifier = modifier.height(46.dp),
    ) {
        Box(contentAlignment = Alignment.Center) {
            Text(
                label,
                color = when {
                    !enabled -> TextDim
                    primary -> Color(0xFF201600)
                    else -> TextMain
                },
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

@Composable
private fun SidebarPlaylistRow(playlist: Playlist, selected: Boolean, playing: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (selected) AmberSoft.copy(alpha = 0.55f) else Color.Transparent,
        modifier = Modifier.fillMaxWidth().height(64.dp),
    ) {
        Row(
            Modifier.fillMaxSize().padding(horizontal = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier.width(4.dp).height(28.dp).clip(RoundedCornerShape(2.dp))
                    .background(if (selected) Amber else Color.Transparent),
            )
            Spacer(Modifier.width(10.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    playlist.name,
                    fontSize = 17.sp,
                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                    color = if (selected) TextMain else TextMain.copy(alpha = 0.92f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Spacer(Modifier.height(2.dp))
                Text(
                    "${playlist.subtitle} · ${playlist.tracks.size} 首",
                    fontSize = 12.sp,
                    color = TextDim,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            if (playing) {
                Icon(AppIcons.Play, contentDescription = "正在播放", tint = Amber, modifier = Modifier.size(16.dp))
            }
        }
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
    modifier: Modifier = Modifier,
) {
    Column(modifier.fillMaxSize()) {
        Column(Modifier.fillMaxWidth().padding(start = 20.dp, end = 24.dp, top = 16.dp, bottom = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (showBack) {
                    IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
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
                    modifier = Modifier.height(50.dp),
                    contentPadding = PaddingValues(horizontal = 20.dp),
                ) {
                    Icon(AppIcons.Play, contentDescription = null, modifier = Modifier.size(20.dp))
                    Spacer(Modifier.width(8.dp))
                    Text("播放全部", fontSize = 16.sp)
                }
                SoftButton("随机播放", onClick = onShuffle, enabled = playlist.tracks.isNotEmpty())
                when (playlist.kind) {
                    PlaylistKind.USER -> {
                        if (onEditTracks != null) SoftButton("选择歌曲", onClick = onEditTracks)
                        if (onRename != null) SoftButton("改名", onClick = onRename)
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
                        else -> "把音乐文件和 playlist.m3u8 歌单放到 U 盘或本机，然后点「重新扫描」。"
                    },
                    color = TextDim,
                    fontSize = 14.sp,
                )
                Spacer(Modifier.height(18.dp))
                when (playlist.kind) {
                    PlaylistKind.USER -> if (onEditTracks != null) {
                        SoftButton("选择歌曲", onClick = onEditTracks)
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
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = RoundedCornerShape(14.dp),
        color = Surface2,
        border = BorderStroke(1.dp, if (danger) Color(0xFF5B2A2A) else Hairline),
        modifier = Modifier.height(50.dp),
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
    Column(Modifier.fillMaxWidth().background(if (current) Amber.copy(alpha = 0.09f) else Color.Transparent)) {
        Row(
            Modifier.fillMaxWidth().height(64.dp).clickable(onClick = onClick).padding(horizontal = 24.dp),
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
        when (p.kind) {
            PlaylistKind.ALL -> "本机与 U 盘"
            PlaylistKind.USER -> "自建歌单"
            PlaylistKind.M3U -> "U 盘歌单"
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
    val filtered = remember(query, allTracks) {
        val q = query.trim()
        if (q.isEmpty()) allTracks
        else allTracks.filter {
            it.title.contains(q, ignoreCase = true) || it.artist.contains(q, ignoreCase = true)
        }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp)) {
                Text("←", color = TextMain, fontSize = 26.sp)
            }
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("选择歌曲", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text("加入歌单「${playlist.name}」", color = TextDim, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            Button(
                onClick = { onSave(allTracks.filter { it.path in selected }) },
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.height(48.dp),
                contentPadding = PaddingValues(horizontal = 22.dp),
            ) {
                Text("完成 (${selected.size})", fontSize = 15.sp)
            }
        }
        OutlinedTextField(
            value = query,
            onValueChange = { query = it },
            placeholder = { Text("搜索歌名或艺人") },
            singleLine = true,
            shape = RoundedCornerShape(14.dp),
            modifier = Modifier.fillMaxWidth().padding(horizontal = 20.dp).height(54.dp),
        )
        Spacer(Modifier.height(8.dp))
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
                items(filtered, key = { it.path }) { track ->
                    val checked = track.path in selected
                    Row(
                        Modifier.fillMaxWidth().height(58.dp)
                            .clickable {
                                selected = if (checked) selected - track.path else selected + track.path
                            }
                            .padding(horizontal = 16.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Checkbox(checked = checked, onCheckedChange = null)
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
                "勾选的歌曲按曲库顺序保存；取消勾选即从歌单移除",
                color = TextDim,
                fontSize = 12.sp,
                modifier = Modifier.padding(horizontal = 20.dp, vertical = 8.dp),
            )
        }
    }
}

@Composable
fun CreatePlaylistDialog(onDismiss: () -> Unit, onCreate: (String) -> Unit) {
    var name by remember { mutableStateOf("") }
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
            )
        },
        confirmButton = {
            TextButton(
                onClick = { onCreate(name.trim()) },
                enabled = name.isNotBlank(),
            ) { Text("创建", color = Amber) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消", color = TextDim) }
        },
    )
}

@Composable
fun RenamePlaylistDialog(initial: String, onDismiss: () -> Unit, onRename: (String) -> Unit) {
    var name by remember { mutableStateOf(initial) }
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
            )
        },
        confirmButton = {
            TextButton(
                onClick = { onRename(name.trim()) },
                enabled = name.isNotBlank(),
            ) { Text("保存", color = Amber) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消", color = TextDim) }
        },
    )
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
            TextButton(onClick = onDelete) { Text("删除", color = Color(0xFFFF8A8A)) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("取消", color = TextDim) }
        },
    )
}

/** Small amber dot used in list placeholders. */
@Composable
fun AmberDot(size: Int = 8) {
    Box(Modifier.size(size.dp).clip(CircleShape).background(Amber))
}
