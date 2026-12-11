package com.formatune.app.audio

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

@Serializable
data class TrackMetadata(
    val trackIndex: Int = 0,
    val trackCount: Int = 1,
    val format: String = "DEMO",
    val system: String = "",
    val game: String = "",
    val song: String = "No Track Loaded",
    val author: String = "",
    val copyright: String = "",
    val comment: String = "",
    val lengthMs: Long? = null,
    val introLengthMs: Long? = null,
    val loopLengthMs: Long? = null,
    val playLengthMs: Long = 150_000,
    val fadeLengthMs: Long? = null,
)

@Serializable
data class VoiceInfo(
    val index: Int = 0,
    val name: String = "",
    val muted: Boolean = false,
    val solo: Boolean = false,
    val active: Boolean = true,
)

@Serializable
enum class LoopMode {
    @SerialName("finite")
    FINITE,

    @SerialName("infinite")
    INFINITE,
}

@Serializable
data class DecoderSettings(
    val gmeAccuracy: Boolean = true,
    val gmeEchoEnabled: Boolean = true,
    val psfPreferHle: Boolean = false,
    val psfReverbEnabled: Boolean = true,
    val xmpInterp: Int = 2,
    val xmpDspLowpass: Boolean = true,
    val xmpStereoMix: Int = 70,
    val vgmstreamIgnoreLoop: Boolean = false,
    val vgmstreamForceLoop: Boolean = false,
    val gsfInterpolation: Boolean = true,
    val gsfDeclicking: Boolean = true,
    val gsfFiltering: Float = 0.5f,
    val twosfInterp: Int = 2,
    val usfHleAudio: Boolean = true,
    val gmeVolume: Float = 1.0f,
    val vgmstreamVolume: Float = 1.0f,
    val xmpVolume: Float = 1.0f,
    val openmptVolume: Float = 1.0f,
    val ftmVolume: Float = 1.0f,
    val gsfVolume: Float = 1.0f,
    val twosfVolume: Float = 1.0f,
    val usfVolume: Float = 1.0f,
    val psfVolume: Float = 1.0f,
    val midiVolume: Float = 1.0f,
    val ffmpegVolume: Float = 1.0f,
)

@Serializable
data class EqConfig(
    val enabled: Boolean = false,
    val gainsDb: List<Float> = List(10) { 0f },
) {
    fun normalized(): EqConfig {
        val fixed = (0 until 10).map { idx ->
            val g = gainsDb.getOrElse(idx) { 0f }
            if (g.isFinite()) g.coerceIn(-12f, 12f) else 0f
        }
        return EqConfig(enabled = enabled, gainsDb = fixed)
    }

    companion object {
        val BAND_FREQUENCIES_HZ: List<Int> = listOf(
            32, 64, 125, 250, 500, 1000, 2000, 4000, 8000, 16000,
        )

        fun formatBandLabel(hz: Int): String =
            if (hz >= 1000) {
                val k = hz / 1000.0
                if (k == k.toLong().toDouble()) "${k.toLong()}kHz"
                else String.format(java.util.Locale.US, "%.1fkHz", k)
            } else {
                "${hz}Hz"
            }
    }
}

@Serializable
data class PlaybackConfig(
    val tempo: Double = 1.0,
    val pitchSemitones: Double = 0.0,
    val linkTempoPitch: Boolean = false,
    val loopMode: LoopMode = LoopMode.FINITE,
    val loopCount: Int = 2,
    val defaultLengthSecs: Int = 150,
    val fadeSecs: Int = 8,
    val stereoDepth: Double = 0.2,
    val echoEnabled: Boolean = true,
    val eq: EqConfig = EqConfig(),
    val decoderSettings: DecoderSettings = DecoderSettings(),
)

@Serializable
data class SubtrackSummary(
    val index: Int = 0,
    val title: String = "",
    val durationMs: Long = 150_000,
)

@Serializable
data class EngineSnapshot(
    val loaded: Boolean = false,
    val isPlaying: Boolean = false,
    val fileName: String = "",
    val positionMs: Long = 0,
    val effectiveDurationMs: Long = 150_000,
    val fadeStartMs: Long? = null,
    val isFading: Boolean = false,
    val metadata: TrackMetadata = TrackMetadata(),
    val voices: List<VoiceInfo> = emptyList(),
    val hasPerChannelWaveforms: Boolean = false,
    val isSequenceFormat: Boolean = false,
    val hasDirectSequence: Boolean = false,
    val config: PlaybackConfig = PlaybackConfig(),
    val subtracks: List<SubtrackSummary> = emptyList(),
    val psfBiosLoaded: Boolean = false,
    val soundfontLoaded: Boolean = false,
    val soundfontName: String = "",
    val error: String? = null,
)

data class ChannelWaveformsState(
    val channelCount: Int = 0,
    val samplesPerChannel: Int = 64,
    val data: FloatArray = FloatArray(0),
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is ChannelWaveformsState) return false
        return channelCount == other.channelCount &&
            samplesPerChannel == other.samplesPerChannel &&
            data.contentEquals(other.data)
    }

    override fun hashCode(): Int {
        var result = channelCount
        result = 31 * result + samplesPerChannel
        result = 31 * result + data.contentHashCode()
        return result
    }
}

@Serializable
data class ControlsVisibility(
    val showEq: Boolean = true,
    val showTempoPitch: Boolean = true,
    val showLoopFade: Boolean = true,
)