package app.amber.car

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.Settings
import androidx.core.content.ContextCompat
import java.io.File

/**
 * Storage permission helpers.
 *
 * Two access models exist:
 *  - Full access: "All files access" on Android 11+ (or READ_EXTERNAL_STORAGE on Android 10 and
 *    below). The whole storage tree including USB drives and .m3u files is scanned directly.
 *  - Restricted mode (Android TV / projectors where the all-files screen is missing): runtime
 *    audio permission only. The library comes from MediaStore and playlists are imported through
 *    the system file picker.
 */
object StorageAccess {
    private const val PREFS = "amber_car"
    private const val KEY_RESTRICTED = "restricted_mode"
    private const val KEY_MANUAL_DIRS = "manual_dirs"

    /**
     * Runtime permission that gates storage reads. The app targets API 29 (legacy storage), so the
     * classic READ_EXTERNAL_STORAGE permission is the right one on every Android version; on
     * Android 13+ the system keeps honouring it for apps that target Android 12L or lower.
     */
    fun mediaPermission(): String = Manifest.permission.READ_EXTERNAL_STORAGE

    /**
     * True when the process runs in the legacy storage model (targetSdk <= 29 and
     * requestLegacyExternalStorage="true"), which gives raw filesystem access to internal storage
     * and USB / SD volumes with just READ_EXTERNAL_STORAGE — exactly what Android 11 TV firmware
     * without an "All files access" screen needs. On Android 10 (API 29) this is also legacy.
     */
    fun usesLegacyStorage(context: Context): Boolean =
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q &&
            context.applicationInfo.targetSdkVersion <= Build.VERSION_CODES.Q

    /** Absolute directory paths the user picked in the in-app folder browser (for projectors without SAF). */
    fun manualDirs(context: Context): List<String> =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getStringSet(KEY_MANUAL_DIRS, emptySet())
            .orEmpty()
            .filter { it.isNotBlank() }
            .sorted()

    fun addManualDir(context: Context, path: String) {
        val clean = path.trimEnd('/').ifBlank { "/" }
        val next = (manualDirs(context) + clean).distinct()
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putStringSet(KEY_MANUAL_DIRS, next.toSet()).apply()
    }

    fun removeManualDir(context: Context, path: String) {
        val clean = path.trimEnd('/').ifBlank { "/" }
        val next = manualDirs(context).filter { it != clean }
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putStringSet(KEY_MANUAL_DIRS, next.toSet()).apply()
    }

    fun clearManualDirs(context: Context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .remove(KEY_MANUAL_DIRS).apply()
    }

    fun hasMediaPermission(context: Context): Boolean =
        ContextCompat.checkSelfPermission(context, mediaPermission()) == PackageManager.PERMISSION_GRANTED

    /**
     * True when the app may walk the filesystem tree. With legacy storage (targetSdk 29) the
     * READ_EXTERNAL_STORAGE grant is enough on Android 10+; on newer Android with scoped storage
     * (if legacy is ever turned off) it falls back to the all-files-app-access check.
     */
    fun hasFullAccess(context: Context): Boolean {
        if (usesLegacyStorage(context) && hasMediaPermission(context)) return true
        return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching { Environment.isExternalStorageManager() }.getOrDefault(false)
        } else {
            hasMediaPermission(context)
        }
    }

    fun isRestrictedMode(context: Context): Boolean =
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getBoolean(KEY_RESTRICTED, false)

    fun setRestrictedMode(context: Context, enabled: Boolean) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
            .putBoolean(KEY_RESTRICTED, enabled).apply()
    }

    fun hasAccess(context: Context): Boolean {
        if (hasFullAccess(context)) return true
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return false
        return isRestrictedMode(context) && hasMediaPermission(context)
    }

    enum class PickerKind { OPEN_DOCUMENT, GET_CONTENT, NONE }

    /**
     * Which system file picker is actually usable. Many Chinese TV / projector firmwares ship the
     * AOSP DocumentsUI stub (which only shows a "no app can do this" toast) but keep an OEM file
     * manager that handles ACTION_GET_CONTENT. Checking both avoids falling back to the in-app
     * browser when a real picker exists.
     */
    fun documentPickerKind(context: Context): PickerKind {
        if (hasActivityFor(context, Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"))) {
            return PickerKind.OPEN_DOCUMENT
        }
        if (hasActivityFor(context, Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"))) {
            return PickerKind.GET_CONTENT
        }
        return PickerKind.NONE
    }

    private fun hasActivityFor(context: Context, intent: Intent): Boolean = runCatching {
        context.packageManager.queryIntentActivities(intent, 0).any {
            !it.activityInfo.packageName.contains("frameworkpackagestubs")
        }
    }.getOrDefault(false)

    /** True when a real system folder picker (not the Android TV stub) handles tree selection. */
    fun hasDocumentTreePicker(context: Context): Boolean = hasActivityFor(
        context,
        Intent(Intent.ACTION_OPEN_DOCUMENT_TREE),
    )

    /** True when a real system document picker (not the Android TV stub) can open files. */
    fun hasDocumentPicker(context: Context): Boolean = documentPickerKind(context) != PickerKind.NONE

    /** Human readable picker availability for the scan diagnostics. */
    fun pickerDiagnostics(context: Context): String {
        val openDoc = resolvedPackages(context, Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"))
        val getContent = resolvedPackages(context, Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType("*/*"))
        val tree = resolvedPackages(context, Intent(Intent.ACTION_OPEN_DOCUMENT_TREE))
        fun fmt(label: String, pkgs: List<String>) =
            "$label=" + (pkgs.joinToString("、").ifBlank { "无" })
        return listOf(fmt("选择文件", openDoc), fmt("选择内容", getContent), fmt("选择文件夹", tree)).joinToString("；")
    }

    private fun resolvedPackages(context: Context, intent: Intent): List<String> = runCatching {
        context.packageManager.queryIntentActivities(intent, 0)
            .filter { !it.activityInfo.packageName.contains("frameworkpackagestubs") }
            .map { "${it.activityInfo.packageName}/${it.activityInfo.name}" }
            .distinct()
    }.getOrDefault(emptyList())

    /**
     * App-specific directories that can be read / written without any storage permission and are
     * visible to file managers and MTP: the external files dir and the external media dir
     * (`/storage/emulated/0/Android/media/<pkg>/`). Used as a fallback drop folder for `.lic`
     * files on devices where USB storage is hidden from third-party apps.
     */
    fun appDirs(context: Context): List<File> {
        val out = LinkedHashMap<String, File>()
        fun add(dir: File?) {
            if (dir == null) return
            runCatching { if (!dir.exists()) dir.mkdirs() }
            out.putIfAbsent(dir.absolutePath, dir)
        }
        add(runCatching { context.getExternalFilesDir(null) }.getOrNull())
        add(runCatching { context.getExternalMediaDirs()?.firstOrNull() }.getOrNull())
        return out.values.toList()
    }

    /**
     * Opens the "all files access" screen. Returns true when a dedicated all-files settings screen
     * was opened; when only the generic app-details page exists it is still opened as a fallback
     * but false is returned so the UI can tell the user where to look manually.
     */
    fun openAllFilesSettings(context: Context): Boolean {
        val allFiles = listOf(
            Intent(
                Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                Uri.parse("package:${context.packageName}"),
            ),
            Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
        )
        for (intent in allFiles) {
            if (runCatching { context.startActivity(intent) }.isSuccess) return true
        }
        // Some TV / projector firmwares expose neither screen; at least try the app details page.
        runCatching {
            context.startActivity(
                Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:${context.packageName}")),
            )
        }
        return false
    }
}
