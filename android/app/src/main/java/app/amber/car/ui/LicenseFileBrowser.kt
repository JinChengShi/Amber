package app.amber.car.ui

import android.content.Context
import android.net.Uri
import android.os.Environment
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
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
import androidx.compose.foundation.text.BasicTextField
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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.amber.car.StorageAccess
import app.amber.car.data.MediaStoreFiles
import app.amber.car.data.StoreFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.Locale

private data class BrowserEntry(
    val file: File,
    val isDir: Boolean,
    val size: Long = -1L,
    val readable: Boolean = true,
    /** MediaStore content URI when the directory can only be read through the system media library. */
    val uri: Uri? = null,
)

/** What the browser knows about the current directory. */
private sealed interface DirListing {
    data object Loading : DirListing

    /** Neither the raw filesystem nor MediaStore.Files could list the directory. */
    data object Unreadable : DirListing

    data class Ready(val entries: List<BrowserEntry>, val fromMediaStore: Boolean) : DirListing
}

private const val LICENSE_FILE_MAX_BYTES = 64 * 1024
private const val MAX_BROWSER_ENTRIES = 400

/**
 * Built-in file browser for picking a `.lic` license file on devices without a usable system
 * document picker (many Android TV boxes and projectors only ship the framework stub) or as a
 * fallback when the system picker cannot see the file. It browses the storage roots discovered by
 * `StorageScanner` (internal storage + USB drives) directly.
 *
 * When the system refuses raw directory listing for a mount (some phones / head units expose
 * removable storage at raw paths like `/mnt/...` that only MediaProvider or the system picker may
 * read, even with "all files access"), the browser falls back to MediaStore.Files rows and opens
 * picked files through their `content://` URI, and offers a manual file-name entry as a last resort.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun LicenseFileBrowser(
    roots: List<File>,
    onPick: (File, Uri?) -> Unit,
    onCancel: () -> Unit,
) {
    val context = LocalContext.current
    val initial = remember(roots) {
        roots.firstOrNull { root ->
            runCatching {
                root.isDirectory && root.canRead() && !root.list().isNullOrEmpty()
            }.getOrDefault(false)
        } ?: roots.firstOrNull()
    }
    var dir by remember { mutableStateOf(initial) }
    var hint by remember { mutableStateOf<String?>(null) }
    val lifecycleOwner = LocalLifecycleOwner.current
    var fullAccess by remember { mutableStateOf(StorageAccess.hasFullAccess(context)) }
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                fullAccess = StorageAccess.hasFullAccess(context)
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    val listing by produceState<DirListing>(initialValue = DirListing.Loading, dir, fullAccess) {
        val target = dir
        value = if (target == null) {
            DirListing.Ready(emptyList(), fromMediaStore = false)
        } else {
            withContext(Dispatchers.IO) { loadListing(context.applicationContext, target) }
        }
    }
    val grantAllFiles: () -> Unit = {
        if (!StorageAccess.openAllFilesSettings(context)) {
            hint = "系统没有提供「所有文件访问权限」设置页，已尝试打开应用详情；请到电视/投影的 系统设置 → 应用 → 权限 里手动为 Amber 开启。"
        }
    }
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }

    // If the license file already sits somewhere on a root (often the USB stick), start there so the
    // user does not have to hunt through folders with the remote. Falls back to MediaStore rows for
    // mounts whose directories cannot be listed directly.
    LaunchedEffect(roots) {
        val found = withContext(Dispatchers.IO) {
            findLicenseDir(roots) ?: runCatching {
                MediaStoreFiles.findLicenseDir(context.applicationContext, roots)
            }.getOrNull() ?: runCatching {
                // The browsable root may be a raw alias (e.g. /mnt/knox) that MediaProvider indexes
                // under its /storage/... path: look the licence file up across all labelled rows.
                MediaStoreFiles.findAnyLicenseDir(context.applicationContext)
            }.getOrNull()
        }
        if (found != null && dir == initial) dir = found
    }

    val root = roots.firstOrNull { r ->
        val d = dir ?: return@firstOrNull false
        d == r || d.absolutePath == r.absolutePath || d.absolutePath.startsWith(r.absolutePath.trimEnd('/') + "/")
    }
    val parent = dir?.parentFile
    val canGoUp = dir != null && root != null && dir != root && parent != null &&
        parent.absolutePath.startsWith(root.absolutePath.trimEnd('/'))

    val goUp = {
        if (canGoUp) {
            hint = null
            dir = parent
        } else {
            onCancel()
        }
    }
    BackHandler { goUp() }

    LaunchedEffect(dir, listing) {
        delay(120)
        runCatching { firstFocus.requestFocus() }
    }
    LaunchedEffect(dir) {
        scrollState.scrollTo(0)
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = goUp, modifier = Modifier.size(48.dp).focusRing(CircleShape)) {
                Text("←", color = TextMain, fontSize = 26.sp)
            }
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("选择许可文件", style = MaterialTheme.typography.titleLarge, color = TextMain)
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
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                val currentEntries = (listing as? DirListing.Ready)?.entries.orEmpty()
                for ((i, r) in roots.withIndex()) {
                    val label = rootLabel(r)
                    if (i == 0) {
                        // Focus target fallback when the directory has no entries.
                        val focusMod = if (currentEntries.isEmpty()) Modifier.focusRequester(firstFocus) else Modifier
                        BrowserChip(label, selected = dir == r, modifier = focusMod) {
                            hint = null
                            dir = r
                        }
                    } else {
                        BrowserChip(label, selected = dir == r) {
                            hint = null
                            dir = r
                        }
                    }
                }
                val download = remember {
                    Environment.getExternalStorageDirectory()?.let { File(it, "Download") }
                        ?.takeIf { runCatching { it.isDirectory }.getOrDefault(false) }
                }
                if (download != null) {
                    BrowserChip("Download", selected = dir == download) {
                        hint = null
                        dir = download
                    }
                }
                if (canGoUp) {
                    BrowserChip("上一级") {
                        hint = null
                        dir = parent
                    }
                }
            }

            Spacer(Modifier.height(10.dp))
            Text(
                "进入 U 盘或本机文件夹，点选授权方发来的许可文件（.lic / .txt 均可，其他小文件也会列出）即可激活。",
                color = TextDim,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
            if (!fullAccess) {
                Spacer(Modifier.height(8.dp))
                Surface(
                    shape = RoundedCornerShape(14.dp),
                    color = Amber.copy(alpha = 0.10f),
                    border = BorderStroke(1.dp, Amber.copy(alpha = 0.4f)),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(Modifier.padding(14.dp)) {
                        Text(
                            "当前是受限模式：Android 11 以上会隐藏 U 盘里的 .lic 等非媒体文件（不是文件不存在）。\n" +
                                "① 点下面「授予全部文件权限」并在系统设置里打开开关后返回重试；\n" +
                                "② 或者把 .lic 改名为 .mp3（例如 license.mp3）再拷贝到 U 盘或本机，应用会按文件内容识别；\n" +
                                "③ 也可以把 .lic 复制到 App 目录（/sdcard/Android/data/app.amber.car/files/）后点上方「App 目录」，或返回授权页直接粘贴激活码。",
                            color = TextMain,
                            fontSize = 13.sp,
                            lineHeight = 19.sp,
                        )
                        Spacer(Modifier.height(10.dp))
                        Surface(
                            onClick = grantAllFiles,
                            shape = RoundedCornerShape(12.dp),
                            color = Amber,
                            modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
                        ) {
                            Box(Modifier.padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                                Text(
                                    "授予全部文件权限",
                                    color = OnAccent,
                                    fontSize = 14.sp,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }
                        }
                    }
                }
            }
            if (hint != null) {
                Spacer(Modifier.height(8.dp))
                Text(hint!!, color = Amber, fontSize = 13.sp, lineHeight = 19.sp)
            }
            Spacer(Modifier.height(10.dp))

            val target = dir
            when (val state = listing) {
                DirListing.Loading -> {
                    EmptyBrowserNotice("正在读取目录…")
                }

                DirListing.Unreadable -> {
                    EmptyBrowserNotice(
                        text = if (!fullAccess) {
                            "无法读取该目录（可能没有「全部文件权限」）。请点下方按钮授权后返回重试，或在下方直接输入许可文件名尝试打开。"
                        } else {
                            "无法读取该目录：这个存储挂载只允许系统媒体库 / 系统文件选择器访问，应用即使已打开「所有文件访问」也不能直接列出目录（常见于部分手机的 SD 卡 / U 盘挂载）。\n" +
                                "① 返回上一页，点「从文件导入」用系统文件选择器直接选中许可文件（手机 / 平板适用）；\n" +
                                "② 在下方输入许可文件名（如 amber.lic）直接尝试打开；\n" +
                                "③ 把 .lic 改名为 .mp3（如 license.mp3）再拷入存储卡，重新打开本页；\n" +
                                "④ 把 .lic 复制到「App 目录」或「App 媒体目录」后点上方对应按钮；\n" +
                                "⑤ 返回授权页直接粘贴激活码。"
                        },
                        onGrant = if (!fullAccess) grantAllFiles else null,
                    )
                    if (target != null) {
                        Spacer(Modifier.height(10.dp))
                        ManualPickCard(dir = target, onPick = onPick)
                    }
                }

                is DirListing.Ready -> {
                    if (target == null) {
                        EmptyBrowserNotice(
                            text = "没有找到可读取的存储目录。请插入装有 .lic 文件的 U 盘后重新打开，或授予全部文件权限。",
                            onGrant = grantAllFiles,
                        )
                    } else if (state.entries.isEmpty()) {
                        EmptyBrowserNotice(
                            text = when {
                                !fullAccess ->
                                    "这个文件夹里没有列出任何可选文件。受限模式下 Android 可能隐藏了 U 盘里的 .lic 等非媒体文件（并不代表文件不存在）：请点下面按钮打开「全部文件权限」开关后返回重试；也可以把 .lic 改名为 .mp3（如 license.mp3）再拷入 U 盘；或把 .lic 复制到「App 目录」；也可返回授权页直接粘贴激活码。"
                                state.fromMediaStore ->
                                    "这个文件夹里没有可读到的文件：系统不允许直接读取该目录，系统媒体库里也还没有收录这里的文件。可在下方输入许可文件名直接尝试打开；也可把 .lic 改名为 .mp3（如 license.mp3）再拷入该文件夹，或把 .lic 放到「App 目录」「App 媒体目录」，或返回授权页直接粘贴激活码。"
                                else ->
                                    "此文件夹里没有可选的许可文件（列出所有 .lic / .txt 及 64KB 内的小文件）。可点上方目录按钮或「上一级」进入其他文件夹查找。"
                            },
                            onGrant = if (!fullAccess) grantAllFiles else null,
                        )
                        Spacer(Modifier.height(10.dp))
                        ManualPickCard(dir = target, onPick = onPick)
                    } else {
                        state.entries.forEachIndexed { index, entry ->
                            val focusMod = if (index == 0) Modifier.focusRequester(firstFocus) else Modifier
                            BrowserRow(
                                entry = entry,
                                modifier = focusMod,
                                onClick = {
                                    hint = null
                                    if (entry.isDir) {
                                        dir = entry.file
                                    } else {
                                        onPick(entry.file, entry.uri)
                                    }
                                },
                            )
                            Spacer(Modifier.height(8.dp))
                        }
                        if (state.fromMediaStore) {
                            Spacer(Modifier.height(2.dp))
                            Text(
                                "该目录由系统媒体库列出（系统限制了直接列目录）；新拷贝的文件若未显示，可在下方输入文件名直接打开。",
                                color = TextDim,
                                fontSize = 12.sp,
                                lineHeight = 18.sp,
                            )
                            Spacer(Modifier.height(10.dp))
                            ManualPickCard(dir = target, onPick = onPick)
                        }
                    }
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }
}

/** What is known about the current directory; runs on an IO thread. */
private fun loadListing(context: Context, dir: File): DirListing {
    val raw = runCatching { dir.listFiles() }.getOrNull()
    if (raw != null) return DirListing.Ready(entriesFromFiles(raw), fromMediaStore = false)
    // Firmware may only let MediaProvider list this mount (e.g. an USB stick at /mnt/knox): ask the
    // media scanner to index it, then read the directory through MediaStore.Files rows.
    runCatching { MediaStoreFiles.requestScan(context, dir) }
    val stored = runCatching { MediaStoreFiles.listChildren(context, dir) }.getOrNull()
        ?: return DirListing.Unreadable
    return DirListing.Ready(entriesFromStore(dir, stored), fromMediaStore = true)
}

private fun entriesFromFiles(files: Array<File>): List<BrowserEntry> {
    val out = ArrayList<BrowserEntry>()
    for (f in files) {
        val name = f.name
        if (name.startsWith(".")) continue
        if (runCatching { f.isDirectory }.getOrDefault(false)) {
            if (name.equals("Android", ignoreCase = true)) continue
            if (name.equals("lost.dir", ignoreCase = true)) continue
            out.add(BrowserEntry(f, true))
        } else {
            // Show every small file, not only .lic/.txt: users sometimes name the file
            // differently (or Windows hides the extension), and the activation step parses the
            // content anyway. Large media files are hidden to keep the list usable. Do not gate
            // on File.isFile: Android 11+ restricted mode may deny stat on USB files while still
            // returning their names from readdir, in which case they are listed as unreadable.
            val len = runCatching { f.length() }.getOrDefault(-1L)
            if (len > LICENSE_FILE_MAX_BYTES) continue
            val readable = runCatching { f.canRead() }.getOrDefault(false)
            out.add(BrowserEntry(f, false, len, readable))
        }
        if (out.size >= MAX_BROWSER_ENTRIES) break
    }
    return sortEntries(out)
}

private fun entriesFromStore(dir: File, stored: List<StoreFile>): List<BrowserEntry> {
    val out = ArrayList<BrowserEntry>()
    for (s in stored) {
        val name = s.file.name
        if (name.startsWith(".")) continue
        if (s.isDir) {
            if (name.equals("Android", ignoreCase = true)) continue
            if (name.equals("lost.dir", ignoreCase = true)) continue
            out.add(BrowserEntry(s.file, true))
        } else {
            if (s.size > LICENSE_FILE_MAX_BYTES) continue
            // MediaProvider serves the bytes itself, so the entry counts as readable even though
            // the app may not be able to open the raw path.
            out.add(BrowserEntry(s.file, false, s.size, readable = true, uri = s.uri))
        }
        if (out.size >= MAX_BROWSER_ENTRIES) break
    }
    return sortEntries(out)
}

private fun sortEntries(list: MutableList<BrowserEntry>): List<BrowserEntry> {
    fun rank(f: BrowserEntry): Int {
        if (f.isDir) return 0
        val ext = f.file.name.substringAfterLast('.', "").lowercase(Locale.US)
        return when (ext) {
            "lic" -> 1
            "txt" -> 2
            else -> 3
        }
    }
    return list.sortedWith(
        compareBy<BrowserEntry> { rank(it) }
            .thenBy(String.CASE_INSENSITIVE_ORDER) { it.file.name },
    )
}

/**
 * Resolves a manually typed file name in [dir] (relative sub paths such as `Music/amber.lic` are
 * allowed): raw path first, then MediaStore rows. Paths never escape [dir].
 */
private fun resolveManual(context: Context, dir: File, rawName: String): BrowserEntry? {
    val cleaned = rawName.trim().replace('\\', '/').removePrefix("/")
    if (cleaned.isEmpty()) return null
    val segments = cleaned.split('/').filter { it.isNotEmpty() }
    if (segments.isEmpty() || segments.any { it == "." || it == ".." }) return null
    val name = segments.last()
    val targetDir = if (segments.size == 1) dir else File(dir, segments.dropLast(1).joinToString("/"))
    val direct = File(targetDir, name)
    val rawReadable = runCatching { direct.isFile && direct.canRead() }.getOrDefault(false)
    if (rawReadable) {
        val len = runCatching { direct.length() }.getOrDefault(-1L)
        if (len > LICENSE_FILE_MAX_BYTES) return null
        return BrowserEntry(direct, false, len, readable = true)
    }
    var stored = runCatching { MediaStoreFiles.findByName(context, targetDir, name) }.getOrNull()
    if (stored == null) {
        // Not in the index yet (freshly copied, or the directory scan request was ignored): scan
        // this exact file path once, then look it up again. If the directory is a raw mount alias
        // indexed under another path, fall back to a name-only lookup.
        runCatching { MediaStoreFiles.scanFile(context, direct) }
        stored = runCatching { MediaStoreFiles.findByName(context, targetDir, name) }.getOrNull()
            ?: runCatching { MediaStoreFiles.findAnyByName(context, name) }.getOrNull()
    }
    val found = stored ?: return null
    if (found.size > LICENSE_FILE_MAX_BYTES) return null
    return BrowserEntry(found.file, false, found.size, readable = true, uri = found.uri)
}

@Composable
private fun BrowserRow(entry: BrowserEntry, modifier: Modifier = Modifier, onClick: () -> Unit) {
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
            val ext = entry.file.name.substringAfterLast('.', "").lowercase(Locale.US)
            val isLicense = ext == "lic" || ext == "txt"
            Text(
                when {
                    entry.isDir -> "▸"
                    isLicense -> "LIC"
                    else -> "文件"
                },
                color = if (isLicense || entry.isDir) Amber else TextDim,
                fontSize = if (entry.isDir) 18.sp else 11.sp,
                fontWeight = FontWeight.SemiBold,
                modifier = Modifier.width(40.dp),
            )
            Column(Modifier.weight(1f)) {
                Text(
                    entry.file.name,
                    color = TextMain,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                if (!entry.isDir) {
                    val sizeLabel = when {
                        entry.size > 0 -> formatSize(entry.size)
                        entry.size == 0L -> "0 B"
                        else -> "大小未知"
                    }
                    Text(
                        if (entry.readable) sizeLabel else "$sizeLabel · 受系统限制，可能无法读取",
                        color = if (entry.readable) TextDim else Amber,
                        fontSize = 11.sp,
                    )
                }
            }
            Spacer(Modifier.width(8.dp))
            Text(
                if (entry.isDir) "进入" else "打开",
                color = TextDim,
                fontSize = 12.sp,
            )
        }
    }
}

@Composable
private fun EmptyBrowserNotice(text: String, onGrant: (() -> Unit)? = null) {
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(16.dp)) {
            Text(text, color = TextMain, fontSize = 14.sp, lineHeight = 21.sp)
            if (onGrant != null) {
                Spacer(Modifier.height(12.dp))
                Surface(
                    onClick = onGrant,
                    shape = RoundedCornerShape(12.dp),
                    color = Amber,
                    modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
                ) {
                    Box(Modifier.padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                        Text("打开「全部文件权限」设置", color = OnAccent, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
                    }
                }
            }
        }
    }
}

/**
 * Last-resort entry: type the license file name and try to open `dir/name` directly (raw path when
 * readable, otherwise its MediaStore content URI). Useful on mounts that deny `opendir()` yet
 * allow opening a file whose name is known.
 */
@Composable
private fun ManualPickCard(dir: File, onPick: (File, Uri?) -> Unit) {
    var name by remember(dir) { mutableStateOf("") }
    var busy by remember(dir) { mutableStateOf(false) }
    var error by remember(dir) { mutableStateOf<String?>(null) }
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    Surface(
        shape = RoundedCornerShape(14.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(14.dp)) {
            Text("手动打开文件", color = TextMain, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
            Spacer(Modifier.height(6.dp))
            Text(
                "输入许可文件名（如 amber.lic）直接尝试打开，不依赖目录列表；文件在子文件夹里时写成 文件夹/文件名（如 license/amber.lic）。",
                color = TextDim,
                fontSize = 12.sp,
                lineHeight = 18.sp,
            )
            Spacer(Modifier.height(10.dp))
            BasicTextField(
                value = name,
                onValueChange = { name = it },
                singleLine = true,
                textStyle = TextStyle(color = TextMain, fontSize = 15.sp),
                cursorBrush = SolidColor(Amber),
                modifier = Modifier.fillMaxWidth().height(46.dp).focusRing(RoundedCornerShape(12.dp)),
                decorationBox = { inner ->
                    Box(
                        Modifier.fillMaxWidth().height(46.dp)
                            .background(Surface2, RoundedCornerShape(12.dp))
                            .border(1.dp, Hairline, RoundedCornerShape(12.dp))
                            .padding(horizontal = 12.dp),
                        contentAlignment = Alignment.CenterStart,
                    ) {
                        if (name.isEmpty()) {
                            Text("例如 amber.lic", color = TextDim, fontSize = 14.sp)
                        }
                        inner()
                    }
                },
            )
            Spacer(Modifier.height(10.dp))
            val attempt: () -> Unit = {
                val wanted = name.trim()
                if (!busy && wanted.isNotEmpty()) {
                    busy = true
                    error = null
                    scope.launch {
                        val found = withContext(Dispatchers.IO) {
                            runCatching { resolveManual(context.applicationContext, dir, wanted) }.getOrNull()
                        }
                        busy = false
                        if (found == null) {
                            error = "未能打开「$wanted」：文件不存在，或系统未收录且无法直接读取该目录。请确认文件名（含扩展名）和所在文件夹后再试。"
                        } else {
                            onPick(found.file, found.uri)
                        }
                    }
                }
            }
            Surface(
                onClick = attempt,
                shape = RoundedCornerShape(12.dp),
                color = if (busy) Surface2 else Amber,
                modifier = Modifier.height(44.dp).focusRing(RoundedCornerShape(12.dp)),
            ) {
                Box(Modifier.padding(horizontal = 16.dp), contentAlignment = Alignment.Center) {
                    Text(
                        if (busy) "正在尝试打开…" else "打开这个文件",
                        color = if (busy) TextDim else OnAccent,
                        fontSize = 14.sp,
                        fontWeight = FontWeight.SemiBold,
                    )
                }
            }
            if (error != null) {
                Spacer(Modifier.height(8.dp))
                Text(error!!, color = Amber, fontSize = 12.sp, lineHeight = 18.sp)
            }
        }
    }
}

@Composable
private fun BrowserChip(label: String, selected: Boolean = false, modifier: Modifier = Modifier, onClick: () -> Unit) {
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
            if (focused) Amber else if (selected) Amber else Hairline,
        ),
        modifier = modifier.height(40.dp).onFocusChanged { focused = it.isFocused },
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

/** Breadth-first bounded search for a `.lic` (or small `.txt`) file under the storage roots. */
private fun findLicenseDir(roots: List<File>): File? {
    var visited = 0
    for (root in roots) {
        if (visited >= 2500) break
        val queue = ArrayDeque<Pair<File, Int>>()
        queue.add(root to 0)
        while (queue.isNotEmpty() && visited < 2500) {
            val (dir, depth) = queue.removeFirst()
            val files = runCatching { dir.listFiles() }.getOrNull() ?: continue
            for (f in files) {
                if (++visited >= 2500) break
                val name = f.name
                if (name.startsWith(".")) continue
                if (runCatching { f.isDirectory }.getOrDefault(false)) {
                    if (depth < 3 && !name.equals("Android", ignoreCase = true) &&
                        !name.equals("lost.dir", ignoreCase = true)
                    ) {
                        queue.add(f to (depth + 1))
                    }
                    continue
                }
                val ext = name.substringAfterLast('.', "").lowercase(Locale.US)
                if (ext != "lic" && ext != "txt") continue
                val len = runCatching { f.length() }.getOrDefault(-1L)
                if (len > LICENSE_FILE_MAX_BYTES) continue
                return dir
            }
        }
    }
    return null
}

private fun rootLabel(root: File): String {
    val primary = Environment.getExternalStorageDirectory()?.absolutePath
    return when {
        root.absolutePath.contains("/Android/media/") -> "App 媒体目录"
        root.absolutePath.contains("/Android/data/") -> "App 目录"
        primary != null && root.absolutePath == primary -> "本机存储"
        root.absolutePath.startsWith("/storage/emulated/") -> "本机存储"
        else -> "U盘 / 存储卡 " + root.name
    }
}

private fun formatSize(bytes: Long): String =
    if (bytes >= 1024) String.format(Locale.US, "%.1f KB", bytes / 1024.0) else "$bytes B"
