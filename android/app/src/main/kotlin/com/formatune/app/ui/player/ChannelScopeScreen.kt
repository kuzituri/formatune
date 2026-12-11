package com.formatune.app.ui.player

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.FullscreenExit
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.GridView
import androidx.compose.material.icons.rounded.Piano
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.audio.VoiceInfo
import com.formatune.app.ui.theme.LocalDarkTheme

val CHANNEL_SCOPE_COLORS: List<Color> = listOf(
    Color(0xFF4FC3F7), // Cyan / Pulse 1
    Color(0xFF81C784), // Mint / Pulse 2
    Color(0xFFFFB74D), // Amber / Triangle
    Color(0xFFE57373), // Coral / Noise
    Color(0xFFBA68C8), // Lavender / DPCM
    Color(0xFF4DB6AC), // Teal / Expansion 1
    Color(0xFFFFD54F), // Gold / Expansion 2
    Color(0xFF64B5F6), // Sky / Expansion 3
)

val CHANNEL_SCOPE_COLORS_LIGHT: List<Color> = listOf(
    Color(0xFF0277BD), // Deep Cyan / Pulse 1
    Color(0xFF2E7D32), // Forest Green / Pulse 2
    Color(0xFFE65100), // Deep Orange / Triangle
    Color(0xFFC62828), // Crimson / Noise
    Color(0xFF7B1FA2), // Deep Purple / DPCM
    Color(0xFF00695C), // Deep Teal / Expansion 1
    Color(0xFFB26A00), // Ochre / Expansion 2
    Color(0xFF1565C0), // Cobalt / Expansion 3
)

fun scopeColorForChannel(index: Int, darkTheme: Boolean = true): Color {
    val palette = if (darkTheme) CHANNEL_SCOPE_COLORS else CHANNEL_SCOPE_COLORS_LIGHT
    return palette[index % palette.size]
}

private fun buildMutedMask(snapshot: EngineSnapshot): Long {
    if (!snapshot.hasPerChannelWaveforms) return 0L
    var mask = 0L
    val count = minOf(snapshot.voices.size, ScopeAutoGain.MAX_CHANNELS)
    for (i in 0 until count) {
        if (!snapshot.voices[i].active) {
            mask = mask or (1L shl i)
        }
    }
    return mask
}

@Composable
fun ChannelWaveCanvas(
    samples: FloatArray,
    offset: Int,
    count: Int,
    color: Color,
    isPlaying: Boolean,
    isMuted: Boolean,
    showGrid: Boolean,
    drawTick: () -> Long,
    gains: FloatArray,
    channelIndex: Int,
    strokeWidth: Float = 3.2f,
    modifier: Modifier = Modifier,
) {
    val guideColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.38f)
    val effectiveColor = if (isMuted) color.copy(alpha = 0.28f) else color
    val path = remember { Path() }

    Canvas(modifier = modifier) {
        if (drawTick() < 0L) return@Canvas
        val midY = size.height / 2f
        drawLine(
            color = guideColor,
            start = Offset(0f, midY),
            end = Offset(size.width, midY),
            strokeWidth = 1.2f,
        )

        if (showGrid) {
            for (q in 1..3) {
                val gx = size.width * (q / 4f)
                drawLine(
                    color = guideColor.copy(alpha = 0.22f),
                    start = Offset(gx, 0f),
                    end = Offset(gx, size.height),
                    strokeWidth = 1f,
                )
            }
        }

        val avail = if (offset >= 0 && offset < samples.size) {
            minOf(count, samples.size - offset)
        } else {
            0
        }
        if (avail < 2) {
            drawLine(
                color = effectiveColor.copy(alpha = 0.45f),
                start = Offset(0f, midY),
                end = Offset(size.width, midY),
                strokeWidth = strokeWidth * 0.7f,
            )
            return@Canvas
        }

        path.rewind()
        val stepX = size.width / (avail - 1).toFloat()
        val amp = if (isPlaying && !isMuted) size.height * 0.47f else 0f
        val gain = if (channelIndex in gains.indices) gains[channelIndex] else ScopeAutoGain.CH_DEFAULT_GAIN

        var prevX = 0f
        var prevY = midY - (if (isPlaying && !isMuted) (samples[offset] * gain).coerceIn(-1f, 1f) else 0f) * amp
        path.moveTo(prevX, prevY)

        for (i in 1 until avail) {
            val x = i * stepX
            val sample = if (isPlaying && !isMuted) {
                (samples[offset + i] * gain).coerceIn(-1f, 1f)
            } else {
                0f
            }
            val y = midY - sample * amp
            val midX = (prevX + x) * 0.5f
            val ctrlMidY = (prevY + y) * 0.5f
            path.quadraticTo(prevX, prevY, midX, ctrlMidY)
            prevX = x
            prevY = y
        }
        path.lineTo(prevX, prevY)

        drawPath(
            path = path,
            color = effectiveColor,
            style = Stroke(
                width = strokeWidth,
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
            ),
        )
    }
}

@Composable
fun InlineChannelScopesGrid(
    snapshot: EngineSnapshot,
    modifier: Modifier = Modifier,
) {
    val spc = 64
    val chWaveBuf = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS * spc) }
    val chEnvPeaks = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_REST_ENV } }
    val chGains = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_DEFAULT_GAIN } }
    var channelCount by remember { mutableIntStateOf(0) }
    var frameTick by remember { mutableLongStateOf(0L) }
    val trackKey = "${snapshot.fileName}#${snapshot.metadata.trackIndex}"
    val latestMutedMask = rememberUpdatedState(buildMutedMask(snapshot))

    LaunchedEffect(trackKey) {
        ScopeAutoGain.resetChannels(chEnvPeaks, chGains)
    }

    LaunchedEffect(snapshot.isPlaying, snapshot.loaded) {
        if (snapshot.isPlaying) {
            while (true) {
                withFrameNanos {
                    val cnt = AudioPlayerController.fillChannelWaveforms(chWaveBuf)
                        .coerceIn(0, ScopeAutoGain.MAX_CHANNELS)
                    val effectiveCnt = if (snapshot.hasPerChannelWaveforms) cnt else maxOf(cnt, 2)
                    if (cnt != channelCount) channelCount = cnt
                    ScopeAutoGain.updateChannels(
                        samples = chWaveBuf,
                        channelCount = effectiveCnt,
                        samplesPerChannel = spc,
                        mutedMask = latestMutedMask.value,
                        isPlaying = true,
                        envPeaks = chEnvPeaks,
                        gains = chGains,
                    )
                    frameTick++
                }
            }
        } else if (snapshot.loaded) {
            val cnt = AudioPlayerController.fillChannelWaveforms(chWaveBuf)
                .coerceIn(0, ScopeAutoGain.MAX_CHANNELS)
            val effectiveCnt = if (snapshot.hasPerChannelWaveforms) cnt else maxOf(cnt, 2)
            if (cnt != channelCount) channelCount = cnt
            ScopeAutoGain.updateChannels(
                samples = chWaveBuf,
                channelCount = effectiveCnt,
                samplesPerChannel = spc,
                mutedMask = latestMutedMask.value,
                isPlaying = false,
                envPeaks = chEnvPeaks,
                gains = chGains,
            )
            frameTick++
        }
    }

    val isPerChannel = snapshot.hasPerChannelWaveforms
    val rawCount = if (isPerChannel) {
        maxOf(channelCount, snapshot.voices.size)
    } else {
        2
    }.coerceAtLeast(1)
    val maxInline = 8
    val visibleCount = minOf(rawCount, maxInline)
    val hiddenCount = (rawCount - visibleCount).coerceAtLeast(0)
    val cols = if (visibleCount <= 2) 1 else 2
    val rows = (visibleCount + cols - 1) / cols
    val darkTheme = LocalDarkTheme.current

    Column(
        modifier = modifier,
        verticalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        for (r in 0 until rows) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                for (c in 0 until cols) {
                    val idx = r * cols + c
                    if (idx < visibleCount) {
                        val voice = snapshot.voices.getOrNull(idx)
                        val label = if (isPerChannel) {
                            voice?.name?.ifBlank { "Ch ${idx + 1}" } ?: "Ch ${idx + 1}"
                        } else {
                            if (idx == 0) "Master L" else "Master R"
                        }
                        val muted = isPerChannel && (voice != null && !voice.active)
                        val color = scopeColorForChannel(idx, darkTheme)

                        Surface(
                            color = MaterialTheme.colorScheme.surfaceContainerLow,
                            shape = RoundedCornerShape(10.dp),
                            modifier = Modifier
                                .weight(1f)
                                .fillMaxSize(),
                        ) {
                            Box(modifier = Modifier.fillMaxSize()) {
                                ChannelWaveCanvas(
                                    samples = chWaveBuf,
                                    offset = idx * spc,
                                    count = spc,
                                    color = color,
                                    isPlaying = snapshot.isPlaying,
                                    isMuted = muted,
                                    showGrid = false,
                                    drawTick = { frameTick },
                                    gains = chGains,
                                    channelIndex = idx,
                                    strokeWidth = 2.6f,
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .padding(horizontal = 6.dp, vertical = 4.dp),
                                )
                                Text(
                                    text = label,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = if (muted) {
                                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
                                    } else {
                                        color
                                    },
                                    fontWeight = FontWeight.SemiBold,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier
                                        .align(Alignment.TopStart)
                                        .padding(horizontal = 6.dp, vertical = 2.dp),
                                )
                            }
                        }
                    } else {
                        Spacer(modifier = Modifier.weight(1f))
                    }
                }
            }
        }
        if (hiddenCount > 0) {
            Text(
                text = stringResource(R.string.scope_inline_more, hiddenCount),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.primary,
                fontWeight = FontWeight.Medium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun FullscreenChannelScopeOverlay(
    snapshot: EngineSnapshot,
    onClose: () -> Unit,
    onTogglePlay: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onToggleMute: (Int) -> Unit,
    onToggleSolo: (Int) -> Unit,
    onResetMixer: () -> Unit,
) {
    val spc = 64
    val chWaveBuf = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS * spc) }
    val chEnvPeaks = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_REST_ENV } }
    val chGains = remember { FloatArray(ScopeAutoGain.MAX_CHANNELS) { ScopeAutoGain.CH_DEFAULT_GAIN } }
    var channelCount by remember { mutableIntStateOf(0) }
    var frameTick by remember { mutableLongStateOf(0L) }
    val trackKey = "${snapshot.fileName}#${snapshot.metadata.trackIndex}"
    val latestMutedMask = rememberUpdatedState(buildMutedMask(snapshot))

    LaunchedEffect(trackKey) {
        ScopeAutoGain.resetChannels(chEnvPeaks, chGains)
    }

    LaunchedEffect(snapshot.isPlaying, snapshot.loaded) {
        if (snapshot.isPlaying) {
            while (true) {
                withFrameNanos {
                    val cnt = AudioPlayerController.fillChannelWaveforms(chWaveBuf)
                        .coerceIn(0, ScopeAutoGain.MAX_CHANNELS)
                    val effectiveCnt = if (snapshot.hasPerChannelWaveforms) cnt else maxOf(cnt, 2)
                    if (cnt != channelCount) channelCount = cnt
                    ScopeAutoGain.updateChannels(
                        samples = chWaveBuf,
                        channelCount = effectiveCnt,
                        samplesPerChannel = spc,
                        mutedMask = latestMutedMask.value,
                        isPlaying = true,
                        envPeaks = chEnvPeaks,
                        gains = chGains,
                    )
                    frameTick++
                }
            }
        } else if (snapshot.loaded) {
            val cnt = AudioPlayerController.fillChannelWaveforms(chWaveBuf)
                .coerceIn(0, ScopeAutoGain.MAX_CHANNELS)
            val effectiveCnt = if (snapshot.hasPerChannelWaveforms) cnt else maxOf(cnt, 2)
            if (cnt != channelCount) channelCount = cnt
            ScopeAutoGain.updateChannels(
                samples = chWaveBuf,
                channelCount = effectiveCnt,
                samplesPerChannel = spc,
                mutedMask = latestMutedMask.value,
                isPlaying = false,
                envPeaks = chEnvPeaks,
                gains = chGains,
            )
            frameTick++
        }
    }

    // columnOverride: 0 = Auto, 1 = 1 col, 2 = 2 cols, 3 = 3 cols, 4 = 4 cols
    var columnOverride by rememberSaveable { mutableIntStateOf(0) }
    var showPianoRoll by rememberSaveable { mutableStateOf(false) }

    LaunchedEffect(snapshot.isSequenceFormat) {
        if (!snapshot.isSequenceFormat && showPianoRoll) {
            showPianoRoll = false
        }
    }
    val config = LocalConfiguration.current
    val isLandscape = config.screenWidthDp > config.screenHeightDp

    val isPerChannel = snapshot.hasPerChannelWaveforms
    val displayCount = if (isPerChannel) {
        maxOf(channelCount, snapshot.voices.size).coerceAtLeast(1)
    } else {
        2
    }
    val columns = when (columnOverride) {
        1 -> 1
        2 -> 2
        3 -> 3
        4 -> 4
        else -> when {
            !isPerChannel -> if (isLandscape) 2 else 1
            displayCount <= 4 -> if (isLandscape) 2 else 1
            displayCount <= 12 -> if (isLandscape) 3 else 2
            displayCount <= 24 -> if (isLandscape) 4 else 3
            else -> if (isLandscape) 4 else 3
        }
    }
    val cellHeight = when {
        !isPerChannel -> 180.dp
        displayCount <= 4 -> 136.dp
        displayCount <= 8 -> 112.dp
        displayCount <= 16 -> 92.dp
        displayCount <= 24 -> 78.dp
        else -> 68.dp
    }
    val anyFiltered = snapshot.voices.any { it.muted || it.solo }
    val activeVoices = snapshot.voices.count { it.active }
    val totalVoices = snapshot.voices.size
    val darkTheme = LocalDarkTheme.current

    Surface(
        color = MaterialTheme.colorScheme.background,
        modifier = Modifier.fillMaxSize(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxSize()
                .systemBarsPadding(),
        ) {
            // Top bar
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalIconButton(
                    onClick = onClose,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        Icons.Rounded.FullscreenExit,
                        contentDescription = stringResource(R.string.cd_exit_fullscreen_scopes),
                    )
                }

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = snapshot.metadata.song,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Bold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    val infoText = if (totalVoices > 0) {
                        "${snapshot.metadata.format} • $activeVoices / $totalVoices ch"
                    } else {
                        snapshot.metadata.format
                    }
                    Text(
                        text = infoText,
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }

                if (snapshot.isSequenceFormat) {
                    FilledTonalButton(
                        onClick = { showPianoRoll = !showPianoRoll },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Icon(
                            imageVector = if (showPianoRoll) Icons.Rounded.GraphicEq else Icons.Rounded.Piano,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.size(4.dp))
                        Text(
                            text = stringResource(
                                if (showPianoRoll) R.string.scope_mode_scopes else R.string.scope_mode_piano,
                            ),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }

                if (!showPianoRoll) {
                    FilledTonalButton(
                        onClick = { columnOverride = (columnOverride + 1) % 5 },
                        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 6.dp),
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Icon(
                            Icons.Rounded.GridView,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.size(4.dp))
                        Text(
                            text = when (columnOverride) {
                                1 -> stringResource(R.string.scope_cols_1)
                                2 -> stringResource(R.string.scope_cols_2)
                                3 -> stringResource(R.string.scope_cols_3)
                                4 -> stringResource(R.string.scope_cols_4)
                                else -> stringResource(R.string.scope_cols_auto, columns)
                            },
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            softWrap = false,
                        )
                    }
                }

            }

            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

            if (showPianoRoll && snapshot.isSequenceFormat) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .weight(1f),
                ) {
                    PianoRollCanvas(
                        snapshot = snapshot,
                        keyboardHeight = if (isLandscape) 44.dp else 54.dp,
                        modifier = Modifier
                            .fillMaxWidth()
                            .weight(1f)
                            .padding(horizontal = 8.dp, vertical = 8.dp),
                    )

                    if (snapshot.voices.isNotEmpty()) {
                        HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f))
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .horizontalScroll(rememberScrollState())
                                .padding(horizontal = 12.dp, vertical = 8.dp),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            snapshot.voices.forEachIndexed { idx, voice ->
                                val chColor = scopeColorForChannel(idx, darkTheme)
                                Surface(
                                    shape = RoundedCornerShape(12.dp),
                                    color = if (voice.active) {
                                        MaterialTheme.colorScheme.surfaceContainerLow
                                    } else {
                                        MaterialTheme.colorScheme.surfaceContainerHighest.copy(alpha = 0.55f)
                                    },
                                ) {
                                    Row(
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 5.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(6.dp),
                                    ) {
                                        Box(
                                            modifier = Modifier
                                                .size(8.dp)
                                                .clip(CircleShape)
                                                .background(if (voice.active) chColor else MaterialTheme.colorScheme.outlineVariant),
                                        )
                                        Text(
                                            text = "${idx + 1}. ${voice.name.ifBlank { "Ch ${idx + 1}" }}",
                                            style = MaterialTheme.typography.labelMedium,
                                            fontWeight = FontWeight.Medium,
                                            color = if (voice.active) {
                                                MaterialTheme.colorScheme.onSurface
                                            } else {
                                                MaterialTheme.colorScheme.onSurfaceVariant
                                            },
                                            maxLines = 1,
                                            softWrap = false,
                                        )
                                        ScopePillToggle(
                                            label = "M",
                                            active = voice.muted,
                                            activeContainer = MaterialTheme.colorScheme.errorContainer,
                                            activeContent = MaterialTheme.colorScheme.onErrorContainer,
                                            onClick = { onToggleMute(voice.index) },
                                        )
                                        ScopePillToggle(
                                            label = "S",
                                            active = voice.solo,
                                            activeContainer = MaterialTheme.colorScheme.tertiaryContainer,
                                            activeContent = MaterialTheme.colorScheme.onTertiaryContainer,
                                            onClick = { onToggleSolo(voice.index) },
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            } else {
            // Multi-channel scope grid
            LazyVerticalGrid(
                columns = GridCells.Fixed(columns),
                contentPadding = PaddingValues(12.dp),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp),
                modifier = Modifier
                    .fillMaxWidth()
                    .weight(1f),
            ) {
                items(displayCount) { idx ->
                    val voice: VoiceInfo? = if (isPerChannel) snapshot.voices.getOrNull(idx) else null
                    val title = if (isPerChannel) {
                        val name = voice?.name?.ifBlank { "Channel ${idx + 1}" } ?: "Channel ${idx + 1}"
                        "${idx + 1}. $name"
                    } else {
                        if (idx == 0) stringResource(R.string.scope_master_left) else stringResource(R.string.scope_master_right)
                    }
                    val color = scopeColorForChannel(idx, darkTheme)
                    val isMuted = isPerChannel && voice != null && !voice.active

                    ElevatedCard(
                        shape = RoundedCornerShape(16.dp),
                        colors = CardDefaults.elevatedCardColors(
                            containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        ),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 10.dp, vertical = 8.dp),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Box(
                                    modifier = Modifier
                                        .size(8.dp)
                                        .clip(CircleShape)
                                        .background(if (isMuted) color.copy(alpha = 0.3f) else color),
                                )
                                Text(
                                    text = title,
                                    style = MaterialTheme.typography.labelLarge,
                                    fontWeight = FontWeight.SemiBold,
                                    color = if (isMuted) {
                                        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.55f)
                                    } else {
                                        MaterialTheme.colorScheme.onSurface
                                    },
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )

                                if (voice != null && idx < 48) {
                                    ScopePillToggle(
                                        label = "M",
                                        active = voice.muted,
                                        activeContainer = MaterialTheme.colorScheme.errorContainer,
                                        activeContent = MaterialTheme.colorScheme.onErrorContainer,
                                        onClick = { onToggleMute(voice.index) },
                                    )
                                    ScopePillToggle(
                                        label = "S",
                                        active = voice.solo,
                                        activeContainer = MaterialTheme.colorScheme.tertiaryContainer,
                                        activeContent = MaterialTheme.colorScheme.onTertiaryContainer,
                                        onClick = { onToggleSolo(voice.index) },
                                    )
                                }
                            }

                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(cellHeight)
                                    .clip(RoundedCornerShape(10.dp))
                                    .background(MaterialTheme.colorScheme.surfaceContainerLowest),
                            ) {
                                ChannelWaveCanvas(
                                    samples = chWaveBuf,
                                    offset = idx * spc,
                                    count = spc,
                                    color = color,
                                    isPlaying = snapshot.isPlaying,
                                    isMuted = isMuted,
                                    showGrid = true,
                                    drawTick = { frameTick },
                                    gains = chGains,
                                    channelIndex = idx,
                                    strokeWidth = if (columns >= 3) 2.6f else 3.4f,
                                    modifier = Modifier
                                        .fillMaxSize()
                                        .padding(horizontal = 6.dp, vertical = 8.dp),
                                )
                            }
                        }
                    }
                }

                if (!isPerChannel) {
                    item(span = { GridItemSpan(columns) }) {
                        ElevatedCard(
                            shape = RoundedCornerShape(16.dp),
                            colors = CardDefaults.elevatedCardColors(
                                containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                            ),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(14.dp),
                                verticalArrangement = Arrangement.spacedBy(10.dp),
                            ) {
                                Text(
                                    text = stringResource(R.string.scope_master_fallback_note),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                                if (snapshot.voices.isNotEmpty()) {
                                    FlowRow(
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                        verticalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        snapshot.voices.forEach { voice ->
                                            Surface(
                                                color = MaterialTheme.colorScheme.surfaceContainerHigh,
                                                shape = RoundedCornerShape(12.dp),
                                            ) {
                                                Row(
                                                    modifier = Modifier.padding(horizontal = 10.dp, vertical = 6.dp),
                                                    verticalAlignment = Alignment.CenterVertically,
                                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                                ) {
                                                    Text(
                                                        text = voice.name,
                                                        style = MaterialTheme.typography.labelMedium,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                        modifier = Modifier.widthIn(max = 120.dp),
                                                    )
                                                    ScopePillToggle(
                                                        label = "M",
                                                        active = voice.muted,
                                                        activeContainer = MaterialTheme.colorScheme.errorContainer,
                                                        activeContent = MaterialTheme.colorScheme.onErrorContainer,
                                                        onClick = { onToggleMute(voice.index) },
                                                    )
                                                    ScopePillToggle(
                                                        label = "S",
                                                        active = voice.solo,
                                                        activeContainer = MaterialTheme.colorScheme.tertiaryContainer,
                                                        activeContent = MaterialTheme.colorScheme.onTertiaryContainer,
                                                        onClick = { onToggleSolo(voice.index) },
                                                    )
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            }

            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

            // Compact bottom transport + mixer reset strip
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    IconButton(onClick = onPrevious) {
                        Icon(Icons.Rounded.SkipPrevious, contentDescription = stringResource(R.string.cd_previous))
                    }
                    FilledTonalIconButton(onClick = onTogglePlay) {
                        Icon(
                            imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                            contentDescription = stringResource(
                                if (snapshot.isPlaying) R.string.cd_pause else R.string.cd_play,
                            ),
                        )
                    }
                    IconButton(onClick = onNext) {
                        Icon(Icons.Rounded.SkipNext, contentDescription = stringResource(R.string.cd_next))
                    }
                }

                TextButton(
                    onClick = onResetMixer,
                    enabled = anyFiltered,
                ) {
                    Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                    Spacer(modifier = Modifier.size(4.dp))
                    Text(stringResource(R.string.btn_reset))
                }
            }
        }
    }
}

@Composable
private fun ScopePillToggle(
    label: String,
    active: Boolean,
    activeContainer: Color,
    activeContent: Color,
    onClick: () -> Unit,
) {
    Surface(
        color = if (active) activeContainer else MaterialTheme.colorScheme.surfaceContainerHighest,
        shape = RoundedCornerShape(6.dp),
        modifier = Modifier
            .clip(RoundedCornerShape(6.dp))
            .clickable(onClick = onClick),
    ) {
        Text(
            text = label,
            style = MaterialTheme.typography.labelSmall,
            fontWeight = FontWeight.Bold,
            color = if (active) activeContent else MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 7.dp, vertical = 3.dp),
        )
    }
}
