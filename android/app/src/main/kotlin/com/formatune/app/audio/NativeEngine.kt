package com.formatune.app.audio

import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json

class NativeEngine(sampleRate: Int = 44_100) {
    private var handle: Long = nativeCreate(sampleRate)

    private val json = Json {
        ignoreUnknownKeys = true
        coerceInputValues = true
        encodeDefaults = true
    }

    fun loadDemo(): Result<EngineSnapshot> = parseSnapshot(nativeLoadDemo(handle))

    fun loadBytes(data: ByteArray, fileName: String): Result<EngineSnapshot> =
        parseSnapshot(nativeLoadBytes(handle, data, fileName))

    fun loadBytesWithLibs(
        data: ByteArray,
        fileName: String,
        libs: Map<String, ByteArray>,
    ): Result<EngineSnapshot> {
        if (libs.isEmpty()) return loadBytes(data, fileName)
        val entries = libs.entries.toList()
        val names = entries.map { it.key }.toTypedArray()
        val blobs = entries.map { it.value }.toTypedArray()
        return parseSnapshot(nativeLoadBytesWithLibs(handle, data, fileName, names, blobs))
    }

    fun setPsfBios(data: ByteArray): Boolean = nativeSetPsfBios(data)

    fun setSoundFont(data: ByteArray, name: String): Boolean = nativeSetSoundFont(data, name)

    fun setEchoEnabled(enabled: Boolean) = nativeSetEchoEnabled(handle, enabled)

    fun selectTrack(trackIndex: Int): Result<EngineSnapshot> =
        parseSnapshot(nativeSelectTrack(handle, trackIndex))

    fun setPlaying(playing: Boolean) = nativeSetPlaying(handle, playing)

    fun seekMs(ms: Long): Boolean = nativeSeekMs(handle, ms)

    fun toggleVoiceMute(voiceIndex: Int) = nativeToggleVoiceMute(handle, voiceIndex)

    fun toggleVoiceSolo(voiceIndex: Int) = nativeToggleVoiceSolo(handle, voiceIndex)

    fun resetMixer() = nativeResetMixer(handle)

    fun setTempo(tempo: Double) = nativeSetTempo(handle, tempo)

    fun setPitchSemitones(semitones: Double) = nativeSetPitchSemitones(handle, semitones)

    fun setLinkTempoPitch(linked: Boolean) = nativeSetLinkTempoPitch(handle, linked)

    fun resetTempoPitch() = nativeResetTempoPitch(handle)

    fun setLoopMode(infinite: Boolean) = nativeSetLoopMode(handle, infinite)

    fun setLoopCount(count: Int) = nativeSetLoopCount(handle, count)

    fun setDefaultLengthSecs(secs: Int) = nativeSetDefaultLengthSecs(handle, secs)

    fun setFadeSecs(secs: Int) = nativeSetFadeSecs(handle, secs)

    fun setStereoDepth(depth: Double) = nativeSetStereoDepth(handle, depth)

    fun setEqConfig(config: EqConfig): Boolean {
        val encoded = json.encodeToString(config.normalized())
        return nativeSetEqConfig(handle, encoded)
    }

    fun setDecoderSettings(settings: DecoderSettings): Boolean {
        val encoded = json.encodeToString(settings)
        return nativeSetDecoderSettings(handle, encoded)
    }

    fun inspectSubtracks(data: ByteArray, fileName: String): List<SubtrackSummary> {
        val raw = nativeInspectSubtracks(data, fileName)
        return runCatching { json.decodeFromString<List<SubtrackSummary>>(raw) }
            .getOrElse { emptyList() }
    }

    fun inspectSubtracksWithLibs(
        data: ByteArray,
        fileName: String,
        libs: Map<String, ByteArray>,
    ): List<SubtrackSummary> {
        if (libs.isEmpty()) return inspectSubtracks(data, fileName)
        val entries = libs.entries.toList()
        val names = entries.map { it.key }.toTypedArray()
        val blobs = entries.map { it.value }.toTypedArray()
        val raw = nativeInspectSubtracksWithLibs(data, fileName, names, blobs)
        return runCatching { json.decodeFromString<List<SubtrackSummary>>(raw) }
            .getOrElse { emptyList() }
    }

    /**
     * Renders stereo interleaved PCM samples into [outBuf].
     * Returns 0 = Paused, 1 = Playing, 2 = TrackEnded.
     */
    fun renderPcm(outBuf: ShortArray, vizEnabled: Boolean = true): Int =
        nativeRenderPcm(handle, outBuf, vizEnabled)

    fun getPositionMs(): Long = nativeGetPositionMs(handle)

    fun getSnapshot(): EngineSnapshot {
        val raw = nativeGetSnapshotJson(handle)
        return runCatching { json.decodeFromString<EngineSnapshot>(raw) }
            .getOrElse { EngineSnapshot() }
    }

    fun getWaveform(outBuf: FloatArray): Int = nativeGetWaveform(handle, outBuf)

    fun getSpectrum(outBuf: FloatArray): Int = nativeGetSpectrum(handle, outBuf)

    fun getChannelWaveforms(outBuf: FloatArray): Int = nativeGetChannelWaveforms(handle, outBuf)

    fun getChannelNotes(outBuf: FloatArray): Int = nativeGetChannelNotes(handle, outBuf)

    fun getFallingNotes(outBuf: FloatArray): Int = nativeGetFallingNotes(handle, outBuf)

    fun exportTrack(
        data: ByteArray?,
        fileName: String,
        libs: Map<String, ByteArray>,
        isDemo: Boolean,
        options: ExportOptions,
        outputPath: String,
    ): ExportNativeResponse {
        val entries = libs.entries.toList()
        val names = entries.map { it.key }.toTypedArray()
        val blobs = entries.map { it.value }.toTypedArray()
        val optionsJson = json.encodeToString(options)
        val raw = nativeExportTrack(
            data,
            fileName,
            names,
            blobs,
            isDemo,
            optionsJson,
            outputPath,
        )
        return runCatching { json.decodeFromString<ExportNativeResponse>(raw) }
            .getOrElse { ExportNativeResponse(ok = false, error = it.message ?: "Export failed") }
    }

    fun getExportProgress(): Float = nativeGetExportProgress()

    fun cancelExport() = nativeCancelExport()

    fun destroy() {
        if (handle != 0L) {
            nativeDestroy(handle)
            handle = 0L
        }
    }

    private fun parseSnapshot(raw: String): Result<EngineSnapshot> {
        return runCatching {
            val snap = json.decodeFromString<EngineSnapshot>(raw)
            if (snap.error != null) {
                throw IllegalStateException(snap.error)
            }
            snap
        }
    }

    companion object {
        const val STATUS_PAUSED = 0
        const val STATUS_PLAYING = 1
        const val STATUS_TRACK_ENDED = 2

        init {
            System.loadLibrary("formatune")
        }

        @JvmStatic private external fun nativeCreate(sampleRate: Int): Long
        @JvmStatic private external fun nativeDestroy(handle: Long)
        @JvmStatic private external fun nativeLoadDemo(handle: Long): String
        @JvmStatic private external fun nativeLoadBytes(handle: Long, data: ByteArray, fileName: String): String
        @JvmStatic private external fun nativeLoadBytesWithLibs(
            handle: Long,
            data: ByteArray,
            fileName: String,
            libNames: Array<String>,
            libBlobs: Array<ByteArray>,
        ): String
        @JvmStatic private external fun nativeSetPsfBios(data: ByteArray): Boolean
        @JvmStatic private external fun nativeSetDecoderSettings(handle: Long, json: String): Boolean
        @JvmStatic private external fun nativeInspectSubtracks(data: ByteArray, fileName: String): String
        @JvmStatic private external fun nativeInspectSubtracksWithLibs(
            data: ByteArray,
            fileName: String,
            libNames: Array<String>,
            libBlobs: Array<ByteArray>,
        ): String
        @JvmStatic private external fun nativeSetSoundFont(data: ByteArray, name: String): Boolean
        @JvmStatic private external fun nativeSetEchoEnabled(handle: Long, enabled: Boolean)
        @JvmStatic private external fun nativeSelectTrack(handle: Long, trackIndex: Int): String
        @JvmStatic private external fun nativeSetPlaying(handle: Long, playing: Boolean)
        @JvmStatic private external fun nativeSeekMs(handle: Long, ms: Long): Boolean
        @JvmStatic private external fun nativeToggleVoiceMute(handle: Long, voiceIndex: Int)
        @JvmStatic private external fun nativeToggleVoiceSolo(handle: Long, voiceIndex: Int)
        @JvmStatic private external fun nativeResetMixer(handle: Long)
        @JvmStatic private external fun nativeSetTempo(handle: Long, tempo: Double)
        @JvmStatic private external fun nativeSetPitchSemitones(handle: Long, semitones: Double)
        @JvmStatic private external fun nativeSetLinkTempoPitch(handle: Long, linked: Boolean)
        @JvmStatic private external fun nativeResetTempoPitch(handle: Long)
        @JvmStatic private external fun nativeSetLoopMode(handle: Long, infinite: Boolean)
        @JvmStatic private external fun nativeSetLoopCount(handle: Long, count: Int)
        @JvmStatic private external fun nativeSetDefaultLengthSecs(handle: Long, secs: Int)
        @JvmStatic private external fun nativeSetFadeSecs(handle: Long, secs: Int)
        @JvmStatic private external fun nativeSetStereoDepth(handle: Long, depth: Double)
        @JvmStatic private external fun nativeSetEqConfig(handle: Long, json: String): Boolean
        @JvmStatic private external fun nativeRenderPcm(
            handle: Long,
            outBuf: ShortArray,
            vizEnabled: Boolean,
        ): Int
        @JvmStatic private external fun nativeGetPositionMs(handle: Long): Long
        @JvmStatic private external fun nativeGetSnapshotJson(handle: Long): String
        @JvmStatic private external fun nativeGetWaveform(handle: Long, outBuf: FloatArray): Int
        @JvmStatic private external fun nativeGetSpectrum(handle: Long, outBuf: FloatArray): Int
        @JvmStatic private external fun nativeGetChannelWaveforms(handle: Long, outBuf: FloatArray): Int
        @JvmStatic private external fun nativeGetChannelNotes(handle: Long, outBuf: FloatArray): Int
        @JvmStatic private external fun nativeGetFallingNotes(handle: Long, outBuf: FloatArray): Int
        @JvmStatic private external fun nativeExportTrack(
            data: ByteArray?,
            fileName: String,
            libNames: Array<String>,
            libBlobs: Array<ByteArray>,
            isDemo: Boolean,
            optionsJson: String,
            outputPath: String,
        ): String
        @JvmStatic private external fun nativeGetExportProgress(): Float
        @JvmStatic private external fun nativeCancelExport()
    }
}
