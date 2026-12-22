package com.formatune.app.ui.settings

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.DecoderSettings
import com.formatune.app.audio.EngineSnapshot
import kotlin.math.roundToInt

@Composable
internal fun FormatVolumeRow(
    formatKey: String,
    volume: Float,
    onVolumeChange: (Float) -> Unit,
    labelOverride: String? = null,
) {
    val clamped = volume.coerceIn(0f, 2f)
    val percent = (clamped * 100f).roundToInt()
    val isCustomized = percent != 100
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = labelOverride ?: formatKey,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = if (isCustomized) FontWeight.SemiBold else FontWeight.Medium,
                color = if (isCustomized) {
                    MaterialTheme.colorScheme.primary
                } else {
                    MaterialTheme.colorScheme.onSurface
                },
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (isCustomized) {
                    TextButton(
                        onClick = { onVolumeChange(1.0f) },
                        modifier = Modifier.padding(0.dp),
                    ) {
                        Text("100%", style = MaterialTheme.typography.labelSmall)
                    }
                }
                Text(
                    text = "$percent%",
                    style = MaterialTheme.typography.labelMedium,
                    color = if (isCustomized) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        Slider(
            value = clamped,
            onValueChange = { raw ->
                val snapped = (raw * 20f).roundToInt() / 20f
                onVolumeChange(snapped.coerceIn(0f, 2f))
            },
            valueRange = 0f..2f,
        )
    }
}

@Composable
internal fun FormatVolumeSettingsContent(
    snapshot: EngineSnapshot,
    onUpdateDecoderSettings: (DecoderSettings) -> Unit,
    modifier: Modifier = Modifier,
) {
    val ds = snapshot.config.decoderSettings
    var formatSearch by rememberSaveable { mutableStateOf("") }
    var addedCustomFormats by rememberSaveable { mutableStateOf(listOf<String>()) }

    val presetFormats = linkedSetOf<String>().apply {
        DecoderPluginId.entries.forEach { plugin -> addAll(plugin.formats) }
    }
    val allFormats = linkedSetOf<String>().apply {
        addAll(ds.formatVolumes.keys.map { it.uppercase() }.sorted())
        addAll(addedCustomFormats)
        addAll(presetFormats)
    }.toList()

    val trimmedQuery = formatSearch.trim().trimStart('.').uppercase()
    val filteredFormats = if (trimmedQuery.isEmpty()) {
        allFormats
    } else {
        allFormats.filter { it.contains(trimmedQuery) }
    }
    val canAddCustom = trimmedQuery.length in 1..12 &&
        trimmedQuery.all { it.isLetterOrDigit() || it == '_' || it == '-' } &&
        !allFormats.contains(trimmedQuery)

    val currentFormat = snapshot.metadata.format.trim().uppercase()
        .takeIf { it.isNotEmpty() && it != "DEMO" }

    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = stringResource(R.string.settings_format_volume_note),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 4.dp),
        )

        if (currentFormat != null) {
            ElevatedCard(
                shape = RoundedCornerShape(20.dp),
                colors = CardDefaults.elevatedCardColors(
                    containerColor = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.45f),
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    FormatVolumeRow(
                        formatKey = currentFormat,
                        labelOverride = stringResource(R.string.settings_format_volume_now_playing, currentFormat),
                        volume = ds.volumeForFormat(currentFormat),
                        onVolumeChange = { newVol ->
                            onUpdateDecoderSettings(ds.withFormatVolume(currentFormat, newVol))
                        },
                    )
                }
            }
        }

        OutlinedTextField(
            value = formatSearch,
            onValueChange = { formatSearch = it },
            singleLine = true,
            shape = RoundedCornerShape(16.dp),
            leadingIcon = {
                Icon(
                    imageVector = Icons.Rounded.Search,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
            trailingIcon = {
                if (formatSearch.isNotEmpty()) {
                    IconButton(onClick = { formatSearch = "" }) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = stringResource(R.string.cd_clear_search),
                        )
                    }
                }
            },
            placeholder = {
                Text(
                    text = stringResource(R.string.settings_format_volume_search_placeholder),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            modifier = Modifier.fillMaxWidth(),
        )

        if (ds.formatVolumes.isNotEmpty()) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
            ) {
                TextButton(
                    onClick = {
                        onUpdateDecoderSettings(ds.copy(formatVolumes = emptyMap()))
                    },
                ) {
                    Text(stringResource(R.string.settings_format_volume_reset_all))
                }
            }
        }

        if (canAddCustom) {
            FilledTonalButton(
                onClick = {
                    addedCustomFormats = listOf(trimmedQuery) + addedCustomFormats
                    onUpdateDecoderSettings(ds.withFormatVolume(trimmedQuery, 1.0f))
                    formatSearch = trimmedQuery
                },
                shape = RoundedCornerShape(14.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Add,
                    contentDescription = null,
                    modifier = Modifier.size(18.dp),
                )
                Text(
                    text = stringResource(R.string.settings_format_volume_add_custom, trimmedQuery),
                    modifier = Modifier.padding(start = 6.dp),
                )
            }
        }

        if (filteredFormats.isEmpty()) {
            Text(
                text = stringResource(R.string.settings_format_volume_no_results),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(vertical = 12.dp, horizontal = 4.dp),
            )
        } else {
            ElevatedCard(
                shape = RoundedCornerShape(20.dp),
                colors = CardDefaults.elevatedCardColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    filteredFormats.forEachIndexed { idx, fmt ->
                        FormatVolumeRow(
                            formatKey = fmt,
                            volume = ds.volumeForFormat(fmt),
                            onVolumeChange = { newVol ->
                                onUpdateDecoderSettings(ds.withFormatVolume(fmt, newVol))
                            },
                        )
                        if (idx < filteredFormats.lastIndex) {
                            HorizontalDivider(
                                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.35f),
                            )
                        }
                    }
                }
            }
        }
    }
}

