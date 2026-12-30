package app.amber.car.playback

import android.content.Context
import android.media.audiofx.BassBoost
import android.media.audiofx.Equalizer
import android.media.audiofx.LoudnessEnhancer
import android.media.audiofx.PresetReverb
import android.media.audiofx.Virtualizer
import kotlin.math.abs

/**
 * A selectable playback sound effect. Mirrors the desktop presets (crates/amber-core effects.rs)
 * and is realised on Android with the platform audio effects attached to ExoPlayer's audio
 * session: 5-band Equalizer, BassBoost, Virtualizer, PresetReverb and LoudnessEnhancer.
 */
data class SoundEffectPreset(
    val id: String,
    val name: String,
    val desc: String,
    val tag: String = "",
    /** Gains in millibels for 60Hz / 230Hz / 910Hz / 3.6kHz / 14kHz. */
    val bands: List<Int> = listOf(0, 0, 0, 0, 0),
    /** BassBoost strength 0..1000. */
    val bass: Int = 0,
    /** Virtualizer strength 0..1000 (surround / spatial widening). */
    val virtualizer: Int = 0,
    /** PresetReverb preset. */
    val reverb: Short = PresetReverb.PRESET_NONE,
    /** LoudnessEnhancer target gain in millibels. */
    val loudness: Int = 0,
)

object SoundEffects {
    const val PREFS = "amber_car"
    const val PREF_KEY = "sound_effect"

    val OFF = SoundEffectPreset("off", "原声", "关闭全部处理，保持原始音质")

    val presets: List<SoundEffectPreset> = listOf(
        SoundEffectPreset(
            "3d_plus", "3D丽音Plus", "环绕声场与人声提亮，旗舰级 3D 听感",
            bands = listOf(120, -60, 180, 260, 140), virtualizer = 750, bass = 220, reverb = PresetReverb.PRESET_SMALLROOM, loudness = 120,
        ),
        SoundEffectPreset(
            "viper", "黑钻蝰蛇", "重低音下潜与动态激励，力量感十足",
            bands = listOf(520, 280, 60, 140, 180), virtualizer = 380, bass = 850, loudness = 160,
        ),
        SoundEffectPreset(
            "3d", "3D丽音", "环绕立体声与清晰人声",
            bands = listOf(80, 0, 120, 200, 100), virtualizer = 600, bass = 160, reverb = PresetReverb.PRESET_SMALLROOM,
        ),
        SoundEffectPreset(
            "surround", "环绕丽音", "多声道环绕声场，四周包围感",
            "多声道", bands = listOf(100, 0, 40, 120, 80), virtualizer = 900, bass = 220, reverb = PresetReverb.PRESET_MEDIUMROOM,
        ),
        SoundEffectPreset(
            "hifi_live", "HiFi现场", "现场调音，通透空气感与大动态",
            bands = listOf(160, -40, 60, 220, 300), virtualizer = 260, bass = 100, reverb = PresetReverb.PRESET_SMALLROOM, loudness = 80,
        ),
        SoundEffectPreset(
            "concert", "演唱会", "大型场馆混响，万人现场氛围",
            bands = listOf(220, 120, 40, 140, 120), virtualizer = 480, bass = 280, reverb = PresetReverb.PRESET_LARGEHALL,
        ),
        SoundEffectPreset(
            "classical", "声乐古风", "温润中频与厅堂余韵，东方古典",
            bands = listOf(0, 140, 240, 120, -60), virtualizer = 220, reverb = PresetReverb.PRESET_MEDIUMHALL,
        ),
        SoundEffectPreset(
            "vocal", "纯净人声", "突出人声、压暗伴奏，K 歌般清晰",
            bands = listOf(-180, -60, 420, 340, 120), loudness = 100,
        ),
        SoundEffectPreset(
            "panorama", "5.1全景", "多声道全景环绕，前后左右包围",
            "多声道", bands = listOf(160, 20, 80, 160, 100), virtualizer = 1000, bass = 320, reverb = PresetReverb.PRESET_MEDIUMROOM,
        ),
        SoundEffectPreset(
            "rotate", "3D旋转", "声像绕耳旋转，动态环绕",
            bands = listOf(60, 0, 60, 160, 140), virtualizer = 820, bass = 140, reverb = PresetReverb.PRESET_MEDIUMHALL,
        ),
        SoundEffectPreset(
            "surround3d", "3D环绕", "强化三维环绕与空间残响",
            bands = listOf(120, 0, 80, 180, 140), virtualizer = 900, bass = 200, reverb = PresetReverb.PRESET_SMALLROOM,
        ),
        SoundEffectPreset(
            "spatial", "空间音效", "空间音频渲染，声场开阔通透",
            bands = listOf(80, 40, 40, 160, 220), virtualizer = 700, bass = 80, reverb = PresetReverb.PRESET_MEDIUMHALL,
        ),
        SoundEffectPreset(
            "bass", "超重低音", "下潜更深的超低频增强",
            bands = listOf(640, 380, 80, 0, 0), bass = 900,
        ),
        SoundEffectPreset(
            "vinyl", "黑胶唱片", "模拟暖声、底噪与轻微爆豆声",
            bands = listOf(240, 220, 120, -80, -320), bass = 160, reverb = PresetReverb.PRESET_SMALLROOM, loudness = 60,
        ),
        SoundEffectPreset(
            "virtual", "虚拟环境", "虚拟声学环境，空灵宽广",
            bands = listOf(60, 0, 80, 140, 180), virtualizer = 760, bass = 120, reverb = PresetReverb.PRESET_LARGEHALL,
        ),
    )

    val all: List<SoundEffectPreset> = listOf(OFF) + presets

    fun find(id: String?): SoundEffectPreset? {
        val key = id?.trim().orEmpty()
        if (key.isEmpty() || key == "off") return OFF
        return presets.firstOrNull { it.id == key }
    }
}

/**
 * Applies [SoundEffects] presets to a live audio session. Every effect is best-effort: some car
 * head units do not implement every AudioEffect, so failures are swallowed individually and the
 * rest of the chain still applies.
 */
class SoundEffectController(context: Context) {
    private val appContext = context.applicationContext
    private var equalizer: Equalizer? = null
    private var bassBoost: BassBoost? = null
    private var virtualizer: Virtualizer? = null
    private var reverb: PresetReverb? = null
    private var loudness: LoudnessEnhancer? = null
    private var sessionId = 0

    fun attachSession(id: Int) {
        if (id <= 0 || id == sessionId) return
        sessionId = id
        apply(currentEffectId())
    }

    /** Re-applies the persisted effect after the preference changed. */
    fun onPreferenceChanged(id: String?) {
        apply(id)
    }

    private fun currentEffectId(): String =
        appContext.getSharedPreferences(SoundEffects.PREFS, Context.MODE_PRIVATE)
            .getString(SoundEffects.PREF_KEY, "off") ?: "off"

    @Synchronized
    private fun apply(id: String?) {
        release()
        val fx = SoundEffects.find(id) ?: return
        if (sessionId <= 0 || fx.id == "off") return

        if (fx.bands.any { it != 0 }) {
            runCatching { setupEqualizer(fx) }.onFailure {
                runCatching { equalizer?.release() }
                equalizer = null
            }
        }
        if (fx.bass > 0) {
            runCatching {
                val b = BassBoost(0, sessionId)
                if (b.strengthSupported) {
                    b.setStrength(fx.bass.coerceIn(0, 1000).toShort())
                    b.enabled = true
                    bassBoost = b
                } else {
                    b.release()
                }
            }
        }
        if (fx.virtualizer > 0) {
            runCatching {
                val v = Virtualizer(0, sessionId)
                if (v.strengthSupported) {
                    v.setStrength(fx.virtualizer.coerceIn(0, 1000).toShort())
                    v.enabled = true
                    virtualizer = v
                } else {
                    v.release()
                }
            }
        }
        if (fx.reverb != PresetReverb.PRESET_NONE) {
            runCatching {
                val r = PresetReverb(0, sessionId)
                r.preset = fx.reverb
                r.enabled = true
                reverb = r
            }
        }
        if (fx.loudness > 0) {
            runCatching {
                val l = LoudnessEnhancer(sessionId)
                l.setTargetGain(fx.loudness.coerceIn(0, 1500))
                l.enabled = true
                loudness = l
            }
        }
    }

    private fun setupEqualizer(fx: SoundEffectPreset) {
        val eq = Equalizer(0, sessionId)
        val bands = eq.numberOfBands.toInt()
        if (bands <= 0) {
            eq.release()
            return
        }
        val range = eq.bandLevelRange
        val minLevel = range[0].toInt()
        val maxLevel = range[1].toInt()
        for (i in 0 until bands) {
            val band = i.toShort()
            val centerHz = eq.getCenterFreq(band) / 1000f // millihertz -> hertz
            val gain = gainFor(centerHz, fx.bands)
            eq.setBandLevel(band, gain.coerceIn(minLevel, maxLevel).toShort())
        }
        eq.enabled = true
        equalizer = eq
    }

    /** Nearest of the five preset band centres (60 / 230 / 910 / 3600 / 14000 Hz). */
    private fun gainFor(centerHz: Float, gains: List<Int>): Int {
        var bestIdx = 0
        var bestDiff = Float.MAX_VALUE
        for (i in BAND_CENTERS.indices) {
            val diff = abs(BAND_CENTERS[i] - centerHz)
            if (diff < bestDiff) {
                bestDiff = diff
                bestIdx = i
            }
        }
        return gains.getOrElse(bestIdx) { 0 }
    }

    @Synchronized
    fun release() {
        runCatching { equalizer?.enabled = false; equalizer?.release() }
        runCatching { bassBoost?.enabled = false; bassBoost?.release() }
        runCatching { virtualizer?.enabled = false; virtualizer?.release() }
        runCatching { reverb?.enabled = false; reverb?.release() }
        runCatching { loudness?.enabled = false; loudness?.release() }
        equalizer = null
        bassBoost = null
        virtualizer = null
        reverb = null
        loudness = null
    }

    private companion object {
        val BAND_CENTERS = floatArrayOf(60f, 230f, 910f, 3600f, 14000f)
    }
}
