package com.formatune.app.ui.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ScopeAutoGainTest {

    @Test
    fun updateMainBoostsQuietVgmTrackTowardTargetFill() {
        val envPeaks = floatArrayOf(ScopeAutoGain.MAIN_REST_ENV)
        val gains = floatArrayOf(ScopeAutoGain.MAIN_DEFAULT_GAIN)
        val samples = FloatArray(256) { idx -> if (idx % 2 == 0) 0.12f else -0.12f }

        repeat(200) {
            ScopeAutoGain.updateMain(samples, samples.size, isPlaying = true, envPeaks = envPeaks, gains = gains)
        }

        val expectedGain = ScopeAutoGain.MAIN_TARGET_FILL / 0.12f
        assertEquals(expectedGain, gains[0], 0.15f)
        assertEquals(ScopeAutoGain.MAIN_TARGET_FILL, 0.12f * gains[0], 0.03f)
    }

    @Test
    fun updateMainAttenuatesLoudPeakToPreventClipping() {
        val envPeaks = floatArrayOf(0.12f)
        val gains = floatArrayOf(7.0f)
        val samples = FloatArray(256) { idx -> if (idx % 2 == 0) 0.90f else -0.90f }

        repeat(20) {
            ScopeAutoGain.updateMain(samples, samples.size, isPlaying = true, envPeaks = envPeaks, gains = gains)
        }

        assertEquals(ScopeAutoGain.MAIN_MIN_GAIN, gains[0], 0.01f)
        assertTrue(0.90f * gains[0] <= 1.0f)
    }

    @Test
    fun updateMainRelaxesTowardRestGainOnSilence() {
        val envPeaks = floatArrayOf(0.10f)
        val gains = floatArrayOf(8.4f)
        val silent = FloatArray(256)

        repeat(300) {
            ScopeAutoGain.updateMain(silent, silent.size, isPlaying = true, envPeaks = envPeaks, gains = gains)
        }

        val restGain = ScopeAutoGain.MAIN_TARGET_FILL / ScopeAutoGain.MAIN_REST_ENV
        assertEquals(ScopeAutoGain.MAIN_REST_ENV, envPeaks[0], 0.01f)
        assertEquals(restGain, gains[0], 0.08f)
        assertTrue(gains[0] < ScopeAutoGain.MAIN_MAX_GAIN)
    }

    @Test
    fun updateMainClampsVeryQuietSignalAtMaxGain() {
        val envPeaks = floatArrayOf(ScopeAutoGain.MAIN_REST_ENV)
        val gains = floatArrayOf(ScopeAutoGain.MAIN_DEFAULT_GAIN)
        val samples = FloatArray(256) { 0.02f }

        repeat(300) {
            ScopeAutoGain.updateMain(samples, samples.size, isPlaying = true, envPeaks = envPeaks, gains = gains)
        }

        assertEquals(ScopeAutoGain.MAIN_MAX_GAIN, gains[0], 0.01f)
    }

    @Test
    fun updateChannelsScalesEachChannelIndependentlyAndRespectsMute() {
        val spc = 64
        val channelCount = 3
        val envPeaks = FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_REST_ENV }
        val gains = FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_DEFAULT_GAIN }
        val samples = FloatArray(channelCount * spc)

        for (i in 0 until spc) {
            samples[i] = 0.10f // ch 0: quiet
            samples[spc + i] = 0.90f // ch 1: loud
            samples[2 * spc + i] = 0.10f // ch 2: muted quiet
        }

        val mutedMask = 1L shl 2
        repeat(200) {
            ScopeAutoGain.updateChannels(
                samples = samples,
                channelCount = channelCount,
                samplesPerChannel = spc,
                mutedMask = mutedMask,
                isPlaying = true,
                envPeaks = envPeaks,
                gains = gains,
            )
        }

        assertEquals(ScopeAutoGain.CH_TARGET_FILL / 0.10f, gains[0], 0.15f)
        assertEquals(ScopeAutoGain.CH_MIN_GAIN, gains[1], 0.01f)
        assertEquals(ScopeAutoGain.CH_TARGET_FILL / ScopeAutoGain.CH_REST_ENV, gains[2], 0.05f)
    }

    @Test
    fun resetRestoresDefaultState() {
        val mainEnv = floatArrayOf(0.9f)
        val mainGain = floatArrayOf(1.0f)
        ScopeAutoGain.resetMain(mainEnv, mainGain)
        assertEquals(ScopeAutoGain.MAIN_REST_ENV, mainEnv[0], 1e-5f)
        assertEquals(ScopeAutoGain.MAIN_DEFAULT_GAIN, mainGain[0], 1e-5f)

        val chEnv = FloatArray(4) { 0.9f }
        val chGain = FloatArray(4) { 8.0f }
        ScopeAutoGain.resetChannels(chEnv, chGain)
        for (i in chEnv.indices) {
            assertEquals(ScopeAutoGain.CH_REST_ENV, chEnv[i], 1e-5f)
            assertEquals(ScopeAutoGain.CH_DEFAULT_GAIN, chGain[i], 1e-5f)
        }
    }
}
