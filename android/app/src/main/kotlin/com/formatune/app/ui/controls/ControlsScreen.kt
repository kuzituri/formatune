package com.formatune.app.ui.controls

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.sp
import kotlin.math.abs
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.ControlsVisibility
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.audio.EqConfig
import com.formatune.app.audio.LoopMode
import java.util.Locale
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ControlsScreen(
    snapshot: EngineSnapshot,
    visibility: ControlsVisibility,
    onTempoChange: (Double) -> Unit,
    onPitchChange: (Double) -> Unit,
    onLinkChange: (Boolean) -> Unit,
    onResetTempoPitch: () -> Unit,
    onLoopModeChange: (Boolean) -> Unit,
    onLoopCountChange: (Int) -> Unit,
    onDefaultLengthChange: (Int) -> Unit,
    onFadeSecsChange: (Int) -> Unit,
    onStereoDepthChange: (Double) -> Unit,
    onEqConfigChange: (EqConfig) -> Unit,
) {
    val cfg = snapshot.config
    val isInfinite = cfg.loopMode == LoopMode.INFINITE

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // 1. 10-Band Graphic Equalizer (32 Hz - 16 kHz, vertical faders)
        if (visibility.showEq) {
            item {
                EqualizerCard(
                    eq = cfg.eq.normalized(),
                    onEqConfigChange = onEqConfigChange,
                )
            }
        }

        // 2. Tempo & Pitch Control
        if (visibility.showTempoPitch) {
        item {
            ElevatedCard(
                shape = RoundedCornerShape(24.dp),
                colors = CardDefaults.elevatedCardColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            Icon(
                                Icons.Rounded.Speed,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                            )
                            Text(
                                text = stringResource(R.string.controls_tempo_pitch),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                        }
                        TextButton(onClick = onResetTempoPitch) {
                            Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                            Spacer(modifier = Modifier.size(4.dp))
                            Text(stringResource(R.string.btn_reset))
                        }
                    }

                    // Link Tempo & Pitch toggle
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.weight(1f),
                        ) {
                            Icon(
                                Icons.Rounded.Link,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(20.dp),
                            )
                            Column {
                                Text(
                                    text = stringResource(R.string.controls_link_tempo_pitch),
                                    style = MaterialTheme.typography.bodyMedium,
                                    fontWeight = FontWeight.Medium,
                                )
                                Text(
                                    text = stringResource(
                                        if (cfg.linkTempoPitch) R.string.controls_link_on_desc
                                        else R.string.controls_link_off_desc
                                    ),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                        Switch(
                            checked = cfg.linkTempoPitch,
                            onCheckedChange = onLinkChange,
                        )
                    }

                    // Tempo Slider
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(stringResource(R.string.controls_tempo), style = MaterialTheme.typography.labelLarge)
                            Text(
                                text = String.format(Locale.US, "%.2fx", cfg.tempo),
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                        Slider(
                            value = cfg.tempo.toFloat().coerceIn(0.25f, 2.0f),
                            onValueChange = { raw ->
                                val snapped = (raw * 20f).roundToInt() / 20.0
                                onTempoChange(snapped)
                            },
                            valueRange = 0.25f..2.0f,
                        )
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(6.dp),
                            verticalArrangement = Arrangement.spacedBy(4.dp),
                        ) {
                            listOf(0.5, 0.75, 1.0, 1.25, 1.5, 2.0).forEach { preset ->
                                FilterChip(
                                    selected = kotlin.math.abs(cfg.tempo - preset) < 0.02,
                                    onClick = { onTempoChange(preset) },
                                    label = { Text("${preset}x") },
                                )
                            }
                        }
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

                    // Pitch Slider
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(stringResource(R.string.controls_pitch), style = MaterialTheme.typography.labelLarge)
                            Text(
                                text = stringResource(R.string.controls_semitones, cfg.pitchSemitones),
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                        Slider(
                            value = cfg.pitchSemitones.toFloat().coerceIn(-12f, 12f),
                            onValueChange = { raw ->
                                val snapped = (raw * 2f).roundToInt() / 2.0
                                onPitchChange(snapped)
                            },
                            valueRange = -12f..12f,
                        )
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            OutlinedButton(
                                onClick = { onPitchChange((cfg.pitchSemitones - 1.0).coerceAtLeast(-12.0)) },
                                modifier = Modifier.weight(1f),
                            ) { Text("-1 st", maxLines = 1, softWrap = false) }
                            FilledTonalButton(
                                onClick = { onPitchChange(0.0) },
                                modifier = Modifier.weight(1f),
                            ) { Text("0 st", maxLines = 1, softWrap = false) }
                            OutlinedButton(
                                onClick = { onPitchChange((cfg.pitchSemitones + 1.0).coerceAtMost(12.0)) },
                                modifier = Modifier.weight(1f),
                            ) { Text("+1 st", maxLines = 1, softWrap = false) }
                        }
                    }

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

                    // Stereo Separation Depth
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(stringResource(R.string.controls_stereo_separation), style = MaterialTheme.typography.labelLarge)
                            Text(
                                text = "${(cfg.stereoDepth * 100).roundToInt()}%",
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        Slider(
                            value = cfg.stereoDepth.toFloat().coerceIn(0f, 1f),
                            onValueChange = { onStereoDepthChange(it.toDouble()) },
                            valueRange = 0f..1f,
                        )
                    }
                }
            }
        }
        }

        // 3. Loop & Fade Control
        if (visibility.showLoopFade) {
        item {
            ElevatedCard(
                shape = RoundedCornerShape(24.dp),
                colors = CardDefaults.elevatedCardColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(14.dp),
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            Icons.Rounded.AllInclusive,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Text(
                            text = stringResource(R.string.controls_loop_fade),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                    }

                    // Loop Mode Segmented Button
                    SingleChoiceSegmentedButtonRow(modifier = Modifier.fillMaxWidth()) {
                        SegmentedButton(
                            selected = !isInfinite,
                            onClick = { onLoopModeChange(false) },
                            shape = SegmentedButtonDefaults.itemShape(index = 0, count = 2),
                            icon = { Icon(Icons.Rounded.Repeat, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            label = { Text(stringResource(R.string.controls_loop_finite), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis) },
                        )
                        SegmentedButton(
                            selected = isInfinite,
                            onClick = { onLoopModeChange(true) },
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                            icon = { Icon(Icons.Rounded.AllInclusive, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            label = { Text(stringResource(R.string.controls_loop_infinite), maxLines = 1, softWrap = false, overflow = TextOverflow.Ellipsis) },
                        )
                    }

                    // Loop Count Chips
                    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        Text(
                            text = stringResource(R.string.controls_loop_count),
                            style = MaterialTheme.typography.labelLarge,
                        )
                        FlowRow(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            listOf(1, 2, 3, 4, 5).forEach { count ->
                                FilterChip(
                                    selected = cfg.loopCount == count,
                                    enabled = !isInfinite,
                                    onClick = { onLoopCountChange(count) },
                                    label = { Text("${count}x") },
                                )
                            }
                        }
                    }

                    // Fade-out duration
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(stringResource(R.string.controls_fade_duration), style = MaterialTheme.typography.labelLarge)
                            Text(
                                text = if (cfg.fadeSecs == 0) stringResource(R.string.label_off) else "${cfg.fadeSecs}s",
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                        Slider(
                            value = cfg.fadeSecs.toFloat().coerceIn(0f, 20f),
                            enabled = !isInfinite,
                            onValueChange = { onFadeSecsChange(it.roundToInt()) },
                            valueRange = 0f..20f,
                            steps = 19,
                        )
                    }

                    // Default track duration (fallback for NSF/GBS without length metadata)
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(stringResource(R.string.controls_default_length), style = MaterialTheme.typography.labelLarge)
                            Text(
                                text = "${cfg.defaultLengthSecs}s",
                                style = MaterialTheme.typography.labelLarge,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.Bold,
                            )
                        }
                        Slider(
                            value = cfg.defaultLengthSecs.toFloat().coerceIn(30f, 300f),
                            enabled = !isInfinite,
                            onValueChange = { raw ->
                                val step10 = (raw / 10f).roundToInt() * 10
                                onDefaultLengthChange(step10.coerceIn(30, 300))
                            },
                            valueRange = 30f..300f,
                        )
                    }
                }
            }
        }

        }

        if (!visibility.showEq && !visibility.showTempoPitch && !visibility.showLoopFade) {
            item {
                ElevatedCard(
                    shape = RoundedCornerShape(24.dp),
                    colors = CardDefaults.elevatedCardColors(
                        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = stringResource(R.string.controls_all_hidden),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(20.dp),
                    )
                }
            }
        }

        item { Spacer(modifier = Modifier.height(12.dp)) }
    }
}

private data class EqPreset(
    val labelRes: Int,
    val gainsDb: List<Float>,
)

private val EQ_PRESETS = listOf(
    EqPreset(R.string.controls_eq_preset_flat, listOf(0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0f)),
    EqPreset(R.string.controls_eq_preset_bass, listOf(6f, 5f, 4f, 2f, 0f, 0f, 0f, 0f, 0f, 0f)),
    EqPreset(R.string.controls_eq_preset_vocal, listOf(-2f, -1f, 0f, 2f, 4f, 4f, 3f, 1f, 0f, -1f)),
    EqPreset(R.string.controls_eq_preset_treble, listOf(0f, 0f, 0f, 0f, 0f, 1f, 2f, 4f, 5f, 6f)),
    EqPreset(R.string.controls_eq_preset_vshape, listOf(5f, 4f, 2f, 0f, -2f, -2f, 0f, 2f, 4f, 5f)),
)

private val EQ_COMPACT_LABELS = listOf("32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k")

private fun formatCompactDb(gain: Float): String {
    val rounded = (gain * 2f).roundToInt() / 2f
    return when {
        abs(rounded) < 0.05f -> "0"
        rounded == rounded.toInt().toFloat() -> String.format(Locale.US, "%+d", rounded.toInt())
        else -> String.format(Locale.US, "%+.1f", rounded)
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun EqualizerCard(
    eq: EqConfig,
    onEqConfigChange: (EqConfig) -> Unit,
) {
    ElevatedCard(
        shape = RoundedCornerShape(24.dp),
        colors = CardDefaults.elevatedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                        modifier = Modifier.weight(1f),
                    ) {
                        Icon(
                            Icons.Rounded.Tune,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                        )
                        Text(
                            text = stringResource(R.string.controls_eq_title),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(2.dp),
                    ) {
                        IconButton(
                            onClick = { onEqConfigChange(eq.copy(gainsDb = List(10) { 0f })) },
                            modifier = Modifier.size(36.dp),
                        ) {
                            Icon(
                                Icons.Rounded.Refresh,
                                contentDescription = stringResource(R.string.btn_reset),
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        Switch(
                            checked = eq.enabled,
                            onCheckedChange = { enabled -> onEqConfigChange(eq.copy(enabled = enabled)) },
                        )
                    }
                }
                Text(
                    text = stringResource(R.string.controls_eq_subtitle),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                EQ_PRESETS.forEach { preset ->
                    val matches = eq.gainsDb.size == preset.gainsDb.size &&
                        eq.gainsDb.indices.all { i -> abs(eq.gainsDb[i] - preset.gainsDb[i]) < 0.05f }
                    FilterChip(
                        selected = eq.enabled && matches,
                        onClick = {
                            val isFlatPreset = preset.gainsDb.all { abs(it) < 0.01f }
                            onEqConfigChange(
                                eq.copy(
                                    enabled = if (isFlatPreset) eq.enabled else true,
                                    gainsDb = preset.gainsDb,
                                ),
                            )
                        },
                        label = { Text(stringResource(preset.labelRes)) },
                    )
                }
            }

            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 4.dp, bottom = 2.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                EqConfig.BAND_FREQUENCIES_HZ.indices.forEach { idx ->
                    val gain = eq.gainsDb.getOrElse(idx) { 0f }.coerceIn(-12f, 12f)
                    Column(
                        modifier = Modifier.weight(1f),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = formatCompactDb(gain),
                            fontSize = 9.5.sp,
                            lineHeight = 12.sp,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Visible,
                            textAlign = TextAlign.Center,
                            fontWeight = if (eq.enabled && abs(gain) >= 0.1f) FontWeight.Bold else FontWeight.Normal,
                            color = if (eq.enabled && abs(gain) >= 0.1f) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )

                        VerticalEqFader(
                            value = gain,
                            enabled = eq.enabled,
                            onValueChange = { snapped ->
                                val updated = eq.gainsDb.toMutableList()
                                while (updated.size < 10) updated.add(0f)
                                updated[idx] = snapped.coerceIn(-12f, 12f)
                                onEqConfigChange(eq.copy(gainsDb = updated))
                            },
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(168.dp),
                        )

                        Text(
                            text = EQ_COMPACT_LABELS[idx],
                            fontSize = 9.5.sp,
                            lineHeight = 12.sp,
                            maxLines = 1,
                            softWrap = false,
                            overflow = TextOverflow.Visible,
                            textAlign = TextAlign.Center,
                            fontWeight = FontWeight.Medium,
                            color = if (eq.enabled) {
                                MaterialTheme.colorScheme.onSurface
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
                            },
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun VerticalEqFader(
    value: Float,
    enabled: Boolean,
    onValueChange: (Float) -> Unit,
    modifier: Modifier = Modifier,
) {
    val activeColor = if (enabled) {
        MaterialTheme.colorScheme.primary
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f)
    }
    val trackColor = MaterialTheme.colorScheme.surfaceContainerHighest
    val zeroTickColor = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.85f)
    val thumbStrokeColor = MaterialTheme.colorScheme.surfaceContainerLow

    val latestEnabled by rememberUpdatedState(enabled)
    val latestOnValueChange by rememberUpdatedState(onValueChange)

    Canvas(
        modifier = modifier.pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                if (!latestEnabled) return@awaitEachGesture
                val thumbPad = 10.dp.toPx()
                val usableHeight = (size.height - thumbPad * 2f).coerceAtLeast(1f)

                fun emitForY(y: Float) {
                    val norm = ((y - thumbPad) / usableHeight).coerceIn(0f, 1f)
                    val rawDb = 12f - norm * 24f
                    val snapped = (rawDb * 2f).roundToInt() / 2f
                    latestOnValueChange(snapped.coerceIn(-12f, 12f))
                }

                down.consume()
                emitForY(down.position.y)

                while (true) {
                    val event = awaitPointerEvent()
                    val change = event.changes.firstOrNull { it.id == down.id } ?: break
                    if (!change.pressed) {
                        change.consume()
                        break
                    }
                    change.consume()
                    emitForY(change.position.y)
                }
            }
        },
    ) {
        val centerX = size.width / 2f
        val thumbRadius = 7.5.dp.toPx()
        val trackWidth = 4.dp.toPx()
        val topY = thumbRadius + 2.dp.toPx()
        val bottomY = size.height - thumbRadius - 2.dp.toPx()
        val trackHeight = (bottomY - topY).coerceAtLeast(1f)
        val midY = topY + trackHeight / 2f

        drawRoundRect(
            color = trackColor,
            topLeft = Offset(centerX - trackWidth / 2f, topY),
            size = Size(trackWidth, trackHeight),
            cornerRadius = CornerRadius(trackWidth / 2f, trackWidth / 2f),
        )

        drawLine(
            color = zeroTickColor,
            start = Offset(centerX - 7.dp.toPx(), midY),
            end = Offset(centerX + 7.dp.toPx(), midY),
            strokeWidth = 1.dp.toPx(),
        )

        val norm = ((12f - value.coerceIn(-12f, 12f)) / 24f).coerceIn(0f, 1f)
        val thumbY = topY + norm * trackHeight

        val fillTop = minOf(midY, thumbY)
        val fillHeight = abs(thumbY - midY)
        if (fillHeight > 0.5f) {
            drawRoundRect(
                color = activeColor,
                topLeft = Offset(centerX - trackWidth / 2f, fillTop),
                size = Size(trackWidth, fillHeight),
                cornerRadius = CornerRadius(trackWidth / 2f, trackWidth / 2f),
            )
        }

        drawCircle(
            color = thumbStrokeColor,
            radius = thumbRadius + 1.5.dp.toPx(),
            center = Offset(centerX, thumbY),
        )
        drawCircle(
            color = activeColor,
            radius = thumbRadius,
            center = Offset(centerX, thumbY),
        )
    }
}