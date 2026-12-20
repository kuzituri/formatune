package com.formatune.app.ui

import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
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
import androidx.compose.ui.platform.LocalContext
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
import com.formatune.app.ui.export.ExportTrackSheet
import com.formatune.app.ui.library.LibraryScreen
import com.formatune.app.ui.player.FullscreenChannelScopeOverlay
import com.formatune.app.ui.player.PlayerScreen
import com.formatune.app.ui.player.computeSeekTimeline
import com.formatune.app.ui.playlists.AddToPlaylistSheet
import com.formatune.app.ui.playlists.PlaylistsScreen
import com.formatune.app.ui.settings.AppLanguageManager
import com.formatune.app.ui.settings.SettingsScreen
import com.formatune.app.ui.theme.AppThemeMode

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
    var pendingExportItem by remember { mutableStateOf<LibraryItem?>(null) }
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
    val controlsVisibility by AudioPlayerController.controlsVisibility.collectAsStateWithLifecycle()
    val exportState by AudioPlayerController.exportState.collectAsStateWithLifecycle()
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

    BackHandler(enabled = !showEngineSettings && !showFullscreenScopes && selectedTab == FormatuneTab.LIBRARY && browserStack.isNotEmpty()) {
        AudioPlayerController.navigateUp()
    }

    BackHandler(enabled = !showEngineSettings && !showFullscreenScopes && selectedTab == FormatuneTab.PLAYLISTS && selectedPlaylistId != null) {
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
                        alwaysShowLabel = true,
                        icon = { Icon(Icons.Rounded.GraphicEq, contentDescription = stringResource(R.string.tab_player)) },
                        label = {
                            Text(
                                text = stringResource(FormatuneTab.PLAYER.labelRes),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.CONTROLS,
                        onClick = { selectedTab = FormatuneTab.CONTROLS },
                        alwaysShowLabel = true,
                        icon = { Icon(Icons.Rounded.Tune, contentDescription = stringResource(R.string.tab_controls)) },
                        label = {
                            Text(
                                text = stringResource(FormatuneTab.CONTROLS.labelRes),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.PLAYLISTS,
                        onClick = { selectedTab = FormatuneTab.PLAYLISTS },
                        alwaysShowLabel = true,
                        icon = { Icon(Icons.AutoMirrored.Rounded.QueueMusic, contentDescription = stringResource(R.string.tab_playlists)) },
                        label = {
                            Text(
                                text = stringResource(FormatuneTab.PLAYLISTS.labelRes),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.LIBRARY,
                        onClick = { selectedTab = FormatuneTab.LIBRARY },
                        alwaysShowLabel = true,
                        icon = { Icon(Icons.Rounded.LibraryMusic, contentDescription = stringResource(R.string.tab_library)) },
                        label = {
                            Text(
                                text = stringResource(FormatuneTab.LIBRARY.labelRes),
                                maxLines = 1,
                                softWrap = false,
                                overflow = TextOverflow.Ellipsis,
                            )
                        },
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
                    onExportTrack = {
                        AudioPlayerController.clearExportStatus()
                        pendingExportItem = AudioPlayerController.getCurrentExportItem()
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
                    showTempoPitchChip = controlsVisibility.showTempoPitch,
                    onOpenControls = { selectedTab = FormatuneTab.CONTROLS },
                    onOpenFullscreenScopes = { showFullscreenScopes = true },
                    onChannelScopeVisibleChanged = { inlineChannelsVisible = it },
                )

                FormatuneTab.CONTROLS -> ControlsScreen(
                    snapshot = snapshot,
                    visibility = controlsVisibility,
                    onTempoChange = { AudioPlayerController.setTempo(it) },
                    onPitchChange = { AudioPlayerController.setPitchSemitones(it) },
                    onLinkChange = { AudioPlayerController.setLinkTempoPitch(it) },
                    onResetTempoPitch = { AudioPlayerController.resetTempoPitch() },
                    onLoopModeChange = { AudioPlayerController.setLoopMode(it) },
                    onLoopCountChange = { AudioPlayerController.setLoopCount(it) },
                    onDefaultLengthChange = { AudioPlayerController.setDefaultLengthSecs(it) },
                    onFadeSecsChange = { AudioPlayerController.setFadeSecs(it) },
                    onStereoDepthChange = { AudioPlayerController.setStereoDepth(it) },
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
                    onExportItem = { item ->
                        AudioPlayerController.clearExportStatus()
                        pendingExportItem = item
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

    val exportTarget = pendingExportItem
    if (exportTarget != null) {
        ExportTrackSheet(
            item = exportTarget,
            exportState = exportState,
            onDismiss = {
                pendingExportItem = null
                AudioPlayerController.clearExportStatus()
            },
            onStartExport = { format, loops, fadeOut, fadeSecs, copyToClipboardOnly ->
                AudioPlayerController.startExport(
                    item = exportTarget,
                    format = format,
                    loopCount = loops,
                    fadeOut = fadeOut,
                    fadeSecs = fadeSecs,
                    copyToClipboardOnly = copyToClipboardOnly,
                )
            },
            onCancelExport = { AudioPlayerController.cancelExport() },
        )
    }

    if (showEngineSettings) {
        val localContext = LocalContext.current
        var languageMode by remember { mutableStateOf(AppLanguageManager.getCurrentMode(localContext)) }
        SettingsScreen(
            snapshot = snapshot,
            themeMode = themeMode,
            languageMode = languageMode,
            controlsVisibility = controlsVisibility,
            onClose = { showEngineSettings = false },
            onThemeModeChange = { AudioPlayerController.setThemeMode(it) },
            onLanguageModeChange = { mode ->
                languageMode = mode
                AppLanguageManager.setLanguageMode(localContext, mode)
            },
            onUpdateControlsVisibility = { AudioPlayerController.updateControlsVisibility(it) },
            onUpdateDecoderSettings = { AudioPlayerController.updateDecoderSettings(it) },
            onOpenBiosPicker = { openBiosLauncher.launch(arrayOf("*/*")) },
            onOpenSoundFontPicker = { openSoundFontLauncher.launch(arrayOf("*/*")) },
        )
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
