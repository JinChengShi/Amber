package app.amber.car.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.StorageAccess
import app.amber.car.data.StorageScanner
import app.amber.car.license.License
import app.amber.car.license.LicenseState
import kotlinx.coroutines.delay
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream

private const val LICENSE_FILE_LIMIT = 64 * 1024

/**
 * 「授权激活」 page: status, machine code, key input and the free / pro feature list. Mirrors the
 * desktop app's license tab and validates the same `AMBER-…` keys offline.
 */
@Composable
fun LicenseScreen(
    state: LicenseState,
    notice: String?,
    onActivate: (String) -> String?,
    onRemove: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val clipboard = remember(context) {
        context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    }
    var keyInput by remember { mutableStateOf("") }
    var error by remember { mutableStateOf<String?>(null) }
    var info by remember { mutableStateOf<String?>(null) }
    var showBrowser by remember { mutableStateOf(false) }
    var importFocused by remember { mutableStateOf(false) }
    val importFocus = remember { FocusRequester() }
    val scanner = remember(context) { StorageScanner(context) }
    val roots = remember(scanner) {
        (scanner.storageRoots() + StorageAccess.appDirs(context)).distinctBy { it.absolutePath }
    }
    val scrollState = rememberScrollState()
    val activateFromText: (String?) -> Unit = { text ->
        when {
            text == null -> {
                error = "读取许可文件失败：当前系统可能限制读取该位置（受限模式）。请先点「从文件导入」后授予全部文件权限再试，或把 .lic 放到 App 目录，也可以直接粘贴激活码。"
                info = null
            }
            text.isBlank() -> {
                error = "许可文件是空的"
                info = null
            }
            License.extractKey(text).isEmpty() -> {
                error = "文件里没有找到激活码，请确认选择的是授权方发来的 .lic 许可文件"
                info = null
            }
            else -> {
                val err = onActivate(text)
                if (err == null) {
                    keyInput = ""
                    error = null
                    info = "已从文件导入并激活，专业版功能已解锁"
                } else {
                    error = err
                    info = null
                }
            }
        }
    }
    // Phones / tablets ship a real system document picker: prefer it so the user can pick the .lic
    // from the SD card / USB / Downloads through the system file browser (which can read mounts
    // that third-party apps may not list directly, e.g. `/mnt/knox`, even with all-files access).
    val pickerKind = remember(context) { StorageAccess.documentPickerKind(context) }
    val hasSystemPicker = pickerKind != StorageAccess.PickerKind.NONE
    val systemPicker = rememberLauncherForActivityResult(
        ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            val text = readLicenseText(context, null, uri)
            showBrowser = false
            activateFromText(text)
        }
    }
    // Always focus the import button on entry so the D-pad / remote has a focus owner even on
    // projectors that are not detected as TV mode (and so scrolling with keys keeps working).
    // Retry briefly: on slow TVs the first frames may still be laying out when the page opens.
    LaunchedEffect(Unit) {
        repeat(15) {
            delay(120)
            if (importFocused) return@LaunchedEffect
            runCatching { importFocus.requestFocus() }
        }
    }

    if (showBrowser) {
        // Always browse in-app: many car head units / TVs either have no document picker or hand
        // .lic files to a system "open with" chooser that cannot read them.
        LicenseFileBrowser(
            roots = roots,
            onPick = { file, uri ->
                showBrowser = false
                activateFromText(readLicenseText(context, file, uri))
            },
            onCancel = { showBrowser = false },
        )
        return
    }

    // tvDpadScroll lives on the page root (header + list) so scrolling keeps working when focus
    // has moved onto the fixed header's back button while the list is scrolled down.
    Column(
        Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)
            .tvDpadScroll(scrollState),
    ) {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            IconButton(onClick = onBack, modifier = Modifier.size(48.dp).focusRing(CircleShape)) {
                Text("←", color = TextMain, fontSize = 26.sp)
            }
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text("授权激活", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    "与 Windows 桌面版共用同一套激活码，离线校验，不联网",
                    color = TextDim,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
            Spacer(Modifier.width(10.dp))
            LicenseBadge(state)
        }
        HorizontalDivider(color = Hairline)
        Column(
            Modifier.fillMaxSize().verticalScroll(scrollState)
                .padding(horizontal = 20.dp, vertical = 14.dp),
        ) {
            if (notice != null) {
                Banner(text = notice, color = Amber)
                Spacer(Modifier.height(12.dp))
            }
            val hint = when {
                state.activated -> "已激活专业版，所有专业功能可用。如需更换激活码，在下方输入新的激活码并点击「激活新激活码」。"
                state.state == "trial" -> "专业功能（歌单导入与导出）正在免费试用，试用结束后输入激活码即可继续使用。"
                else -> "专业功能试用已结束，输入激活码后即可继续使用；本地曲库、播放、音效、皮肤与自建歌单等免费功能不受影响。"
            }
            Banner(text = hint, color = if (state.pro) Amber else TextDim)
            if (state.keyError != null) {
                Spacer(Modifier.height(10.dp))
                Banner(text = "已保存的激活码未生效：${state.keyError}", color = Color(0xFFFF8A8A))
            }
            Spacer(Modifier.height(12.dp))

            CardBox {
                if (state.activated) {
                    KeyValueRow("授权类型", "专业版（${if (state.plan == "std") "标准版" else state.plan}）")
                    KeyValueRow(
                        "有效期",
                        if (state.expiresAtMs > 0) "至 ${License.formatDateCn(state.expiresAtMs / 1000)}" else "永久有效",
                    )
                    if (state.reference.isNotBlank()) KeyValueRow("授权备注", state.reference)
                    KeyValueRow(
                        "设备绑定",
                        if (state.boundMachine.isNotBlank()) "绑定本机（${state.boundMachine}）"
                        else "不绑定设备（可在任意设备使用）",
                    )
                } else if (state.state == "trial") {
                    KeyValueRow("当前版本", "免费版（专业功能试用中）")
                    KeyValueRow(
                        "试用期",
                        "剩余 ${state.trialDaysLeft} 天，${License.formatDateCn(state.trialEndsAtMs / 1000)} 结束",
                    )
                } else {
                    KeyValueRow("当前版本", "免费版（专业功能试用已结束）")
                }
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("本机机器码", color = TextDim, fontSize = 13.sp, modifier = Modifier.width(88.dp))
                    Text(
                        state.machineCode,
                        color = TextMain,
                        fontSize = 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        modifier = Modifier.weight(1f),
                    )
                    Spacer(Modifier.width(8.dp))
                    SmallButton("复制") {
                        val copied = runCatching {
                            clipboard?.setPrimaryClip(ClipData.newPlainText("机器码", state.machineCode))
                        }.isSuccess
                        info = if (copied) "已复制机器码" else "复制失败，请手动记录机器码"
                        error = null
                    }
                }

                Spacer(Modifier.height(16.dp))
                Text("输入激活码", color = TextDim, fontSize = 13.sp)
                Spacer(Modifier.height(6.dp))
                Text(
                    "收到授权方发来的 .lic 许可文件时，点下方「从文件导入」：手机 / 平板会打开系统文件选择器（在 SD 卡、U 盘或 Download 里找到文件点选即可）；电视 / 车机没有系统选择器时会在应用内打开文件浏览。也可以把激活码或整份许可文件内容粘贴到这里。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(8.dp))
                KeyInputField(
                    value = keyInput,
                    onValueChange = {
                        keyInput = it
                        error = null
                        info = null
                    },
                    // The text field swallows D-pad up / down for cursor movement; route them through
                    // the same focus / scroll fallback so the remote can never get stuck in the field.
                    modifier = Modifier.tvDpadScroll(scrollState),
                )
                Spacer(Modifier.height(10.dp))
                Row(verticalAlignment = Alignment.CenterVertically) {
                    LicButton(
                        label = if (state.activated) "激活新激活码" else "激活",
                        primary = true,
                        onClick = {
                            val err = onActivate(keyInput)
                            if (err == null) {
                                keyInput = ""
                                error = null
                                info = "激活成功，专业版功能已解锁"
                            } else {
                                error = err
                                info = null
                            }
                        },
                    )
                    Spacer(Modifier.width(8.dp))
                    LicButton(label = "粘贴", onClick = {
                        val pasted = runCatching {
                            clipboard?.primaryClip?.takeIf { it.itemCount > 0 }
                                ?.getItemAt(0)?.coerceToText(context)?.toString()
                        }.getOrNull()
                        if (pasted.isNullOrBlank()) {
                            error = "剪贴板里没有可粘贴的文本"
                            info = null
                        } else {
                            keyInput = pasted.trim()
                            error = null
                            info = "已粘贴，请点击「激活」（整份许可文件内容也可以直接粘贴）"
                        }
                    })
                    Spacer(Modifier.width(8.dp))
                    LicButton(
                        label = "从文件导入",
                        modifier = Modifier.focusRequester(importFocus)
                            .onFocusChanged { importFocused = it.isFocused },
                        onClick = {
                        error = null
                        info = null
                        // System file picker when the device has one (phones / tablets); fall back
                        // to the built-in browser on TVs / head units without a usable picker.
                        if (hasSystemPicker) {
                            val launched = runCatching { systemPicker.launch(arrayOf("*/*")) }.isSuccess
                            if (!launched) showBrowser = true
                        } else {
                            showBrowser = true
                        }
                    },
                    )
                }
                if (hasSystemPicker) {
                    Spacer(Modifier.height(4.dp))
                    Text(
                        "系统选择器里找不到许可文件？点这里改用应用内浏览",
                        color = Amber,
                        fontSize = 12.sp,
                        modifier = Modifier
                            .clip(RoundedCornerShape(8.dp))
                            .clickable {
                                error = null
                                info = null
                                showBrowser = true
                            }
                            .padding(vertical = 6.dp),
                    )
                }
                if (state.hasKey) {
                    Spacer(Modifier.height(8.dp))
                    LicButton(label = "移除本机激活", danger = true, onClick = {
                        onRemove()
                        error = null
                        info = "已移除本机激活（7 天试用不会重置）"
                    })
                }
                if (error != null) {
                    Spacer(Modifier.height(10.dp))
                    Text(error!!, color = Color(0xFFFF8A8A), fontSize = 13.sp, lineHeight = 19.sp)
                }
                if (info != null) {
                    Spacer(Modifier.height(10.dp))
                    Text(info!!, color = Amber, fontSize = 13.sp, lineHeight = 19.sp)
                }
                Spacer(Modifier.height(12.dp))
                Text(
                    "激活码使用 Ed25519 签名离线校验，只保存在本机，不联网、不上传机器码与任何使用数据。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
            }

            Spacer(Modifier.height(12.dp))
            CardBox {
                Text("版本功能说明", style = MaterialTheme.typography.titleMedium, color = TextMain)
                Spacer(Modifier.height(10.dp))
                FeatureList(
                    title = "免费版（永久可用）",
                    items = listOf(
                        "本地曲库扫描（本机 / U 盘 / SD 卡）",
                        "本地音频播放、后台播放与熄火恢复会话",
                        "自建歌单与曲目增删",
                        "音效与皮肤（6 套皮肤 · 15 种音效）",
                    ),
                )
                Spacer(Modifier.height(12.dp))
                FeatureList(
                    title = "专业版（激活后 / 7 天试用期内）",
                    items = listOf(
                        "歌单导入（通过文件选择器导入 .m3u / .m3u8）",
                        "歌单导出（.m3u8，与桌面版及车机通用）",
                    ),
                )
                Spacer(Modifier.height(14.dp))
                KeyValueRow(
                    "换设备 / 重装",
                    "未绑定设备的激活码可直接继续使用；绑定设备的激活码请把新设备机器码发给授权方重新签发。移除本机激活不会重置 7 天试用。",
                )
                KeyValueRow(
                    "桌面与车机",
                    "安卓版与 Windows 桌面版共用同一套激活码：未绑定设备的激活码两端都能用；绑定设备的激活码只认签发时填写的机器码。",
                )
            }
            Spacer(Modifier.height(12.dp))
        }
    }
}

@Composable
private fun LicenseBadge(state: LicenseState) {
    val (label, color) = when (state.state) {
        "activated" -> "专业版 · 已激活" to Amber
        "trial" -> "免费试用 · 剩余 ${state.trialDaysLeft} 天" to Amber
        else -> "免费版 · 试用已结束" to TextDim
    }
    Text(
        label,
        color = color,
        fontSize = 12.sp,
        fontWeight = FontWeight.SemiBold,
        maxLines = 1,
        modifier = Modifier
            .clip(RoundedCornerShape(20.dp))
            .background(color.copy(alpha = 0.14f))
            .border(1.dp, color.copy(alpha = 0.4f), RoundedCornerShape(20.dp))
            .padding(horizontal = 10.dp, vertical = 5.dp),
    )
}

@Composable
private fun Banner(text: String, color: Color) {
    Surface(
        shape = RoundedCornerShape(12.dp),
        color = color.copy(alpha = 0.10f),
        border = BorderStroke(1.dp, color.copy(alpha = 0.35f)),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Text(
            text,
            color = if (color == TextDim) TextMain else color,
            fontSize = 13.sp,
            lineHeight = 19.sp,
            modifier = Modifier.padding(horizontal = 14.dp, vertical = 10.dp),
        )
    }
}

@Composable
private fun CardBox(content: @Composable ColumnScope.() -> Unit) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(horizontal = 18.dp, vertical = 16.dp), content = content)
    }
}

@Composable
private fun KeyValueRow(label: String, value: String) {
    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp)) {
        Text(label, color = TextDim, fontSize = 13.sp, modifier = Modifier.width(88.dp))
        Text(value, color = TextMain, fontSize = 14.sp, lineHeight = 20.sp, modifier = Modifier.weight(1f))
    }
}

@Composable
private fun FeatureList(title: String, items: List<String>) {
    Text(title, color = Amber, fontSize = 14.sp, fontWeight = FontWeight.SemiBold)
    Spacer(Modifier.height(6.dp))
    for (item in items) {
        Row(Modifier.padding(vertical = 3.dp)) {
            Text("·", color = Amber, fontSize = 14.sp, modifier = Modifier.width(14.dp))
            Text(item, color = TextMain, fontSize = 13.sp, lineHeight = 19.sp, modifier = Modifier.weight(1f))
        }
    }
}

@Composable
private fun KeyInputField(
    value: String,
    onValueChange: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        maxLines = 4,
        textStyle = TextStyle(color = TextMain, fontSize = 14.sp, lineHeight = 20.sp),
        cursorBrush = SolidColor(Amber),
        modifier = Modifier.fillMaxWidth().heightIn(min = 88.dp)
            .then(modifier)
            .focusRing(RoundedCornerShape(12.dp)),
        decorationBox = { inner ->
            Box(
                Modifier.fillMaxWidth().heightIn(min = 88.dp)
                    .background(Surface2, RoundedCornerShape(12.dp))
                    .border(1.dp, Hairline, RoundedCornerShape(12.dp))
                    .padding(12.dp),
            ) {
                if (value.isEmpty()) {
                    Text(
                        "粘贴以 AMBER- 开头的激活码，或整份许可文件内容；也可用下方「从文件导入」选择 .lic 文件",
                        color = TextDim,
                        fontSize = 14.sp,
                        lineHeight = 20.sp,
                    )
                }
                inner()
            }
        },
    )
}

@Composable
private fun LicButton(
    label: String,
    onClick: () -> Unit,
    primary: Boolean = false,
    danger: Boolean = false,
    modifier: Modifier = Modifier,
) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(12.dp),
        color = when {
            focused -> if (primary) AmberBright else FocusBg
            primary -> Amber
            else -> Surface2
        },
        border = when {
            focused -> BorderStroke(2.dp, if (danger) Color(0xFFFF8A8A) else Amber)
            primary -> null
            danger -> BorderStroke(1.dp, Color(0xFF5B2A2A))
            else -> BorderStroke(1.dp, Hairline)
        },
        modifier = modifier.height(46.dp).focusRing(RoundedCornerShape(12.dp)),
    ) {
        Box(Modifier.padding(horizontal = 18.dp), contentAlignment = Alignment.Center) {
            Text(
                label,
                color = when {
                    primary -> OnAccent
                    danger -> Color(0xFFFF8A8A)
                    else -> TextMain
                },
                fontSize = 14.sp,
                fontWeight = FontWeight.SemiBold,
            )
        }
    }
}

@Composable
private fun SmallButton(label: String, onClick: () -> Unit) {
    var focused by remember { mutableStateOf(false) }
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(10.dp),
        color = if (focused) FocusBg else Surface2,
        border = BorderStroke(if (focused) 2.dp else 1.dp, if (focused) Amber else Hairline),
        modifier = Modifier.height(38.dp),
    ) {
        Box(Modifier.padding(horizontal = 14.dp), contentAlignment = Alignment.Center) {
            Text(label, color = TextMain, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
        }
    }
}

/**
 * Reads the picked license file: through its MediaStore `content://` URI when the browser had to
 * list the folder via the media library (mounts the app cannot open directly), otherwise straight
 * from the raw path. Bounded to [LICENSE_FILE_LIMIT] bytes.
 */
private fun readLicenseText(context: Context, file: File?, uri: Uri?): String? {
    if (uri != null) {
        val fromUri = runCatching {
            context.contentResolver.openInputStream(uri)?.use { readBoundedUtf8(it) }
        }.getOrNull()
        if (fromUri != null) return fromUri
    }
    if (file == null) return null
    return runCatching {
        if (file.length() > LICENSE_FILE_LIMIT) null
        else file.inputStream().use { readBoundedUtf8(it) }
    }.getOrNull()
}

private fun readBoundedUtf8(input: InputStream): String? {
    val out = ByteArrayOutputStream()
    val buf = ByteArray(4096)
    while (true) {
        val n = input.read(buf)
        if (n < 0) break
        out.write(buf, 0, n)
        if (out.size() > LICENSE_FILE_LIMIT) return null
    }
    return out.toByteArray().toString(Charsets.UTF_8)
}
