package app.amber.car.license

import android.content.Context
import android.os.Build
import android.os.Environment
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
 * Persists the offline activation key and the 7-day trial for the Android app. The activation key
 * is mirrored (HMAC-protected) into app-private files, app-external files and the public
 * `Download/Amber` folder so that reinstalling or clearing preferences does not lose a paid
 * activation; [status] restores it automatically on first launch after reinstall. The trial start
 * is anchored the same way so clearing preferences alone does not restart the trial. Removing the
 * activation key from the UI deletes every copy on purpose.
 */
class LicenseStore(context: Context) {
    private val app = context.applicationContext
    private val prefs = app.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    private val anchorFiles: List<File> = buildList {
        add(File(app.filesDir, ".trial-anchor"))
        app.getExternalFilesDir(null)?.let { add(File(it, ".trial-anchor")) }
    }
    private val keyBackupFiles: List<File> = buildList {
        add(File(app.filesDir, ".license-anchor"))
        app.getExternalFilesDir(null)?.let { add(File(it, ".license-anchor")) }
        // Public Download/Amber survives uninstall + reinstall (the app already exports playlists
        // there), so the activation key can be restored even if the APK signature changed and
        // Android forced a full uninstall first.
        runCatching {
            val dir = File(
                Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS),
                "Amber",
            )
            if (!dir.exists()) dir.mkdirs()
            if (dir.isDirectory) add(File(dir, ".amber-license"))
        }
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
        var key = prefs.getString(KEY_KEY, null)
        if (key.isNullOrBlank()) {
            key = restoreKeyFromBackup(nowMs)
        } else if (!hasKeyBackup()) {
            writeKeyBackup(key)
        }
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
                writeKeyBackup(key)
                status(nowMs)
                null
            }
        }
    }

    fun remove(nowMs: Long = System.currentTimeMillis()) {
        prefs.edit().remove(KEY_KEY).apply()
        clearKeyBackup()
        status(nowMs)
    }

    // ------------------------------------------------------------------ trial anchors
    private data class Anchor(val trialStart: Long, val lastSeen: Long)

    private fun hmac(text: String): String {
        val mac = Mac.getInstance("HmacSHA256")
        mac.init(SecretKeySpec(ANCHOR_KEY, "HmacSHA256"))
        return mac.doFinal(text.toByteArray(Charsets.UTF_8))
            .joinToString("") { String.format("%02x", it) }
    }

    private fun anchorMac(trialStart: Long, lastSeen: Long): String =
        hmac("amber-trial-v1|$trialStart|$lastSeen")

    // ------------------------------------------------------------- activation key backup
    private fun encodeKeyBackup(key: String): String =
        "$LICENSE_MAGIC|$key|${hmac("amber-license-v1|$key")}"

    private fun decodeKeyBackup(text: String): String? {
        val parts = text.trim().split("|")
        if (parts.size != 3 || parts[0] != LICENSE_MAGIC) return null
        val key = parts[1]
        if (key.isEmpty()) return null
        if (parts[2] != hmac("amber-license-v1|$key")) return null
        return key
    }

    private fun hasKeyBackup(): Boolean = keyBackupFiles.any { file ->
        runCatching { file.isFile && file.length() > 0L }.getOrDefault(false)
    }

    private fun writeKeyBackup(key: String) {
        val text = encodeKeyBackup(key)
        for (file in keyBackupFiles) {
            runCatching {
                file.parentFile?.mkdirs()
                file.writeText(text)
            }
        }
    }

    private fun clearKeyBackup() {
        for (file in keyBackupFiles) {
            runCatching { if (file.exists()) file.delete() }
        }
    }

    /** Reads a valid backed-up key (verified + checked for this device) and stores it again. */
    private fun restoreKeyFromBackup(nowMs: Long): String? {
        for (file in keyBackupFiles) {
            val key = runCatching {
                if (file.isFile && file.length() in 1..2048) decodeKeyBackup(file.readText()) else null
            }.getOrNull() ?: continue
            val check = License.checkKey(key, machineCode, nowMs / 1000)
            if (check is License.KeyCheck.Valid) {
                prefs.edit().putString(KEY_KEY, key).apply()
                writeKeyBackup(key)
                return key
            }
        }
        return null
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
        const val LICENSE_MAGIC = "AMBER-LIC-1"
        val ANCHOR_KEY = "amber-trial-anchor-v1:5a1f0c93d7b24e68b0c4".toByteArray(Charsets.UTF_8)
    }
}
