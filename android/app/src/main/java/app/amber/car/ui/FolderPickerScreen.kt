package app.amber.car.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.amber.car.StorageAccess
import app.amber.car.data.MediaStoreFiles
import app.amber.car.data.StorageScanner
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale

/**
 * In-app folder picker used on TVs / projectors that ship no system folder picker (SAF). The user
 * browses the storage roots (internal + USB drives) with the D-pad and picks a folder; only that
 * folder is scanned afterwards. Mirrors the manual-folder behaviour of a SAF tree grant.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FolderPickerScreen(
    onPick: (String) -> Unit,
    onBack: () -> Unit,
    title: String = "选择扫描文件夹",
    hint: String = "进入 U 盘或本机文件夹，点「选择当前文件夹」后只扫描该文件夹里的歌曲，其他目录的歌曲会被移除；之后可在「存储与扫描」里恢复自动扫描。",
    actionLabel: String = "选择当前文件夹",
    restrictedHint: String = "当前是受限模式：有些系统会隐藏 U 盘里的歌曲文件（进得了文件夹却看不到歌）。请先点下面的「授予全部文件权限」，打开开关后返回即可。",
    showAudioSummary: Boolean = true,
    extraActionLabel: String? = null,
    onExtraAction: (() -> Unit)? = null,
) {
    val context = LocalContext.current
    val scanner = remember(context) { StorageScanner(context) }
    val roots = remember(scanner) { scanner.storageRoots() }
    val initial = remember(roots) {
        roots.firstOrNull { runCatching { it.isDirectory && it.canRead() }.getOrDefault(false) }
            ?: roots.firstOrNull()
    }
    var dir by remember { mutableStateOf(initial) }
    var fullAccess by remember { mutableStateOf(StorageAccess.hasFullAccess(context)) }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                fullAccess = StorageAccess.hasFullAccess(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    val state by produceState<SubDirsState>(initialValue = SubDirsState.Loading, dir, fullAccess) {
        val target = dir
        value = if (target == null) {
            SubDirsState.Unreadable
        } else {
            withContext(Dispatchers.IO) { listSubDirs(context.applicationContext, target) }
        }
    }
    val listing = (state as? SubDirsState.Ready)?.dirs
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }

    val root = roots.firstOrNull { r ->
        val d = dir ?: return@firstOrNull false
        d == r || d.absolutePath == r.absolutePath ||
            d.absolutePath.startsWith(r.absolutePath.trimEnd('/') + "/")
    }
    val parent = dir?.parentFile
    val canGoUp = dir != null && root != null && dir != root && parent != null &&
        parent.absolutePath.startsWith(root.absolutePath.trimEnd('/'))

    LaunchedEffect(dir, listing) {
        delay(140)
        runCatching { firstFocus.requestFocus() }
    }
    LaunchedEffect(dir) { scrollState.scrollTo(0) }

    BackHandler { onBack() }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp).focusRing(CircleShape)) {
                Text("←", color = TextMain, fontSize = 26.sp)
            }
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    dir?.absolutePath ?: "未找到可浏览的存储目录",
                    color = TextDim,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(color = Hairline)

        Column(
            Modifier.weight(1f).fillMaxWidth().clipToBounds()
                .verticalScroll(scrollState).tvDpadScroll(scrollState)
                .padding(horizontal = 20.dp, vertical = 14.dp),
        ) {
            Text(
                hint,
                color = TextDim,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
            Spacer(Modifier.height(10.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                PickerAction(
                    label = actionLabel,
                    primary = true,
                    enabled = dir != null,
                    modifier = Modifier.focusRequester(firstFocus),
                    onClick = { dir?.let { onPick(it.absolutePath) } },
                )
                if (canGoUp) {
                    Spacer(Modifier.width(10.dp))
                    PickerAction("上一级", onClick = { dir = parent })
                }
            }
            if (extraActionLabel != null && onExtraAction != null) {
                Spacer(Modifier.height(8.dp))
                PickerAction(label = extraActionLabel, onClick = onExtraAction)
            }
            if (!fullAccess) {
                Spacer(Modifier.height(8.dp))
                Text(
                    restrictedHint,
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(8.dp))
                PickerAction(
                    label = "授予全部文件权限",
                    primary = true,
                    onClick = { StorageAccess.openAllFilesSettings(context) },
                )
            }
            Spacer(Modifier.height(12.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (r in roots) {
                    PickerChip(rootLabel(r), selected = dir == r) { dir = r }
                }
            }
            Spacer(Modifier.height(12.dp))

            when {
                dir == null -> PickerNotice("没有找到可读取的存储目录。请插入 U 盘后重新打开，或授予全部文件权限。")
                state is SubDirsState.Loading -> PickerNotice("正在读取目录…")
                listing == null -> PickerNotice(
                    if (fullAccess) {
                        "系统只允许系统媒体库访问这个存储挂载，应用无法直接列出目录里的子文件夹。可点上方「选择当前文件夹」仍尝试扫描该目录里的歌曲（通过系统媒体库），或换一个目录。"
                    } else {
                        "无法读取该目录（可能没有「全部文件权限」）。可点上方「选择当前文件夹」仍尝试扫描，或先授予全部文件权限。"
                    }
                )
                listing.isEmpty() -> PickerNotice(
                    if (fullAccess) "该文件夹下没有子文件夹（或系统限制了目录列举）。可直接点上方「选择当前文件夹」扫描这里的歌曲。"
                    else "该文件夹下没有子文件夹，可直接点上方「选择当前文件夹」扫描这里的歌曲。"
                )
                else -> listing.forEach { child ->
                    PickerDirRow(dir = child, showAudioSummary = showAudioSummary, onClick = { dir = child })
                    Spacer(Modifier.height(8.dp))
                }
            }
            Spacer(Modifier.height(10.dp))
        }
    }
}

@Composable
private fun PickerAction(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    enabled: Boolean = true,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(12.dp)
    Surface(
        onClick = onClick,
        enabled = enabled,
        shape = shape,
        color = when {
            !enabled -> Surface2.copy(alpha = 0.5f)
            primary -> Amber
            focused -> FocusBg
            else -> Surface2
        },
        border = when {
            focused -> BorderStroke(2.dp, if (primary) TextMain else Amber)
            primary -> null
            else -> BorderStroke(1.dp, Hairline)
        },
        modifier = modifier.height(50.dp).onFocusChanged { focused = it.isFocused }.focusRing(shape),
    ) {
        Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                fontSize = 15.sp,
                lineHeight = 20.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (enabled) (if (primary) OnAccent else TextMain) else TextDim.copy(alpha = 0.6f),
            )
        }
    }
}

@Composable
private fun PickerDirRow(
    dir: File,
    showAudioSummary: Boolean = true,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(12.dp)
    Surface(
        onClick = onClick,
        shape = shape,
        color = if (focused) FocusBg else Surface1,
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Hairline),
        modifier = modifier.fillMaxWidth().heightIn(min = 54.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Row(
            Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text("▸", color = Amber, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, modifier = Modifier.width(34.dp))
            Column(Modifier.weight(1f)) {
                Text(
                    dir.name,
                    color = TextMain,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (showAudioSummary) {
                    val summary by produceState<FolderSummary?>(initialValue = null, dir) {
                        value = withContext(Dispatchers.IO) { summarizeFolder(dir) }
                    }
                    val s = summary
                    Text(
                        when {
                            s == null -> "正在统计歌曲数量…"
                            s.unreadable -> "文件夹 · 无法读取（受系统限制）"
                            s.audio > 0 -> "包含 ${s.audio} 首歌曲（含子文件夹）"
                            s.otherFiles > 0 -> "未发现支持的歌曲（另有 ${s.otherFiles} 个文件）"
                            else -> "文件夹 · 未发现歌曲"
                        },
                        color = if ((s?.audio ?: 0) > 0) Amber else TextDim,
                        fontSize = 11.sp,
                    )
                } else {
                    Text("文件夹 · 可导出到这里", color = TextDim, fontSize = 11.sp)
                }
            }
            Spacer(Modifier.width(8.dp))
            Text("进入", color = TextDim, fontSize = 12.sp)
        }
    }
}

@Composable
private fun PickerChip(label: String, selected: Boolean = false, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    Surface(
        onClick = onClick,
        shape = shape,
        color = when {
            selected -> AmberSoft
            focused -> FocusBg
            else -> Surface2
        },
        border = BorderStroke(
            if (focused || selected) 2.dp else 1.dp,
            if (focused || selected) Amber else Hairline,
        ),
        modifier = Modifier.height(40.dp).onFocusChanged { focused = it.isFocused },
    ) {
        Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                color = if (selected) Amber else TextMain,
                fontSize = 13.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun PickerNotice(text: String) {
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(text, color = TextMain, fontSize = 14.sp, lineHeight = 21.sp, modifier = Modifier.padding(16.dp))
    }
}

private sealed interface SubDirsState {
    data object Loading : SubDirsState
    data object Unreadable : SubDirsState
    data class Ready(val dirs: List<File>) : SubDirsState
}

/**
 * Lists sub folders for the picker. Falls back to MediaStore.Files rows when the firmware denies
 * raw directory listing for the mount (some car head units only let MediaProvider read the USB
 * stick, e.g. `/mnt/knox`, even with "all files access").
 */
private fun listSubDirs(context: android.content.Context, dir: File): SubDirsState {
    val files = runCatching { dir.listFiles() }.getOrNull()
    val dirs = if (files != null) {
        files.filter { f ->
            val name = f.name
            f.isDirectory && !name.startsWith(".") &&
                !name.equals("Android", ignoreCase = true) &&
                !name.equals("lost.dir", ignoreCase = true)
        }
    } else {
        val stored = runCatching { MediaStoreFiles.listChildren(context, dir) }.getOrNull()
            ?: return SubDirsState.Unreadable
        stored.filter { s ->
            val name = s.file.name
            s.isDir && !name.startsWith(".") &&
                !name.equals("Android", ignoreCase = true) &&
                !name.equals("lost.dir", ignoreCase = true)
        }.map { it.file }
    }
    return SubDirsState.Ready(dirs.sortedBy { it.name.lowercase(Locale.US) })
}

private fun rootLabel(root: File): String {
    val primary = android.os.Environment.getExternalStorageDirectory()?.absolutePath
    return when {
        primary != null && root.absolutePath == primary -> "本机存储"
        root.absolutePath.startsWith("/storage/emulated/") -> "本机存储"
        else -> "U盘 / 存储卡 " + root.name
    }
}

private data class FolderSummary(val audio: Int, val otherFiles: Int, val unreadable: Boolean)

/**
 * Recursive audio count shown under each folder name to help pick the USB music folder.
 * Does not rely on File.isFile: in Android 11 restricted mode stat on USB files can fail while
 * readdir still returns the names, so non-directory entries are classified by extension.
 * The entry limit is deliberately high: music folders on a car USB stick routinely hold several
 * thousand files (a 4,271-track folder used to be capped at 799 by an earlier 800-entry budget).
 */
private fun summarizeFolder(root: File): FolderSummary {
    val audioExt = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")
    var audio = 0
    var other = 0
    var visited = 0
    val maxEntries = 100_000
    val stack = ArrayDeque<Pair<File, Int>>()
    stack.add(root to 0)
    var rootListed = false
    while (stack.isNotEmpty() && visited < maxEntries) {
        val (dir, depth) = stack.removeLast()
        val children = runCatching { dir.listFiles() }.getOrNull()
        if (children == null) {
            if (dir == root) return FolderSummary(0, 0, true)
            continue
        }
        if (dir == root) rootListed = true
        for (f in children) {
            if (++visited >= maxEntries) break
            val name = f.name
            if (name.startsWith(".")) continue
            if (runCatching { f.isDirectory }.getOrDefault(false)) {
                if (depth < 6 && !name.equals("Android", ignoreCase = true) &&
                    !name.equals("lost.dir", ignoreCase = true)
                ) {
                    stack.add(f to (depth + 1))
                }
            } else {
                val ext = name.substringAfterLast('.', "").lowercase(Locale.US)
                if (ext in audioExt) audio++ else other++
            }
        }
    }
    if (!rootListed) return FolderSummary(0, 0, true)
    return FolderSummary(audio, other, false)
}
