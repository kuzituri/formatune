package com.formatune.app.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.Close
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupProperties
import kotlinx.coroutines.delay
import androidx.lifecycle.compose.collectAsStateWithLifecycle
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
    var selectedPlaylistId by rememberSaveable { mutableStateOf<String?>(null) }
    var pendingPlaylistItems by remember { mutableStateOf<List<LibraryItem>?>(null) }
    var pendingAddCurrentTrack by remember { mutableStateOf(false) }
    var fullTitlePreview by remember { mutableStateOf<TrackTitlePreview?>(null) }
    val snapshot by AudioPlayerController.snapshot.collectAsStateWithLifecycle()
    val waveform by AudioPlayerController.waveform.collectAsStateWithLifecycle()
    val spectrum by AudioPlayerController.spectrum.collectAsStateWithLifecycle()
    val channelWaveforms by AudioPlayerController.channelWaveforms.collectAsStateWithLifecycle()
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
        selectedPlaylistId = null
    }

    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(statusMessage) {
        val msg = statusMessage ?: return@LaunchedEffect
        snackbarHostState.showSnackbar(msg)
        AudioPlayerController.clearStatusMessage()
    }

    LaunchedEffect(fullTitlePreview?.token) {
        if (fullTitlePreview != null) {
            delay(5_000L)
            fullTitlePreview = null
        }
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
                        onLongPress = {
                            fullTitlePreview = TrackTitlePreview(
                                title = snapshot.metadata.song,
                                subtitle = snapshot.metadata.game.takeIf { it.isNotBlank() && it != snapshot.metadata.song } ?: snapshot.fileName,
                                formatBadge = snapshot.metadata.format,
                            )
                        },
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
                    waveform = waveform,
                    spectrum = spectrum,
                    channelWaveforms = channelWaveforms,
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
                        selectedPlaylistId = activePlaylist?.id
                        selectedTab = FormatuneTab.PLAYLISTS
                    },
                    onLongPressTitle = { title, subtitle, badge ->
                        fullTitlePreview = TrackTitlePreview(
                            title = title,
                            subtitle = subtitle,
                            formatBadge = badge,
                        )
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
                    onToggleMute = { AudioPlayerController.toggleVoiceMute(it) },
                    onToggleSolo = { AudioPlayerController.toggleVoiceSolo(it) },
                    onResetMixer = { AudioPlayerController.resetMixer() },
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
                    onOpenFullscreenScopes = { showFullscreenScopes = true },
                )

                FormatuneTab.PLAYLISTS -> PlaylistsScreen(
                    playlists = playlists,
                    selectedPlaylistId = selectedPlaylistId,
                    activePlaylistId = activePlaylistId,
                    activeEntryId = activePlaylistEntryId,
                    isPlaying = snapshot.isPlaying,
                    shuffleEnabled = shuffleEnabled,
                    onSelectPlaylist = { selectedPlaylistId = it },
                    onBackToList = { selectedPlaylistId = null },
                    onCreatePlaylist = { name ->
                        val created = AudioPlayerController.createPlaylist(name)
                        if (created != null) {
                            selectedPlaylistId = created.id
                        }
                    },
                    onRenamePlaylist = { id, newName -> AudioPlayerController.renamePlaylist(id, newName) },
                    onDeletePlaylist = { id -> AudioPlayerController.deletePlaylist(id) },
                    onPlayPlaylist = { id, startIdx, shuffle ->
                        AudioPlayerController.playPlaylist(id, startIdx, shuffle)
                    },
                    onRemoveEntry = { plId, entryId -> AudioPlayerController.removePlaylistEntry(plId, entryId) },
                    onMoveEntry = { plId, fromIdx, toIdx -> AudioPlayerController.movePlaylistEntry(plId, fromIdx, toIdx) },
                    onLongPressEntry = { entry ->
                        fullTitlePreview = TrackTitlePreview(
                            title = entry.title,
                            subtitle = entry.fileName,
                            formatBadge = entry.formatBadge,
                        )
                    },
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
                    onLongPressItem = { item ->
                        fullTitlePreview = TrackTitlePreview(
                            title = item.title,
                            subtitle = item.fileName,
                            formatBadge = item.formatBadge,
                        )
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
            channelWaveforms = channelWaveforms,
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

    fullTitlePreview?.let { preview ->
        FullTitleTopBanner(
            preview = preview,
            onDismiss = { fullTitlePreview = null },
        )
    }

    if (showEngineSettings) {
        val ds = snapshot.config.decoderSettings
        ModalBottomSheet(onDismissRequest = { showEngineSettings = false }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState())
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 32.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text(
                    text = stringResource(R.string.settings_title),
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )

                // 1. GME (SPC / NSF / GBS / VGM)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = stringResource(R.string.settings_gme_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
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
                }

                HorizontalDivider()

                // 2. VGMStream (FSB / SVS / PSH / BRSTM / ADX / HCA)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = stringResource(R.string.settings_vgmstream_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_vgmstream_ignore_loop),
                        subtitle = stringResource(R.string.settings_vgmstream_ignore_loop_desc),
                        checked = ds.vgmstreamIgnoreLoop,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(
                                ds.copy(
                                    vgmstreamIgnoreLoop = it,
                                    vgmstreamForceLoop = if (it) false else ds.vgmstreamForceLoop,
                                )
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
                                )
                            )
                        },
                    )
                }

                HorizontalDivider()

                // 3. libxmp (Tracker: MOD / XM / S3M / IT)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = stringResource(R.string.settings_xmp_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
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
                                    ds.copy(xmpStereoMix = it.toInt().coerceIn(0, 100))
                                )
                            },
                            valueRange = 0f..100f,
                        )
                    }
                }

                HorizontalDivider()

                // 3b. Game Boy Advance GSF (viogsf)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = stringResource(R.string.settings_gsf_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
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
                                    ds.copy(gsfFiltering = it.coerceIn(0f, 1f))
                                )
                            },
                            valueRange = 0f..1f,
                        )
                    }
                }

                HorizontalDivider()

                // 3c. Nintendo DS 2SF (vio2sf)
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(
                        text = stringResource(R.string.settings_twosf_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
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
                }

                HorizontalDivider()

                // 3d. Nintendo 64 USF (lazyusf2)
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(
                        text = stringResource(R.string.settings_usf_header),
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.Medium,
                    )
                    SettingsSwitchRow(
                        title = stringResource(R.string.settings_usf_hle),
                        subtitle = stringResource(R.string.settings_usf_hle_desc),
                        checked = ds.usfHleAudio,
                        onCheckedChange = {
                            AudioPlayerController.updateDecoderSettings(ds.copy(usfHleAudio = it))
                        },
                    )
                }

                HorizontalDivider()

                // 4. PlayStation PSF / PSF2
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = if (snapshot.psfBiosLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Memory,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = stringResource(R.string.settings_psf_header),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Medium,
                        )
                    }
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
                            else R.string.settings_psf_bios_builtin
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
                                else R.string.settings_psf_bios_load
                            )
                        )
                    }
                }

                HorizontalDivider()

                // 5. MIDI SoundFont
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        Icon(
                            imageVector = if (snapshot.soundfontLoaded) Icons.Rounded.CheckCircle else Icons.Rounded.Piano,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.primary,
                            modifier = Modifier.size(20.dp),
                        )
                        Text(
                            text = stringResource(R.string.settings_midi_header),
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Medium,
                        )
                    }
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
                                else R.string.settings_midi_sf2_select
                            )
                        )
                    }
                }
            }
        }
    }
}

private data class TrackTitlePreview(
    val title: String,
    val subtitle: String? = null,
    val formatBadge: String? = null,
    val token: Long = System.nanoTime(),
)

@Composable
private fun FullTitleTopBanner(
    preview: TrackTitlePreview,
    onDismiss: () -> Unit,
) {
    Popup(
        alignment = Alignment.TopCenter,
        onDismissRequest = onDismiss,
        properties = PopupProperties(focusable = false),
    ) {
        ElevatedCard(
            shape = RoundedCornerShape(18.dp),
            elevation = CardDefaults.elevatedCardElevation(defaultElevation = 8.dp),
            colors = CardDefaults.elevatedCardColors(
                containerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
            ),
            modifier = Modifier
                .fillMaxWidth()
                .statusBarsPadding()
                .padding(horizontal = 12.dp, vertical = 8.dp)
                .clickable(onClick = onDismiss),
        ) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 14.dp, vertical = 12.dp),
                verticalAlignment = Alignment.Top,
                horizontalArrangement = Arrangement.spacedBy(10.dp),
            ) {
                if (!preview.formatBadge.isNullOrBlank()) {
                    Surface(
                        color = MaterialTheme.colorScheme.primaryContainer,
                        shape = RoundedCornerShape(8.dp),
                        modifier = Modifier.padding(top = 2.dp),
                    ) {
                        Text(
                            text = preview.formatBadge.take(5),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.Bold,
                            color = MaterialTheme.colorScheme.onPrimaryContainer,
                            modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                        )
                    }
                }
                Column(
                    modifier = Modifier.weight(1f),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    Text(
                        text = preview.title,
                        style = MaterialTheme.typography.titleMedium,
                        fontWeight = FontWeight.SemiBold,
                        color = MaterialTheme.colorScheme.onSurface,
                    )
                    if (!preview.subtitle.isNullOrBlank() && preview.subtitle != preview.title) {
                        Text(
                            text = preview.subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            maxLines = 3,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                IconButton(
                    onClick = onDismiss,
                    modifier = Modifier.size(28.dp),
                ) {
                    Icon(
                        imageVector = Icons.Rounded.Close,
                        contentDescription = stringResource(R.string.cd_dismiss_title_preview),
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MiniPlayerBar(
    snapshot: EngineSnapshot,
    onOpenPlayer: () -> Unit,
    onLongPress: () -> Unit,
    onTogglePlay: () -> Unit,
    onNext: () -> Unit,
) {
    val haptics = LocalHapticFeedback.current
    val (posMs, durMs) = computeSeekTimeline(snapshot)
    val progress = (posMs.toFloat() / durMs.toFloat()).coerceIn(0f, 1f)

    Surface(
        tonalElevation = 4.dp,
        modifier = Modifier
            .fillMaxWidth()
            .combinedClickable(
                onClick = onOpenPlayer,
                onLongClick = {
                    haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                    onLongPress()
                },
            ),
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
