package com.formatune.app.ui.settings

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Piano
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.audio.ControlsVisibility
import com.formatune.app.audio.DecoderSettings
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.ui.theme.AppThemeMode
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun SettingsScreen(
    snapshot: EngineSnapshot,
    themeMode: AppThemeMode,
    languageMode: AppLanguageMode,
    controlsVisibility: ControlsVisibility,
    onClose: () -> Unit,
    onThemeModeChange: (AppThemeMode) -> Unit,
    onLanguageModeChange: (AppLanguageMode) -> Unit,
    onUpdateControlsVisibility: (ControlsVisibility) -> Unit,
    onUpdateDecoderSettings: (DecoderSettings) -> Unit,
    onOpenBiosPicker: () -> Unit,
    onOpenSoundFontPicker: () -> Unit,
) {
    var selectedPluginName by rememberSaveable { mutableStateOf<String?>(null) }
    var showDspDisplayPage by rememberSaveable { mutableStateOf(false) }
    var showFormatVolumePage by rememberSaveable { mutableStateOf(false) }
    var searchQuery by rememberSaveable { mutableStateOf("") }
    val selectedPlugin = selectedPluginName?.let { name ->
        DecoderPluginId.entries.firstOrNull { it.name == name }
    }

    fun navigateBack() {
        when {
            selectedPlugin != null -> selectedPluginName = null
            showFormatVolumePage -> showFormatVolumePage = false
            showDspDisplayPage -> showDspDisplayPage = false
            else -> onClose()
        }
    }

    BackHandler { navigateBack() }

    Scaffold(
        topBar = {
            TopAppBar(
                navigationIcon = {
                    IconButton(onClick = { navigateBack() }) {
                        Icon(
                            imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                            contentDescription = stringResource(R.string.cd_back),
                        )
                    }
                },
                title = {
                    Text(
                        text = when {
                            selectedPlugin != null -> stringResource(selectedPlugin.titleRes)
                            showFormatVolumePage -> stringResource(R.string.settings_format_volume_header)
                            showDspDisplayPage -> stringResource(R.string.settings_controls_visibility_header)
                            else -> stringResource(R.string.settings_title)
                        },
                        fontWeight = FontWeight.SemiBold,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            )
        },
        modifier = Modifier.fillMaxSize(),
    ) { innerPadding ->
        when {
            selectedPlugin != null -> {
                PluginDetailContent(
                    plugin = selectedPlugin,
                    snapshot = snapshot,
                    onUpdateDecoderSettings = onUpdateDecoderSettings,
                    onOpenBiosPicker = onOpenBiosPicker,
                    onOpenSoundFontPicker = onOpenSoundFontPicker,
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                )
            }
            showFormatVolumePage -> {
                FormatVolumeSettingsContent(
                    snapshot = snapshot,
                    onUpdateDecoderSettings = onUpdateDecoderSettings,
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                )
            }
            showDspDisplayPage -> {
                DspDisplaySettingsContent(
                    controlsVisibility = controlsVisibility,
                    onUpdateControlsVisibility = onUpdateControlsVisibility,
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                )
            }
            else -> {
                SettingsOverviewContent(
                    snapshot = snapshot,
                    themeMode = themeMode,
                    languageMode = languageMode,
                    controlsVisibility = controlsVisibility,
                    searchQuery = searchQuery,
                    onSearchQueryChange = { searchQuery = it },
                    onThemeModeChange = onThemeModeChange,
                    onLanguageModeChange = onLanguageModeChange,
                    onOpenDspDisplaySettings = { showDspDisplayPage = true },
                    onOpenFormatVolumeSettings = { showFormatVolumePage = true },
                    onSelectPlugin = { selectedPluginName = it.name },
                    modifier = Modifier
                        .fillMaxSize()
                        .padding(innerPadding),
                )
            }
        }
    }
}
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SettingsOverviewContent(
    snapshot: EngineSnapshot,
    themeMode: AppThemeMode,
    languageMode: AppLanguageMode,
    controlsVisibility: ControlsVisibility,
    searchQuery: String,
    onSearchQueryChange: (String) -> Unit,
    onThemeModeChange: (AppThemeMode) -> Unit,
    onLanguageModeChange: (AppLanguageMode) -> Unit,
    onOpenDspDisplaySettings: () -> Unit,
    onOpenFormatVolumeSettings: () -> Unit,
    onSelectPlugin: (DecoderPluginId) -> Unit,
    modifier: Modifier = Modifier,
) {
    val ds = snapshot.config.decoderSettings
    val trimmedQuery = searchQuery.trim().lowercase()
    val queryTokens = if (trimmedQuery.isEmpty()) emptyList() else trimmedQuery.split(Regex("\\s+")).filter { it.isNotEmpty() }

    val pluginTitles = DecoderPluginId.entries.associateWith { stringResource(it.titleRes) }
    val filteredPlugins = DecoderPluginId.entries.filter { plugin ->
        if (queryTokens.isEmpty()) {
            true
        } else {
            val haystack = "${pluginTitles[plugin].orEmpty()} ${plugin.formatsSubtitle} ${plugin.searchKeywords}".lowercase()
            queryTokens.all { token -> haystack.contains(token) }
        }
    }

    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        // Appearance / Theme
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
                Text(
                    text = stringResource(R.string.settings_appearance_header),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = stringResource(R.string.settings_theme_desc),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    listOf(
                        AppThemeMode.SYSTEM to R.string.settings_theme_system,
                        AppThemeMode.LIGHT to R.string.settings_theme_light,
                        AppThemeMode.DARK to R.string.settings_theme_dark,
                    ).forEach { (mode, labelRes) ->
                        FilterChip(
                            selected = themeMode == mode,
                            onClick = { onThemeModeChange(mode) },
                            label = { Text(stringResource(labelRes), maxLines = 1, softWrap = false) },
                        )
                    }
                }
            }
        }

        // Language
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
                Text(
                    text = stringResource(R.string.settings_language_header),
                    style = MaterialTheme.typography.titleMedium,
                    fontWeight = FontWeight.SemiBold,
                )
                Text(
                    text = stringResource(R.string.settings_language_desc),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    listOf(
                        AppLanguageMode.SYSTEM to R.string.settings_language_system,
                        AppLanguageMode.JAPANESE to R.string.settings_language_japanese,
                        AppLanguageMode.ENGLISH to R.string.settings_language_english,
                    ).forEach { (mode, labelRes) ->
                        FilterChip(
                            selected = languageMode == mode,
                            onClick = { onLanguageModeChange(mode) },
                            label = { Text(stringResource(labelRes), maxLines = 1, softWrap = false) },
                        )
                    }
                }
            }
        }

        // DSP & EQ Display Settings menu item (opens dedicated page)
        val enabledDspPanels = listOf(
            controlsVisibility.showEq,
            controlsVisibility.showTempoPitch,
            controlsVisibility.showLoopFade,
        ).count { it }
        ElevatedCard(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            ),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onOpenDspDisplaySettings)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Tune,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(22.dp),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.settings_controls_visibility_header),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = stringResource(R.string.settings_controls_visibility_desc),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = "$enabledDspPanels/3",
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                )
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
        }

        // Per-Format Volume menu item (opens dedicated page)
        val customizedFormatCount = ds.formatVolumes.size
        ElevatedCard(
            shape = RoundedCornerShape(20.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
            ),
            modifier = Modifier.fillMaxWidth(),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onOpenFormatVolumeSettings)
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.VolumeUp,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(22.dp),
                )
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = stringResource(R.string.settings_format_volume_header),
                        style = MaterialTheme.typography.titleSmall,
                        fontWeight = FontWeight.SemiBold,
                    )
                    Text(
                        text = stringResource(R.string.settings_format_volume_desc),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = if (customizedFormatCount > 0) {
                        stringResource(R.string.settings_format_volume_customized_count, customizedFormatCount)
                    } else {
                        stringResource(R.string.settings_format_volume_default_badge)
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = if (customizedFormatCount > 0) {
                        MaterialTheme.colorScheme.primary
                    } else {
                        MaterialTheme.colorScheme.onSurfaceVariant
                    },
                    fontWeight = FontWeight.SemiBold,
                )
                Icon(
                    imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
        }

        Text(
            text = stringResource(R.string.settings_plugins_section),
            style = MaterialTheme.typography.titleSmall,
            color = MaterialTheme.colorScheme.primary,
            fontWeight = FontWeight.SemiBold,
            modifier = Modifier.padding(top = 4.dp, start = 4.dp),
        )

        // Plugin & Format Search Box
        OutlinedTextField(
            value = searchQuery,
            onValueChange = onSearchQueryChange,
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
                if (searchQuery.isNotEmpty()) {
                    IconButton(onClick = { onSearchQueryChange("") }) {
                        Icon(
                            imageVector = Icons.Rounded.Close,
                            contentDescription = stringResource(R.string.cd_clear_search),
                        )
                    }
                }
            },
            placeholder = {
                Text(
                    text = stringResource(R.string.settings_search_plugins_placeholder),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
            modifier = Modifier.fillMaxWidth(),
        )

        if (filteredPlugins.isEmpty()) {
            Text(
                text = stringResource(R.string.settings_search_no_results),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.padding(vertical = 16.dp, horizontal = 4.dp),
            )
        } else {
            ElevatedCard(
                shape = RoundedCornerShape(20.dp),
                colors = CardDefaults.elevatedCardColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                ),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    filteredPlugins.forEachIndexed { index, plugin ->
                        val leadingIcon: ImageVector? = when (plugin) {
                            DecoderPluginId.PSF -> if (snapshot.psfBiosLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Memory
                            DecoderPluginId.MIDI -> if (snapshot.soundfontLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Piano
                            else -> null
                        }
                        val volPercent = (plugin.volumeFrom(ds).coerceIn(0f, 2f) * 100f).roundToInt()
                        Row(
                            modifier = Modifier
                                .fillMaxWidth()
                                .clickable { onSelectPlugin(plugin) }
                                .padding(horizontal = 16.dp, vertical = 14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            if (leadingIcon != null) {
                                Icon(
                                    imageVector = leadingIcon,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.primary,
                                    modifier = Modifier.size(20.dp),
                                )
                            }
                            Column(modifier = Modifier.weight(1f)) {
                                Text(
                                    text = pluginTitles[plugin].orEmpty(),
                                    style = MaterialTheme.typography.titleSmall,
                                    fontWeight = FontWeight.Medium,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                                Text(
                                    text = plugin.formatsSubtitle,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                            Text(
                                text = "$volPercent%",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.primary,
                                fontWeight = FontWeight.SemiBold,
                            )
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.KeyboardArrowRight,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                modifier = Modifier.size(20.dp),
                            )
                        }
                        if (index < filteredPlugins.lastIndex) {
                            HorizontalDivider(
                                color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f),
                                modifier = Modifier.padding(horizontal = 16.dp),
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun DspDisplaySettingsContent(
    controlsVisibility: ControlsVisibility,
    onUpdateControlsVisibility: (ControlsVisibility) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier
            .verticalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = stringResource(R.string.settings_controls_visibility_desc),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.padding(horizontal = 4.dp),
        )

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
                SettingsSwitchRow(
                    title = stringResource(R.string.controls_eq_title),
                    subtitle = stringResource(R.string.controls_eq_subtitle),
                    checked = controlsVisibility.showEq,
                    onCheckedChange = { onUpdateControlsVisibility(controlsVisibility.copy(showEq = it)) },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
                SettingsSwitchRow(
                    title = stringResource(R.string.controls_tempo_pitch),
                    subtitle = stringResource(R.string.controls_link_off_desc),
                    checked = controlsVisibility.showTempoPitch,
                    onCheckedChange = { onUpdateControlsVisibility(controlsVisibility.copy(showTempoPitch = it)) },
                )
                HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
                SettingsSwitchRow(
                    title = stringResource(R.string.controls_loop_fade),
                    subtitle = stringResource(R.string.controls_loop_finite),
                    checked = controlsVisibility.showLoopFade,
                    onCheckedChange = { onUpdateControlsVisibility(controlsVisibility.copy(showLoopFade = it)) },
                )
            }
        }
    }
}