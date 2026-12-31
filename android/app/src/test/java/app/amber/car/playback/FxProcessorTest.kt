package app.amber.car.playback

import androidx.media3.common.C
import androidx.media3.common.audio.AudioProcessor
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.sin
import kotlin.math.sqrt

/**
 * Verifies that the in-app DSP really changes the audio: every preset alters the signal, presets
 * differ from each other, and expected presets boost / cut the right frequency bands. This is the
 * guarantee the old platform `android.media.audiofx` path could not give (effects silently absent
 * or inaudible on many devices).
 */
class FxProcessorTest {

    private val sr = 48000.0

    /** Stereo test tone: bass + mid + high content with a small L/R phase difference. */
    private fun musicFrame(i: Int): DoubleArray {
        val t = i / sr
        val l = 0.24 * sin(2 * PI * 60 * t) + 0.20 * sin(2 * PI * 1000 * t) + 0.14 * sin(2 * PI * 5000 * t)
        val r = 0.24 * sin(2 * PI * 60 * t + 0.3) + 0.20 * sin(2 * PI * 1000 * t + 0.6) + 0.14 * sin(2 * PI * 5000 * t + 1.1)
        return doubleArrayOf(l, r)
    }

    private fun render(presetId: String, seconds: Double = 0.4, generator: (Int) -> DoubleArray = ::musicFrame): DoubleArray {
        val frames = (sr * seconds).toInt()
        val out = DoubleArray(frames * 2)
        val proc = FxProcessor(sr, presetId)
        val frame = DoubleArray(2)
        for (i in 0 until frames) {
            val input = generator(i)
            proc.process(input[0], input[1], frame)
            out[i * 2] = frame[0]
            out[i * 2 + 1] = frame[1]
        }
        return out
    }

    private fun rms(x: DoubleArray, from: Int = 0): Double {
        var sum = 0.0
        var n = 0
        for (i in from until x.size) {
            sum += x[i] * x[i]
            n++
        }
        return if (n == 0) 0.0 else sqrt(sum / n)
    }

    private fun differenceRms(a: DoubleArray, b: DoubleArray): Double {
        require(a.size == b.size)
        var sum = 0.0
        for (i in a.indices) {
            val d = a[i] - b[i]
            sum += d * d
        }
        return sqrt(sum / a.size)
    }

    @Test
    fun offPresetIsBitExactPassThrough() {
        val frames = 2400
        val input = DoubleArray(frames * 2) { i -> musicFrame(i / 2)[i % 2] }
        val out = render("off", frames / sr)
        assertTrue(input.contentEquals(out))
    }

    @Test
    fun everyPresetAudiblyChangesTheSignal() {
        val input = render("off")
        val inputRms = rms(input)
        val quiet = mutableListOf<String>()
        val report = mutableListOf<String>()
        for (fx in SoundEffects.presets) {
            val out = render(fx.id)
            val delta = differenceRms(input, out) / inputRms
            report += "${fx.id}=${"%.3f".format(delta)}"
            // No NaN / out-of-range samples.
            assertTrue("${fx.id}: output has non-finite sample", out.all { it.isFinite() })
            assertTrue("${fx.id}: output clips hard (max=${out.maxOf { abs(it) }})", out.all { abs(it) <= 1.0001 })
            if (delta < 0.12) quiet += "${fx.id}=${"%.3f".format(delta)}"
        }
        println("FX_DIFF_VS_DRY " + report.joinToString(" "))
        assertTrue("presets too close to the dry signal: $quiet", quiet.isEmpty())
    }

    @Test
    fun presetsDifferFromEachOther() {
        val outputs = SoundEffects.presets.associate { it.id to render(it.id) }
        val refRms = rms(render("off"))
        val tooSimilar = mutableListOf<String>()
        val presets = SoundEffects.presets
        for (i in presets.indices) {
            for (j in i + 1 until presets.size) {
                val a = presets[i]
                val b = presets[j]
                val delta = differenceRms(outputs.getValue(a.id), outputs.getValue(b.id)) / refRms
                if (delta < 0.08) tooSimilar += "${a.id}~${b.id}=${"%.3f".format(delta)}"
            }
        }
        assertTrue("presets sound too similar: $tooSimilar", tooSimilar.isEmpty())
    }

    @Test
    fun bassPresetBoostsLowFrequencyAndVocalPresetBoostsPresence() {
        val frames = (sr * 0.6).toInt()

        fun sineRender(presetId: String, hz: Double): DoubleArray {
            val out = DoubleArray(frames)
            val proc = FxProcessor(sr, presetId)
            val frame = DoubleArray(2)
            for (i in 0 until frames) {
                val v = 0.2 * sin(2 * PI * hz * i / sr)
                proc.process(v, v, frame)
                out[i] = frame[0]
            }
            return out
        }

        val start = frames / 3
        val dry60 = rms(sineRender("off", 60.0), start)
        val bass60 = rms(sineRender("bass", 60.0), start)
        val bassGain = bass60 / dry60
        println("FX_BASS_60HZ_GAIN=${"%.2f".format(bassGain)}")
        assertTrue("bass preset should lift 60 Hz clearly (got x${"%.2f".format(bassGain)})", bassGain > 1.5)

        val dry3k = rms(sineRender("off", 3000.0), start)
        val vocal3k = rms(sineRender("vocal", 3000.0), start)
        val vocalGain = vocal3k / dry3k
        println("FX_VOCAL_3KHZ_GAIN=${"%.2f".format(vocalGain)}")
        assertTrue("vocal preset should lift 3 kHz (got x${"%.2f".format(vocalGain)})", vocalGain > 1.2)

        // Vocal preset also cuts the lows (high-pass at 70 Hz + low-mid dip).
        val vocal60 = rms(sineRender("vocal", 60.0), start)
        assertTrue("vocal preset should cut 60 Hz (got ${"%.2f".format(vocal60 / dry60)})", vocal60 < dry60 * 0.6)
    }

    @Test
    fun changingPresetMidStreamKeepsProcessorStable() {
        val proc = FxProcessor(sr, "off")
        val frame = DoubleArray(2)
        var phase = 0.0
        for (id in listOf("off", "3d_plus", "bass", "vinvl-bogus", "concert", "off", "vinyl", "rotate", "off")) {
            proc.setMode(id)
            for (i in 0 until 4800) {
                phase += 2 * PI * 220 / sr
                val v = 0.3 * sin(phase)
                proc.process(v, v, frame)
                assertTrue(frame.all { it.isFinite() && abs(it) <= 1.0001 })
            }
        }
        assertEquals(SoundEffects.OFF.id, proc.mode)
    }

    @Test
    fun audioProcessorSamplesFollowCurrentPreset() {
        val processor = FxAudioProcessor()
        val format = AudioProcessor.AudioFormat(48000, 2, C.ENCODING_PCM_16BIT)
        processor.configure(format)
        processor.flush()

        // Build ~20 ms of stereo PCM16.
        val frames = 960
        val pcm = ByteBuffer.allocateDirect(frames * 4).order(ByteOrder.LITTLE_ENDIAN)
        for (i in 0 until frames) {
            val v = 0.3 * sin(2 * PI * 60 * i / sr)
            pcm.putShort((v * 32767).toInt().toShort())
            pcm.putShort((v * 32767).toInt().toShort())
        }
        pcm.flip()
        val dryBytes = ByteArray(pcm.remaining())
        pcm.duplicate().get(dryBytes)

        // Off: bytes pass through untouched.
        processor.setEffect("off")
        processor.queueInput(pcm)
        val dryOut = processor.output!!
        val dryOutBytes = ByteArray(dryOut.remaining())
        dryOut.duplicate().get(dryOutBytes)
        val diffAt = dryBytes.indices.firstOrNull { it >= dryOutBytes.size || dryBytes[it] != dryOutBytes[it] }
        assertTrue(
            "off should be a bit-exact pass-through (in=${dryBytes.size} out=${dryOutBytes.size} firstDiff=$diffAt " +
                "inByte=${diffAt?.let { dryBytes[it] }} outByte=${diffAt?.takeIf { it < dryOutBytes.size }?.let { dryOutBytes[it] }})",
            dryBytes.contentEquals(dryOutBytes),
        )

        // Bass: same input must produce different (boosted) samples.
        val pcm2 = ByteBuffer.allocateDirect(frames * 4).order(ByteOrder.LITTLE_ENDIAN)
        pcm2.put(dryBytes)
        pcm2.flip()
        processor.setEffect("bass")
        processor.queueInput(pcm2)
        val wetOut = processor.output!!
        val wetBytes = ByteArray(wetOut.remaining())
        wetOut.duplicate().get(wetBytes)
        assertEquals(dryBytes.size, wetBytes.size)
        assertNotEquals(dryBytes.toList(), wetBytes.toList())

        // Both left/right should be louder with the bass preset.
        val wet = wetOut.duplicate().order(ByteOrder.LITTLE_ENDIAN)
        var sumSq = 0.0
        var count = 0
        while (wet.remaining() >= 2) {
            val s = wet.short / 32768.0
            sumSq += s * s
            count++
        }
        val wetRms = sqrt(sumSq / count)
        assertTrue("bass preset should raise output RMS on 60 Hz (wet=$wetRms)", wetRms > 0.3 * 1.3)
    }

    private val AudioProcessor.output: ByteBuffer?
        get() {
            val out = getOutput()
            return if (out.hasRemaining()) out else null
        }
}
