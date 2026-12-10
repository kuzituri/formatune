package com.formatune.app.audio

import kotlin.math.abs

internal data class SeekTimelineState(
    val positionMs: Long,
    val durationMs: Long,
    val loopCycle: Long,
    val isInfinite: Boolean,
)

internal fun computeSeekTimelineState(snapshot: EngineSnapshot): SeekTimelineState {
    val isInfinite = snapshot.config.loopMode == LoopMode.INFINITE
    val introMs = (snapshot.metadata.introLengthMs ?: 0L).coerceAtLeast(0L)
    val loopLenMs = snapshot.metadata.loopLengthMs?.takeIf { it > 0L }

    val durationMs = if (isInfinite && loopLenMs != null) {
        (introMs + loopLenMs).coerceAtLeast(1_000L)
    } else {
        snapshot.effectiveDurationMs.coerceAtLeast(1_000L)
    }

    val rawPos = snapshot.positionMs.coerceAtLeast(0L)
    val posMs: Long
    val loopCycle: Long
    if (isInfinite) {
        if (loopLenMs != null) {
            if (rawPos < introMs) {
                posMs = rawPos
                loopCycle = -1L
            } else {
                val inLoop = rawPos - introMs
                posMs = introMs + (inLoop % loopLenMs)
                loopCycle = inLoop / loopLenMs
            }
        } else {
            posMs = rawPos % durationMs
            loopCycle = rawPos / durationMs
        }
    } else {
        posMs = rawPos.coerceIn(0L, durationMs)
        loopCycle = 0L
    }

    return SeekTimelineState(
        positionMs = posMs,
        durationMs = durationMs,
        loopCycle = loopCycle,
        isInfinite = isInfinite,
    )
}

internal enum class MediaSessionSyncAction {
    NONE,
    POSITION_ONLY,
    FULL_SYNC,
}

/**
 * Tracks the last PlaybackState/MediaMetadata sent to MediaSession so that:
 * 1. When infinite loop wraps back to loop start (in foreground or background),
 *    MediaSession receives a lightweight PlaybackState refresh instead of letting
 *    SystemUI's seek bar clamp at METADATA_KEY_DURATION forever.
 * 2. If clock extrapolation hits the right edge slightly early or drifts from the
 *    audio engine, MediaSession is smoothly resynchronized without spamming updates.
 */
internal class MediaSessionSyncTracker {
    private var hasSynced = false
    private var lastSyncedPosMs = 0L
    private var lastSyncedDurationMs = 0L
    private var lastSyncedCycle = 0L
    private var lastSyncedSpeed = 1.0
    private var lastSyncedIsPlaying = false
    private var lastSyncedLoopMode = LoopMode.FINITE
    private var lastSyncedElapsedMs = 0L

    fun recordFullSync(snapshot: EngineSnapshot, nowElapsedMs: Long) {
        if (!snapshot.loaded) {
            reset()
            return
        }
        val state = computeSeekTimelineState(snapshot)
        hasSynced = true
        lastSyncedPosMs = state.positionMs
        lastSyncedDurationMs = state.durationMs
        lastSyncedCycle = state.loopCycle
        lastSyncedSpeed = snapshot.config.tempo.coerceIn(0.25, 4.0)
        lastSyncedIsPlaying = snapshot.isPlaying
        lastSyncedLoopMode = snapshot.config.loopMode
        lastSyncedElapsedMs = nowElapsedMs
    }

    fun reset() {
        hasSynced = false
        lastSyncedPosMs = 0L
        lastSyncedDurationMs = 0L
        lastSyncedCycle = 0L
        lastSyncedSpeed = 1.0
        lastSyncedIsPlaying = false
        lastSyncedLoopMode = LoopMode.FINITE
        lastSyncedElapsedMs = 0L
    }

    fun evaluateTick(
        snapshot: EngineSnapshot,
        nowElapsedMs: Long,
        serviceReady: Boolean,
    ): MediaSessionSyncAction {
        if (!snapshot.loaded || !snapshot.isPlaying || !serviceReady) {
            return MediaSessionSyncAction.NONE
        }

        val state = computeSeekTimelineState(snapshot)
        val speed = snapshot.config.tempo.coerceIn(0.25, 4.0)

        if (!hasSynced ||
            lastSyncedDurationMs != state.durationMs ||
            lastSyncedLoopMode != snapshot.config.loopMode ||
            !lastSyncedIsPlaying ||
            abs(lastSyncedSpeed - speed) > 0.005
        ) {
            recordFullSync(snapshot, nowElapsedMs)
            return MediaSessionSyncAction.FULL_SYNC
        }

        val elapsedSinceSyncMs = (nowElapsedMs - lastSyncedElapsedMs).coerceAtLeast(0L)
        val estimatedUiPosMs = lastSyncedPosMs + (elapsedSinceSyncMs * lastSyncedSpeed).toLong()

        val loopWrappedCycle = state.loopCycle != lastSyncedCycle &&
            !(lastSyncedCycle < 0L && state.loopCycle == 0L)
        val wrapped = state.isInfinite && (
            loopWrappedCycle ||
                state.positionMs + WRAP_BACKWARD_THRESHOLD_MS < lastSyncedPosMs
            )

        val hitRightEdgeEarly = state.isInfinite &&
            estimatedUiPosMs >= state.durationMs &&
            (state.positionMs < state.durationMs - RIGHT_EDGE_GUARD_MS || elapsedSinceSyncMs >= RIGHT_EDGE_RETRY_MS)

        val drifted = elapsedSinceSyncMs >= DRIFT_CHECK_MIN_ELAPSED_MS &&
            abs(estimatedUiPosMs - state.positionMs) >= DRIFT_THRESHOLD_MS

        if (wrapped || hitRightEdgeEarly || drifted) {
            lastSyncedPosMs = state.positionMs
            lastSyncedCycle = state.loopCycle
            lastSyncedSpeed = speed
            lastSyncedElapsedMs = nowElapsedMs
            return MediaSessionSyncAction.POSITION_ONLY
        }

        return MediaSessionSyncAction.NONE
    }

    private companion object {
        const val WRAP_BACKWARD_THRESHOLD_MS = 500L
        const val RIGHT_EDGE_GUARD_MS = 150L
        const val RIGHT_EDGE_RETRY_MS = 1_500L
        const val DRIFT_CHECK_MIN_ELAPSED_MS = 1_000L
        const val DRIFT_THRESHOLD_MS = 2_500L
    }
}
