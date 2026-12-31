package app.amber.car.playback

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import androidx.media3.common.audio.BaseAudioProcessor
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.ceil
import kotlin.math.exp
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin
import kotlin.math.sqrt
import kotlin.math.tanh

/**
 * In-app real-time sound effect DSP, ported 1:1 from the desktop engine
 * (`crates/amber-core/effects.rs`) so Android sounds the same as Windows / macOS.
 *
 * Why not `android.media.audiofx.*`? Those platform effects (BassBoost / Virtualizer /
 * PresetReverb) are optional HAL implementations: many phones and car head units do not
 * implement them at all, and where they exist the strengths are capped so low that switching
 * presets is barely audible. Processing the PCM samples ourselves inside ExoPlayer's audio
 * pipeline guarantees every preset changes the sound on every device and needs no permission.
 *
 * Signal chain (per stereo frame):
 * `vinyl pre-stage → biquad EQ → bass exciter → mid/side width → rotating pan → spatial
 * cross-feed taps → hall reverb → compressor → makeup gain → vinyl crackle/hiss → peak limiter`
 */
private const val TWO_PI = 2.0 * PI
private val SQRT2 = sqrt(2.0)

// ---------------------------------------------------------------------------- primitives

/** RBJ biquad, transposed direct form II, f64 state for numerical stability. */
internal class Biquad private constructor(
    private val b0: Double,
    private val b1: Double,
    private val b2: Double,
    private val a1: Double,
    private val a2: Double,
) {
    private var z1 = 0.0
    private var z2 = 0.0

    fun process(x: Double): Double {
        val y = b0 * x + z1
        z1 = b1 * x - a1 * y + z2
        z2 = b2 * x - a2 * y
        return y
    }

    companion object {
        fun neutral(): Biquad = Biquad(1.0, 0.0, 0.0, 0.0, 0.0)

        private fun fromCoeffs(b0: Double, b1: Double, b2: Double, a0: Double, a1: Double, a2: Double): Biquad {
            val inv = 1.0 / a0
            return Biquad(b0 * inv, b1 * inv, b2 * inv, a1 * inv, a2 * inv)
        }

        private fun w0Of(sr: Double, freq: Double): Double = TWO_PI * min(freq, sr * 0.45) / sr

        fun lowPass(sr: Double, freq: Double, q: Double): Biquad {
            val w0 = w0Of(sr, freq)
            val sin = sin(w0)
            val cos = cos(w0)
            val alpha = sin / (2.0 * q)
            val b0 = (1.0 - cos) * 0.5
            val b1 = 1.0 - cos
            val b2 = b0
            val a0 = 1.0 + alpha
            val a1 = -2.0 * cos
            val a2 = 1.0 - alpha
            return fromCoeffs(b0, b1, b2, a0, a1, a2)
        }

        fun highPass(sr: Double, freq: Double, q: Double): Biquad {
            val w0 = w0Of(sr, freq)
            val sin = sin(w0)
            val cos = cos(w0)
            val alpha = sin / (2.0 * q)
            val b0 = (1.0 + cos) * 0.5
            val b1 = -(1.0 + cos)
            val b2 = b0
            val a0 = 1.0 + alpha
            val a1 = -2.0 * cos
            val a2 = 1.0 - alpha
            return fromCoeffs(b0, b1, b2, a0, a1, a2)
        }

        fun peaking(sr: Double, freq: Double, gainDb: Double, q: Double): Biquad {
            val w0 = w0Of(sr, freq)
            val sin = sin(w0)
            val cos = cos(w0)
            val alpha = sin / (2.0 * q)
            val a = 10.0.pow(gainDb / 40.0)
            val b0 = 1.0 + alpha * a
            val b1 = -2.0 * cos
            val b2 = 1.0 - alpha * a
            val a0 = 1.0 + alpha / a
            val a1 = -2.0 * cos
            val a2 = 1.0 - alpha / a
            return fromCoeffs(b0, b1, b2, a0, a1, a2)
        }

        fun lowShelf(sr: Double, freq: Double, gainDb: Double): Biquad {
            val w0 = w0Of(sr, freq)
            val sin = sin(w0)
            val cos = cos(w0)
            val a = 10.0.pow(gainDb / 40.0)
            val slope = 0.9
            val alpha = sin * 0.5 * sqrt((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0)
            val twoSqrtAAlpha = 2.0 * sqrt(a) * alpha
            val b0 = a * ((a + 1.0) - (a - 1.0) * cos + twoSqrtAAlpha)
            val b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cos)
            val b2 = a * ((a + 1.0) - (a - 1.0) * cos - twoSqrtAAlpha)
            val a0 = (a + 1.0) + (a - 1.0) * cos + twoSqrtAAlpha
            val a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cos)
            val a2 = (a + 1.0) + (a - 1.0) * cos - twoSqrtAAlpha
            return fromCoeffs(b0, b1, b2, a0, a1, a2)
        }

        fun highShelf(sr: Double, freq: Double, gainDb: Double): Biquad {
            val w0 = w0Of(sr, freq)
            val sin = sin(w0)
            val cos = cos(w0)
            val a = 10.0.pow(gainDb / 40.0)
            val slope = 0.9
            val alpha = sin * 0.5 * sqrt((a + 1.0 / a) * (1.0 / slope - 1.0) + 2.0)
            val twoSqrtAAlpha = 2.0 * sqrt(a) * alpha
            val b0 = a * ((a + 1.0) + (a - 1.0) * cos + twoSqrtAAlpha)
            val b1 = -2.0 * a * ((a - 1.0) + (a + 1.0) * cos)
            val b2 = a * ((a + 1.0) + (a - 1.0) * cos - twoSqrtAAlpha)
            val a0 = (a + 1.0) - (a - 1.0) * cos + twoSqrtAAlpha
            val a1 = 2.0 * ((a - 1.0) - (a + 1.0) * cos)
            val a2 = (a + 1.0) - (a - 1.0) * cos - twoSqrtAAlpha
            return fromCoeffs(b0, b1, b2, a0, a1, a2)
        }
    }
}

/** Power-of-two circular delay line with fractional read (`read(d)` = sample `d` frames ago). */
internal class Delay(maxSamples: Int) {
    private val buf = DoubleArray(nextPowerOfTwo(maxSamples.coerceAtLeast(4)))
    private val mask = buf.size - 1
    private var write = 0

    fun read(delay: Double): Double {
        val d = delay.coerceIn(1.0, (buf.size - 2).toDouble())
        val pos = write.toDouble() - d
        val fl = floor(pos)
        val frac = pos - fl
        val i = fl.toInt()
        val a = buf[i and mask]
        val b = buf[(i + 1) and mask]
        return a + (b - a) * frac
    }

    fun push(x: Double) {
        buf[write] = x
        write = (write + 1) and mask
    }

    fun reset() {
        buf.fill(0.0)
        write = 0
    }

    private companion object {
        fun nextPowerOfTwo(v: Int): Int {
            var n = 1
            while (n < v) n = n shl 1
            return n
        }
    }
}

// ---------------------------------------------------------------------------- reverb (Freeverb-style)

private val COMB_TUNINGS = intArrayOf(1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617)
private val ALLPASS_TUNINGS = intArrayOf(556, 441, 341, 225)
private const val STEREO_SPREAD = 23

private class Comb(maxSamples: Int) {
    private val dl = Delay(maxSamples)
    var len = 1.0
    var feedback = 0.0
    var damp = 0.0
    private var filter = 0.0

    fun process(x: Double): Double {
        val out = dl.read(len)
        filter = out * (1.0 - damp) + filter * damp
        dl.push(x + filter * feedback)
        return out
    }

    fun reset() {
        dl.reset()
        filter = 0.0
    }
}

private class Allpass(maxSamples: Int) {
    private val dl = Delay(maxSamples)
    var len = 1.0
    var gain = 0.5

    fun process(x: Double): Double {
        val buf = dl.read(len)
        val out = -x + buf
        dl.push(x + buf * gain)
        return out
    }

    fun reset() = dl.reset()
}

private class Reverb(sr: Double) {
    private val combsL: Array<Comb>
    private val combsR: Array<Comb>
    private val apsL: Array<Allpass>
    private val apsR: Array<Allpass>
    private val preL: Delay
    private val preR: Delay
    private var preLen = 1.0
    private var wet = 0.0
    private var lpL = 0.0
    private var lpR = 0.0
    private var lpCoef = 1.0
    private var norm = 0.3

    init {
        val scale = sr / 44100.0
        val maxComb = ceil((COMB_TUNINGS[7] + STEREO_SPREAD) * scale).toInt() + 8
        val maxAp = ceil((ALLPASS_TUNINGS[0] + STEREO_SPREAD) * scale).toInt() + 8
        val maxPre = (0.1 * sr).toInt() + 8
        combsL = Array(8) { Comb(maxComb) }
        combsR = Array(8) { Comb(maxComb) }
        apsL = Array(4) { Allpass(maxAp) }
        apsR = Array(4) { Allpass(maxAp) }
        preL = Delay(maxPre)
        preR = Delay(maxPre)
    }

    fun configure(sr: Double, room: Double, damp: Double, wetValue: Double, preDelayMs: Double, wetLpHz: Double) {
        val scale = sr / 44100.0
        for (i in 0 until 8) {
            combsL[i].len = Math.round(COMB_TUNINGS[i] * scale).toDouble().coerceAtLeast(2.0)
            combsL[i].feedback = room.coerceIn(0.0, 0.96)
            combsL[i].damp = damp.coerceIn(0.0, 0.95)
            combsR[i].len = Math.round((COMB_TUNINGS[i] + STEREO_SPREAD) * scale).toDouble().coerceAtLeast(2.0)
            combsR[i].feedback = room.coerceIn(0.0, 0.96)
            combsR[i].damp = damp.coerceIn(0.0, 0.95)
        }
        for (i in 0 until 4) {
            apsL[i].len = Math.round(ALLPASS_TUNINGS[i] * scale).toDouble().coerceAtLeast(2.0)
            apsL[i].gain = 0.5
            apsR[i].len = Math.round((ALLPASS_TUNINGS[i] + STEREO_SPREAD) * scale).toDouble().coerceAtLeast(2.0)
            apsR[i].gain = 0.5
        }
        preLen = Math.round(preDelayMs * 0.001 * sr).toDouble().coerceAtLeast(1.0)
        wet = wetValue
        lpCoef = if (wetLpHz > 0.0) 1.0 - exp(-TWO_PI * wetLpHz / sr) else 1.0
        // Combs are normalised by (1 - feedback) so changing room size does not change wet level.
        norm = (1.0 - room) * 0.3
    }

    fun process(l: Double, r: Double, out: DoubleArray) {
        preL.push(l)
        preR.push(r)
        val inL = preL.read(preLen)
        val inR = preR.read(preLen)

        var outL = 0.0
        for (c in combsL) outL += c.process(inL)
        outL *= norm
        for (a in apsL) outL = a.process(outL)
        lpL += (outL - lpL) * lpCoef

        var outR = 0.0
        for (c in combsR) outR += c.process(inR)
        outR *= norm
        for (a in apsR) outR = a.process(outR)
        lpR += (outR - lpR) * lpCoef

        out[0] = lpL * wet
        out[1] = lpR * wet
    }

    fun reset() {
        for (c in combsL) c.reset()
        for (c in combsR) c.reset()
        for (a in apsL) a.reset()
        for (a in apsR) a.reset()
        preL.reset()
        preR.reset()
        lpL = 0.0
        lpR = 0.0
    }
}

// ---------------------------------------------------------------------------- processor

/** One complete preset processor. Not thread-safe: created and driven on the audio thread. */
internal class FxProcessor(private val sr: Double, initialMode: String) {
    var mode: String = "off"
        private set

    private val eqL = Array(6) { Biquad.neutral() }
    private val eqR = Array(6) { Biquad.neutral() }
    private var eqN = 0

    private var midGain = 1.0
    private var sideGain = 1.0

    private var bassOn = false
    private var bassLpL = Biquad.neutral()
    private var bassLpR = Biquad.neutral()
    private var bassDrive = 0.0
    private var bassMix = 0.0

    private val spL = Delay((0.09 * sr).toInt() + 8)
    private val spR = Delay((0.09 * sr).toInt() + 8)
    private val tapDl = DoubleArray(4)
    private val tapDr = DoubleArray(4)
    private val tapGain = DoubleArray(4)
    private var tapN = 0

    private val reverb = Reverb(sr)
    private var reverbOn = false
    private val reverbOut = DoubleArray(2)

    private var rotOn = false
    private val rotL = Delay((0.01 * sr).toInt() + 8)
    private val rotR = Delay((0.01 * sr).toInt() + 8)
    private var rotPhase = 0.0
    private var rotInc = 0.0
    private var rotPan = 0.0
    private var rotBase = 1.0
    private var rotDepth = 0.0

    private var vinylOn = false
    private var vinylDrive = 1.0
    private val wowL = Delay((0.015 * sr).toInt() + 8)
    private val wowR = Delay((0.015 * sr).toInt() + 8)
    private var wowPhase = 0.0
    private var wowInc = 0.0
    private var wowModDepth = 0.0
    private var wowBaseSamples = 1.0
    private var flutterPhase = 0.0
    private var flutterInc = 0.0
    private var flutterDepth = 0.0
    private var crackleHpL = Biquad.neutral()
    private var crackleHpR = Biquad.neutral()
    private var crackleEnvL = 0.0
    private var crackleEnvR = 0.0
    private var crackleProb = 0.0
    private var crackleAmp = 0.0
    private var hissLpL = Biquad.neutral()
    private var hissLpR = Biquad.neutral()
    private var hissAmp = 0.0

    private var compOn = false
    private var compThresh = 1.0
    private var compRatio = 1.0
    private var compMakeup = 1.0
    private var compEnv = 0.0
    private var compAtt = 1.0
    private var compRel = 1.0

    private var makeup = 1.0

    private var limGain = 1.0
    private val limAtt = timeCoef(0.001, sr)
    private val limRel = timeCoef(0.12, sr)

    private var rng = 0x9E3779B97F4A7C15UL.toLong()

    init {
        setMode(initialMode)
    }

    /** Switches the active preset, clearing all running state so no tail from the old effect leaks. */
    fun setMode(id: String) {
        val next = SoundEffects.find(id)?.id ?: SoundEffects.OFF.id
        if (next == mode) return
        resetState()
        mode = next
        if (next != SoundEffects.OFF.id) configure(next)
    }

    /** Keeps the active preset but clears all running state (used after a seek / flush). */
    fun resetForSeek() {
        resetState()
        if (mode != SoundEffects.OFF.id) configure(mode)
    }

    private fun resetState() {
        for (i in 0 until 6) {
            eqL[i] = Biquad.neutral()
            eqR[i] = Biquad.neutral()
        }
        eqN = 0
        midGain = 1.0
        sideGain = 1.0
        bassOn = false
        bassLpL = Biquad.neutral()
        bassLpR = Biquad.neutral()
        bassDrive = 0.0
        bassMix = 0.0
        spL.reset()
        spR.reset()
        tapN = 0
        reverbOn = false
        reverb.reset()
        rotOn = false
        rotL.reset()
        rotR.reset()
        rotPhase = 0.0
        rotInc = 0.0
        rotPan = 0.0
        rotBase = 1.0
        rotDepth = 0.0
        vinylOn = false
        vinylDrive = 1.0
        wowL.reset()
        wowR.reset()
        wowPhase = 0.0
        wowInc = 0.0
        wowModDepth = 0.0
        wowBaseSamples = 1.0
        flutterPhase = 0.0
        flutterInc = 0.0
        flutterDepth = 0.0
        crackleHpL = Biquad.neutral()
        crackleHpR = Biquad.neutral()
        crackleEnvL = 0.0
        crackleEnvR = 0.0
        crackleProb = 0.0
        crackleAmp = 0.0
        hissLpL = Biquad.neutral()
        hissLpR = Biquad.neutral()
        hissAmp = 0.0
        compOn = false
        compThresh = 1.0
        compRatio = 1.0
        compMakeup = 1.0
        compEnv = 0.0
        makeup = 1.0
        limGain = 1.0
    }

    // ---- preset helpers

    private fun addBand(b: Biquad) {
        if (eqN < eqL.size) {
            eqL[eqN] = b
            eqR[eqN] = b
            eqN++
        }
    }

    private fun hp(f: Double, q: Double) = addBand(Biquad.highPass(sr, f, q))
    private fun lp(f: Double, q: Double) = addBand(Biquad.lowPass(sr, f, q))
    private fun peak(f: Double, gainDb: Double, q: Double) = addBand(Biquad.peaking(sr, f, gainDb, q))
    private fun lowShelf(f: Double, gainDb: Double) = addBand(Biquad.lowShelf(sr, f, gainDb))
    private fun highShelf(f: Double, gainDb: Double) = addBand(Biquad.highShelf(sr, f, gainDb))

    private fun width(w: Double) {
        midGain = 1.0
        sideGain = w
    }

    private fun stereoBalance(mid: Double, side: Double) {
        midGain = mid
        sideGain = side
    }

    private fun enableBassExciter(lpHz: Double, drive: Double, mix: Double) {
        bassLpL = Biquad.lowPass(sr, lpHz, 0.7)
        bassLpR = Biquad.lowPass(sr, lpHz, 0.7)
        bassDrive = drive
        bassMix = mix
        bassOn = true
    }

    private fun enableReverb(room: Double, damp: Double, wet: Double, preMs: Double, wetLpHz: Double) {
        reverb.configure(sr, room, damp, wet, preMs, wetLpHz)
        reverbOn = true
    }

    private fun setTaps(vararg taps: Triple<Double, Double, Double>) {
        tapN = 0
        for ((lMs, rMs, gain) in taps) {
            if (tapN >= 4) break
            tapDl[tapN] = max(1.0, lMs * 0.001 * sr)
            tapDr[tapN] = max(1.0, rMs * 0.001 * sr)
            tapGain[tapN] = gain
            tapN++
        }
    }

    private fun enableRotate(rateHz: Double, pan: Double, baseMs: Double, modMs: Double) {
        rotOn = true
        rotPhase = 0.0
        rotInc = TWO_PI * rateHz / sr
        rotPan = pan
        rotBase = max(1.0, baseMs * 0.001 * sr)
        rotDepth = max(0.0, modMs * 0.001 * sr)
    }

    private fun enableVinyl(
        drive: Double,
        wowBaseMs: Double,
        wowDepthMs: Double,
        wowRateHz: Double,
        flutterDepthMs: Double,
        flutterRateHz: Double,
        crackleRate: Double,
        crackleAmpValue: Double,
    ) {
        vinylOn = true
        vinylDrive = drive
        wowPhase = 0.0
        wowInc = TWO_PI * wowRateHz / sr
        flutterPhase = 0.0
        flutterInc = TWO_PI * flutterRateHz / sr
        wowBaseSamples = max(2.0, wowBaseMs * 0.001 * sr)
        wowModDepth = wowDepthMs * 0.001 * sr
        flutterDepth = flutterDepthMs * 0.001 * sr
        crackleProb = crackleRate / sr
        crackleAmp = crackleAmpValue
        crackleHpL = Biquad.highPass(sr, 1400.0, 0.7)
        crackleHpR = Biquad.highPass(sr, 1400.0, 0.7)
        crackleEnvL = 0.0
        crackleEnvR = 0.0
        hissLpL = Biquad.lowPass(sr, 5200.0, 0.5)
        hissLpR = Biquad.lowPass(sr, 5200.0, 0.5)
        hissAmp = 0.004
    }

    private fun enableComp(thresh: Double, ratio: Double, compMakeupValue: Double) {
        compOn = true
        compThresh = thresh
        compRatio = ratio
        compMakeup = compMakeupValue
        compEnv = 0.0
        compAtt = timeCoef(0.008, sr)
        compRel = timeCoef(0.14, sr)
    }

    private fun rand01(): Double {
        var x = rng
        x = x xor (x shl 13)
        x = x xor (x ushr 7)
        x = x xor (x shl 17)
        rng = x
        return (x ushr 11).toDouble() / (1L shl 53).toDouble()
    }

    // ---- presets (same parameters as crates/amber-core/src/effects.rs)

    private fun configure(id: String) {
        when (id) {
            "3d_plus" -> {
                hp(30.0, 0.7)
                lowShelf(110.0, 3.5)
                peak(320.0, -1.5, 1.0)
                peak(2800.0, 2.5, 1.0)
                highShelf(9500.0, 3.0)
                width(1.5)
                enableReverb(0.72, 0.35, 0.16, 12.0, 9000.0)
                setTaps(Triple(0.35, 0.5, 0.16), Triple(1.9, 2.6, 0.08))
                makeup = 0.9
            }
            "viper" -> {
                hp(25.0, 0.7)
                lowShelf(85.0, 7.0)
                peak(55.0, 3.0, 0.9)
                peak(420.0, -2.0, 1.2)
                peak(3200.0, 2.5, 1.0)
                highShelf(10000.0, 1.5)
                enableBassExciter(95.0, 2.2, 0.45)
                width(1.15)
                enableComp(0.72, 3.0, 1.12)
                makeup = 0.92
            }
            "3d" -> {
                hp(30.0, 0.7)
                lowShelf(110.0, 2.5)
                peak(3000.0, 2.0, 1.0)
                highShelf(10000.0, 2.0)
                width(1.42)
                enableReverb(0.70, 0.4, 0.10, 10.0, 9000.0)
                setTaps(Triple(0.3, 0.45, 0.12))
                makeup = 0.93
            }
            "surround" -> {
                hp(30.0, 0.7)
                lowShelf(100.0, 2.0)
                peak(1800.0, 1.5, 0.9)
                highShelf(8500.0, 2.0)
                width(1.3)
                setTaps(Triple(0.45, 0.7, 0.30), Triple(1.5, 2.1, 0.18), Triple(3.2, 2.7, 0.12))
                enableReverb(0.76, 0.35, 0.20, 18.0, 8000.0)
                makeup = 0.85
            }
            "hifi_live" -> {
                hp(28.0, 0.7)
                lowShelf(100.0, 3.0)
                peak(190.0, -1.5, 0.8)
                peak(1200.0, 1.0, 1.0)
                peak(5500.0, 2.5, 0.9)
                highShelf(12000.0, 3.5)
                width(1.25)
                enableReverb(0.78, 0.28, 0.22, 16.0, 12000.0)
                setTaps(Triple(0.25, 0.35, 0.10))
                enableComp(0.78, 2.2, 1.08)
                makeup = 0.9
            }
            "concert" -> {
                hp(32.0, 0.7)
                lowShelf(90.0, 2.5)
                peak(500.0, 1.5, 0.8)
                peak(3500.0, 1.5, 0.9)
                highShelf(9000.0, 0.5)
                width(1.3)
                enableReverb(0.86, 0.45, 0.36, 28.0, 7000.0)
                setTaps(Triple(0.9, 1.2, 0.12), Triple(2.4, 3.0, 0.08))
                makeup = 0.82
            }
            "classical" -> {
                hp(38.0, 0.7)
                lowShelf(140.0, 1.5)
                peak(180.0, -1.0, 0.9)
                peak(750.0, 2.5, 0.9)
                peak(2600.0, 0.8, 1.0)
                highShelf(7500.0, -1.5)
                width(1.12)
                enableReverb(0.82, 0.55, 0.26, 24.0, 4500.0)
                makeup = 0.9
            }
            "vocal" -> {
                hp(70.0, 0.7)
                peak(260.0, -2.0, 1.0)
                peak(2800.0, 4.0, 1.1)
                peak(5200.0, 1.5, 1.2)
                highShelf(10500.0, 1.5)
                stereoBalance(1.08, 0.5)
                enableReverb(0.55, 0.5, 0.05, 6.0, 6000.0)
                enableComp(0.62, 2.5, 1.12)
                makeup = 0.95
            }
            "panorama" -> {
                hp(28.0, 0.7)
                lowShelf(100.0, 2.5)
                peak(1600.0, 1.5, 0.9)
                highShelf(9000.0, 2.0)
                width(1.35)
                setTaps(Triple(0.6, 0.95, 0.32), Triple(2.2, 2.9, 0.20), Triple(4.2, 3.4, 0.12))
                enableReverb(0.8, 0.4, 0.18, 20.0, 8500.0)
                makeup = 0.85
            }
            "rotate" -> {
                hp(28.0, 0.7)
                lowShelf(100.0, 1.5)
                peak(2500.0, 1.2, 1.0)
                highShelf(9500.0, 1.5)
                width(1.15)
                enableRotate(0.17, 0.75, 0.5, 0.8)
                enableReverb(0.62, 0.4, 0.07, 8.0, 9000.0)
                makeup = 0.9
            }
            "surround3d" -> {
                hp(28.0, 0.7)
                lowShelf(110.0, 3.0)
                peak(4000.0, 2.0, 1.0)
                highShelf(9500.0, 2.0)
                width(1.45)
                setTaps(Triple(0.8, 1.1, 0.30), Triple(1.7, 2.3, -0.16), Triple(3.1, 2.6, 0.14))
                enableReverb(0.78, 0.35, 0.17, 14.0, 9000.0)
                makeup = 0.85
            }
            "spatial" -> {
                hp(28.0, 0.7)
                lowShelf(100.0, 1.5)
                peak(3500.0, 1.0, 1.0)
                highShelf(11000.0, 3.0)
                width(1.25)
                setTaps(Triple(8.5, 11.5, 0.22), Triple(17.0, 23.0, 0.14), Triple(29.0, 26.0, 0.08))
                enableReverb(0.8, 0.3, 0.20, 24.0, 10000.0)
                makeup = 0.86
            }
            "bass" -> {
                hp(20.0, 0.7)
                lowShelf(60.0, 8.5)
                peak(42.0, 4.0, 1.3)
                lowShelf(130.0, 2.5)
                peak(280.0, -1.5, 1.1)
                highShelf(8000.0, -0.5)
                enableBassExciter(110.0, 2.8, 0.5)
                width(1.0)
                enableComp(0.68, 4.0, 1.1)
                makeup = 0.9
            }
            "vinyl" -> {
                hp(45.0, 0.7)
                lp(9000.0, 0.7)
                lowShelf(150.0, 2.0)
                peak(900.0, -1.0, 0.8)
                highShelf(7500.0, -2.0)
                width(0.9)
                enableVinyl(1.5, 3.0, 0.35, 0.55, 0.03, 6.8, 7.0, 0.07)
                makeup = 0.95
            }
            "virtual" -> {
                hp(30.0, 0.7)
                lowShelf(110.0, 1.5)
                peak(600.0, 1.0, 0.9)
                peak(3500.0, 1.0, 1.0)
                highShelf(11000.0, 2.5)
                width(1.35)
                setTaps(Triple(0.5, 0.75, 0.2), Triple(5.5, 7.5, 0.14), Triple(13.0, 17.0, 0.1))
                enableReverb(0.85, 0.25, 0.30, 36.0, 10000.0)
                makeup = 0.84
            }
        }
    }

    // ---- per-frame processing

    /** Processes one stereo frame; writes the result into [out] (length >= 2). */
    fun process(lIn: Double, rIn: Double, out: DoubleArray) {
        if (mode == SoundEffects.OFF.id) {
            out[0] = lIn
            out[1] = rIn
            return
        }
        var l = lIn
        var r = rIn

        // 1) vinyl pre-stage: wow & flutter modulated delay followed by tape-like saturation.
        if (vinylOn) {
            wowL.push(l)
            wowR.push(r)
            wowPhase += wowInc
            if (wowPhase >= TWO_PI) wowPhase -= TWO_PI
            flutterPhase += flutterInc
            if (flutterPhase >= TWO_PI) flutterPhase -= TWO_PI
            val wobble = wowModDepth * sin(wowPhase) + flutterDepth * sin(flutterPhase)
            val dl = wowBaseSamples + wobble
            val dr = wowBaseSamples + wobble * 1.07
            l = wowL.read(dl)
            r = wowR.read(dr)
            val drive = vinylDrive
            l = tanh(l * drive) / drive
            r = tanh(r * drive) / drive
        }

        // 2) EQ chain.
        for (i in 0 until eqN) {
            l = eqL[i].process(l)
            r = eqR[i].process(r)
        }

        // 3) low-band exciter (adds harmonics to what the low-shelf already lifted).
        if (bassOn) {
            val lowL = bassLpL.process(l)
            val lowR = bassLpR.process(r)
            val drive = bassDrive
            l += bassMix * (tanh(lowL * drive) - lowL)
            r += bassMix * (tanh(lowR * drive) - lowR)
        }

        // 4) mid/side width.
        if (abs(sideGain - 1.0) > 1e-12 || abs(midGain - 1.0) > 1e-12) {
            val m = (l + r) * 0.5 * midGain
            val s = (l - r) * 0.5 * sideGain
            l = m + s
            r = m - s
        }

        // 5) rotating auto-pan with modulated cross delay.
        if (rotOn) {
            rotPhase += rotInc
            if (rotPhase >= TWO_PI) rotPhase -= TWO_PI
            val pan = sin(rotPhase) * rotPan
            val angle = (pan + 1.0) * (PI * 0.25)
            val gl = cos(angle) * SQRT2
            val gr = sin(angle) * SQRT2
            rotL.push(l)
            rotR.push(r)
            val dR = rotBase + rotDepth * (0.5 + 0.5 * sin(rotPhase * 0.5 + 0.7))
            val dL = rotBase + rotDepth * (0.5 + 0.5 * sin(rotPhase * 0.5 + 2.1))
            val crossFromR = rotR.read(dL)
            val crossFromL = rotL.read(dR)
            l = l * gl + crossFromR * 0.32
            r = r * gr + crossFromL * 0.32
        }

        // 6) spatial cross-feed taps (each tap feeds the opposite channel with its own delay).
        if (tapN > 0) {
            spL.push(l)
            spR.push(r)
            var addL = 0.0
            var addR = 0.0
            for (i in 0 until tapN) {
                addL += tapGain[i] * spR.read(tapDr[i])
                addR += tapGain[i] * spL.read(tapDl[i])
            }
            l += addL
            r += addR
        }

        // 7) reverb.
        if (reverbOn) {
            reverb.process(l, r, reverbOut)
            l += reverbOut[0]
            r += reverbOut[1]
        }

        // 8) compressor.
        if (compOn) {
            val peak = max(abs(l), abs(r))
            val coef = if (peak > compEnv) compAtt else compRel
            compEnv += (peak - compEnv) * coef
            val reduction = if (compEnv > compThresh) {
                (compEnv / compThresh).pow(1.0 / compRatio - 1.0)
            } else {
                1.0
            }
            val gain = reduction * compMakeup
            l *= gain
            r *= gain
        }

        // 9) preset output trim.
        l *= makeup
        r *= makeup

        // 10) vinyl hiss and crackle (added after the EQ so the pops stay crisp).
        if (vinylOn) {
            val nL = rand01() * 2.0 - 1.0
            val nR = rand01() * 2.0 - 1.0
            val hissL = hissLpL.process(nL) * hissAmp
            val hissR = hissLpR.process(nR) * hissAmp
            if (rand01() < crackleProb) {
                val amp = (0.4 + 0.6 * rand01()) * crackleAmp
                val sign = if (rand01() < 0.5) -1.0 else 1.0
                crackleEnvL = sign * amp
                crackleEnvR = sign * amp * (0.55 + 0.45 * rand01())
            }
            if (rand01() < crackleProb) {
                val amp = (0.3 + 0.5 * rand01()) * crackleAmp
                val sign = if (rand01() < 0.5) -1.0 else 1.0
                crackleEnvR = sign * amp
            }
            val crackleL = crackleHpL.process(crackleEnvL)
            val crackleR = crackleHpR.process(crackleEnvR)
            crackleEnvL *= 0.42
            crackleEnvR *= 0.42
            l += hissL + crackleL
            r += hissR + crackleR
        }

        // 11) peak limiter: transparent below 0.98, fast attack / slow release above it.
        val peak = max(abs(l), abs(r))
        val target = if (peak > 0.98) 0.98 / peak else 1.0
        val coef = if (target < limGain) limAtt else limRel
        limGain += (target - limGain) * coef
        l = (l * limGain).coerceIn(-1.0, 1.0)
        r = (r * limGain).coerceIn(-1.0, 1.0)
        out[0] = l
        out[1] = r
    }

    private companion object {
        fun timeCoef(seconds: Double, sr: Double): Double =
            1.0 - exp(-1.0 / (max(seconds, 1e-5) * sr))
    }
}

// ---------------------------------------------------------------------------- media3 audio processor

/**
 * Media3 [AudioProcessor] wrapping [FxProcessor]. Runs directly on the decoded PCM inside
 * ExoPlayer's `DefaultAudioSink`, so presets take effect on every phone / tablet / TV / car
 * head unit regardless of platform audio-effect support, and change mid-song without restarting
 * playback.
 */
class FxAudioProcessor : BaseAudioProcessor() {
    @Volatile
    private var effectId: String = SoundEffects.OFF.id

    private var dsp: FxProcessor? = null
    private val frame = DoubleArray(2)

    /** Switches the active effect immediately (thread-safe; picked up on the next audio frame). */
    fun setEffect(id: String?) {
        effectId = SoundEffects.find(id)?.id ?: SoundEffects.OFF.id
    }

    val currentEffectId: String
        get() = effectId

    override fun onConfigure(inputAudioFormat: AudioProcessor.AudioFormat): AudioProcessor.AudioFormat {
        val encoding = inputAudioFormat.encoding
        if (encoding != C.ENCODING_PCM_16BIT && encoding != C.ENCODING_PCM_FLOAT) {
            throw AudioProcessor.UnhandledAudioFormatException(inputAudioFormat)
        }
        if (inputAudioFormat.channelCount != 1 && inputAudioFormat.channelCount != 2) {
            throw AudioProcessor.UnhandledAudioFormatException(inputAudioFormat)
        }
        dsp = FxProcessor(inputAudioFormat.sampleRate.toDouble(), effectId)
        return inputAudioFormat
    }

    override fun queueInput(inputBuffer: ByteBuffer) {
        val format = inputAudioFormat
        val channels = format.channelCount
        val isFloat = format.encoding == C.ENCODING_PCM_FLOAT
        val sampleBytes = if (isFloat) 4 else 2
        val frameBytes = sampleBytes * channels
        val frames = inputBuffer.remaining() / frameBytes
        if (frames <= 0) {
            inputBuffer.position(inputBuffer.limit())
            return
        }

        val processor = dsp ?: FxProcessor(format.sampleRate.toDouble(), SoundEffects.OFF.id).also { dsp = it }
        val want = effectId
        if (want != processor.mode) processor.setMode(want)

        val source = inputBuffer.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        val output = replaceOutputBuffer(frames * frameBytes).order(ByteOrder.LITTLE_ENDIAN)
        if (processor.mode == SoundEffects.OFF.id) {
            // 原声：逐字节透传，保证与解码输出完全一致（也避免每帧浮点往返的量化误差）。
            output.put(source)
            inputBuffer.position(inputBuffer.limit())
            output.flip()
            return
        }
        val tmp = frame
        if (channels == 2) {
            if (isFloat) {
                for (i in 0 until frames) {
                    val l = source.float.toDouble()
                    val r = source.float.toDouble()
                    processor.process(l, r, tmp)
                    output.putFloat(tmp[0].toFloat().coerceIn(-1f, 1f))
                    output.putFloat(tmp[1].toFloat().coerceIn(-1f, 1f))
                }
            } else {
                for (i in 0 until frames) {
                    val l = source.short / 32768.0
                    val r = source.short / 32768.0
                    processor.process(l, r, tmp)
                    output.putShort(toPcm16(tmp[0]))
                    output.putShort(toPcm16(tmp[1]))
                }
            }
        } else {
            if (isFloat) {
                for (i in 0 until frames) {
                    val m = source.float.toDouble()
                    processor.process(m, m, tmp)
                    output.putFloat(((tmp[0] + tmp[1]) * 0.5).toFloat().coerceIn(-1f, 1f))
                }
            } else {
                for (i in 0 until frames) {
                    val m = source.short / 32768.0
                    processor.process(m, m, tmp)
                    output.putShort(toPcm16((tmp[0] + tmp[1]) * 0.5))
                }
            }
        }
        inputBuffer.position(inputBuffer.limit())
        output.flip()
    }

    override fun onFlush() {
        dsp?.resetForSeek()
    }

    override fun onReset() {
        dsp = null
    }

    private fun toPcm16(v: Double): Short {
        val scaled = v.coerceIn(-1.0, 1.0) * 32767.0
        return Math.round(scaled).toInt().coerceIn(-32768, 32767).toShort()
    }
}
