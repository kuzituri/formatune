package com.formatune.app.ui.controls

import androidx.compose.foundation.background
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
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.AllInclusive
import androidx.compose.material.icons.rounded.Fullscreen
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Link
import androidx.compose.material.icons.rounded.Refresh
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.Speed
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.audio.EqConfig
import com.formatune.app.audio.LoopMode
import com.formatune.app.audio.VoiceInfo
import java.util.Locale
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ControlsScreen(
    snapshot: EngineSnapshot,
    onToggleMute: (Int) -> Unit,
    onToggleSolo: (Int) -> Unit,
    onResetMixer: () -> Unit,
    onTempoChange: (Double) -> Unit,
    onPitchChange: (Double) -> Unit,
    onLinkChange: (Boolean) -> Unit,
    onResetTempoPitch: () -> Unit,
    onLoopModeChange: (Boolean) -> Unit,
    onLoopCountChange: (Int) -> Unit,
    onDefaultLengthChange: (Int) -> Unit,
    onFadeSecsChange: (Int) -> Unit,
    onStereoDepthChange: (Double) -> Unit,
    onEchoEnabledChange: (Boolean) -> Unit,
    onEqConfigChange: (EqConfig) -> Unit,
    onOpenFullscreenScopes: () -> Unit,
) {
    val cfg = snapshot.config
    val anySolo = snapshot.voices.any { it.solo }
    val isInfinite = cfg.loopMode == LoopMode.INFINITE

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        // 1. Channel Mixer (Mute / Solo)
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
                    verticalArrangement = Arrangement.spacedBy(10.dp),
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
                                Icons.Rounded.GraphicEq,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                            )
                            Text(
                                text = stringResource(R.string.controls_channel_mixer),
                                style = MaterialTheme.typography.titleMedium,
                                fontWeight = FontWeight.SemiBold,
                            )
                            if (anySolo) {
                                Surface(
                                    color = MaterialTheme.colorScheme.tertiaryContainer,
                                    shape = RoundedCornerShape(8.dp),
                                ) {
                                    Text(
                                        text = "SOLO",
                                        style = MaterialTheme.typography.labelSmall,
                                        color = MaterialTheme.colorScheme.onTertiaryContainer,
                                        fontWeight = FontWeight.Bold,
                                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                                    )
                                }
                            }
                        }

                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(2.dp),
                        ) {
                            IconButton(
                                onClick = onOpenFullscreenScopes,
                                modifier = Modifier.size(36.dp),
                            ) {
                                Icon(
                                    Icons.Rounded.Fullscreen,
                                    contentDescription = stringResource(R.string.cd_fullscreen_scopes),
                                    tint = MaterialTheme.colorScheme.primary,
                                )
                            }
                            TextButton(onClick = onResetMixer) {
                                Icon(Icons.Rounded.Refresh, contentDescription = null, modifier = Modifier.size(16.dp))
                                Spacer(modifier = Modifier.size(4.dp))
                                Text(stringResource(R.string.btn_reset))
                            }
                        }
                    }

                    if (snapshot.voices.isEmpty()) {
                        Text(
                            text = stringResource(R.string.controls_mixer_empty),
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        snapshot.voices.forEachIndexed { idx, voice ->
                            VoiceRow(
                                voice = voice,
                                onToggleMute = { onToggleMute(voice.index) },
                                onToggleSolo = { onToggleSolo(voice.index) },
                            )
                            if (idx < snapshot.voices.lastIndex) {
                                HorizontalDivider(
                                    color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
                                )
                            }
                        }
                    }
                }
            }
        }

        // 2. Tempo & Pitch Control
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
                            ) { Text("-1 st") }
                            FilledTonalButton(
                                onClick = { onPitchChange(0.0) },
                                modifier = Modifier.weight(1f),
                            ) { Text("0 st") }
                            OutlinedButton(
                                onClick = { onPitchChange((cfg.pitchSemitones + 1.0).coerceAtMost(12.0)) },
                                modifier = Modifier.weight(1f),
                            ) { Text("+1 st") }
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

                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))

                    // Hardware Echo / Reverb (SNES SPC / PS1-PS2 SPU)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        Column(modifier = Modifier.weight(1f)) {
                            Text(
                                text = stringResource(R.string.controls_hardware_echo),
                                style = MaterialTheme.typography.bodyMedium,
                                fontWeight = FontWeight.Medium,
                            )
                            Text(
                                text = stringResource(R.string.controls_hardware_echo_desc),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                        }
                        Switch(
                            checked = cfg.echoEnabled,
                            onCheckedChange = onEchoEnabledChange,
                        )
                    }
                }
            }
        }

        // 3. 10-Band Graphic Equalizer (32 Hz - 16 kHz)
        item {
            EqualizerCard(
                eq = cfg.eq.normalized(),
                onEqConfigChange = onEqConfigChange,
            )
        }

        // 4. Loop & Fade Control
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
                            label = { Text(stringResource(R.string.controls_loop_finite)) },
                        )
                        SegmentedButton(
                            selected = isInfinite,
                            onClick = { onLoopModeChange(true) },
                            shape = SegmentedButtonDefaults.itemShape(index = 1, count = 2),
                            icon = { Icon(Icons.Rounded.AllInclusive, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            label = { Text(stringResource(R.string.controls_loop_infinite)) },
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

        item { Spacer(modifier = Modifier.height(12.dp)) }
    }
}

@Composable
private fun VoiceRow(
    voice: VoiceInfo,
    onToggleMute: () -> Unit,
    onToggleSolo: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        Box(
            modifier = Modifier
                .size(10.dp)
                .clip(CircleShape)
                .background(
                    if (voice.active) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.outlineVariant
                    },
                ),
        )

        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = voice.name,
                style = MaterialTheme.typography.bodyLarge,
                fontWeight = if (voice.active) FontWeight.Medium else FontWeight.Normal,
                color = if (voice.active) {
                    MaterialTheme.colorScheme.onSurface
                } else {
                    MaterialTheme.colorScheme.onSurfaceVariant
                },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = "CH ${voice.index + 1}",
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }

        // Mute button
        FilledTonalButton(
            onClick = onToggleMute,
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 6.dp),
            shape = RoundedCornerShape(10.dp),
            colors = if (voice.muted) {
                ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.errorContainer,
                    contentColor = MaterialTheme.colorScheme.onErrorContainer,
                )
            } else {
                ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
        ) {
            Text("M", fontWeight = FontWeight.Bold)
        }

        // Solo button
        FilledTonalButton(
            onClick = onToggleSolo,
            contentPadding = PaddingValues(horizontal = 14.dp, vertical = 6.dp),
            shape = RoundedCornerShape(10.dp),
            colors = if (voice.solo) {
                ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.tertiaryContainer,
                    contentColor = MaterialTheme.colorScheme.onTertiaryContainer,
                )
            } else {
                ButtonDefaults.filledTonalButtonColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
        ) {
            Text("S", fontWeight = FontWeight.Bold)
        }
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
                    Column {
                        Text(
                            text = stringResource(R.string.controls_eq_title),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = stringResource(R.string.controls_eq_subtitle),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    TextButton(
                        onClick = {
                            onEqConfigChange(eq.copy(gainsDb = List(10) { 0f }))
                        },
                    ) {
                        Icon(
                            Icons.Rounded.Refresh,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp),
                        )
                        Spacer(modifier = Modifier.size(4.dp))
                        Text(stringResource(R.string.btn_reset))
                    }
                    Switch(
                        checked = eq.enabled,
                        onCheckedChange = { enabled ->
                            onEqConfigChange(eq.copy(enabled = enabled))
                        },
                    )
                }
            }

            // Preset Chips
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                EQ_PRESETS.forEach { preset ->
                    val matches = eq.gainsDb.size == preset.gainsDb.size &&
                        eq.gainsDb.indices.all { i ->
                            kotlin.math.abs(eq.gainsDb[i] - preset.gainsDb[i]) < 0.05f
                        }
                    FilterChip(
                        selected = eq.enabled && matches,
                        onClick = {
                            val isFlatPreset = preset.gainsDb.all { kotlin.math.abs(it) < 0.01f }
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

            // 10 Band Sliders (32Hz .. 16kHz)
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                EqConfig.BAND_FREQUENCIES_HZ.forEachIndexed { idx, freqHz ->
                    val gain = eq.gainsDb.getOrElse(idx) { 0f }.coerceIn(-12f, 12f)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = EqConfig.formatBandLabel(freqHz),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.Medium,
                            color = if (eq.enabled) {
                                MaterialTheme.colorScheme.onSurface
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            modifier = Modifier.width(46.dp),
                        )
                        Slider(
                            value = gain,
                            enabled = eq.enabled,
                            onValueChange = { raw ->
                                val snapped = (raw * 2f).roundToInt() / 2f
                                val updated = eq.gainsDb.toMutableList()
                                while (updated.size < 10) updated.add(0f)
                                updated[idx] = snapped.coerceIn(-12f, 12f)
                                onEqConfigChange(eq.copy(gainsDb = updated))
                            },
                            valueRange = -12f..12f,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            text = String.format(Locale.US, "%+.1fdB", gain),
                            style = MaterialTheme.typography.labelSmall,
                            fontWeight = if (eq.enabled && kotlin.math.abs(gain) >= 0.1f) {
                                FontWeight.Bold
                            } else {
                                FontWeight.Normal
                            },
                            color = if (eq.enabled && kotlin.math.abs(gain) >= 0.1f) {
                                MaterialTheme.colorScheme.primary
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            modifier = Modifier.width(50.dp),
                        )
                    }
                }
            }
        }
    }
}