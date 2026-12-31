package app.amber.car.playback

/**
 * A selectable playback sound effect. Mirrors the desktop presets (crates/amber-core effects.rs)
 * with the same ids, names and descriptions.
 *
 * Rendering is done by [FxAudioProcessor] — the DSP is ported from the desktop engine and runs
 * inside ExoPlayer's PCM pipeline, so every preset audibly changes the sound on every device.
 * (Previously these presets were mapped onto `android.media.audiofx` BassBoost / Virtualizer /
 * PresetReverb, which are optional platform effects: many phones and car head units silently
 * ignore them, and where present the parameters were far too weak to hear.)
 */
data class SoundEffectPreset(
    val id: String,
    val name: String,
    val desc: String,
    val tag: String = "",
)

object SoundEffects {
    const val PREFS = "amber_car"
    const val PREF_KEY = "sound_effect"

    val OFF = SoundEffectPreset("off", "原声", "关闭全部处理，保持原始音质")

    val presets: List<SoundEffectPreset> = listOf(
        SoundEffectPreset("3d_plus", "3D丽音Plus", "环绕声场与人声提亮，旗舰级 3D 听感"),
        SoundEffectPreset("viper", "黑钻蝰蛇", "重低音下潜与动态激励，力量感十足"),
        SoundEffectPreset("3d", "3D丽音", "环绕立体声与清晰人声"),
        SoundEffectPreset("surround", "环绕丽音", "多声道环绕声场，四周包围感", "多声道"),
        SoundEffectPreset("hifi_live", "HiFi现场", "现场调音，通透空气感与大动态"),
        SoundEffectPreset("concert", "演唱会", "大型场馆混响，万人现场氛围"),
        SoundEffectPreset("classical", "声乐古风", "温润中频与厅堂余韵，东方古典"),
        SoundEffectPreset("vocal", "纯净人声", "突出人声、压暗伴奏，K 歌般清晰"),
        SoundEffectPreset("panorama", "5.1全景", "多声道全景环绕，前后左右包围", "多声道"),
        SoundEffectPreset("rotate", "3D旋转", "声像绕耳旋转，动态环绕"),
        SoundEffectPreset("surround3d", "3D环绕", "强化三维环绕与空间残响"),
        SoundEffectPreset("spatial", "空间音效", "空间音频渲染，声场开阔通透"),
        SoundEffectPreset("bass", "超重低音", "下潜更深的超低频增强"),
        SoundEffectPreset("vinyl", "黑胶唱片", "模拟暖声、底噪与轻微爆豆声"),
        SoundEffectPreset("virtual", "虚拟环境", "虚拟声学环境，空灵宽广"),
    )

    val all: List<SoundEffectPreset> = listOf(OFF) + presets

    fun find(id: String?): SoundEffectPreset? {
        val key = id?.trim().orEmpty()
        if (key.isEmpty() || key == "off") return OFF
        return presets.firstOrNull { it.id == key }
    }
}
