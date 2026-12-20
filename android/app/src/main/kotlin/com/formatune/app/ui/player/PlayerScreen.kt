package com.formatune.app.ui.player

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.ChevronLeft
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Info
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.AssistChip
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilledTonalIconToggleButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.audio.LoopMode
import com.formatune.app.audio.computeSeekTimelineState
import com.formatune.app.ui.common.HoldToPreviewTitleBox
import java.util.Locale

private enum class VisualizerMode(val badge: String) {
    OSCILLOSCOPE("SCOPE"),
    CHANNELS("CH"),
    PIANO_ROLL("PIANO"),
    SPECTRUM("SPEC"),
}

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun PlayerScreen(
    snapshot: EngineSnapshot,
    isFavorite: Boolean,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: () -> Unit = {},
    onExportTrack: () -> Unit = {},
    activePlaylistName: String? = null,
    activePlaylistPositionText: String? = null,
    shuffleEnabled: Boolean = false,
    onToggleShuffle: () -> Unit = {},
    onOpenActivePlaylist: () -> Unit = {},
    onTogglePlay: () -> Unit,
    onNext: () -> Unit,
    onPrevious: () -> Unit,
    onSeek: (Long) -> Unit,
    onSelectSubtrack: (Int) -> Unit,
    onToggleInfiniteLoop: () -> Unit,
    showTempoPitchChip: Boolean = true,
    onOpenControls: () -> Unit,
    onOpenFullscreenScopes: () -> Unit,
    onChannelScopeVisibleChanged: (Boolean) -> Unit,
) {
    var showSubtracksSheet by remember { mutableStateOf(false) }
    var showTrackInfoSheet by remember { mutableStateOf(false) }
    var vizMode by rememberSaveable { mutableStateOf(VisualizerMode.OSCILLOSCOPE) }

    LaunchedEffect(snapshot.isSequenceFormat) {
        if (!snapshot.isSequenceFormat && vizMode == VisualizerMode.PIANO_ROLL) {
            vizMode = VisualizerMode.OSCILLOSCOPE
        }
    }

    DisposableEffect(vizMode) {
        onChannelScopeVisibleChanged(vizMode == VisualizerMode.CHANNELS || vizMode == VisualizerMode.PIANO_ROLL)
        onDispose {
            onChannelScopeVisibleChanged(false)
        }
    }
    var isDraggingSeek by remember { mutableStateOf(false) }
    var dragSeekFraction by remember { mutableFloatStateOf(0f) }

    val isInfinite = snapshot.config.loopMode == LoopMode.INFINITE
    val (loopedPosMs, durationMs) = computeSeekTimeline(snapshot)
    val currentFraction = if (isDraggingSeek) {
        dragSeekFraction
    } else {
        (loopedPosMs.toFloat() / durationMs.toFloat()).coerceIn(0f, 1f)
    }
    val displayPosMs = if (isDraggingSeek) {
        (dragSeekFraction * durationMs).toLong()
    } else {
        loopedPosMs
    }

    val activeVoices = snapshot.voices.count { it.active }
    val totalVoices = snapshot.voices.size

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 20.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(18.dp),
    ) {
        // Sound Chip & Dual Visualizer Card
        ElevatedCard(
            shape = RoundedCornerShape(28.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
            ),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(20.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp),
            ) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Surface(
                        color = MaterialTheme.colorScheme.primaryContainer,
                        shape = RoundedCornerShape(10.dp),
                        modifier = Modifier.weight(1f, fill = false),
                    ) {
                        Text(
                            text = snapshot.metadata.system.ifBlank { snapshot.metadata.format },
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onPrimaryContainer,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                        )
                    }

                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        if (snapshot.isFading) {
                            Surface(
                                color = MaterialTheme.colorScheme.tertiaryContainer,
                                shape = RoundedCornerShape(10.dp),
                            ) {
                                Text(
                                    text = stringResource(R.string.player_fading),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onTertiaryContainer,
                                    fontWeight = FontWeight.Bold,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                )
                            }
                        } else if (isInfinite) {
                            Surface(
                                color = MaterialTheme.colorScheme.secondaryContainer,
                                shape = RoundedCornerShape(10.dp),
                            ) {
                                Text(
                                    text = stringResource(R.string.player_infinite_loop_badge),
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                                    fontWeight = FontWeight.SemiBold,
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                )
                            }
                        }
                        IconButton(
                            onClick = onToggleFavorite,
                            modifier = Modifier.size(34.dp),
                        ) {
                            Icon(
                                imageVector = if (isFavorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = stringResource(R.string.cd_favorite),
                                tint = if (isFavorite) {
                                    MaterialTheme.colorScheme.primary
                                } else {
                                    MaterialTheme.colorScheme.onSurfaceVariant
                                },
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        IconButton(
                            onClick = onAddToPlaylist,
                            modifier = Modifier.size(34.dp),
                        ) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.PlaylistAdd,
                                contentDescription = stringResource(R.string.cd_add_to_playlist),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        IconButton(
                            onClick = onExportTrack,
                            enabled = snapshot.loaded,
                            modifier = Modifier.size(34.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.FileDownload,
                                contentDescription = stringResource(R.string.cd_export_track),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        IconButton(
                            onClick = { showTrackInfoSheet = true },
                            modifier = Modifier.size(34.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Info,
                                contentDescription = stringResource(R.string.cd_track_details),
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                    }
                }

                // Interactive Triple Visualizer (Tap to cycle SCOPE -> CH -> SPEC; top-left icon opens Fullscreen)
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(
                            when (vizMode) {
                                VisualizerMode.OSCILLOSCOPE -> 188.dp
                                VisualizerMode.CHANNELS -> 196.dp
                                VisualizerMode.PIANO_ROLL -> 204.dp
                                VisualizerMode.SPECTRUM -> 148.dp
                            },
                        )
                        .clip(RoundedCornerShape(18.dp))
                        .background(MaterialTheme.colorScheme.surfaceContainerLowest)
                        .clickable {
                            vizMode = when (vizMode) {
                                VisualizerMode.OSCILLOSCOPE -> VisualizerMode.CHANNELS
                                VisualizerMode.CHANNELS -> if (snapshot.isSequenceFormat) {
                                    VisualizerMode.PIANO_ROLL
                                } else {
                                    VisualizerMode.SPECTRUM
                                }
                                VisualizerMode.PIANO_ROLL -> VisualizerMode.SPECTRUM
                                VisualizerMode.SPECTRUM -> VisualizerMode.OSCILLOSCOPE
                            }
                        },
                ) {
                    val trackKey = "${snapshot.fileName}#${snapshot.metadata.trackIndex}"
                    when (vizMode) {
                        VisualizerMode.OSCILLOSCOPE -> OscilloscopeCanvas(
                            isPlaying = snapshot.isPlaying,
                            trackKey = trackKey,
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = 10.dp, vertical = 6.dp),
                        )
                        VisualizerMode.CHANNELS -> InlineChannelScopesGrid(
                            snapshot = snapshot,
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(start = 8.dp, end = 8.dp, top = 34.dp, bottom = 8.dp),
                        )
                        VisualizerMode.PIANO_ROLL -> PianoRollCanvas(
                            snapshot = snapshot,
                            keyboardHeight = 32.dp,
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(start = 6.dp, end = 6.dp, top = 34.dp, bottom = 6.dp),
                        )
                        VisualizerMode.SPECTRUM -> SpectrumCanvas(
                            isPlaying = snapshot.isPlaying,
                            modifier = Modifier
                                .fillMaxSize()
                                .padding(horizontal = 12.dp, vertical = 14.dp),
                        )
                    }

                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.85f),
                        shape = RoundedCornerShape(8.dp),
                        modifier = Modifier
                            .align(Alignment.TopStart)
                            .padding(8.dp)
                            .clip(RoundedCornerShape(8.dp))
                            .clickable(onClick = onOpenFullscreenScopes),
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(3.dp),
                            modifier = Modifier.padding(horizontal = 7.dp, vertical = 3.dp),
                        ) {
                            Icon(
                                imageVector = Icons.Rounded.Fullscreen,
                                contentDescription = stringResource(R.string.cd_fullscreen_scopes),
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(16.dp),
                            )
                            Text(
                                text = stringResource(R.string.player_scope_fullscreen_short),
                                style = MaterialTheme.typography.labelSmall,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                    }

                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHigh.copy(alpha = 0.85f),
                        shape = RoundedCornerShape(6.dp),
                        modifier = Modifier
                            .align(Alignment.TopEnd)
                            .padding(8.dp),
                    ) {
                        Text(
                            text = if (vizMode == VisualizerMode.PIANO_ROLL && snapshot.hasDirectSequence) "PIANO • SEQ" else vizMode.badge,
                            style = MaterialTheme.typography.labelSmall,
                            color = MaterialTheme.colorScheme.primary,
                            fontWeight = FontWeight.Bold,
                            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                        )
                    }
                }

                // Track & Game Info
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    HoldToPreviewTitleBox(
                        title = snapshot.metadata.song,
                        subtitle = snapshot.metadata.game.takeIf { it.isNotBlank() && it != snapshot.metadata.song } ?: snapshot.fileName,
                        formatBadge = snapshot.metadata.format,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            text = snapshot.metadata.song,
                            style = MaterialTheme.typography.headlineSmall,
                            fontWeight = FontWeight.Bold,
                            maxLines = 2,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    val subline = listOfNotNull(
                        snapshot.metadata.game.takeIf { it.isNotBlank() && it != snapshot.metadata.song },
                        snapshot.metadata.author.takeIf { it.isNotBlank() },
                    ).joinToString(" • ")
                    if (subline.isNotBlank()) {
                        Text(
                            text = subline,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }

                // Multi-track selector pill (for NSF / GBS / Demo / MOD sequences)
                if (snapshot.metadata.trackCount > 1) {
                    Surface(
                        color = MaterialTheme.colorScheme.surfaceContainerHighest,
                        shape = RoundedCornerShape(14.dp),
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .padding(horizontal = 6.dp, vertical = 4.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            IconButton(
                                onClick = {
                                    onSelectSubtrack((snapshot.metadata.trackIndex - 1).coerceAtLeast(0))
                                },
                                enabled = snapshot.metadata.trackIndex > 0,
                            ) {
                                Icon(Icons.Rounded.ChevronLeft, contentDescription = "Previous subtrack")
                            }

                            Row(
                                modifier = Modifier
                                    .clip(RoundedCornerShape(10.dp))
                                    .clickable { showSubtracksSheet = true }
                                    .padding(horizontal = 12.dp, vertical = 6.dp),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                            ) {
                                Icon(
                                    Icons.AutoMirrored.Rounded.QueueMusic,
                                    contentDescription = null,
                                    modifier = Modifier.size(18.dp),
                                    tint = MaterialTheme.colorScheme.primary,
                                )
                                Text(
                                    text = stringResource(
                                        R.string.player_subtrack_counter,
                                        snapshot.metadata.trackIndex + 1,
                                        snapshot.metadata.trackCount,
                                    ),
                                    style = MaterialTheme.typography.labelLarge,
                                    fontWeight = FontWeight.SemiBold,
                                )
                            }

                            IconButton(
                                onClick = {
                                    onSelectSubtrack(
                                        (snapshot.metadata.trackIndex + 1)
                                            .coerceAtMost(snapshot.metadata.trackCount - 1),
                                    )
                                },
                                enabled = snapshot.metadata.trackIndex + 1 < snapshot.metadata.trackCount,
                            ) {
                                Icon(Icons.Rounded.ChevronRight, contentDescription = "Next subtrack")
                            }
                        }
                    }
                }
            }
        }

        // Seek Slider & Timestamps
        Column(modifier = Modifier.fillMaxWidth()) {
            Slider(
                value = currentFraction,
                onValueChange = { value ->
                    isDraggingSeek = true
                    dragSeekFraction = value
                },
                onValueChangeFinished = {
                    isDraggingSeek = false
                    onSeek((dragSeekFraction * durationMs).toLong())
                },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Text(
                    text = formatTimeMs(displayPosMs),
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(
                    text = if (isInfinite) {
                        stringResource(R.string.player_infinite_duration, formatTimeMs(durationMs))
                    } else {
                        formatTimeMs(durationMs)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }

        // Transport Controls
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            FilledTonalIconToggleButton(
                checked = isInfinite,
                onCheckedChange = { onToggleInfiniteLoop() },
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    imageVector = if (isInfinite) Icons.Rounded.AllInclusive else Icons.Rounded.Repeat,
                    contentDescription = "Toggle Infinite Loop",
                )
            }

            FilledTonalIconButton(
                onClick = onPrevious,
                modifier = Modifier.size(54.dp),
            ) {
                Icon(
                    Icons.Rounded.SkipPrevious,
                    contentDescription = "Previous",
                    modifier = Modifier.size(28.dp),
                )
            }

            FilledIconButton(
                onClick = onTogglePlay,
                modifier = Modifier.size(72.dp),
                shape = CircleShape,
                colors = IconButtonDefaults.filledIconButtonColors(
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary,
                ),
            ) {
                Icon(
                    imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                    modifier = Modifier.size(36.dp),
                )
            }

            FilledTonalIconButton(
                onClick = onNext,
                modifier = Modifier.size(54.dp),
            ) {
                Icon(
                    Icons.Rounded.SkipNext,
                    contentDescription = "Next",
                    modifier = Modifier.size(28.dp),
                )
            }

            FilledTonalIconButton(
                onClick = onOpenControls,
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    Icons.Rounded.Tune,
                    contentDescription = stringResource(R.string.cd_open_mixer),
                )
            }
        }

        // Live DSP Status Chips
        FlowRow(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            AssistChip(
                onClick = onOpenControls,
                label = { Text(stringResource(R.string.player_chip_channels, activeVoices, totalVoices)) },
                leadingIcon = {
                    Icon(Icons.Rounded.GraphicEq, contentDescription = null, modifier = Modifier.size(18.dp))
                },
            )
            if (showTempoPitchChip) {
                AssistChip(
                    onClick = onOpenControls,
                    label = {
                        Text(
                            String.format(
                                Locale.US,
                                "%.2fx • %+.1f st",
                                snapshot.config.tempo,
                                snapshot.config.pitchSemitones,
                            ),
                        )
                    },
                    leadingIcon = {
                        Icon(Icons.Rounded.Speed, contentDescription = null, modifier = Modifier.size(18.dp))
                    },
                )
            }
            AssistChip(
                onClick = onOpenControls,
                label = {
                    Text(
                        if (isInfinite) {
                            stringResource(R.string.player_chip_infinite)
                        } else {
                            stringResource(R.string.player_chip_finite, snapshot.config.loopCount, snapshot.config.fadeSecs)
                        },
                    )
                },
                leadingIcon = {
                    Icon(Icons.Rounded.AllInclusive, contentDescription = null, modifier = Modifier.size(18.dp))
                },
            )
            if (activePlaylistName != null) {
                AssistChip(
                    onClick = onOpenActivePlaylist,
                    label = {
                        Text(
                            text = if (activePlaylistPositionText != null) {
                                "$activePlaylistName ($activePlaylistPositionText)"
                            } else {
                                activePlaylistName
                            },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    },
                    leadingIcon = {
                        Icon(
                            Icons.AutoMirrored.Rounded.QueueMusic,
                            contentDescription = null,
                            modifier = Modifier.size(18.dp),
                        )
                    },
                )
                FilterChip(
                    selected = shuffleEnabled,
                    onClick = onToggleShuffle,
                    label = {
                        Text(
                            stringResource(
                                if (shuffleEnabled) R.string.playlist_shuffle_on else R.string.playlist_shuffle_off,
                            ),
                        )
                    },
                    leadingIcon = {
                        Icon(
                            Icons.Rounded.Shuffle,
                            contentDescription = stringResource(R.string.cd_toggle_shuffle),
                            modifier = Modifier.size(18.dp),
                        )
                    },
                )
            }
        }

        Spacer(modifier = Modifier.height(8.dp))
    }

    if (showSubtracksSheet) {
        ModalBottomSheet(onDismissRequest = { showSubtracksSheet = false }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
            ) {
                Text(
                    text = stringResource(R.string.player_subtracks_title, snapshot.subtracks.size),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.Bold,
                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 8.dp),
                )
                LazyColumn(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(320.dp),
                ) {
                    items(snapshot.subtracks) { sub ->
                        val isCurrent = sub.index == snapshot.metadata.trackIndex
                        HoldToPreviewTitleBox(
                            title = "${sub.index + 1}. ${sub.title}",
                            subtitle = snapshot.metadata.game.takeIf { it.isNotBlank() } ?: snapshot.fileName,
                            formatBadge = snapshot.metadata.format,
                            onClick = {
                                onSelectSubtrack(sub.index)
                                showSubtracksSheet = false
                            },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            ListItem(
                                modifier = Modifier.clip(RoundedCornerShape(12.dp)),
                                colors = ListItemDefaults.colors(
                                    containerColor = if (isCurrent) {
                                        MaterialTheme.colorScheme.primaryContainer
                                    } else {
                                        Color.Transparent
                                    },
                                ),
                                headlineContent = {
                                    Text(
                                        text = "${sub.index + 1}. ${sub.title}",
                                        fontWeight = if (isCurrent) FontWeight.Bold else FontWeight.Normal,
                                        color = if (isCurrent) {
                                            MaterialTheme.colorScheme.onPrimaryContainer
                                        } else {
                                            MaterialTheme.colorScheme.onSurface
                                        },
                                    )
                                },
                                trailingContent = {
                                    Text(
                                        text = formatTimeMs(sub.durationMs),
                                        style = MaterialTheme.typography.labelMedium,
                                        color = if (isCurrent) {
                                            MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.78f)
                                        } else {
                                            MaterialTheme.colorScheme.onSurfaceVariant
                                        },
                                    )
                                },
                            )
                        }
                    }
                }
                Spacer(modifier = Modifier.height(16.dp))
            }
        }
    }

    if (showTrackInfoSheet) {
        ModalBottomSheet(onDismissRequest = { showTrackInfoSheet = false }) {
            val m = snapshot.metadata
            val rows = listOfNotNull(
                stringResource(R.string.detail_file) to snapshot.fileName,
                stringResource(R.string.detail_format) to m.format,
                stringResource(R.string.detail_system) to m.system.ifBlank { null },
                stringResource(R.string.detail_title) to m.song.ifBlank { null },
                stringResource(R.string.detail_game) to m.game.ifBlank { null },
                stringResource(R.string.detail_author) to m.author.ifBlank { null },
                stringResource(R.string.detail_copyright) to m.copyright.ifBlank { null },
                stringResource(R.string.detail_comment) to m.comment.ifBlank { null },
                stringResource(R.string.detail_voices) to stringResource(R.string.detail_voices_count, snapshot.voices.size),
                stringResource(R.string.detail_duration) to formatTimeMs(snapshot.effectiveDurationMs),
            ).filter { it.second != null }

            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(
                    text = stringResource(R.string.player_track_details_title),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.Bold,
                )
                HorizontalDivider()
                rows.forEach { (label, value) ->
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(vertical = 4.dp),
                        horizontalArrangement = Arrangement.SpaceBetween,
                    ) {
                        Text(
                            text = label,
                            style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.weight(0.38f),
                        )
                        Text(
                            text = value!!,
                            style = MaterialTheme.typography.bodyMedium,
                            fontWeight = FontWeight.Medium,
                            modifier = Modifier.weight(0.62f),
                        )
                    }
                }
                Spacer(modifier = Modifier.height(20.dp))
            }
        }
    }
}

@Composable
private fun OscilloscopeCanvas(
    isPlaying: Boolean,
    trackKey: String,
    modifier: Modifier = Modifier,
) {
    val lineColor = MaterialTheme.colorScheme.primary
    val guideColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.45f)
    val samples = remember { FloatArray(256) }
    val envPeaks = remember { FloatArray(1) { ScopeAutoGain.MAIN_REST_ENV } }
    val gains = remember { FloatArray(1) { ScopeAutoGain.MAIN_DEFAULT_GAIN } }
    val path = remember { Path() }
    var frameTick by remember { mutableLongStateOf(0L) }

    LaunchedEffect(trackKey) {
        ScopeAutoGain.resetMain(envPeaks, gains)
    }

    LaunchedEffect(isPlaying) {
        if (isPlaying) {
            while (true) {
                withFrameNanos {
                    AudioPlayerController.fillWaveform(samples)
                    ScopeAutoGain.updateMain(samples, samples.size, true, envPeaks, gains)
                    frameTick++
                }
            }
        } else {
            samples.fill(0f)
            ScopeAutoGain.updateMain(samples, 0, false, envPeaks, gains)
            frameTick++
        }
    }

    Canvas(modifier = modifier) {
        if (frameTick < 0L) return@Canvas
        val midY = size.height / 2f
        drawLine(
            color = guideColor,
            start = Offset(0f, midY),
            end = Offset(size.width, midY),
            strokeWidth = 1.5f,
        )

        if (samples.size < 2) return@Canvas
        path.rewind()
        val stepX = size.width / (samples.size - 1).toFloat()
        val amp = if (isPlaying) size.height * 0.47f else size.height * 0.06f
        val gain = gains[0]

        var prevX = 0f
        var prevY = midY - (if (isPlaying) (samples[0] * gain).coerceIn(-1f, 1f) else 0f) * amp
        path.moveTo(prevX, prevY)

        for (i in 1 until samples.size) {
            val x = i * stepX
            val sample = if (isPlaying) (samples[i] * gain).coerceIn(-1f, 1f) else 0f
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
            color = lineColor,
            style = Stroke(
                width = 3.2f,
                cap = StrokeCap.Round,
                join = StrokeJoin.Round,
            ),
        )
    }
}

@Composable
private fun SpectrumCanvas(
    isPlaying: Boolean,
    modifier: Modifier = Modifier,
) {
    val barColor = MaterialTheme.colorScheme.primary
    val peakColor = MaterialTheme.colorScheme.tertiary
    val trackColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val bands = remember { FloatArray(24) }
    var frameTick by remember { mutableLongStateOf(0L) }

    LaunchedEffect(isPlaying) {
        if (isPlaying) {
            while (true) {
                withFrameNanos {
                    AudioPlayerController.fillSpectrum(bands)
                    frameTick++
                }
            }
        } else {
            bands.fill(0f)
            frameTick++
        }
    }

    Canvas(modifier = modifier) {
        if (frameTick < 0L) return@Canvas
        if (bands.isEmpty()) return@Canvas
        val count = bands.size
        val gap = 6f
        val barWidth = ((size.width - gap * (count - 1)) / count.toFloat()).coerceAtLeast(4f)
        val radius = CornerRadius(barWidth / 2f, barWidth / 2f)

        for (i in 0 until count) {
            val x = i * (barWidth + gap)
            drawRoundRect(
                color = trackColor,
                topLeft = Offset(x, 0f),
                size = Size(barWidth, size.height),
                cornerRadius = radius,
            )
            val level = if (isPlaying) bands[i].coerceIn(0.05f, 1f) else 0.06f
            val h = size.height * level
            drawRoundRect(
                color = if (level > 0.75f) peakColor else barColor,
                topLeft = Offset(x, size.height - h),
                size = Size(barWidth, h),
                cornerRadius = radius,
            )
        }
    }
}

/**
 * Returns (positionMs, durationMs) for the seek bar & mini-player progress bar.
 * In Infinite Loop mode, wraps position smoothly around the loop section
 * (intro + loopLength when loop metadata exists, otherwise 0..duration).
 */
fun computeSeekTimeline(snapshot: EngineSnapshot): Pair<Long, Long> {
    val state = computeSeekTimelineState(snapshot)
    return state.positionMs to state.durationMs
}

fun formatTimeMs(ms: Long): String {
    val totalSecs = (ms / 1000L).coerceAtLeast(0L)
    val mins = totalSecs / 60L
    val secs = totalSecs % 60L
    return String.format(Locale.US, "%d:%02d", mins, secs)
}
