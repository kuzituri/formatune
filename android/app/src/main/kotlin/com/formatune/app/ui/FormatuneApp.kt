package com.formatune.app.ui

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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CheckCircle
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.LibraryMusic
import androidx.compose.material.icons.rounded.Memory
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.Piano
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Settings
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.audio.EngineSnapshot
import com.formatune.app.ui.controls.ControlsScreen
import com.formatune.app.ui.library.LibraryScreen
import com.formatune.app.ui.player.PlayerScreen

enum class FormatuneTab(val label: String) {
    PLAYER("Player"),
    CONTROLS("Mixer & DSP"),
    LIBRARY("Library"),
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun FormatuneApp() {
    var selectedTab by rememberSaveable { mutableStateOf(FormatuneTab.PLAYER) }
    var showEngineSettings by rememberSaveable { mutableStateOf(false) }
    val snapshot by AudioPlayerController.snapshot.collectAsStateWithLifecycle()
    val waveform by AudioPlayerController.waveform.collectAsStateWithLifecycle()
    val spectrum by AudioPlayerController.spectrum.collectAsStateWithLifecycle()
    val library by AudioPlayerController.library.collectAsStateWithLifecycle()
    val isScanningLibrary by AudioPlayerController.isScanningLibrary.collectAsStateWithLifecycle()
    val favoriteIds by AudioPlayerController.favoriteIds.collectAsStateWithLifecycle()
    val activeLibraryId by AudioPlayerController.activeLibraryId.collectAsStateWithLifecycle()
    val statusMessage by AudioPlayerController.statusMessage.collectAsStateWithLifecycle()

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
                            contentDescription = "Engine Settings",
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
                        icon = { Icon(Icons.Rounded.GraphicEq, contentDescription = "Player") },
                        label = { Text(FormatuneTab.PLAYER.label) },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.CONTROLS,
                        onClick = { selectedTab = FormatuneTab.CONTROLS },
                        icon = { Icon(Icons.Rounded.Tune, contentDescription = "Mixer & DSP") },
                        label = { Text(FormatuneTab.CONTROLS.label) },
                    )
                    NavigationBarItem(
                        selected = selectedTab == FormatuneTab.LIBRARY,
                        onClick = { selectedTab = FormatuneTab.LIBRARY },
                        icon = { Icon(Icons.Rounded.LibraryMusic, contentDescription = "Library") },
                        label = { Text(FormatuneTab.LIBRARY.label) },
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
                    isFavorite = activeLibraryId != null && activeLibraryId in favoriteIds,
                    onToggleFavorite = {
                        activeLibraryId?.let { AudioPlayerController.toggleFavorite(it) }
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
                )

                FormatuneTab.LIBRARY -> LibraryScreen(
                    items = library,
                    activeItemId = activeLibraryId,
                    favoriteIds = favoriteIds,
                    isPlaying = snapshot.isPlaying,
                    isScanning = isScanningLibrary,
                    onSelectItem = { item ->
                        AudioPlayerController.loadLibraryItem(item, autoPlay = true)
                        selectedTab = FormatuneTab.PLAYER
                    },
                    onToggleFavorite = { AudioPlayerController.toggleFavorite(it) },
                    onOpenFile = { openFileLauncher.launch(arrayOf("*/*")) },
                    onAddFolder = { openFolderLauncher.launch(null) },
                )
            }
        }
    }

    if (showEngineSettings) {
        ModalBottomSheet(onDismissRequest = { showEngineSettings = false }) {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 20.dp)
                    .padding(bottom = 32.dp),
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                Text(
                    text = "Engine Settings",
                    style = MaterialTheme.typography.titleLarge,
                    fontWeight = FontWeight.SemiBold,
                )

                // PSF BIOS override (hidden by default; built-in HLE BIOS handles PSF1 automatically)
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
                            text = "PlayStation PSF BIOS",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                    Text(
                        text = if (snapshot.psfBiosLoaded) {
                            "Custom hebios.bin loaded (used for PSF1 & PSF2)."
                        } else {
                            "Built-in open-source HLE BIOS active for PSF1. Optional custom hebios.bin is only needed for PSF2."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FilledTonalButton(
                        onClick = { openBiosLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(if (snapshot.psfBiosLoaded) "Replace Custom BIOS" else "Load Custom BIOS (Optional)")
                    }
                }

                HorizontalDivider()

                // MIDI SoundFont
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
                            text = "MIDI SoundFont (.sf2)",
                            style = MaterialTheme.typography.titleMedium,
                            fontWeight = FontWeight.Medium,
                        )
                    }
                    Text(
                        text = if (snapshot.soundfontLoaded) {
                            "Loaded: ${snapshot.soundfontName}"
                        } else {
                            "No SoundFont loaded. Select a .sf2 file to play General MIDI tracks."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    FilledTonalButton(
                        onClick = { openSoundFontLauncher.launch(arrayOf("*/*")) },
                        shape = RoundedCornerShape(12.dp),
                    ) {
                        Text(if (snapshot.soundfontLoaded) "Change SoundFont (.sf2)" else "Select SoundFont (.sf2)")
                    }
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
    val progress = if (snapshot.effectiveDurationMs > 0) {
        (snapshot.positionMs.toFloat() / snapshot.effectiveDurationMs.toFloat()).coerceIn(0f, 1f)
    } else {
        0f
    }

    Surface(
        tonalElevation = 4.dp,
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onOpenPlayer),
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
