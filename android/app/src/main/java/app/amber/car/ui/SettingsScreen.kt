package app.amber.car.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import app.amber.car.playback.SoundEffectPreset
import app.amber.car.playback.SoundEffects
import kotlinx.coroutines.delay

/** Full-screen 「音效与皮肤」 settings, shared by phones, car head units and Android TV. */
@Composable
fun SettingsScreen(
    skinId: String,
    effectId: String,
    onSelectSkin: (String) -> Unit,
    onSelectEffect: (String) -> Unit,
    onBack: () -> Unit,
) {
    val activeFx = SoundEffects.find(effectId) ?: SoundEffects.OFF
    val activeSkin = AmberSkins.firstOrNull { it.id == skinId } ?: AmberSkins[0]
    val tv = LocalTvMode.current
    val scrollState = rememberScrollState()
    val firstFocus = remember { FocusRequester() }
    LaunchedEffect(tv) {
        if (tv) {
            delay(180)
            runCatching { firstFocus.requestFocus() }
        }
    }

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
                Text("音效与皮肤", style = MaterialTheme.typography.titleLarge, color = TextMain)
                Text(
                    "选择后立即生效并记住上次设置",
                    color = TextDim,
                    fontSize = 13.sp,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
        HorizontalDivider(color = Hairline)
        BoxWithConstraints(Modifier.weight(1f).fillMaxWidth()) {
            val columns = if (maxWidth >= 720.dp) 3 else 2
            Column(
                Modifier.fillMaxSize().verticalScroll(scrollState).tvDpadScroll(scrollState)
                    .padding(horizontal = 20.dp, vertical = 14.dp),
            ) {
                SettingsSectionHeader("音效", "当前：${activeFx.name} · ${activeFx.desc}")
                Spacer(Modifier.height(10.dp))
                SettingsGrid(SoundEffects.all, columns) { index, fx ->
                    EffectCard(
                        fx = fx,
                        selected = fx.id == activeFx.id,
                        modifier = if (index == 0) Modifier.focusRequester(firstFocus) else Modifier,
                    ) { onSelectEffect(fx.id) }
                }

                Spacer(Modifier.height(26.dp))
                SettingsSectionHeader("皮肤", "当前：${activeSkin.name} · ${activeSkin.desc}")
                Spacer(Modifier.height(10.dp))
                SettingsGrid(AmberSkins, columns) { _, skin ->
                    SkinCard(skin = skin, selected = skin.id == activeSkin.id) { onSelectSkin(skin.id) }
                }

                Spacer(Modifier.height(20.dp))
                Text(
                    "音效通过系统音频效果（均衡器 / 低音增强 / 环绕 / 混响）实时处理，部分车机系统可能不支持其中个别效果；皮肤只改变界面配色，不影响播放。",
                    color = TextDim,
                    fontSize = 12.sp,
                    lineHeight = 18.sp,
                )
                Spacer(Modifier.height(12.dp))
            }
        }
    }
}

@Composable
private fun SettingsSectionHeader(title: String, subtitle: String) {
    Row(verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(4.dp).height(18.dp).clip(RoundedCornerShape(2.dp)).background(Amber))
        Spacer(Modifier.width(10.dp))
        Text(title, style = MaterialTheme.typography.titleMedium, color = TextMain)
        Spacer(Modifier.width(12.dp))
        Text(
            subtitle,
            color = TextDim,
            fontSize = 12.sp,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f),
        )
    }
}

@Composable
private fun <T> SettingsGrid(items: List<T>, columns: Int, card: @Composable (Int, T) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
        items.chunked(columns).forEachIndexed { rowIndex, row ->
            Row(
                Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                row.forEachIndexed { colIndex, item ->
                    Box(Modifier.weight(1f)) { card(rowIndex * columns + colIndex, item) }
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
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (selected) AmberSoft else Surface1,
        border = BorderStroke(if (selected) 2.dp else 1.dp, if (selected) Amber else Hairline),
        modifier = modifier.fillMaxWidth().heightIn(min = 82.dp).focusRing(RoundedCornerShape(14.dp)),
    ) {
        Column(Modifier.padding(horizontal = 14.dp, vertical = 12.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(
                    fx.name,
                    fontSize = 15.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = if (selected) Amber else TextMain,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false),
                )
                if (fx.tag.isNotBlank()) {
                    Spacer(Modifier.width(6.dp))
                    Text(
                        fx.tag,
                        color = Amber,
                        fontSize = 10.sp,
                        maxLines = 1,
                        modifier = Modifier
                            .clip(RoundedCornerShape(6.dp))
                            .background(Amber.copy(alpha = 0.16f))
                            .padding(horizontal = 5.dp, vertical = 1.dp),
                    )
                }
                Spacer(Modifier.weight(1f))
                if (selected) {
                    Text("✓", color = Amber, fontSize = 14.sp, fontWeight = FontWeight.Bold)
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

@Composable
private fun SkinCard(skin: AmberSkin, selected: Boolean, onClick: () -> Unit) {
    Surface(
        onClick = onClick,
        shape = RoundedCornerShape(14.dp),
        color = if (selected) AmberSoft else Surface1,
        border = BorderStroke(if (selected) 2.dp else 1.dp, if (selected) Amber else Hairline),
        modifier = Modifier.fillMaxWidth().heightIn(min = 100.dp).focusRing(RoundedCornerShape(14.dp)),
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
