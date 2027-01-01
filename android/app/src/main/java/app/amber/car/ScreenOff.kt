package app.amber.car

import android.app.Activity
import android.app.admin.DevicePolicyManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings

/**
 * Real display sleep for 「息屏播放」. Two independent helpers can put the display to sleep
 * (which is what turns a projector / TV light source off — painting the window black does not):
 *
 *  1. [ScreenOffService] — accessibility service performing GLOBAL_ACTION_LOCK_SCREEN (API 28+).
 *     Preferred when the user managed to enable it; some ROMs hide that settings page entirely.
 *  2. [ScreenOffAdminReceiver] — device admin calling [DevicePolicyManager.lockNow]. Activated
 *     with a single system confirmation dialog, so it does not depend on the hidden
 *     accessibility page. Used as the fallback and works on every supported API level.
 *
 * If neither is available the caller degrades to black-only playback.
 */
object ScreenOff {
    private fun adminComponent(context: Context) =
        ComponentName(context, ScreenOffAdminReceiver::class.java)

    private fun policyManager(context: Context) =
        context.getSystemService(Context.DEVICE_POLICY_SERVICE) as? DevicePolicyManager

    /** True once the user accepted the device-admin confirmation dialog. */
    fun isAdminActive(context: Context): Boolean = runCatching {
        policyManager(context)?.isAdminActive(adminComponent(context)) == true
    }.getOrDefault(false)

    /** True when the display can really be put to sleep through either helper. */
    fun ready(context: Context): Boolean =
        isAdminActive(context) ||
            (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P && ScreenOffService.isConnected)

    /**
     * Opens the system confirmation dialog that activates the device-admin receiver. Returns
     * false when the ROM has no such dialog (then only the accessibility path / black-only is
     * left).
     */
    fun requestAdmin(context: Context): Boolean {
        val intent = Intent(DevicePolicyManager.ACTION_ADD_DEVICE_ADMIN)
            .putExtra(DevicePolicyManager.EXTRA_DEVICE_ADMIN, adminComponent(context))
            .putExtra(
                DevicePolicyManager.EXTRA_ADD_EXPLANATION,
                "只用于「息屏播放」时让设备休眠（关闭投影光源）；不改密码、不抹除数据。",
            )
        // DeviceAdminAdd refuses to be started as a new task ("Cannot start ADD_DEVICE_ADMIN as
        // a new task"), so only add NEW_TASK when the caller is not an Activity.
        if (context !is Activity) intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        return runCatching { context.startActivity(intent) }.isSuccess
    }

    /** Lets the user revoke the device-admin grant from inside the app. */
    fun deactivateAdmin(context: Context): Boolean = runCatching {
        policyManager(context)?.removeActiveAdmin(adminComponent(context))
        true
    }.getOrDefault(false)

    /** Locks the screen (= display sleeps) through the device-admin force-lock policy. */
    fun lockNow(context: Context): Boolean {
        val dpm = policyManager(context) ?: return false
        if (!isAdminActive(context)) return false
        return runCatching {
            dpm.lockNow()
            true
        }.getOrDefault(false)
    }

    /** Puts the display to sleep: accessibility helper first, device admin as fallback. */
    fun sleep(context: Context): Boolean = ScreenOffService.lockScreen() || lockNow(context)

    /**
     * Tries the stock accessibility page, then explicit AOSP settings components (some ROMs keep
     * the fragment but hide it from the settings home), then the generic settings entry.
     */
    fun openAccessibilitySettings(context: Context): Boolean {
        val candidates = listOf(
            Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS),
            Intent().setComponent(
                ComponentName(
                    "com.android.settings",
                    "com.android.settings.Settings\$AccessibilitySettingsActivity",
                ),
            ),
            Intent().setComponent(
                ComponentName(
                    "com.android.settings",
                    "com.android.settings.accessibility.AccessibilitySettings",
                ),
            ),
            Intent()
                .setComponent(
                    ComponentName("com.android.settings", "com.android.settings.SubSettings"),
                )
                .putExtra(
                    ":settings:show_fragment",
                    "com.android.settings.accessibility.AccessibilitySettings",
                ),
        )
        for (intent in candidates) {
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            if (runCatching { context.startActivity(intent) }.isSuccess) return true
        }
        return runCatching {
            context.startActivity(
                Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
            )
        }.isSuccess
    }
}
