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

    fun mediaPermission(): String =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Manifest.permission.READ_MEDIA_AUDIO
        } else {
            Manifest.permission.READ_EXTERNAL_STORAGE
        }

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

    /** True when the app may walk the filesystem tree (all-files access / legacy storage). */
    fun hasFullAccess(context: Context): Boolean =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            runCatching { Environment.isExternalStorageManager() }.getOrDefault(false)
        } else {
            hasMediaPermission(context)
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

    /** True when a real system folder picker (not the Android TV stub) handles tree selection. */
    fun hasDocumentTreePicker(context: Context): Boolean = runCatching {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
        context.packageManager.queryIntentActivities(intent, 0).any {
            !it.activityInfo.packageName.contains("frameworkpackagestubs")
        }
    }.getOrDefault(false)

    /** True when a real system document picker (not the Android TV stub) can open files. */
    fun hasDocumentPicker(context: Context): Boolean = runCatching {
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
            .addCategory(Intent.CATEGORY_OPENABLE)
            .setType("*/*")
        context.packageManager.queryIntentActivities(intent, 0).any {
            !it.activityInfo.packageName.contains("frameworkpackagestubs")
        }
    }.getOrDefault(false)

    fun openAllFilesSettings(context: Context) {
        // Some TV / projector firmwares only expose the generic list, or neither screen at all.
        val candidates = listOf(
            Intent(
                Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                Uri.parse("package:${context.packageName}"),
            ),
            Intent(Settings.ACTION_MANAGE_ALL_FILES_ACCESS_PERMISSION),
            Intent(
                Settings.ACTION_APPLICATION_DETAILS_SETTINGS,
                Uri.parse("package:${context.packageName}"),
            ),
        )
        for (intent in candidates) {
            if (runCatching { context.startActivity(intent) }.isSuccess) return
        }
    }
}
