package app.amber.car

import android.accessibilityservice.AccessibilityService
import android.os.Build
import android.view.accessibility.AccessibilityEvent

/**
 * Helper accessibility service for 「息屏播放」 on TVs and projectors.
 *
 * Drawing a black page (or setting the window brightness to 0) only paints black pixels — the
 * projector keeps its lamp / laser on. Real screen-off on these devices means putting the display
 * to sleep through the system power manager, which a normal app cannot call directly
 * (`PowerManager.goToSleep` requires the signature-level DEVICE_POWER permission).
 *
 * Once the user enables this service in 系统设置 → 无障碍, the app can ask it to perform
 * [GLOBAL_ACTION_LOCK_SCREEN] (public API 28+): the system sleeps the display (turning off the
 * projector light engine) while the foreground playback service keeps the audio going, and the
 * next remote key press wakes the display right back into the player page.
 *
 * The service never reads screen content or intercepts input.
 */
class ScreenOffService : AccessibilityService() {

    override fun onServiceConnected() {
        super.onServiceConnected()
        instance = this
    }

    override fun onAccessibilityEvent(event: AccessibilityEvent?) = Unit

    override fun onInterrupt() = Unit

    override fun onUnbind(intent: android.content.Intent?): Boolean {
        if (instance === this) instance = null
        return super.onUnbind(intent)
    }

    override fun onDestroy() {
        if (instance === this) instance = null
        super.onDestroy()
    }

    companion object {
        @Volatile
        private var instance: ScreenOffService? = null

        /** True when the user has enabled the service and the system has bound it. */
        val isConnected: Boolean
            get() = instance != null

        /**
         * Puts the display to sleep (real screen-off: the projector light goes out). Returns false
         * when the service is not connected / the platform predates the API / the system refused.
         */
        fun lockScreen(): Boolean {
            if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P) return false
            val service = instance ?: return false
            return runCatching {
                service.performGlobalAction(AccessibilityService.GLOBAL_ACTION_LOCK_SCREEN)
            }.getOrDefault(false)
        }
    }
}
