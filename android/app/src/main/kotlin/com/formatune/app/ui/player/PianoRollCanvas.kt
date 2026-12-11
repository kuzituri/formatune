package com.formatune.app.ui.player

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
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
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.ui.theme.LocalDarkTheme
import kotlin.math.roundToInt

private const val PIANO_MIN_MIDI = 12 // C0
private const val PIANO_MAX_MIDI = 120 // C9
private const val PIANO_KEY_COUNT = PIANO_MAX_MIDI - PIANO_MIN_MIDI + 1 // 109 keys (9 octaves)
private const val PIANO_VISIBLE_KEYS = 61f // 5 octaves visible per viewport width
private const val PIANO_DEFAULT_START_MIDI = 36 // C2..C7 centered by default
private const val PIANO_MAX_CHANNELS = 32
private const val PIANO_HISTORY_FRAMES = 150 // ~2.5s at 60Hz
private const val PIANO_FALLING_MAX_NOTES = 256
private const val PIANO_LOOKAHEAD_MS = 2400f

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
 * Real-time horizontally scrollable Piano Roll + keyboard visualizer (C0..C9, 9 octaves).
 *
 * - For sequence-backed formats (MIDI / 2SF / FTM), notes fall smoothly top-to-bottom onto the
 *   keyboard with audio-buffer latency compensation so visual hit matches speaker output.
 * - For live hardware / synth formats (SPC / PSF / GSF / VGM / NSF / GBS / Tracker), active notes
 *   scroll upward from the keyboard with per-trigger note separation.
 * - Drag horizontally anywhere on the canvas to pan across the full C0..C9 keyboard range.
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

    // Horizontal pan state in key-index units (0f = C0 at left edge)
    val maxStartKey = (PIANO_KEY_COUNT.toFloat() - PIANO_VISIBLE_KEYS).coerceAtLeast(0f)
    var scrollStartKey by remember {
        mutableFloatStateOf((PIANO_DEFAULT_START_MIDI - PIANO_MIN_MIDI).toFloat().coerceIn(0f, maxStartKey))
    }
    var lastKeyWidthPx by remember { mutableFloatStateOf(12f) }

    // Scratch buffer for live-history JNI: [midi0, vel0, noteId0, ...]
    val rawNotes = remember { FloatArray(PIANO_MAX_CHANNELS * 3) }
    // Scratch buffer for falling-notes JNI: [speed, updateSeq, ch0, midi0, vel0, relStart0, relEnd0, ...]
    val rawFalling = remember { FloatArray(2 + PIANO_FALLING_MAX_NOTES * 5) }
    // Ring buffer of historical frames (used when format does not support lookahead falling notes)
    val histMidi = remember { IntArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) { -1 } }
    val histVel = remember { FloatArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) }
    val histId = remember { IntArray(PIANO_HISTORY_FRAMES * PIANO_MAX_CHANNELS) { -1 } }
    val activeKeyCh = remember { IntArray(PIANO_KEY_COUNT) { -1 } }
    var headIndex by remember { mutableLongStateOf(0L) }
    var activeChannelCount by remember { mutableLongStateOf(0L) }
    var fallingCount by remember { mutableLongStateOf(-1L) } // -1 = history mode, >=0 = falling mode
    var fallingLastSeq by remember { mutableLongStateOf(-1L) }
    var fallingSnapNanos by remember { mutableLongStateOf(0L) }
    var fallingInterpMs by remember { mutableLongStateOf(0L) } // stored as tenths of ms for smooth animation
    var frameTick by remember { mutableLongStateOf(0L) }

    LaunchedEffect(trackKey) {
        histMidi.fill(-1)
        histVel.fill(0f)
        histId.fill(-1)
        activeKeyCh.fill(-1)
        headIndex = 0L
        fallingLastSeq = -1L
        fallingSnapNanos = 0L
        fallingInterpMs = 0L
        val fc = AudioPlayerController.fillFallingNotes(rawFalling)
        fallingCount = fc.toLong()
        frameTick++
    }

    LaunchedEffect(snapshot.isPlaying, trackKey) {
        if (snapshot.isPlaying) {
            while (true) {
                withFrameNanos { frameNanos ->
                    val fc = AudioPlayerController.fillFallingNotes(rawFalling)
                    if (fc >= 0) {
                        fallingCount = fc.toLong()
                        val speed = rawFalling[0].coerceIn(0.25f, 4.0f)
                        val seq = rawFalling[1].roundToInt().toLong()
                        if (seq != fallingLastSeq || fallingSnapNanos == 0L) {
                            fallingLastSeq = seq
                            fallingSnapNanos = frameNanos
                            fallingInterpMs = 0L
                        } else {
                            val dtMs = ((frameNanos - fallingSnapNanos) / 1_000_000f)
                                .coerceIn(0f, 65f) * speed
                            fallingInterpMs = (dtMs * 10f).roundToInt().toLong()
                        }
                        frameTick++
                    } else {
                        fallingCount = -1L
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
        } else {
            val fc = AudioPlayerController.fillFallingNotes(rawFalling)
            fallingCount = fc.toLong()
            fallingInterpMs = 0L
            frameTick++
        }
    }

    val bgColor = MaterialTheme.colorScheme.surfaceContainerLowest
    val blackLaneColor = if (darkTheme) Color.White.copy(alpha = 0.03f) else Color.Black.copy(alpha = 0.035f)
    val octaveLineColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)
    val whiteKeyColor = if (darkTheme) Color(0xFFE6E8EE) else Color(0xFFFFFFFF)
    val whiteKeyBorderColor = if (darkTheme) Color(0xFF2B2F3A) else Color(0xFFD0D5E0)
    val blackKeyColor = if (darkTheme) Color(0xFF181B22) else Color(0xFF222630)
    val keyboardDividerColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.65f)
    val scrollTrackColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.25f)
    val scrollThumbColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.65f)

    Canvas(
        modifier = modifier.pointerInput(Unit) {
            detectHorizontalDragGestures { change, dragAmount ->
                change.consume()
                val kw = lastKeyWidthPx.coerceAtLeast(1f)
                scrollStartKey = (scrollStartKey - dragAmount / kw).coerceIn(0f, maxStartKey)
            }
        },
    ) {
        @Suppress("UNUSED_VARIABLE")
        val tick = frameTick

        val w = size.width
        val h = size.height
        if (w <= 4f || h <= 16f) return@Canvas

        val kbHeight = keyboardHeight.toPx().coerceAtMost(h * 0.42f)
        val rollHeight = (h - kbHeight).coerceAtLeast(8f)
        val keyW = w / PIANO_VISIBLE_KEYS
        lastKeyWidthPx = keyW
        val totalWidth = keyW * PIANO_KEY_COUNT.toFloat()
        val scrollPx = (scrollStartKey * keyW).coerceIn(0f, (totalWidth - w).coerceAtLeast(0f))

        clipRect(0f, 0f, w, h) {
            // 1. Roll background & lane guides
            drawRect(color = bgColor, topLeft = Offset.Zero, size = Size(w, rollHeight))
            for (k in 0 until PIANO_KEY_COUNT) {
                val x = k * keyW - scrollPx
                if (x + keyW < 0f || x > w) continue
                val midi = PIANO_MIN_MIDI + k
                if (isBlackKey(midi)) {
                    drawRect(
                        color = blackLaneColor,
                        topLeft = Offset(x, 0f),
                        size = Size(keyW, rollHeight),
                    )
                }
                if (midi % 12 == 0) {
                    drawLine(
                        color = octaveLineColor,
                        start = Offset(x, 0f),
                        end = Offset(x, rollHeight),
                        strokeWidth = 1f,
                    )
                }
            }

            // 2. Active & scrolling note bars
            val head = headIndex
            val validFrames = minOf(head, PIANO_HISTORY_FRAMES.toLong()).toInt()
            val chLimit = activeChannelCount.toInt().coerceIn(0, PIANO_MAX_CHANNELS)
            val rowH = rollHeight / PIANO_HISTORY_FRAMES.toFloat()
            val barCorner = CornerRadius((keyW * 0.32f).coerceIn(1.5f, 4f))

            activeKeyCh.fill(-1)

            val fCount = fallingCount.toInt()
            if (fCount >= 0) {
                // 2A. Falling lookahead mode (MIDI / 2SF / FTM): notes fall top -> bottom onto the keyboard
                val mask = latestActiveMask.value
                val interpMs = fallingInterpMs / 10f
                val latencyMs = AudioPlayerController.audioOutputLatencyMs
                val outlineStroke = Stroke(width = 1.dp.toPx())
                val capH = 2.5.dp.toPx()
                val gapPx = 2.0.dp.toPx()
                val nNotes = minOf(fCount, PIANO_FALLING_MAX_NOTES)
                for (i in 0 until nNotes) {
                    val off = 2 + i * 5
                    val ch = rawFalling[off].roundToInt().coerceIn(0, PIANO_MAX_CHANNELS - 1)
                    if (((mask ushr ch) and 1L) == 0L) continue
                    val midi = rawFalling[off + 1].roundToInt()
                    if (midi < PIANO_MIN_MIDI || midi > PIANO_MAX_MIDI) continue
                    val vel = rawFalling[off + 2].coerceIn(0.2f, 1f)
                    val relStart = rawFalling[off + 3] - interpMs + latencyMs
                    val relEnd = rawFalling[off + 4] - interpMs + latencyMs
                    if (relEnd <= 0f || relStart >= PIANO_LOOKAHEAD_MS) continue

                    val k = midi - PIANO_MIN_MIDI
                    if (relStart <= 0f && relEnd > 0f) {
                        activeKeyCh[k] = ch
                    }

                    val x = k * keyW + (keyW * 0.08f) - scrollPx
                    val bw = (keyW * 0.84f).coerceAtLeast(1.5f)
                    if (x + bw < 0f || x > w) continue

                    val rawBottom = (rollHeight * (1f - (relStart / PIANO_LOOKAHEAD_MS))).coerceIn(0f, rollHeight)
                    val rawTop = (rollHeight * (1f - (relEnd / PIANO_LOOKAHEAD_MS))).coerceIn(0f, rollHeight)
                    val rawH = (rawBottom - rawTop).coerceAtLeast(2.0f)
                    val gap = if (rawH > 4.0f) minOf(gapPx, rawH * 0.25f) else 0f
                    val yTop = rawTop + gap * 0.5f
                    val bh = (rawH - gap).coerceAtLeast(1.8f)
                    val baseColor = scopeColorForChannel(ch, darkTheme)

                    drawRoundRect(
                        color = baseColor.copy(alpha = 0.50f + vel * 0.50f),
                        topLeft = Offset(x, yTop),
                        size = Size(bw, bh),
                        cornerRadius = barCorner,
                    )
                    if (bh >= 3.5f) {
                        drawRoundRect(
                            color = bgColor.copy(alpha = 0.85f),
                            topLeft = Offset(x, yTop),
                            size = Size(bw, bh),
                            cornerRadius = barCorner,
                            style = outlineStroke,
                        )
                    }
                    // Leading (bottom) onset edge highlight — hits the keyboard first
                    if (bh >= 5.0f) {
                        val hlH = minOf(capH, bh * 0.28f)
                        drawRoundRect(
                            color = Color.White.copy(alpha = 0.42f),
                            topLeft = Offset(x + 0.5f, (yTop + bh - hlH - 0.5f).coerceAtLeast(yTop)),
                            size = Size((bw - 1f).coerceAtLeast(1f), hlH),
                            cornerRadius = barCorner,
                        )
                    }
                }
            } else if (validFrames > 0 && chLimit > 0) {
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
                        val x = k * keyW + (keyW * 0.08f) - scrollPx
                        val bw = (keyW * 0.84f).coerceAtLeast(1.5f)
                        if (x + bw < 0f || x > w) return
                        val rawBottom = rollHeight - runStartAge * rowH
                        val rawTop = (rollHeight - endAgeExclusive * rowH).coerceAtLeast(0f)
                        val rawH = (rawBottom - rawTop).coerceAtLeast(rowH)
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
                        if (bh >= 3.5f) {
                            drawRoundRect(
                                color = bgColor.copy(alpha = 0.85f),
                                topLeft = Offset(x, yTop),
                                size = Size(bw, bh),
                                cornerRadius = barCorner,
                                style = outlineStroke,
                            )
                        }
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

            // 2.5 Subtle horizontal scroll range indicator at top edge
            if (maxStartKey > 0f && rollHeight > 24f) {
                val barH = 2.5.dp.toPx()
                val padX = 8.dp.toPx()
                val trackW = (w - padX * 2f).coerceAtLeast(16f)
                val thumbW = (trackW * (PIANO_VISIBLE_KEYS / PIANO_KEY_COUNT.toFloat())).coerceAtLeast(24.dp.toPx())
                val frac = (scrollStartKey / maxStartKey).coerceIn(0f, 1f)
                val thumbX = padX + frac * (trackW - thumbW)
                val barY = 3.dp.toPx()
                val cr = CornerRadius(barH * 0.5f)
                drawRoundRect(
                    color = scrollTrackColor,
                    topLeft = Offset(padX, barY),
                    size = Size(trackW, barH),
                    cornerRadius = cr,
                )
                drawRoundRect(
                    color = scrollThumbColor,
                    topLeft = Offset(thumbX, barY),
                    size = Size(thumbW, barH),
                    cornerRadius = cr,
                )
            }

            // 3. Keyboard divider line
            drawLine(
                color = keyboardDividerColor,
                start = Offset(0f, rollHeight),
                end = Offset(w, rollHeight),
                strokeWidth = 1.5f,
            )

            // 4. Draw white keys first, then black keys on top (scrolled with scrollPx)
            val whiteCount = (0 until PIANO_KEY_COUNT).count { !isBlackKey(PIANO_MIN_MIDI + it) }
            val whiteKeyW = totalWidth / whiteCount.toFloat()
            var whiteIdx = 0
            for (k in 0 until PIANO_KEY_COUNT) {
                val midi = PIANO_MIN_MIDI + k
                if (!isBlackKey(midi)) {
                    val x = whiteIdx * whiteKeyW - scrollPx
                    if (x + whiteKeyW >= 0f && x <= w) {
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
                    }
                    whiteIdx++
                }
            }

            val blackKeyH = kbHeight * 0.62f
            val blackKeyW = (whiteKeyW * 0.66f).coerceAtLeast(keyW * 0.9f)
            for (k in 0 until PIANO_KEY_COUNT) {
                val midi = PIANO_MIN_MIDI + k
                if (isBlackKey(midi)) {
                    val centerX = (k + 0.5f) * keyW - scrollPx
                    val x = centerX - blackKeyW / 2f
                    if (x + blackKeyW < 0f || x > w) continue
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
}