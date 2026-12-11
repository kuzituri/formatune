package com.formatune.app.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Piano
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Slider
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.formatune.app.ui.common.HoldToPreviewTitleBox
import com.formatune.app.R
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.data.LibraryItem
import com.formatune.app.ui.controls.ControlsScreen
import com.formatune.app.ui.library.LibraryScreen
import com.formatune.app.ui.player.FullscreenChannelScopeOverlay
import com.formatune.app.ui.player.PlayerScreen
import com.formatune.app.ui.player.computeSeekTimeline
import com.formatune.app.ui.playlists.AddToPlaylistSheet
import com.formatune.app.ui.playlists.PlaylistsScreen
import com.formatune.app.ui.theme.AppThemeMode
import kotlin.math.roundToInt

enum class FormatuneTab(val labelRes: Int) {
    PLAYER(R.string.tab_player),
    CONTROLS(R.string.tab_controls),
    PLAYLISTS(R.string.tab_playlists),
    LIBRARY(R.string.tab_library),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FormatuneApp() {
    var selectedTab by rememberSaveable { mutableStateOf(FormatuneTab.PLAYER) }
    var showEngineSettings by rememberSaveable { mutableStateOf(false) }
    var showFullscreenScopes by rememberSaveable { mutableStateOf(false) }
    var inlineChannelsVisible by remember { mutableStateOf(false) }
    var pendingPlaylistItems by remember { mutableStateOf<List<LibraryItem>?>(null) }
    var pendingAddCurrentTrack by remember { mutableStateOf(false) }
    val selectedPlaylistId by AudioPlayerController.selectedPlaylistId.collectAsStateWithLifecycle()
    val snapshot by AudioPlayerController.snapshot.collectAsStateWithLifecycle()
    val browserStack by AudioPlayerController.browserStack.collectAsStateWithLifecycle()
    val browserEntries by AudioPlayerController.browserEntries.collectAsStateWithLifecycle()
    val showAllFiles by AudioPlayerController.showAllFiles.collectAsStateWithLifecycle()
    val isScanningLibrary by AudioPlayerController.isScanningLibrary.collectAsStateWithLifecycle()
    val favoriteIds by AudioPlayerController.favoriteIds.collectAsStateWithLifecycle()
    val activeLibraryId by AudioPlayerController.activeLibraryId.collectAsStateWithLifecycle()
    val playlists by AudioPlayerController.playlists.collectAsStateWithLifecycle()
    val activePlaylistId by AudioPlayerController.activePlaylistId.collectAsStateWithLifecycle()
    val activePlaylistEntryId by AudioPlayerController.activePlaylistEntryId.collectAsStateWithLifecycle()
    val shuffleEnabled by AudioPlayerController.shuffleEnabled.collectAsStateWithLifecycle()
    val themeMode by AudioPlayerController.themeMode.collectAsStateWithLifecycle()
    val statusMessage by AudioPlayerController.statusMessage.collectAsStateWithLifecycle()

    val activePlaylist = remember(playlists, activePlaylistId) {
        activePlaylistId?.let { id -> playlists.firstOrNull { it.id == id } }
    }
    val activePlaylistPosText = remember(activePlaylist, activePlaylistEntryId) {
        val pl = activePlaylist ?: return@remember null
        val idx = pl.items.indexOfFirst { it.entryId == activePlaylistEntryId }
        if (idx >= 0) "${idx + 1}/${pl.items.size}" else null
    }

    LaunchedEffect(showFullscreenScopes, inlineChannelsVisible, selectedTab) {
        AudioPlayerController.setChannelScopeActive(
            showFullscreenScopes || (selectedTab == FormatuneTab.PLAYER && inlineChannelsVisible),
        )
    }

    BackHandler(enabled = showFullscreenScopes) {
        showFullscreenScopes = false
    }

    BackHandler(enabled = !showFullscreenScopes && selectedTab == FormatuneTab.LIBRARY && browserStack.isNotEmpty()) {
        AudioPlayerController.navigateUp()
    }

    BackHandler(enabled = !showFullscreenScopes && selectedTab == FormatuneTab.PLAYLISTS && selectedPlaylistId != null) {
        AudioPlayerController.selectPlaylist(null)
    }

    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(statusMessage) {
        val msg = statusMessage ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(msg)
        AudioPlayerController.clearStatusMessage()
    }

    val openFileLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            AudioPlayerController.openSingleFileUri(uri)
            selectedTab = FormatuneTab.PLAYER
        }
    }

    val openFolderLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocumentTree(),
    ) { uri ->
        if (uri != null) {
            AudioPlayerController.addFolderUri(uri)
        }
    }

    val openBiosLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            AudioPlayerController.importPsfBios(uri)
        }
    }

    val openSoundFontLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.OpenDocument(),
    ) { uri ->
        if (uri != null) {
            AudioPlayerController.importSoundFont(uri)
        }
    }

    Scaffold(
        snackbarHost = { SnackbarHost(hostState = snackbarHostState) },
        topBar = {
            TopAppBar(
                title = {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = "Formatune",
                            style = MaterialTheme.typography.titleLarge,
                            fontWeight = FontWeight.SemiBold,
                        )
                        if (snapshot.loaded) {
                            Surface(
                                color = MaterialTheme.colorScheme.secondaryContainer,
                                shape = RoundedCornerShape(6.dp),
                            ) {
                                Text(
                                    text = snapshot.metadata.format,
                                    style = MaterialTheme.typography.labelSmall,
                                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                                    fontWeight = FontWeight.Bold,
                                    modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
                                )
                            }
                        }
                    }
                },
                actions = {
                    IconButton(onClick = { showEngineSettings = true }) {
                        Icon(
                            imageVector = Icons.Rounded.Settings,
                            contentDescription = stringResource(R.string.cd_settings),
                        )
                    }
                },
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = MaterialTheme.colorScheme.surface,
                ),
            )
        },
        bottomBar = {
            Column {
                AnimatedVisibility(visible = selectedTab != FormatuneTab.PLAYER && snapshot.loaded) {
                    MiniPlayerBar(
                        snapshot = snapshot,
                        onOpenPlayer = { selectedTab = FormatuneTab.PLAYER },
                        onTogglePlay = { AudioPlayerController.togglePlayPause() },
                        onNext = { AudioPlayerController.nextTrack() },
                    )
                }
                NavigationBar {
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.PLAYER,
                        onClick = { selectedTab = FormatuneTab.PLAYER },
                        icon = { Icon(Icons.Rounded.GraphicEq, contentDescription = stringResource(R.string.tab_player)) },
                        label = { Text(stringResource(FormatuneTab.PLAYER.labelRes)) },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.CONTROLS,
                        onClick = { selectedTab = FormatuneTab.CONTROLS },
                        icon = { Icon(Icons.Rounded.Tune, contentDescription = stringResource(R.string.tab_controls)) },
                        label = { Text(stringResource(FormatuneTab.CONTROLS.labelRes)) },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.PLAYLISTS,
                        onClick = { selectedTab = FormatuneTab.PLAYLISTS },
                        icon = { Icon(Icons.AutoMirrored.Rounded.QueueMusic, contentDescription = stringResource(R.string.tab_playlists)) },
                        label = { Text(stringResource(FormatuneTab.PLAYLISTS.labelRes)) },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.LIBRARY,
                        onClick = { selectedTab = FormatuneTab.LIBRARY },
                        icon = { Icon(Icons.Rounded.LibraryMusic, contentDescription = stringResource(R.string.tab_library)) },
                        label = { Text(stringResource(FormatuneTab.LIBRARY.labelRes)) },
                    )
                }
            }
        },
    ) { innerPadding ->
        Box(
            modifier = Modifier
                .fillMaxSize()
                .padding(innerPadding),
        ) {
            when (selectedTab) {
                FormatuneTab.PLAYER -> PlayerScreen(
                    snapshot = snapshot,
                    isFavorite = activeLibraryId != null && activeLibraryId in favoriteIds,
                    onToggleFavorite = {
                        activeLibraryId?.let { AudioPlayerController.toggleFavorite(it) }
                    },
                    onAddToPlaylist = {
                        pendingAddCurrentTrack = true
                        pendingPlaylistItems = null
                    },
                    activePlaylistName = activePlaylist?.name,
                    activePlaylistPositionText = activePlaylistPosText,
                    shuffleEnabled = shuffleEnabled,
                    onToggleShuffle = { AudioPlayerController.setShuffleEnabled(!shuffleEnabled) },
                    onOpenActivePlaylist = {
                        AudioPlayerController.selectPlaylist(activePlaylist?.id)
                        selectedTab = FormatuneTab.PLAYLISTS
                    },
                    onTogglePlay = { AudioPlayerController.togglePlayPause() },
                    onNext = { AudioPlayerController.nextTrack() },
                    onPrevious = { AudioPlayerController.previousTrack() },
                    onSeek = { AudioPlayerController.seekMs(it) },
                    onSelectSubtrack = { AudioPlayerController.selectSubtrack(it) },
                    onToggleInfiniteLoop = {
                        val isInf = snapshot.config.loopMode == com.formatune.app.audio.LoopMode.INFINITE
                        AudioPlayerController.setLoopMode(!isInf)
                    },
                    onOpenControls = { selectedTab = FormatuneTab.CONTROLS },
                    onOpenFullscreenScopes = { showFullscreenScopes = true },
                    onChannelScopeVisibleChanged = { inlineChannelsVisible = it },
                )

                FormatuneTab.CONTROLS -> ControlsScreen(
                    snapshot = snapshot,
                    onTempoChange = { AudioPlayerController.setTempo(it) },
                    onPitchChange = { AudioPlayerController.setPitchSemitones(it) },
                    onLinkChange = { AudioPlayerController.setLinkTempoPitch(it) },
                    onResetTempoPitch = { AudioPlayerController.resetTempoPitch() },
                    onLoopModeChange = { AudioPlayerController.setLoopMode(it) },
                    onLoopCountChange = { AudioPlayerController.setLoopCount(it) },
                    onDefaultLengthChange = { AudioPlayerController.setDefaultLengthSecs(it) },
                    onFadeSecsChange = { AudioPlayerController.setFadeSecs(it) },
                    onStereoDepthChange = { AudioPlayerController.setStereoDepth(it) },
                    onEchoEnabledChange = { AudioPlayerController.setEchoEnabled(it) },
                    onEqConfigChange = { AudioPlayerController.setEqConfig(it) },
                )

                FormatuneTab.PLAYLISTS -> PlaylistsScreen(
                    playlists = playlists,
                    selectedPlaylistId = selectedPlaylistId,
                    activePlaylistId = activePlaylistId,
                    activeEntryId = activePlaylistEntryId,
                    isPlaying = snapshot.isPlaying,
                    shuffleEnabled = shuffleEnabled,
                    onSelectPlaylist = { AudioPlayerController.selectPlaylist(it) },
                    onBackToList = { AudioPlayerController.selectPlaylist(null) },
                    onCreatePlaylist = { name ->
                        val created = AudioPlayerController.createPlaylist(name)
                        if (created != null) {
                            AudioPlayerController.selectPlaylist(created.id)
                        }
                    },
                    onRenamePlaylist = { id, newName -> AudioPlayerController.renamePlaylist(id, newName) },
                    onDeletePlaylist = { id -> AudioPlayerController.deletePlaylist(id) },
                    onPlayPlaylist = { id, startIdx, shuffle ->
                        AudioPlayerController.playPlaylist(id, startIdx, shuffle)
                    },
                    onRemoveEntry = { plId, entryId -> AudioPlayerController.removePlaylistEntry(plId, entryId) },
                    onMoveEntry = { plId, fromIdx, toIdx -> AudioPlayerController.movePlaylistEntry(plId, fromIdx, toIdx) },
                )

                FormatuneTab.LIBRARY -> LibraryScreen(
                    browserStack = browserStack,
                    entries = browserEntries,
                    activeItemId = activeLibraryId,
                    favoriteIds = favoriteIds,
                    isPlaying = snapshot.isPlaying,
                    isScanning = isScanningLibrary,
                    showAllFiles = showAllFiles,
                    onOpenFolder = { AudioPlayerController.openFolder(it) },
                    onRemoveRootFolder = { AudioPlayerController.removeRootFolder(it) },
                    onNavigateUp = { AudioPlayerController.navigateUp() },
                    onNavigateToRoot = { AudioPlayerController.navigateToRoot() },
                    onNavigateToStackIndex = { AudioPlayerController.navigateToStackIndex(it) },
                    onToggleShowAllFiles = { AudioPlayerController.setShowAllFiles(it) },
                    onSelectItem = { item ->
                        AudioPlayerController.openOrPlayItem(item) {}
                    },
                    onToggleFavorite = { AudioPlayerController.toggleFavorite(it) },
                    onAddToPlaylist = { item ->
                        pendingAddCurrentTrack = false
                        pendingPlaylistItems = listOf(item)
                    },
                    onAddAllToPlaylist = { items ->
                        pendingAddCurrentTrack = false
                        pendingPlaylistItems = items
                    },
                    onOpenFile = { openFileLauncher.launch(arrayOf("*/*")) },
                    onAddFolder = { openFolderLauncher.launch(null) },
                )
            }
        }
    }

    if (showFullscreenScopes) {
        FullscreenChannelScopeOverlay(
            snapshot = snapshot,
            onClose = { showFullscreenScopes = false },
            onTogglePlay = { AudioPlayerController.togglePlayPause() },
            onNext = { AudioPlayerController.nextTrack() },
            onPrevious = { AudioPlayerController.previousTrack() },
            onToggleMute = { AudioPlayerController.toggleVoiceMute(it) },
            onToggleSolo = { AudioPlayerController.toggleVoiceSolo(it) },
            onResetMixer = { AudioPlayerController.resetMixer() },
        )
    }

    val batchItems = pendingPlaylistItems
    if (pendingAddCurrentTrack || batchItems != null) {
        val sheetTitle = when {
            pendingAddCurrentTrack -> stringResource(
                R.string.playlist_add_to_title,
                snapshot.metadata.song.ifBlank { snapshot.metadata.format },
            )
            batchItems != null && batchItems.size == 1 -> stringResource(
                R.string.playlist_add_to_title,
                batchItems.first().title,
            )
            else -> stringResource(
                R.string.playlist_add_tracks_to_title,
                batchItems?.size ?: 0,
            )
        }
        AddToPlaylistSheet(
            title = sheetTitle,
            playlists = playlists,
            onDismiss = {
                pendingAddCurrentTrack = false
                pendingPlaylistItems = null
            },
            onSelectPlaylist = { plId ->
                if (pendingAddCurrentTrack) {
                    AudioPlayerController.addCurrentTrackToPlaylist(plId)
                } else if (batchItems != null) {
                    AudioPlayerController.addLibraryItemsToPlaylist(plId, batchItems)
                }
                pendingAddCurrentTrack = false
                pendingPlaylistItems = null
            },
            onCreateAndAdd = { newName ->
                val created = AudioPlayerController.createPlaylist(newName)
                if (created != null) {
                    if (pendingAddCurrentTrack) {
                        AudioPlayerController.addCurrentTrackToPlaylist(created.id)
                    } else if (batchItems != null) {
                        AudioPlayerController.addLibraryItemsToPlaylist(created.id, batchItems)
                    }
                }
                pendingAddCurrentTrack = false
                pendingPlaylistItems = null
            },
        )
    }

    if (showEngineSettings) {
        val ds = snapshot.config.decoderSettings
        var expandedPlugin by remember { mutableStateOf<String?>(null) }
        fun togglePlugin(id: String) {
            expandedPlugin = if (expandedPlugin == id) null else id
        }

        ModalBottomSheet(onDismissRequest = { showEngineSettings = false }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 32.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(
                    text = stringResource(R.string.settings_title),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )

                // 0. Appearance / Theme
                ElevatedCard(
                    shape = RoundedCornerShape(18.dp),
                    colors = CardDefaults.elevatedCardColors(
                        containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
                    ),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Text(
                            text = stringResource(R.string.settings_appearance_header),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.SemiBold,
                        )
                        Text(
                            text = stringResource(R.string.settings_theme_desc),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            listOf(
                                AppThemeMode.SYSTEM to R.string.settings_theme_system,
                                AppThemeMode.LIGHT to R.string.settings_theme_light,
                                AppThemeMode.DARK to R.string.settings_theme_dark,
                            ).forEach { (mode, labelRes) ->
                                FilterChip(
                                    selected = themeMode == mode,
                                    onClick = { AudioPlayerController.setThemeMode(mode) },
                                    label = { Text(stringResource(labelRes)) },
                                )
                            }
                        }
                    }
                }

                Text(
                    text = stringResource(R.string.settings_plugins_section),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                    modifier = Modifier.padding(top = 4.dp),
                )

                // 1. GME (SPC / NSF / GBS / VGM)
                PluginSettingsCard(
                    title = stringResource(R.string.settings_gme_header),
                    summary = "${(ds.gmeVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "gme",
                    onToggle = { togglePlugin("gme") },
                ) {
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_gme_accuracy),
                        subtitle = stringResource(R.string.settings_gme_accuracy_desc),
                        checked = ds.gmeAccuracy,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(gmeAccuracy = it))
                        },
                    )
                    SettingsSwitchRow(
                        title = stringResource(R.string.controls_hardware_echo),
                        subtitle = stringResource(R.string.controls_hardware_echo_desc),
                        checked = snapshot.config.echoEnabled,
                        onCheckedChange = { AudioPlayerController.setEchoEnabled(it) },
                    )
                    DecoderVolumeSlider(
                        volume = ds.gmeVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(gmeVolume = it)) },
                    )
                }

                // 2. VGMStream
                PluginSettingsCard(
                    title = stringResource(R.string.settings_vgmstream_header),
                    summary = "${(ds.vgmstreamVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "vgmstream",
                    onToggle = { togglePlugin("vgmstream") },
                ) {
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_vgmstream_ignore_loop),
                        subtitle = stringResource(R.string.settings_vgmstream_ignore_loop_desc),
                        checked = ds.vgmstreamIgnoreLoop,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(
                                ds.copy(
                                    vgmstreamIgnoreLoop = it,
                                    vgmstreamForceLoop = if (it) false else ds.vgmstreamForceLoop,
                                ),
                            )
                        },
                    )
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_vgmstream_force_loop),
                        subtitle = stringResource(R.string.settings_vgmstream_force_loop_desc),
                        checked = ds.vgmstreamForceLoop,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(
                                ds.copy(
                                    vgmstreamForceLoop = it,
                                    vgmstreamIgnoreLoop = if (it) false else ds.vgmstreamIgnoreLoop,
                                ),
                            )
                        },
                    )
                    DecoderVolumeSlider(
                        volume = ds.vgmstreamVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(vgmstreamVolume = it)) },
                    )
                }

                // 3. FFmpeg Audio
                PluginSettingsCard(
                    title = stringResource(R.string.settings_ffmpeg_header),
                    summary = "${(ds.ffmpegVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "ffmpeg",
                    onToggle = { togglePlugin("ffmpeg") },
                ) {
                    DecoderVolumeSlider(
                        volume = ds.ffmpegVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(ffmpegVolume = it)) },
                    )
                }

                // 4. libxmp
                PluginSettingsCard(
                    title = stringResource(R.string.settings_xmp_header),
                    summary = "${(ds.xmpVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "xmp",
                    onToggle = { togglePlugin("xmp") },
                ) {
                    Text(
                        text = stringResource(R.string.settings_xmp_interp),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(
                            0 to R.string.settings_xmp_interp_nearest,
                            1 to R.string.settings_xmp_interp_linear,
                            2 to R.string.settings_xmp_interp_spline,
                        ).forEach { (mode, labelRes) ->
                            FilterChip(
                                selected = ds.xmpInterp == mode,
                                onClick = {
                                    AudioPlayerController.updateDecoderSettings(ds.copy(xmpInterp = mode))
                                },
                                label = { Text(stringResource(labelRes)) },
                            )
                        }
                    }
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_xmp_dsp),
                        subtitle = stringResource(R.string.settings_xmp_dsp_desc),
                        checked = ds.xmpDspLowpass,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(xmpDspLowpass = it))
                        },
                    )
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = stringResource(R.string.settings_xmp_stereo),
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            Text(
                                text = "${ds.xmpStereoMix}%",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        Slider(
                            value = ds.xmpStereoMix.toFloat(),
                            onValueChange = {
                                AudioPlayerController.updateDecoderSettings(
                                    ds.copy(xmpStereoMix = it.toInt().coerceIn(0, 100)),
                                )
                            },
                            valueRange = 0f..100f,
                        )
                    }
                    DecoderVolumeSlider(
                        volume = ds.xmpVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(xmpVolume = it)) },
                    )
                }

                // 5. OpenMPT
                PluginSettingsCard(
                    title = stringResource(R.string.settings_openmpt_header),
                    summary = "${(ds.openmptVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "openmpt",
                    onToggle = { togglePlugin("openmpt") },
                ) {
                    DecoderVolumeSlider(
                        volume = ds.openmptVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(openmptVolume = it)) },
                    )
                }

                // 6. FamiTracker
                PluginSettingsCard(
                    title = stringResource(R.string.settings_ftm_header),
                    summary = "${(ds.ftmVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "ftm",
                    onToggle = { togglePlugin("ftm") },
                ) {
                    DecoderVolumeSlider(
                        volume = ds.ftmVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(ftmVolume = it)) },
                    )
                }

                // 7. Game Boy Advance GSF (viogsf)
                PluginSettingsCard(
                    title = stringResource(R.string.settings_gsf_header),
                    summary = "${(ds.gsfVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "gsf",
                    onToggle = { togglePlugin("gsf") },
                ) {
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_gsf_interpolation),
                        subtitle = stringResource(R.string.settings_gsf_interpolation_desc),
                        checked = ds.gsfInterpolation,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(gsfInterpolation = it))
                        },
                    )
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_gsf_declicking),
                        subtitle = stringResource(R.string.settings_gsf_declicking_desc),
                        checked = ds.gsfDeclicking,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(gsfDeclicking = it))
                        },
                    )
                    Column {
                        Row(
                            modifier = Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                        ) {
                            Text(
                                text = stringResource(R.string.settings_gsf_filtering),
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            Text(
                                text = "${(ds.gsfFiltering * 100f).toInt()}%",
                                style = MaterialTheme.typography.labelMedium,
                                color = MaterialTheme.colorScheme.primary,
                            )
                        }
                        Slider(
                            value = ds.gsfFiltering.coerceIn(0f, 1f),
                            onValueChange = {
                                AudioPlayerController.updateDecoderSettings(
                                    ds.copy(gsfFiltering = it.coerceIn(0f, 1f)),
                                )
                            },
                            valueRange = 0f..1f,
                        )
                    }
                    DecoderVolumeSlider(
                        volume = ds.gsfVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(gsfVolume = it)) },
                    )
                }

                // 8. Nintendo DS 2SF (vio2sf)
                PluginSettingsCard(
                    title = stringResource(R.string.settings_twosf_header),
                    summary = "${(ds.twosfVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "twosf",
                    onToggle = { togglePlugin("twosf") },
                ) {
                    Text(
                        text = stringResource(R.string.settings_twosf_interp),
                        style = MaterialTheme.typography.labelMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        listOf(
                            0 to R.string.settings_twosf_interp_none,
                            1 to R.string.settings_twosf_interp_linear,
                            2 to R.string.settings_twosf_interp_cosine,
                        ).forEach { (mode, labelRes) ->
                            FilterChip(
                                selected = ds.twosfInterp == mode,
                                onClick = {
                                    AudioPlayerController.updateDecoderSettings(ds.copy(twosfInterp = mode))
                                },
                                label = { Text(stringResource(labelRes)) },
                            )
                        }
                    }
                    DecoderVolumeSlider(
                        volume = ds.twosfVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(twosfVolume = it)) },
                    )
                }

                // 9. Nintendo 64 USF (lazyusf2)
                PluginSettingsCard(
                    title = stringResource(R.string.settings_usf_header),
                    summary = "${(ds.usfVolume * 100f).roundToInt()}%",
                    expanded = expandedPlugin == "usf",
                    onToggle = { togglePlugin("usf") },
                ) {
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_usf_hle),
                        subtitle = stringResource(R.string.settings_usf_hle_desc),
                        checked = ds.usfHleAudio,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(usfHleAudio = it))
                        },
                    )
                    DecoderVolumeSlider(
                        volume = ds.usfVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(usfVolume = it)) },
                    )
                }

                // 10. PlayStation PSF / PSF2
                PluginSettingsCard(
                    title = stringResource(R.string.settings_psf_header),
                    summary = "${(ds.psfVolume * 100f).roundToInt()}%",
                    leadingIcon = if (snapshot.psfBiosLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Memory,
                    expanded = expandedPlugin == "psf",
                    onToggle = { togglePlugin("psf") },
                ) {
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_psf_prefer_hle),
                        subtitle = stringResource(R.string.settings_psf_prefer_hle_desc),
                        checked = ds.psfPreferHle,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(psfPreferHle = it))
                        },
                    )
                    Text(
                        text = stringResource(
                            if (snapshot.psfBiosLoaded) R.string.settings_psf_bios_loaded
                            else R.string.settings_psf_bios_builtin,
                        ),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FilledTonalButton(
                        onClick = { openBiosLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(
                            stringResource(
                                if (snapshot.psfBiosLoaded) R.string.settings_psf_bios_replace
                                else R.string.settings_psf_bios_load,
                            ),
                        )
                    }
                    DecoderVolumeSlider(
                        volume = ds.psfVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(psfVolume = it)) },
                    )
                }

                // 11. MIDI SoundFont
                PluginSettingsCard(
                    title = stringResource(R.string.settings_midi_header),
                    summary = "${(ds.midiVolume * 100f).roundToInt()}%",
                    leadingIcon = if (snapshot.soundfontLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Piano,
                    expanded = expandedPlugin == "midi",
                    onToggle = { togglePlugin("midi") },
                ) {
                    Text(
                        text = if (snapshot.soundfontLoaded) {
                            stringResource(R.string.settings_midi_sf2_loaded, snapshot.soundfontName)
                        } else {
                            stringResource(R.string.settings_midi_sf2_empty)
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FilledTonalButton(
                        onClick = { openSoundFontLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(
                            stringResource(
                                if (snapshot.soundfontLoaded) R.string.settings_midi_sf2_change
                                else R.string.settings_midi_sf2_select,
                            ),
                        )
                    }
                    DecoderVolumeSlider(
                        volume = ds.midiVolume,
                        onVolumeChange = { AudioPlayerController.updateDecoderSettings(ds.copy(midiVolume = it)) },
                    )
                }
            }
        }
    }
}

@Composable
private fun PluginSettingsCard(
    title: String,
    summary: String,
    expanded: Boolean,
    onToggle: () -> Unit,
    leadingIcon: androidx.compose.ui.graphics.vector.ImageVector? = null,
    content: @Composable androidx.compose.foundation.layout.ColumnScope.() -> Unit,
) {
    ElevatedCard(
        shape = RoundedCornerShape(18.dp),
        colors = CardDefaults.elevatedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Column(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable(onClick = onToggle)
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                if (leadingIcon != null) {
                    Icon(
                        imageVector = leadingIcon,
                        contentDescription = null,
                        tint = MaterialTheme.colorScheme.primary,
                        modifier = Modifier.size(18.dp),
                    )
                }
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.Medium,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f),
                )
                Text(
                    text = summary,
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                )
                Icon(
                    imageVector = if (expanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.size(20.dp),
                )
            }
            AnimatedVisibility(visible = expanded) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 14.dp, end = 14.dp, bottom = 14.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
                    content()
                }
            }
        }
    }
}

@Composable
private fun MiniPlayerBar(
    snapshot: EngineSnapshot,
    onOpenPlayer: () -> Unit,
    onTogglePlay: () -> Unit,
    onNext: () -> Unit,
) {
    val (posMs, durMs) = computeSeekTimeline(snapshot)
    val progress = (posMs.toFloat() / durMs.toFloat()).coerceIn(0f, 1f)

    Surface(
        tonalElevation = 4.dp,
        modifier = Modifier.fillMaxWidth(),
    ) {
        HoldToPreviewTitleBox(
            title = snapshot.metadata.song,
            subtitle = snapshot.metadata.game.takeIf { it.isNotBlank() && it != snapshot.metadata.song } ?: snapshot.fileName,
            formatBadge = snapshot.metadata.format,
            onClick = onOpenPlayer,
            modifier = Modifier.fillMaxWidth(),
        ) {
            Column {
            LinearProgressIndicator(
                progress = { progress },
                modifier = Modifier.fillMaxWidth(),
            )
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 16.dp, vertical = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = snapshot.metadata.song,
                        style = MaterialTheme.typography.titleSmall,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    Text(
                        text = "${snapshot.metadata.format} • ${snapshot.metadata.system.ifBlank { snapshot.metadata.game }}",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                FilledTonalIconButton(
                    onClick = onTogglePlay,
                    modifier = Modifier.size(40.dp),
                ) {
                    Icon(
                        imageVector = if (snapshot.isPlaying) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                        contentDescription = if (snapshot.isPlaying) "Pause" else "Play",
                    )
                }
                IconButton(onClick = onNext) {
                    Icon(Icons.Rounded.SkipNext, contentDescription = "Next")
                }
            }
        }
        }
    }
}

@Composable
private fun SettingsSwitchRow(
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onCheckedChange(!checked) }
            .padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                style = MaterialTheme.typography.bodyMedium,
                fontWeight = FontWeight.Medium,
            )
            Text(
                text = subtitle,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Switch(checked = checked, onCheckedChange = onCheckedChange)
    }
}

@Composable
private fun DecoderVolumeSlider(
    volume: Float,
    onVolumeChange: (Float) -> Unit,
) {
    val clamped = volume.coerceIn(0f, 2f)
    val percent = (clamped * 100f).roundToInt()
    Column(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.SpaceBetween,
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = stringResource(R.string.settings_decoder_volume),
                style = MaterialTheme.typography.bodyMedium,
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                if (percent != 100) {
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
                    color = MaterialTheme.colorScheme.primary,
                    fontWeight = FontWeight.SemiBold,
                )
            }
        }
        Slider(
            value = clamped,
            onValueChange = { raw ->
                val snapped = ((raw * 20f).roundToInt() / 20f).coerceIn(0f, 2f)
                onVolumeChange(snapped)
            },
            valueRange = 0f..2f,
            steps = 39,
        )
    }
}
