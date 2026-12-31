package app.amber.car.ui

import android.content.ClipData
import android.net.Uri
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
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import app.amber.car.StorageAccess
import app.amber.car.data.LibraryState
import app.amber.car.data.SafStorage
import kotlinx.coroutines.delay

/**
 * 「存储与扫描」: explains why a TV / projector might not see the USB drive, lets the user grant a
 * folder through the system picker (SAF) — after which only picked folders are scanned — and shows
 * copyable scan diagnostics.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun StorageScreen(
    state: LibraryState,
    canPickTree: Boolean,
    fullAccess: Boolean,
    restrictedMode: Boolean,
    onRescan: () -> Unit,
    onPickUsbFolder: () -> Unit,
    onRemoveTree: (Uri) -> Unit,
    onRemoveManualDir: (String) -> Unit,
    onClearTrees: () -> Unit,
    onGrantAllFiles: () -> Boolean,
    onScanSystemMedia: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val legacyStorage = remember { StorageAccess.usesLegacyStorage(context) }
    val clipboard = remember(context) {
        context.getSystemService(android.content.ClipboardManager::class.java)
    }
    var copied by remember { mutableStateOf(false) }
    var full by remember { mutableStateOf(fullAccess) }
    var grantFailed by remember { mutableStateOf(false) }
    val lifecycleOwner = LocalLifecycleOwner.current
    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                val now = StorageAccess.hasFullAccess(context)
                if (now != full) {
                    full = now
                    if (now) {
                        grantFailed = false
                        onRescan()
                    }
                }
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }
    LaunchedEffect(fullAccess) { full = fullAccess }
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }
    // Always grab focus on entry: on some TV / projector firmwares LocalTvMode is false and the
    // button that opened this page is gone, which would leave no key-focus owner at all (so the
    // remote could not scroll). Requesting focus unconditionally is harmless on touch devices.
    LaunchedEffect(Unit) {
        delay(160)
        runCatching { firstFocus.requestFocus() }
    }
    val safLabels = remember(state.safTrees) {
        state.safTrees.associateWith { raw ->
            runCatching { SafStorage.displayName(context, Uri.parse(raw)) }.getOrDefault(raw)
        }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
        // Solid header: keeps its own height and never lets scrolled content bleed into it.
        Surface(color = MaterialTheme.colorScheme.background) {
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
                        "存储与扫描",
                        style = MaterialTheme.typography.titleLarge,
                        color = TextMain,
                        lineHeight = 30.sp,
                    )
                    Spacer(Modifier.height(2.dp))
                    Text(
                        "U 盘 / 存储卡扫描设置与诊断",
                        color = TextDim,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        HorizontalDivider(color = Hairline)

        Column(
            Modifier.weight(1f).fillMaxWidth().clipToBounds()
                .verticalScroll(scrollState).tvDpadScroll(scrollState)
                .padding(horizontal = 24.dp, vertical = 18.dp),
        ) {
            Text(
                "让投影 / 电视找到 U 盘里的音乐",
                style = MaterialTheme.typography.titleMedium,
                color = Amber,
                lineHeight = 26.sp,
            )
            Spacer(Modifier.height(8.dp))
            Text(
                if (legacyStorage) {
                    "已启用旧版存储兼容（targetSdk 29）：应用可直接读取本机存储与 U 盘里的歌曲、歌单和 .lic 许可文件，" +
                        "无需「所有文件访问权限」。如果 U 盘歌曲仍未出现：\n" +
                        "① 重新插拔 U 盘后点「重新扫描」；\n" +
                        "② 点「选择 U 盘文件夹」手动选中 U 盘里的音乐目录；\n" +
                        "③ 仍不行可点「用系统媒体库扫描 U 盘」；\n" +
                        "④ 点「复制诊断信息」把内容发给开发者定位。"
                } else {
                    "如果自动扫描没有发现 U 盘歌曲，请按顺序尝试：\n" +
                        "① 点「授予全部文件权限」，在系统设置里打开 Amber 的开关（U 盘歌曲和 .lic 许可文件都需要它）；\n" +
                        "② 系统设置里没有这个开关时，点「用系统媒体库扫描 U 盘」，让系统把 U 盘歌曲登记进媒体库；\n" +
                        "③ 仍不行可点「选择 U 盘文件夹」手动选目录，或把歌曲复制到本机存储的 Music 文件夹；\n" +
                        "④ 点「复制诊断信息」把内容发给开发者定位。\n" +
                        "提示：如果 U 盘文件夹能进去却显示没有歌曲/许可文件，通常是受限模式隐藏了文件，并不是文件不存在。"
                },
                color = TextMain,
                fontSize = 15.sp,
                lineHeight = 24.sp,
            )
            Spacer(Modifier.height(16.dp))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                StorageAction(
                    "重新扫描",
                    primary = true,
                    onClick = onRescan,
                    modifier = Modifier.focusRequester(firstFocus),
                )
                if (!full) StorageAction("授予全部文件权限", onClick = {
                    val ok = onGrantAllFiles()
                    grantFailed = !ok
                })
                StorageAction(
                    "用系统媒体库扫描 U 盘",
                    onClick = onScanSystemMedia,
                )
                StorageAction(
                    "选择 U 盘文件夹",
                    onClick = onPickUsbFolder,
                )
                StorageAction(
                    if (copied) "已复制诊断信息" else "复制诊断信息",
                    onClick = {
                        clipboard?.setPrimaryClip(
                            ClipData.newPlainText("Amber 存储诊断", state.diagnostics),
                        )
                        copied = true
                    },
                )
            }
            if (grantFailed) {
                Spacer(Modifier.height(10.dp))
                Text(
                    "没有找到可打开的系统设置页面。请到电视/投影的系统设置 → 应用 → 权限（或「所有文件访问权限」）里手动给 Amber 开启「所有文件访问权限」。",
                    color = Amber,
                    fontSize = 13.sp,
                    lineHeight = 20.sp,
                )
            }
            Spacer(Modifier.height(10.dp))
            Text(
                if (canPickTree) {
                    "「选择 U 盘文件夹」会打开系统文件夹选择器；选中 U 盘目录后只显示该目录里的歌曲，其他目录的歌曲会被移除。"
                } else {
                    "当前系统没有系统文件夹选择器，点「选择 U 盘文件夹」会打开应用内文件夹浏览，直接进入 U 盘目录选中即可；选中后其他目录的歌曲会被移除。"
                },
                color = TextDim,
                fontSize = 13.sp,
                lineHeight = 20.sp,
            )

            if (state.manualFolders) {
                Spacer(Modifier.height(16.dp))
                Surface(
                    shape = RoundedCornerShape(16.dp),
                    color = AmberSoft,
                    border = BorderStroke(1.dp, Amber.copy(alpha = 0.6f)),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(Modifier.padding(16.dp)) {
                        Text(
                            "已手动选择文件夹",
                            style = MaterialTheme.typography.titleMedium,
                            color = Amber,
                            lineHeight = 26.sp,
                        )
                        Spacer(Modifier.height(6.dp))
                        Text(
                            "现在只显示所选文件夹里的歌曲，其他目录自动扫描到的歌曲已全部移除；移除全部已选文件夹后会恢复自动扫描整个存储。",
                            color = TextMain,
                            fontSize = 14.sp,
                            lineHeight = 22.sp,
                        )
                        Spacer(Modifier.height(12.dp))
                        StorageAction("恢复自动扫描（清除已选文件夹）", onClick = onClearTrees)
                    }
                }
            }

            Spacer(Modifier.height(16.dp))
            Surface(
                shape = RoundedCornerShape(16.dp),
                color = Surface1,
                border = BorderStroke(1.dp, Hairline),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(Modifier.padding(16.dp)) {
                    Text(
                        "本次扫描",
                        style = MaterialTheme.typography.titleMedium,
                        color = TextMain,
                        lineHeight = 26.sp,
                    )
                    if (state.loading) {
                        Spacer(Modifier.height(6.dp))
                        Text(
                            state.scanMessage.ifBlank { "正在扫描存储…" },
                            color = Amber,
                            fontSize = 14.sp,
                        )
                    }
                    Spacer(Modifier.height(8.dp))
                    Text(
                        if (state.manualFolders) {
                            "已选文件夹 ${state.safFound} 首（手动模式，其他目录不参与）"
                        } else {
                            "目录遍历 ${state.walkFound} 首 · 系统媒体库补充 ${state.mediaStoreFound} 首 · " +
                                "已选文件夹 ${state.safFound} 首"
                        },
                        color = TextMain,
                        fontSize = 15.sp,
                        lineHeight = 24.sp,
                    )
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "当前模式：" + when {
                            state.manualFolders -> "仅已选文件夹（手动选择）"
                            full -> if (StorageAccess.usesLegacyStorage(context)) {
                                "旧版存储兼容（可直接读取本机与 U 盘文件）"
                            } else {
                                "全部文件访问（可直接遍历存储）"
                            }
                            restrictedMode -> "受限模式（没有全部文件访问权限，仍会遍历存储目录并读取系统媒体库）"
                            else -> "媒体权限模式"
                        },
                        color = TextDim,
                        fontSize = 13.sp,
                        lineHeight = 20.sp,
                    )
                }
            }

            if (state.manualDirs.isNotEmpty()) {
                Spacer(Modifier.height(16.dp))
                Text(
                    "已选择的文件夹",
                    style = MaterialTheme.typography.titleMedium,
                    color = TextMain,
                    lineHeight = 26.sp,
                )
                Spacer(Modifier.height(8.dp))
                for (path in state.manualDirs) {
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = Surface1,
                        border = BorderStroke(1.dp, Hairline),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    path.substringAfterLast('/').ifBlank { path },
                                    color = TextMain,
                                    fontSize = 15.sp,
                                    lineHeight = 22.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    path,
                                    color = TextDim,
                                    fontSize = 12.sp,
                                    lineHeight = 18.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Spacer(Modifier.width(10.dp))
                            StorageAction(
                                "移除",
                                danger = true,
                                onClick = { onRemoveManualDir(path) },
                            )
                        }
                    }
                    Spacer(Modifier.height(8.dp))
                }
            }

            if (state.safTrees.isNotEmpty()) {
                Spacer(Modifier.height(16.dp))
                Text(
                    "已授权的文件夹",
                    style = MaterialTheme.typography.titleMedium,
                    color = TextMain,
                    lineHeight = 26.sp,
                )
                Spacer(Modifier.height(8.dp))
                for (raw in state.safTrees) {
                    val uri = Uri.parse(raw)
                    Spacer(Modifier.height(8.dp))
                    Surface(
                        shape = RoundedCornerShape(14.dp),
                        color = Surface1,
                        border = BorderStroke(1.dp, Hairline),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            Modifier.padding(horizontal = 14.dp, vertical = 12.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Column(Modifier.weight(1f)) {
                                Text(
                                    safLabels[raw] ?: raw,
                                    color = TextMain,
                                    fontSize = 15.sp,
                                    lineHeight = 22.sp,
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    raw,
                                    color = TextDim,
                                    fontSize = 12.sp,
                                    lineHeight = 18.sp,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Spacer(Modifier.width(10.dp))
                            StorageAction(
                                "移除",
                                danger = true,
                                onClick = { onRemoveTree(uri) },
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(18.dp))
            Text(
                "诊断信息",
                style = MaterialTheme.typography.titleMedium,
                color = TextMain,
                lineHeight = 26.sp,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                "内容包含设备型号、权限状态、存储根目录、系统媒体库与挂载表；每次扫描后自动更新。",
                color = TextDim,
                fontSize = 13.sp,
                lineHeight = 20.sp,
            )
            Spacer(Modifier.height(8.dp))
            Surface(
                shape = RoundedCornerShape(14.dp),
                color = Surface1,
                border = BorderStroke(1.dp, Hairline),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    state.diagnostics.ifBlank { "暂无诊断信息，点「重新扫描」生成" },
                    color = TextMain,
                    fontSize = 13.sp,
                    lineHeight = 20.sp,
                    fontFamily = FontFamily.Monospace,
                    modifier = Modifier.padding(16.dp),
                )
            }
            Spacer(Modifier.height(28.dp))
        }
    }
}

@Composable
private fun StorageAction(
    label: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    primary: Boolean = false,
    enabled: Boolean = true,
    danger: Boolean = false,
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
            focused -> BorderStroke(
                2.dp,
                if (primary) TextMain else if (danger) Color(0xFFFF8A8A) else Amber,
            )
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
                color = when {
                    !enabled -> TextDim.copy(alpha = 0.6f)
                    primary -> OnAccent
                    danger -> Color(0xFFFF8A8A)
                    else -> TextMain
                },
            )
        }
    }
}
