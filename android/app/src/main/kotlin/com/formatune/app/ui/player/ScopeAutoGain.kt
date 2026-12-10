package com.formatune.app.ui.player

import kotlin.math.abs

/**
 * Envelope-following adaptive vertical auto-gain for the main and per-channel oscilloscopes.
 *
 * Updates pre-allocated [FloatArray] state inside VSYNC `withFrameNanos` callbacks with zero
 * heap allocations so Compose UI recomposition stays completely decoupled from 60+ FPS drawing.
 */
object ScopeAutoGain {
    const val MAX_CHANNELS = 48

    const val MAIN_MIN_GAIN = 1.0f
    const val MAIN_MAX_GAIN = 10.0f
    const val MAIN_TARGET_FILL = 0.84f
    const val MAIN_REST_ENV = 0.35f
    const val MAIN_DEFAULT_GAIN = 1.85f

    const val CH_MIN_GAIN = 1.0f
    const val CH_MAX_GAIN = 9.0f
    const val CH_TARGET_FILL = 0.82f
    const val CH_REST_ENV = 0.40f
    const val CH_DEFAULT_GAIN = 1.45f

    private const val NOISE_GATE = 0.004f
    private const val ATTACK_ALPHA = 0.35f
    private const val DECAY_ALPHA = 0.03f
    private const val SILENCE_ALPHA = 0.025f

    fun resetMain(envPeaks: FloatArray, gains: FloatArray) {
        if (envPeaks.isNotEmpty()) envPeaks[0] = MAIN_REST_ENV
        if (gains.isNotEmpty()) gains[0] = MAIN_DEFAULT_GAIN
    }

    fun resetChannels(envPeaks: FloatArray, gains: FloatArray) {
        val count = minOf(envPeaks.size, gains.size)
        for (i in 0 until count) {
            envPeaks[i] = CH_REST_ENV
            gains[i] = CH_DEFAULT_GAIN
        }
    }

    fun updateMain(
        samples: FloatArray,
        sampleCount: Int,
        isPlaying: Boolean,
        envPeaks: FloatArray,
        gains: FloatArray,
    ) {
        if (envPeaks.isEmpty() || gains.isEmpty()) return
        val count = minOf(sampleCount, samples.size)
        val peak = if (isPlaying && count > 0) peakAbs(samples, 0, count) else 0f
        val nextEnv = updateEnvelope(envPeaks[0], peak, MAIN_REST_ENV, isPlaying)
        envPeaks[0] = nextEnv
        gains[0] = (MAIN_TARGET_FILL / nextEnv.coerceAtLeast(1e-4f)).coerceIn(MAIN_MIN_GAIN, MAIN_MAX_GAIN)
    }

    fun updateChannels(
        samples: FloatArray,
        channelCount: Int,
        samplesPerChannel: Int,
        mutedMask: Long,
        isPlaying: Boolean,
        envPeaks: FloatArray,
        gains: FloatArray,
    ) {
        val safeChannels = minOf(channelCount, envPeaks.size, gains.size)
        if (safeChannels <= 0 || samplesPerChannel <= 0) return

        for (ch in 0 until safeChannels) {
            val offset = ch * samplesPerChannel
            val avail = minOf(samplesPerChannel, samples.size - offset).coerceAtLeast(0)
            val isMuted = (mutedMask and (1L shl ch)) != 0L
            val active = isPlaying && !isMuted && avail > 0
            val peak = if (active) peakAbs(samples, offset, avail) else 0f
            val nextEnv = updateEnvelope(envPeaks[ch], peak, CH_REST_ENV, active)
            envPeaks[ch] = nextEnv
            gains[ch] = (CH_TARGET_FILL / nextEnv.coerceAtLeast(1e-4f)).coerceIn(CH_MIN_GAIN, CH_MAX_GAIN)
        }
    }

    private fun peakAbs(samples: FloatArray, offset: Int, count: Int): Float {
        var peak = 0f
        val end = offset + count
        for (i in offset until end) {
            val a = abs(samples[i])
            if (a > peak) peak = a
        }
        return peak
    }

    private fun updateEnvelope(
        prevEnv: Float,
        peak: Float,
        restEnv: Float,
        isActive: Boolean,
    ): Float {
        if (!isActive || peak <= NOISE_GATE) {
            return prevEnv + (restEnv - prevEnv) * SILENCE_ALPHA
        }
        val alpha = if (peak > prevEnv) ATTACK_ALPHA else DECAY_ALPHA
        return prevEnv + (peak - prevEnv) * alpha
    }
}
