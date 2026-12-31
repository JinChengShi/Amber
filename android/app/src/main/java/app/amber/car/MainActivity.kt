package app.amber.car

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.viewModels
import app.amber.car.lyrics.LyricsRepository
import app.amber.car.playback.PlayerViewModel
import app.amber.car.playback.SoundEffects
import app.amber.car.ui.CarApp
import app.amber.car.ui.applySkin

class MainActivity : ComponentActivity() {

    private val vm: PlayerViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        LyricsRepository.init(applicationContext)
        val prefs = getSharedPreferences(SoundEffects.PREFS, MODE_PRIVATE)
        applySkin(prefs.getString("skin", "amber"))
        setContent { CarApp(vm) }
    }
}
