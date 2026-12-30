package app.amber.car.license

import android.content.Context
import android.os.Build
import android.provider.Settings
import java.io.File
import javax.crypto.Mac
import javax.crypto.spec.SecretKeySpec

/** License + trial state consumed by the UI. */
data class LicenseState(
    val machineCode: String,
    /** `activated` | `trial` | `expired` */
    val state: String,
    /** True while Pro features may be used (activated, or inside the free trial). */
    val pro: Boolean,
    val plan: String = "",
    val expiresAtMs: Long = 0L,
    val reference: String = "",
    val boundMachine: String = "",
    val trialDaysLeft: Int = 0,
    val trialEndsAtMs: Long = 0L,
    val keyError: String? = null,
    val hasKey: Boolean = false,
) {
    val activated: Boolean get() = state == "activated"
    val shortLabel: String
        get() = when (state) {
            "activated" -> "专业版"
            "trial" -> "免费试用 · 剩余 $trialDaysLeft 天"
            else -> "免费版"
        }
}

/**
 * Persists the offline activation key and the 7-day trial for the Android app. The trial start is
 * mirrored into app-private and app-external files (HMAC-protected) so clearing the database or
 * preferences alone does not restart the trial. Removing the activation key never resets it.
 */
class LicenseStore(context: Context) {
    private val app = context.applicationContext
    private val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private val anchorFiles: List<File> = buildList {
        add(File(app.filesDir, ".trial-anchor"))
        app.getExternalFilesDir(null)?.let { add(File(it, ".trial-anchor")) }
    }

    /** Stable per-installation machine code derived from `ANDROID_ID`. */
    val machineCode: String = License.machineCode(deviceFingerprint())

    private fun deviceFingerprint(): String {
        val androidId = runCatching {
            Settings.Secure.getString(app.contentResolver, Settings.Secure.ANDROID_ID)
        }.getOrNull()
        return androidId?.takeIf { it.isNotBlank() }
            ?: "fp:${Build.FINGERPRINT}:${Build.BOARD}:${Build.DEVICE}"
    }

    fun status(nowMs: Long = System.currentTimeMillis()): LicenseState {
        val storedStart = prefs.getLong(KEY_TRIAL_START, 0L)
        val storedLast = prefs.getLong(KEY_LAST_SEEN, 0L)
        var start = storedStart
        var last = storedLast
        for (anchor in readAnchors()) {
            start = when {
                start <= 0L -> anchor.trialStart
                anchor.trialStart > 0L -> minOf(start, anchor.trialStart)
                else -> start
            }
            last = maxOf(last, anchor.lastSeen)
        }
        val key = prefs.getString(KEY_KEY, null)
        val ev = License.evaluate(key, machineCode, nowMs, start, last)
        prefs.edit()
            .putLong(KEY_TRIAL_START, ev.trialStartMs)
            .putLong(KEY_LAST_SEEN, ev.lastSeenMs)
            .apply()
        writeAnchor(Anchor(ev.trialStartMs, ev.lastSeenMs))
        return LicenseState(
            machineCode = machineCode,
            state = ev.state,
            pro = ev.pro,
            plan = ev.plan,
            expiresAtMs = ev.expiresAt * 1000L,
            reference = ev.reference,
            boundMachine = ev.boundMachine,
            trialDaysLeft = ev.trialDaysLeft,
            trialEndsAtMs = ev.trialEndsAtMs,
            keyError = ev.keyError,
            hasKey = !key.isNullOrBlank(),
        )
    }

    /** Verifies and stores [rawKey] (a key or a license file's text); returns null or the error. */
    fun activate(rawKey: String, nowMs: Long = System.currentTimeMillis()): String? {
        if (rawKey.isBlank()) return "请输入激活码"
        val key = License.extractKey(rawKey)
        if (key.isEmpty()) return "没有找到激活码：请粘贴激活码，或选择许可文件（.lic）"
        status(nowMs)
        val effectiveNow = maxOf(nowMs, prefs.getLong(KEY_LAST_SEEN, 0L))
        return when (val check = License.checkKey(key, machineCode, effectiveNow / 1000)) {
            is License.KeyCheck.Invalid -> check.message
            is License.KeyCheck.Valid -> {
                prefs.edit().putString(KEY_KEY, key).apply()
                status(nowMs)
                null
            }
        }
    }

    fun remove(nowMs: Long = System.currentTimeMillis()) {
        prefs.edit().remove(KEY_KEY).apply()
        status(nowMs)
    }

    // ------------------------------------------------------------------ trial anchors
    private data class Anchor(val trialStart: Long, val lastSeen: Long)

    private fun anchorMac(trialStart: Long, lastSeen: Long): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(ANCHOR_KEY, "HmacSHA256"))
        return mac.doFinal("amber-trial-v1|$trialStart|$lastSeen".toByteArray(Charsets.UTF_8))
            .joinToString("") { String.format("%02x", it) }
    }

    private fun encodeAnchor(a: Anchor): String =
        "$ANCHOR_MAGIC|${a.trialStart}|${a.lastSeen}|${anchorMac(a.trialStart, a.lastSeen)}"

    private fun decodeAnchor(text: String): Anchor? {
        val parts = text.trim().split("|")
        if (parts.size != 4 || parts[0] != ANCHOR_MAGIC) return null
        val trialStart = parts[1].toLongOrNull() ?: return null
        val lastSeen = parts[2].toLongOrNull() ?: return null
        if (trialStart <= 0L || lastSeen <= 0L) return null
        if (parts[3] != anchorMac(trialStart, lastSeen)) return null
        return Anchor(trialStart, lastSeen)
    }

    private fun readAnchors(): List<Anchor> = anchorFiles.mapNotNull { file ->
        runCatching {
            if (file.isFile && file.length() in 1..512) decodeAnchor(file.readText()) else null
        }.getOrNull()
    }

    private fun writeAnchor(anchor: Anchor) {
        val text = encodeAnchor(anchor)
        for (file in anchorFiles) {
            runCatching { file.writeText(text) }
        }
    }

    private companion object {
        const val PREFS = "amber_license"
        const val KEY_KEY = "license_key"
        const val KEY_TRIAL_START = "license_trial_start"
        const val KEY_LAST_SEEN = "license_trial_last_seen"
        const val ANCHOR_MAGIC = "AMBER-TRIAL-1"
        val ANCHOR_KEY = "amber-trial-anchor-v1:5a1f0c93d7b24e68b0c4".toByteArray(Charsets.UTF_8)
    }
}
