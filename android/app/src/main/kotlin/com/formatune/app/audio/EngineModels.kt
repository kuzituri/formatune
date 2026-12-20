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
    val formatVolumes: Map<String, Float> = emptyMap(),
) {
    fun volumeForFormat(formatKey: String): Float {
        val key = formatKey.trim().trimStart('.').uppercase()
        if (key.isEmpty()) return 1.0f
        return formatVolumes[key]?.takeIf { it.isFinite() }?.coerceIn(0f, 2f) ?: 1.0f
    }

    fun withFormatVolume(formatKey: String, volume: Float): DecoderSettings {
        val key = formatKey.trim().trimStart('.').uppercase()
        if (key.isEmpty()) return this
        val clamped = if (volume.isFinite()) volume.coerceIn(0f, 2f) else 1.0f
        val next = formatVolumes.toMutableMap()
        if (kotlin.math.abs(clamped - 1.0f) < 0.005f) {
            next.remove(key)
        } else {
            next[key] = clamped
        }
        return copy(formatVolumes = next)
    }
}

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

@Serializable
enum class ExportFormat(
    val extension: String,
    val mimeType: String,
    val displayLabel: String,
) {
    @SerialName("mp3")
    MP3("mp3", "audio/mpeg", "MP3"),

    @SerialName("wav")
    WAV("wav", "audio/wav", "WAV"),

    @SerialName("ogg")
    OGG("ogg", "audio/ogg", "OGG"),

    @SerialName("flac")
    FLAC("flac", "audio/flac", "FLAC"),
}

@Serializable
data class ExportOptions(
    val format: ExportFormat = ExportFormat.MP3,
    val loopCount: Int = 2,
    val fadeOut: Boolean = true,
    val fadeSecs: Int = 8,
    val defaultLengthSecs: Int = 150,
    val sampleRate: Int = 44_100,
    val trackIndex: Int = 0,
    val mp3BitrateKbps: Int = 192,
    val oggQuality: Float = 0.5f,
    val echoEnabled: Boolean = true,
    val stereoDepth: Double = 0.2,
    val decoderSettings: DecoderSettings = DecoderSettings(),
)

@Serializable
data class ExportNativeResponse(
    val ok: Boolean = false,
    val cancelled: Boolean = false,
    val bytesWritten: Long = 0L,
    val durationMs: Long = 0L,
    val sampleRate: Int = 44_100,
    val error: String? = null,
)

data class ExportUiState(
    val isExporting: Boolean = false,
    val trackTitle: String = "",
    val format: ExportFormat = ExportFormat.MP3,
    val progress: Float = 0f,
    val savedDisplayPath: String? = null,
    val copiedToClipboard: Boolean = false,
    val clipboardShareUri: String? = null,
    val clipboardMimeType: String? = null,
    val errorMessage: String? = null,
)