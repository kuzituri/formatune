package com.formatune.app.audio

import org.junit.Assert.assertEquals
import org.junit.Test

class MediaSessionSyncTrackerTest {

    private fun snapshot(
        posMs: Long,
        loopMode: LoopMode = LoopMode.INFINITE,
        effectiveDurationMs: Long = 150_000L,
        introLengthMs: Long? = null,
        loopLengthMs: Long? = null,
        tempo: Double = 1.0,
        isPlaying: Boolean = true,
    ): EngineSnapshot = EngineSnapshot(
        loaded = true,
        isPlaying = isPlaying,
        fileName = "test.spc",
        positionMs = posMs,
        effectiveDurationMs = effectiveDurationMs,
        metadata = TrackMetadata(
            introLengthMs = introLengthMs,
            loopLengthMs = loopLengthMs,
        ),
        config = PlaybackConfig(
            tempo = tempo,
            loopMode = loopMode,
        ),
    )

    @Test
    fun timelineWrapsIntroAndLoopSectionCorrectly() {
        val intro = 10_000L
        val loop = 60_000L

        val inIntro = computeSeekTimelineState(
            snapshot(posMs = 5_000L, introLengthMs = intro, loopLengthMs = loop),
        )
        assertEquals(5_000L, inIntro.positionMs)
        assertEquals(70_000L, inIntro.durationMs)
        assertEquals(-1L, inIntro.loopCycle)

        val firstLoop = computeSeekTimelineState(
            snapshot(posMs = 69_500L, introLengthMs = intro, loopLengthMs = loop),
        )
        assertEquals(69_500L, firstLoop.positionMs)
        assertEquals(0L, firstLoop.loopCycle)

        val secondLoop = computeSeekTimelineState(
            snapshot(posMs = 70_500L, introLengthMs = intro, loopLengthMs = loop),
        )
        assertEquals(10_500L, secondLoop.positionMs)
        assertEquals(1L, secondLoop.loopCycle)
    }

    @Test
    fun infiniteLoopTriggersPositionSyncWhenCrossingLoopBoundary() {
        val tracker = MediaSessionSyncTracker()
        val intro = 10_000L
        val loop = 60_000L

        tracker.recordFullSync(
            snapshot(posMs = 0L, introLengthMs = intro, loopLengthMs = loop),
            nowElapsedMs = 1_000L,
        )

        // Normal progression inside intro, crossing intro -> loop 0, and inside loop 0 should not emit extra syncs
        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 9_000L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 10_000L,
                serviceReady = true,
            ),
        )
        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 10_500L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 11_500L,
                serviceReady = true,
            ),
        )
        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 69_000L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 70_000L,
                serviceReady = true,
            ),
        )

        // Crossing 70_000ms wraps back to 10_200ms -> must refresh MediaSession position
        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 70_200L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 71_200L,
                serviceReady = true,
            ),
        )

        // Subsequent progression in loop 1 stays quiet until loop 2
        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 80_200L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 81_200L,
                serviceReady = true,
            ),
        )
        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 130_500L, introLengthMs = intro, loopLengthMs = loop),
                nowElapsedMs = 131_500L,
                serviceReady = true,
            ),
        )
    }

    @Test
    fun infiniteLoopWithoutLoopMetadataWrapsAtEffectiveDuration() {
        val tracker = MediaSessionSyncTracker()
        tracker.recordFullSync(
            snapshot(posMs = 0L, effectiveDurationMs = 150_000L),
            nowElapsedMs = 0L,
        )

        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 149_000L, effectiveDurationMs = 150_000L),
                nowElapsedMs = 149_000L,
                serviceReady = true,
            ),
        )

        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 150_300L, effectiveDurationMs = 150_000L),
                nowElapsedMs = 150_300L,
                serviceReady = true,
            ),
        )
    }

    @Test
    fun backgroundOneSecondTicksCatchShortLoopWrap() {
        val tracker = MediaSessionSyncTracker()
        // 800ms loop section: 1s background tick advances >= 1 full loop cycle
        tracker.recordFullSync(
            snapshot(posMs = 0L, introLengthMs = 0L, loopLengthMs = 800L),
            nowElapsedMs = 0L,
        )

        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 1_000L, introLengthMs = 0L, loopLengthMs = 800L),
                nowElapsedMs = 1_000L,
                serviceReady = true,
            ),
        )
    }

    @Test
    fun recoversIfSystemUiReachesRightEdgeSlightlyBeforeEngineWrap() {
        val tracker = MediaSessionSyncTracker()
        tracker.recordFullSync(
            snapshot(posMs = 0L, effectiveDurationMs = 60_000L),
            nowElapsedMs = 0L,
        )

        // At wall-clock 60_000ms, audio engine is 300ms behind at 59_700ms (still < 60_000 - 150)
        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 59_700L, effectiveDurationMs = 60_000L),
                nowElapsedMs = 60_000L,
                serviceReady = true,
            ),
        )

        // Once engine crosses 60_000ms on the next tick, loop wrap triggers another sync
        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 60_700L, effectiveDurationMs = 60_000L),
                nowElapsedMs = 61_000L,
                serviceReady = true,
            ),
        )
    }

    @Test
    fun pendingWrapIsPreservedWhileServiceNotReady() {
        val tracker = MediaSessionSyncTracker()
        tracker.recordFullSync(
            snapshot(posMs = 0L, effectiveDurationMs = 30_000L),
            nowElapsedMs = 0L,
        )

        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 30_500L, effectiveDurationMs = 30_000L),
                nowElapsedMs = 30_500L,
                serviceReady = false,
            ),
        )

        assertEquals(
            MediaSessionSyncAction.POSITION_ONLY,
            tracker.evaluateTick(
                snapshot(posMs = 31_500L, effectiveDurationMs = 30_000L),
                nowElapsedMs = 31_500L,
                serviceReady = true,
            ),
        )
    }

    @Test
    fun finiteModeDoesNotWrapAndRequestsFullSyncWhenConfigChanges() {
        val tracker = MediaSessionSyncTracker()
        tracker.recordFullSync(
            snapshot(posMs = 0L, loopMode = LoopMode.FINITE, effectiveDurationMs = 158_000L),
            nowElapsedMs = 0L,
        )

        assertEquals(
            MediaSessionSyncAction.NONE,
            tracker.evaluateTick(
                snapshot(posMs = 60_000L, loopMode = LoopMode.FINITE, effectiveDurationMs = 158_000L),
                nowElapsedMs = 60_000L,
                serviceReady = true,
            ),
        )

        assertEquals(
            MediaSessionSyncAction.FULL_SYNC,
            tracker.evaluateTick(
                snapshot(
                    posMs = 60_500L,
                    loopMode = LoopMode.INFINITE,
                    introLengthMs = 10_000L,
                    loopLengthMs = 60_000L,
                ),
                nowElapsedMs = 60_500L,
                serviceReady = true,
            ),
        )
    }
}
