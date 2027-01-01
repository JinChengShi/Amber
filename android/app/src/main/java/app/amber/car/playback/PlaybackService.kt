package app.amber.car.playback

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.DefaultRenderersFactory
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.audio.AudioSink
import androidx.media3.exoplayer.audio.DefaultAudioSink
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import app.amber.car.MainActivity

/**
 * Foreground playback service backed by ExoPlayer and a Media3 MediaSession, so playlists keep
 * playing while the UI is closed and hardware keys (steering wheel / Bluetooth) work.
 */
class PlaybackService : MediaSessionService() {

    private var mediaSession: MediaSession? = null
    private var prefs: SharedPreferences? = null

    /**
     * Sound effects run as an in-app DSP [FxAudioProcessor] inserted into ExoPlayer's audio sink,
     * so presets work identically on every device (no dependence on optional platform effects).
     */
    private val fxProcessor = FxAudioProcessor()
    private val prefListener = SharedPreferences.OnSharedPreferenceChangeListener { sp, key ->
        if (key == SoundEffects.PREF_KEY) {
            fxProcessor.setEffect(sp.getString(key, SoundEffects.OFF.id))
        }
    }

    override fun onCreate() {
        super.onCreate()
        val shared = getSharedPreferences(SoundEffects.PREFS, Context.MODE_PRIVATE).also { prefs = it }
        fxProcessor.setEffect(shared.getString(SoundEffects.PREF_KEY, SoundEffects.OFF.id))
        shared.registerOnSharedPreferenceChangeListener(prefListener)

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(C.USAGE_MEDIA)
            .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
            .build()
        val renderersFactory = FxRenderersFactory(this, fxProcessor)
        val player = ExoPlayer.Builder(this, renderersFactory)
            .setAudioAttributes(audioAttributes, /* handleAudioFocus = */ true)
            // Hold a partial wake lock while playing so audio keeps going when the display really
            // sleeps (real 息屏播放 on TVs / projectors) instead of being suspended with the CPU.
            .setWakeMode(C.WAKE_MODE_LOCAL)
            .build()

        val sessionActivity = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        mediaSession = MediaSession.Builder(this, player)
            .setSessionActivity(sessionActivity)
            .build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? = mediaSession

    override fun onTaskRemoved(rootIntent: Intent?) {
        val player = mediaSession?.player
        if (player == null || !player.playWhenReady || player.mediaItemCount == 0 ||
            player.playbackState == Player.STATE_ENDED
        ) {
            stopSelf()
        }
    }

    override fun onDestroy() {
        prefs?.unregisterOnSharedPreferenceChangeListener(prefListener)
        prefs = null
        mediaSession?.run {
            player.release()
            release()
            mediaSession = null
        }
        super.onDestroy()
    }

    /** Builds an ExoPlayer renderers factory whose audio sink runs decoded PCM through [fxProcessor]. */
    @OptIn(UnstableApi::class)
    private class FxRenderersFactory(
        context: Context,
        private val fxProcessor: FxAudioProcessor,
    ) : DefaultRenderersFactory(context) {
        override fun buildAudioSink(
            context: Context,
            enableFloatOutput: Boolean,
            enableAudioTrackPlaybackParams: Boolean,
        ): AudioSink {
            return DefaultAudioSink.Builder(context)
                .setAudioProcessors(arrayOf(fxProcessor))
                .setEnableFloatOutput(enableFloatOutput)
                .setEnableAudioTrackPlaybackParams(enableAudioTrackPlaybackParams)
                .build()
        }
    }
}
