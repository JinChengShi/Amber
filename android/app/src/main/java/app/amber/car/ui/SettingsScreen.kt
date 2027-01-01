package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.R
import app.amber.car.ScreenOff
import app.amber.car.ScreenOffService
import app.amber.car.playback.SoundEffectPreset
import app.amber.car.playback.SoundEffects
import kotlinx.coroutines.delay

/** Shared header for the three former-settings pages (音效 / 皮肤 / 关于). */
@Composable
private fun SettingsPageHeader(
    title: String,
    subtitle: String,
    onBack: () -> Unit,
    focusRequester: FocusRequester? = null,
) {
    Column {
        Row(
            Modifier.fillMaxWidth().padding(start = 12.dp, end = 20.dp, top = 12.dp, bottom = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HubBackButton(onBack, focusRequester)
            Spacer(Modifier.width(4.dp))
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    subtitle,
                    color = TextDim,
                    fontSize = 13.sp,
                    lineHeight = 18.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(color = Hairline)
    }
}

/** Full-screen 音效 page: 原声 + 15 presets, applied immediately and remembered. */
@Composable
fun EffectsScreen(
    effectId: String,
    onSelectEffect: (String) -> Unit,
    onBack: () -> Unit,
) {
    val activeFx = SoundEffects.find(effectId) ?: SoundEffects.OFF
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        delay(180)
        runCatching { firstFocus.requestFocus() }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).tvDpadScroll(scrollState)) {
        SettingsPageHeader(
            title = "音效",
            subtitle = "当前：${activeFx.name} · ${activeFx.desc}",
            onBack = onBack,
        )
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            // 按卡片最小可读宽度 140dp 自动算列数：360dp 手机双列、320dp 及更窄单列、平板/电视 3–4 列。
            val gap = 10.dp
            val minCardWidth = 140.dp
            val columns = ((maxWidth - 32.dp + gap) / (minCardWidth + gap)).toInt().coerceIn(1, 4)
            // 双列窄卡片收紧内边距与字号，保证「3D丽音Plus」这类较长名称完整显示。
            val compact = columns >= 2 && maxWidth < 480.dp
            Column(
                Modifier.fillMaxSize().verticalScroll(scrollState)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
            ) {
                SettingsGrid(SoundEffects.all, columns) { index, fx ->
                    EffectCard(
                        fx = fx,
                        selected = fx.id == activeFx.id,
                        compact = compact,
                        modifier = if (index == 0) Modifier.focusRequester(firstFocus) else Modifier,
                    ) { onSelectEffect(fx.id) }
                }
                Spacer(Modifier.height(16.dp))
                Text(
                    "音效由应用内 DSP 实时处理（与桌面版同一套信号链：EQ / 低音激励 / 声场展宽 / 环绕延迟 / 混响 / 压缩 / 限幅），不依赖系统音效组件，切换不中断播放、立即生效并记住。正在播放页的音效图标也能直接切换。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(12.dp))
            }
        }
    }
}

/** Full-screen 皮肤 page: 6 color themes, applied immediately and remembered. */
@Composable
fun SkinScreen(
    skinId: String,
    onSelectSkin: (String) -> Unit,
    onBack: () -> Unit,
) {
    val activeSkin = AmberSkins.firstOrNull { it.id == skinId } ?: AmberSkins[0]
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        delay(180)
        runCatching { firstFocus.requestFocus() }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).tvDpadScroll(scrollState)) {
        SettingsPageHeader(
            title = "皮肤",
            subtitle = "当前：${activeSkin.name} · ${activeSkin.desc}",
            onBack = onBack,
        )
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val columns = if (maxWidth >= 720.dp) 3 else 2
            Column(
                Modifier.fillMaxSize().verticalScroll(scrollState)
                    .padding(horizontal = 20.dp, vertical = 14.dp),
            ) {
                SettingsGrid(AmberSkins, columns) { index, skin ->
                    SkinCard(
                        skin = skin,
                        selected = skin.id == activeSkin.id,
                        modifier = if (index == 0) Modifier.focusRequester(firstFocus) else Modifier,
                    ) { onSelectSkin(skin.id) }
                }
                Spacer(Modifier.height(16.dp))
                Text(
                    "皮肤只改变界面配色（背景、面板、强调色与文字），不影响播放与音效；选中立即换色并记住。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(12.dp))
            }
        }
    }
}

/** Full-screen 关于 page: app identity, version, data & license notes. */
@Composable
fun AboutScreen(onBack: () -> Unit) {
    val context = LocalContext.current
    val versionName = remember(context) {
        runCatching {
            context.packageManager.getPackageInfo(context.packageName, 0).versionName
        }.getOrNull().orEmpty().ifBlank { "0.4.42" }
    }
    val backFocus = remember { FocusRequester() }
    val scrollState = rememberScrollState()
    LaunchedEffect(Unit) {
        delay(180)
        runCatching { backFocus.requestFocus() }
    }

    Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).tvDpadScroll(scrollState)) {
        SettingsPageHeader(
            title = "关于",
            subtitle = "手机 / 平板 / 车机 / 电视 / 投影本地音乐播放器",
            onBack = onBack,
            focusRequester = backFocus,
        )
        Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.TopCenter) {
            Column(
                Modifier.fillMaxSize().widthIn(max = 820.dp)
                    .verticalScroll(scrollState)
                    .padding(horizontal = 20.dp, vertical = 18.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Image(
                        painterResource(R.mipmap.ic_launcher),
                        contentDescription = null,
                        modifier = Modifier.size(64.dp),
                    )
                    Spacer(Modifier.width(16.dp))
                    Column(Modifier.weight(1f)) {
                        Text("琥珀 Amber", color = TextMain, fontSize = 24.sp, fontWeight = FontWeight.Bold)
                        Spacer(Modifier.height(2.dp))
                        Text("手机 · 平板 · 车机 · 电视 · 投影", color = Amber, fontSize = 13.sp, letterSpacing = 1.sp)
                        Spacer(Modifier.height(4.dp))
                        Text("版本 $versionName", color = TextDim, fontSize = 13.sp)
                    }
                }
                ScreenOffPermissionCard()
                AboutInfoCard(
                    rows = listOf(
                        "适用设备" to "Android 8.0 及以上的安卓手机、平板、车机、电视与投影仪",
                        "曲库与数据" to "曲库、自建歌单、我喜欢与最近播放只保存在本机；不移动、不删除音频文件",
                        "隐私" to "没有账号、没有广告、没有遥测；不会上传音频文件、文件路径或机器码",
                        "授权校验" to "许可证完全离线校验（Ed25519），激活码与 .lic 许可文件只保存在本机，重装应用后自动恢复",
                        "在线歌词" to "仅播放时按歌名、艺人、专辑、时长向公开歌词源查询；同目录同名 .lrc / .krc 优先离线显示",
                        "歌手照片" to "本地音乐「艺人」页按歌手名向公开音乐源（QQ 音乐）查询照片并缓存在本机；占位名不会查询",
                    ),
                )
                Text(
                    "琥珀 Amber · 只做歌单播放的本地音乐播放器",
                    color = TextDim,
                    fontSize = 12.sp,
                )
                Spacer(Modifier.height(8.dp))
            }
        }
    }
}

/**
 * 「投影息屏服务」授权卡片: lets the user grant / revoke the device-admin force-lock policy
 * (works even on ROMs that hide the accessibility settings page) and shows whether the
 * accessibility helper is also enabled.
 */
@Composable
private fun ScreenOffPermissionCard() {
    val context = LocalContext.current
    var adminActive by remember { mutableStateOf(ScreenOff.isAdminActive(context)) }
    var accessOn by remember { mutableStateOf(ScreenOffService.isConnected) }
    LaunchedEffect(Unit) {
        while (true) {
            adminActive = ScreenOff.isAdminActive(context)
            accessOn = ScreenOffService.isConnected
            delay(700)
        }
    }
    val status = when {
        adminActive && accessOn ->
            "设备管理与无障碍服务均已开启。息屏播放会让投影真正休眠、关闭光源，音乐继续播放。"
        adminActive ->
            "已授权设备管理（仅「强制锁屏」）。息屏播放会让投影真正休眠、关闭光源，音乐继续播放；无需再开启无障碍服务。"
        accessOn ->
            "已开启无障碍服务「Amber 息屏服务」。息屏播放会让投影真正休眠、关闭光源，音乐继续播放。"
        else ->
            "未授权。点右侧按钮并在系统弹窗里确认一次即可（仅使用「强制锁屏」权限，不改密码、不抹除数据）；系统没有无障碍入口也能用这一条。"
    }
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            Modifier.padding(horizontal = 18.dp, vertical = 14.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text("投影息屏服务", fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = TextMain)
                Spacer(Modifier.height(4.dp))
                Text(status, fontSize = 13.sp, color = TextDim, lineHeight = 19.sp)
            }
            Spacer(Modifier.width(14.dp))
            Surface(
                onClick = {
                    if (adminActive) {
                        ScreenOff.deactivateAdmin(context)
                    } else {
                        ScreenOff.requestAdmin(context)
                    }
                    adminActive = ScreenOff.isAdminActive(context)
                    accessOn = ScreenOffService.isConnected
                },
                shape = RoundedCornerShape(12.dp),
                color = if (adminActive) Surface2 else Amber,
                border = if (adminActive) BorderStroke(1.dp, Hairline) else null,
                modifier = Modifier.focusRing(RoundedCornerShape(12.dp), color = if (adminActive) Amber else AmberBright),
            ) {
                Text(
                    if (adminActive) "取消授权" else "激活授权",
                    color = if (adminActive) TextMain else OnAccent,
                    fontSize = 14.sp,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
                )
            }
        }
    }
}

@Composable
private fun AboutInfoCard(rows: List<Pair<String, String>>) {
    Surface(
        shape = RoundedCornerShape(16.dp),
        color = Surface1,
        border = BorderStroke(1.dp, Hairline),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(Modifier.padding(horizontal = 18.dp, vertical = 6.dp)) {
            rows.forEachIndexed { index, (label, value) ->
                if (index > 0) HorizontalDivider(color = Hairline)
                Column(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
                    Text(label, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, color = TextMain)
                    Spacer(Modifier.height(4.dp))
                    Text(
                        value,
                        fontSize = 13.sp,
                        color = TextDim,
                        lineHeight = 19.sp,
                    )
                }
            }
        }
    }
}

@Composable
private fun <T> SettingsGrid(items: List<T>, columns: Int, card: @Composable (Int, T) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        items.chunked(columns).forEachIndexed { rowIndex, row ->
            Row(
                // 同一行卡片等高：描述行数不同时由 IntrinsicSize.Min 拉伸对齐。
                Modifier.fillMaxWidth().height(IntrinsicSize.Min),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                row.forEachIndexed { colIndex, item ->
                    Box(Modifier.weight(1f).fillMaxHeight()) { card(rowIndex * columns + colIndex, item) }
                }
                repeat(columns - row.size) { Spacer(Modifier.weight(1f)) }
            }
        }
    }
}

@Composable
private fun EffectCard(
    fx: SoundEffectPreset,
    selected: Boolean,
    compact: Boolean = false,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (selected) AmberSoft else Surface1,
        border = BorderStroke(if (selected) 2.dp else 1.dp, if (selected) Amber else Hairline),
        modifier = modifier.fillMaxWidth().heightIn(min = 82.dp).fillMaxHeight().focusRing(RoundedCornerShape(14.dp)),
    ) {
        Row(
            // 双列窄卡片收紧内边距与图标盒，为「名称 + 多声道」同行留出足够宽度。
            Modifier.padding(horizontal = if (compact) 8.dp else 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            // Same gold preset glyphs as the desktop 音效 picker (原声 is monochrome and tinted).
            val glyphBox = if (compact) 30.dp else 40.dp
            Box(Modifier.size(glyphBox)) {
                Box(
                    Modifier.matchParentSize().clip(RoundedCornerShape(12.dp))
                        .background(if (selected) Amber.copy(alpha = 0.16f) else Color.White.copy(alpha = 0.04f)),
                    contentAlignment = Alignment.Center,
                ) {
                    FxGlyph(
                        id = fx.id,
                        size = if (compact) 25.dp else 32.dp,
                        // 原声是单色图形，统一用金色着色，和其他预设的金色图标保持一致。
                        tint = Amber.copy(alpha = if (selected) 1f else 0.78f),
                    )
                }
                // 选中角标叠在图标右上角：不占标题行宽度，窄卡片上也不会把名称挤成省略号。
                if (selected) {
                    Box(
                        Modifier.align(Alignment.TopEnd).offset(x = 4.dp, y = (-4).dp)
                            .size(16.dp).clip(CircleShape).background(Amber),
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(
                            imageVector = AppIcons.Check,
                            contentDescription = "已选中",
                            tint = Color(0xFF1B1408),
                            modifier = Modifier.size(11.dp),
                        )
                    }
                }
            }
            Spacer(Modifier.width(if (compact) 6.dp else 12.dp))
            Column(Modifier.weight(1f)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    // 名称占满整行剩余宽度（不要再放另一个带 weight 的 Spacer，否则两者平分宽度，
                    // 名称只拿到一半，会把「3D丽音Plus」截成「3D…」）。
                    Text(
                        fx.name,
                        fontSize = if (compact) 13.sp else 15.sp,
                        fontWeight = FontWeight.SemiBold,
                        color = if (selected) Amber else TextMain,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    // 「多声道」标签紧跟主标题右侧（双列窄卡片同样内联，通过收紧的内边距 / 字号
                    // 保证「环绕丽音」「5.1全景」等名称仍完整显示）。
                    if (fx.tag.isNotBlank()) {
                        Spacer(Modifier.width(if (compact) 4.dp else 6.dp))
                        Text(
                            fx.tag,
                            color = Amber,
                            fontSize = if (compact) 9.sp else 10.sp,
                            maxLines = 1,
                            modifier = Modifier
                                .clip(RoundedCornerShape(if (compact) 5.dp else 6.dp))
                                .background(Amber.copy(alpha = 0.16f))
                                .padding(horizontal = if (compact) 3.dp else 5.dp, vertical = 1.dp),
                        )
                    }
                }
                Spacer(Modifier.height(4.dp))
                Text(
                    fx.desc,
                    fontSize = 12.sp,
                    color = TextDim,
                    lineHeight = 17.sp,
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun SkinCard(
    skin: AmberSkin,
    selected: Boolean,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (selected) AmberSoft else Surface1,
        border = BorderStroke(if (selected) 2.dp else 1.dp, if (selected) Amber else Hairline),
        modifier = modifier.fillMaxWidth().heightIn(min = 100.dp).focusRing(RoundedCornerShape(14.dp)),
    ) {
        Column(Modifier.padding(horizontal = 14.dp, vertical = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    for (c in listOf(skin.bg, skin.panel, skin.accent, skin.text)) {
                        Box(
                            Modifier.size(18.dp).clip(RoundedCornerShape(5.dp)).background(c)
                                .border(1.dp, Hairline, RoundedCornerShape(5.dp)),
                        )
                    }
                }
                Spacer(Modifier.weight(1f))
                if (selected) {
                    Text("✓", color = Amber, fontSize = 14.sp, fontWeight = FontWeight.Bold)
                }
            }
            Spacer(Modifier.height(8.dp))
            Text(
                skin.name,
                fontSize = 15.sp,
                fontWeight = FontWeight.SemiBold,
                color = if (selected) Amber else TextMain,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Spacer(Modifier.height(3.dp))
            Text(
                skin.desc,
                fontSize = 11.sp,
                color = TextDim,
                lineHeight = 15.sp,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}
