package app.amber.car

import android.app.admin.DeviceAdminReceiver
import android.content.Context
import android.content.Intent

/**
 * Device-admin receiver used by 「息屏播放」 on TVs / projectors whose ROM hides or removes the
 * system accessibility settings page (for example Hisense C2U / JUUI), where [ScreenOffService]
 * cannot be enabled by hand.
 *
 * Activating it once (one system confirmation dialog) grants only the `force-lock` policy.
 * [ScreenOff.lockNow] then puts the display to sleep through the same system power path as the
 * power key, while the foreground playback service keeps the music playing.
 */
class ScreenOffAdminReceiver : DeviceAdminReceiver() {
    override fun onDisableRequested(context: Context, intent: Intent): CharSequence =
        "关闭后「息屏播放」将无法让投影关闭光源，只能黑屏播放。"
}
