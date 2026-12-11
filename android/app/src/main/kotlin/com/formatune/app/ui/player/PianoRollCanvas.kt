package com.formatune.app.ui.player

import androidx.compose.foundation.Canvas
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.ui.theme.LocalDarkTheme
import kotlin.math.roundToInt

private const val PIANO_MIN_MIDI = 24 // C1
private const val PIANO_MAX_MIDI = 108 // C8
private const val PIANO_KEY_COUNT = PIANO_MAX_MIDI - PIANO_MIN_MIDI + 1 // 61 keys
private const val PIANO_MAX_CHANNELS = 32
private const val PIANO_HISTORY_FRAMES = 150 // ~2.5s at 60Hz

private fun isBlackKey(midi: Int): Boolean {
    return when (midi % 12) {
        1, 3, 6, 8, 10 -> true
        else -> false
    }
}

private fun buildActiveChannelMask(snapshot: EngineSnapshot): Long {
    val voices = snapshot.voices
    if (voices.isEmpty()) return -1L
    var mask = 0L
    val count = minOf(voices.size, PIANO_MAX_CHANNELS)
    for (i in 0 until count) {
        if (voices[i].active) {
            mask = mask or (1L shl i)
        }
    }
    // Keep extra virtual sequence channels (e.g. GBA MP2K 12ch > 6 HW voices) visible
    for (i in count until PIANO_MAX_CHANNELS) {
        mask = mask or (1L shl i)
    }
    return mask
}

/**
 * Real-time scrolling piano roll visualizer for sequence formats (SPC, NSF, VGM, FTM, MOD, MIDI, etc.).
 * Displays a 5-octave keyboard (C2-C7) along the bottom with color-coded per-channel note bars
 * scrolling upward from the active keys.
 */
@Composable
fun PianoRollCanvas(
    snapshot: EngineSnapshot,
    modifier: Modifier = Modifier,
    keyboardHeight: Dp = 32.dp,
) {
    val darkTheme = LocalDarkTheme.current
    val trackKey = "${snapshot.fileName}#${snapshot.metadata.trackIndex}"
    val latestActiveMask = rememberUpdatedState(buildActiveChannelMask(snapshot))

    // Scratch buffer for JNI: [midi0, vel0, noteId0, midi1, vel1, noteId1, ...]
    val rawNotes = remember { FloatArray(PIANO_MAX_CHANNELS * 3) }
    // Ring buffer of historical frames: each frame stores midi (-1 = off), velocity, and trigger noteId
    val histMidi = remember { IntArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) { -1 } }
    val histVel = remember { FloatArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) }
    val histId = remember { IntArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) { -1 } }
    val activeKeyCh = remember { IntArray(PIANO_KEY_COUNT) { -1 } }
    var headIndex by remember { mutableLongStateOf(0L) }
    var activeChannelCount by remember { mutableLongStateOf(0L) }
    var frameTick by remember { mutableLongStateOf(0L) }

    LaunchedEffect(trackKey) {
        histMidi.fill(-1)
        histVel.fill(0f)
        histId.fill(-1)
        activeKeyCh.fill(-1)
        headIndex = 0L
        frameTick++
    }

    LaunchedEffect(snapshot.isPlaying, trackKey) {
        if (snapshot.isPlaying) {
            while (true) {
                withFrameNanos {
                    val chCount = AudioPlayerController.fillChannelNotes(rawNotes)
                        .coerceIn(0, PIANO_MAX_CHANNELS)
                    activeChannelCount = chCount.toLong()
                    val mask = latestActiveMask.value
                    val slot = ((headIndex + 1L) % PIANO_HISTORY_FRAMES).toInt()
                    val base = slot * PIANO_MAX_CHANNELS
                    for (c in 0 until PIANO_MAX_CHANNELS) {
                        if (c < chCount && ((mask ushr c) and 1L) != 0L) {
                            val midiF = rawNotes[c * 3]
                            val vel = rawNotes[c * 3 + 1].coerceIn(0f, 1f)
                            val noteId = rawNotes[c * 3 + 2].roundToInt()
                            if (midiF >= 12f && vel >= 0.04f) {
                                histMidi[base + c] = midiF.roundToInt().coerceIn(PIANO_MIN_MIDI, PIANO_MAX_MIDI)
                                histVel[base + c] = vel
                                histId[base + c] = noteId
                            } else {
                                histMidi[base + c] = -1
                                histVel[base + c] = 0f
                                histId[base + c] = -1
                            }
                        } else {
                            histMidi[base + c] = -1
                            histVel[base + c] = 0f
                            histId[base + c] = -1
                        }
                    }
                    headIndex++
                    frameTick++
                }
            }
        }
    }

    val bgColor = MaterialTheme.colorScheme.surfaceContainerLowest
    val blackLaneColor = if (darkTheme) Color.White.copy(alpha = 0.03f) else Color.Black.copy(alpha = 0.035f)
    val octaveLineColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)
    val whiteKeyColor = if (darkTheme) Color(0xFFE6E8EE) else Color(0xFFFFFFFF)
    val whiteKeyBorderColor = if (darkTheme) Color(0xFF2B2F3A) else Color(0xFFD0D5E0)
    val blackKeyColor = if (darkTheme) Color(0xFF181B22) else Color(0xFF222630)
    val keyboardDividerColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f)

    Canvas(modifier = modifier) {
        @Suppress("UNUSED_VARIABLE")
        val tick = frameTick

        val w = size.width
        val h = size.height
        if (w <= 4f || h <= 16f) return@Canvas

        val kbHeight = keyboardHeight.toPx().coerceAtMost(h * 0.42f)
        val rollHeight = (h - kbHeight).coerceAtLeast(8f)
        val keyW = w / PIANO_KEY_COUNT.toFloat()

        // 1. Roll background & lane guides
        drawRect(color = bgColor, topLeft = Offset.Zero, size = Size(w, rollHeight))
        for (k in 0 until PIANO_KEY_COUNT) {
            val midi = PIANO_MIN_MIDI + k
            val x = k * keyW
            if (isBlackKey(midi)) {
                drawRect(
                    color = blackLaneColor,
                    topLeft = Offset(x, 0f),
                    size = Size(keyW, rollHeight),
                )
            }
            if (midi % 12 == 0 && k > 0) {
                drawLine(
                    color = octaveLineColor,
                    start = Offset(x, 0f),
                    end = Offset(x, rollHeight),
                    strokeWidth = 1f,
                )
            }
        }

        // 2. Draw scrolling note bars (merged per-channel runs for crisp visuals & low draw call count)
        val head = headIndex
        val validFrames = minOf(head, PIANO_HISTORY_FRAMES.toLong()).toInt()
        val chLimit = activeChannelCount.toInt().coerceIn(0, PIANO_MAX_CHANNELS)
        val rowH = rollHeight / PIANO_HISTORY_FRAMES.toFloat()
        val barCorner = CornerRadius((keyW * 0.32f).coerceIn(1.5f, 4f))

        activeKeyCh.fill(-1)

        if (validFrames > 0 && chLimit > 0) {
            for (c in 0 until chLimit) {
                val baseColor = scopeColorForChannel(c, darkTheme)
                var runMidi = -1
                var runId = -1
                var runStartAge = 0
                var runVelSum = 0f
                var runLen = 0

                val targetGapPx = 3.2.dp.toPx()
                val outlineStroke = Stroke(width = 1.dp.toPx())

                fun flushRun(endAgeExclusive: Int) {
                    if (runMidi < PIANO_MIN_MIDI || runMidi > PIANO_MAX_MIDI || runLen <= 0) return
                    val k = runMidi - PIANO_MIN_MIDI
                    val x = k * keyW + (keyW * 0.08f)
                    val bw = (keyW * 0.84f).coerceAtLeast(1.5f)
                    val rawBottom = rollHeight - runStartAge * rowH
                    val rawTop = (rollHeight - endAgeExclusive * rowH).coerceAtLeast(0f)
                    val rawH = (rawBottom - rawTop).coerceAtLeast(rowH)
                    // Density-aware separation gap so consecutive notes stay clearly split even in fullscreen
                    val gap = if (rawH > 3.5f) minOf(targetGapPx, rawH * 0.36f) else 0f
                    val yTop = rawTop + gap * 0.5f
                    val bh = (rawH - gap).coerceAtLeast(1.5f)
                    val avgVel = (runVelSum / runLen).coerceIn(0.25f, 1f)
                    drawRoundRect(
                        color = baseColor.copy(alpha = 0.48f + avgVel * 0.52f),
                        topLeft = Offset(x, yTop),
                        size = Size(bw, bh),
                        cornerRadius = barCorner,
                    )
                    // Crisp dark border around each note block to separate consecutive retriggers in fullscreen
                    if (bh >= 3.5f) {
                        drawRoundRect(
                            color = bgColor.copy(alpha = 0.85f),
                            topLeft = Offset(x, yTop),
                            size = Size(bw, bh),
                            cornerRadius = barCorner,
                            style = outlineStroke,
                        )
                    }
                    // Bright onset cap at the leading (top) edge of each note block
                    if (bh >= 5.0f) {
                        drawRoundRect(
                            color = Color.White.copy(alpha = 0.38f),
                            topLeft = Offset(x + 0.5f, yTop + 0.5f),
                            size = Size((bw - 1f).coerceAtLeast(1f), minOf(2.5.dp.toPx(), bh * 0.28f)),
                            cornerRadius = barCorner,
                        )
                    }
                }

                for (age in 0 until validFrames) {
                    val slot = (((head - age) % PIANO_HISTORY_FRAMES) + PIANO_HISTORY_FRAMES).toInt() % PIANO_HISTORY_FRAMES
                    val idx = slot * PIANO_MAX_CHANNELS + c
                    val m = histMidi[idx]
                    val v = histVel[idx]
                    val id = histId[idx]

                    if (age == 0 && m in PIANO_MIN_MIDI..PIANO_MAX_MIDI) {
                        activeKeyCh[m - PIANO_MIN_MIDI] = c
                    }

                    if (m == runMidi && id == runId) {
                        if (m >= 0) {
                            runVelSum += v
                            runLen++
                        }
                    } else {
                        flushRun(age)
                        runMidi = m
                        runId = id
                        runStartAge = age
                        runVelSum = if (m >= 0) v else 0f
                        runLen = if (m >= 0) 1 else 0
                    }
                }
                flushRun(validFrames)
            }
        }

        // 3. Keyboard divider line
        drawLine(
            color = keyboardDividerColor,
            start = Offset(0f, rollHeight),
            end = Offset(w, rollHeight),
            strokeWidth = 1.5f,
        )

        // 4. Draw white keys first, then black keys on top
        val whiteCount = (0 until PIANO_KEY_COUNT).count { !isBlackKey(PIANO_MIN_MIDI + it) }
        val whiteKeyW = w / whiteCount.toFloat()
        var whiteIdx = 0
        for (k in 0 until PIANO_KEY_COUNT) {
            val midi = PIANO_MIN_MIDI + k
            if (!isBlackKey(midi)) {
                val x = whiteIdx * whiteKeyW
                val activeCh = activeKeyCh[k]
                val fill = if (activeCh >= 0) {
                    scopeColorForChannel(activeCh, darkTheme)
                } else {
                    whiteKeyColor
                }
                drawRect(
                    color = fill,
                    topLeft = Offset(x, rollHeight),
                    size = Size((whiteKeyW - 0.8f).coerceAtLeast(1f), kbHeight),
                )
                drawLine(
                    color = whiteKeyBorderColor,
                    start = Offset(x, rollHeight),
                    end = Offset(x, rollHeight + kbHeight),
                    strokeWidth = 0.8f,
                )
                whiteIdx++
            }
        }

        val blackKeyH = kbHeight * 0.62f
        val blackKeyW = (whiteKeyW * 0.66f).coerceAtLeast(keyW * 0.9f)
        for (k in 0 until PIANO_KEY_COUNT) {
            val midi = PIANO_MIN_MIDI + k
            if (isBlackKey(midi)) {
                val centerX = (k + 0.5f) * keyW
                val x = (centerX - blackKeyW / 2f).coerceIn(0f, w - blackKeyW)
                val activeCh = activeKeyCh[k]
                val fill = if (activeCh >= 0) {
                    scopeColorForChannel(activeCh, darkTheme)
                } else {
                    blackKeyColor
                }
                drawRoundRect(
                    color = fill,
                    topLeft = Offset(x, rollHeight),
                    size = Size(blackKeyW, blackKeyH),
                    cornerRadius = CornerRadius(2f, 2f),
                )
            }
        }
    }
}