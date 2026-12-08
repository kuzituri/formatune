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
    val psfPreferHle: Boolean = false,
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
)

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
    val config: PlaybackConfig = PlaybackConfig(),
    val subtracks: List<SubtrackSummary> = emptyList(),
    val psfBiosLoaded: Boolean = false,
    val soundfontLoaded: Boolean = false,
    val soundfontName: String = "",
    val error: String? = null,
)
