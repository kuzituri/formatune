package com.formatune.app.audio

import android.content.ClipData
import android.content.ClipboardManager
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.os.Process
import android.os.SystemClock
import android.provider.MediaStore
import androidx.core.content.ContextCompat
import androidx.core.content.FileProvider
import com.formatune.app.R
import com.formatune.app.data.BrowserEntry
import com.formatune.app.data.BrowserLocation
import com.formatune.app.data.LibraryItem
import com.formatune.app.data.MusicLibrary
import com.formatune.app.data.Playlist
import com.formatune.app.data.PlaylistEntry
import com.formatune.app.data.PlaylistRepository
import com.formatune.app.ui.theme.AppThemeMode
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.locks.ReentrantLock

object AudioPlayerController {
    private const val SAMPLE_RATE = 44_100
    private const val FG_CHUNK_FRAMES = 256 // ~5.8ms stereo buffer (~172 Hz audio cadence for VSYNC scopes)
    private const val BG_CHUNK_FRAMES = 1024 // ~23.2ms stereo buffer in background to cut JNI/mutex overhead
    private const val PLAYER_PREFS_NAME = "formatune_player_prefs"
    private const val KEY_PLAYER_SETTINGS = "player_settings_json"
    private const val KEY_LAST_TRACK = "last_track_json"

    @Serializable
    private data class PersistedPlayerSettings(
        val tempo: Double = 1.0,
        val pitchSemitones: Double = 0.0,
        val linkTempoPitch: Boolean = false,
        val loopInfinite: Boolean = false,
        val loopCount: Int = 2,
        val defaultLengthSecs: Int = 150,
        val fadeSecs: Int = 8,
        val stereoDepth: Double = 0.2,
        val echoEnabled: Boolean = true,
        val eq: EqConfig = EqConfig(),
        val showAllFiles: Boolean = false,
        val shuffleEnabled: Boolean = false,
        val selectedPlaylistId: String? = null,
        val themeMode: String = AppThemeMode.SYSTEM.prefValue,
        val controlsVisibility: ControlsVisibility = ControlsVisibility(),
    )

    @Serializable
    private data class PersistedTrackState(
        val id: String,
        val title: String,
        val subtitle: String,
        val fileName: String,
        val formatBadge: String,
        val sourceType: String,
        val assetPath: String? = null,
        val uri: String? = null,
        val treeUri: String? = null,
        val parentDocumentId: String? = null,
        val subtrackIndex: Int? = null,
        val positionMs: Long = 0L,
        val activePlaylistId: String? = null,
        val activePlaylistEntryId: String? = null,
    )

    private val persistJson = Json {
        ignoreUnknownKeys = true
        coerceInputValues = true
    }

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val initialized = AtomicBoolean(false)
    private val running = AtomicBoolean(false)
    private val trackEndTransitioning = AtomicBoolean(false)
    private val loadGeneration = AtomicLong(0L)
    private val loadMutex = Mutex()

    private lateinit var appContext: Context
    private lateinit var engine: NativeEngine
    @Volatile
    private var audioTrack: AudioTrack? = null
    private val audioTrackLock = Any()
    private val audioWakeLock = ReentrantLock()
    private val audioWakeCond = audioWakeLock.newCondition()
    private val audioSuspended = AtomicBoolean(false)
    @Volatile
    private var fgBufferFrames: Int = 4410
    @Volatile
    private var bgBufferFrames: Int = 11025
    private val audioWrittenFrames = java.util.concurrent.atomic.AtomicLong(0L)
    @Volatile
    private var measuredOutputLatencyMs: Float = -1f
    private val audioTimestamp = AudioTimestamp()
    private var lastTimestampPollNs: Long = 0L
    private var audioThread: Thread? = null
    private var tickerJob: Job? = null
    @Volatile
    private var currentItem: LibraryItem? = null

    private val _snapshot = MutableStateFlow(EngineSnapshot())
    val snapshot: StateFlow<EngineSnapshot> = _snapshot.asStateFlow()

    private val channelScopeActive = AtomicBoolean(false)
    private val uiVisible = AtomicBoolean(true)
    private val mediaSessionSyncLock = Any()
    private val mediaSessionSyncTracker = MediaSessionSyncTracker()
    private val playbackSyncEpoch = AtomicLong(0L)

    fun fillWaveform(outBuf: FloatArray): Int =
        if (::engine.isInitialized) engine.getWaveform(outBuf) else 0

    fun fillSpectrum(outBuf: FloatArray): Int =
        if (::engine.isInitialized) engine.getSpectrum(outBuf) else 0

    fun fillChannelWaveforms(outBuf: FloatArray): Int =
        if (::engine.isInitialized) engine.getChannelWaveforms(outBuf) else 0

    fun fillChannelNotes(outBuf: FloatArray): Int =
        if (::engine.isInitialized) engine.getChannelNotes(outBuf) else 0

    fun fillFallingNotes(outBuf: FloatArray): Int =
        if (::engine.isInitialized) engine.getFallingNotes(outBuf) else -1

    val audioOutputLatencyMs: Float
        get() {
            val measured = measuredOutputLatencyMs
            if (measured > 0f) return measured
            return ((fgBufferFrames.coerceAtLeast(0).toFloat() * 1000f) / SAMPLE_RATE.toFloat()).coerceIn(20f, 250f)
        }

    @Volatile
    private var notificationThemeColorArgb: Int = 0

    fun setChannelScopeActive(active: Boolean) {
        channelScopeActive.set(active)
    }

    fun setUiVisible(visible: Boolean) {
        val prev = uiVisible.getAndSet(visible)
        if (prev == visible) return
        synchronized(audioTrackLock) {
            audioTrack?.let { trk -> applyAudioTrackBufferSize(trk, visible) }
        }
        if (visible && ::engine.isInitialized) {
            scope.launch(Dispatchers.Default) {
                _snapshot.value = engine.getSnapshot()
            }
        }
    }

    fun getNotificationThemeColor(): Int = notificationThemeColorArgb

    fun setNotificationThemeColor(colorArgb: Int) {
        if (notificationThemeColorArgb == colorArgb) return
        notificationThemeColorArgb = colorArgb
        val svc = FormatunePlaybackService.activeInstance
        val snap = _snapshot.value
        if (svc != null && snap.loaded) {
            svc.syncWithSnapshot(snap)
        }
    }

    private val _library = MutableStateFlow<List<LibraryItem>>(MusicLibrary.BUNDLED_ITEMS)
    val library: StateFlow<List<LibraryItem>> = _library.asStateFlow()

    private val _browserStack = MutableStateFlow<List<BrowserLocation>>(emptyList())
    val browserStack: StateFlow<List<BrowserLocation>> = _browserStack.asStateFlow()

    private val _browserEntries = MutableStateFlow<List<BrowserEntry>>(emptyList())
    val browserEntries: StateFlow<List<BrowserEntry>> = _browserEntries.asStateFlow()

    private val _showAllFiles = MutableStateFlow(false)
    val showAllFiles: StateFlow<Boolean> = _showAllFiles.asStateFlow()

    private val _isScanningLibrary = MutableStateFlow(false)
    val isScanningLibrary: StateFlow<Boolean> = _isScanningLibrary.asStateFlow()

    private val _favoriteIds = MutableStateFlow<Set<String>>(emptySet())
    val favoriteIds: StateFlow<Set<String>> = _favoriteIds.asStateFlow()

    private val _activeLibraryId = MutableStateFlow<String?>(null)
    val activeLibraryId: StateFlow<String?> = _activeLibraryId.asStateFlow()

    private val _statusMessage = MutableStateFlow<String?>(null)
    val statusMessage: StateFlow<String?> = _statusMessage.asStateFlow()

    private val _playlists = MutableStateFlow<List<Playlist>>(emptyList())
    val playlists: StateFlow<List<Playlist>> = _playlists.asStateFlow()

    private val _activePlaylistId = MutableStateFlow<String?>(null)
    val activePlaylistId: StateFlow<String?> = _activePlaylistId.asStateFlow()

    private val _activePlaylistEntryId = MutableStateFlow<String?>(null)
    val activePlaylistEntryId: StateFlow<String?> = _activePlaylistEntryId.asStateFlow()

    private val _shuffleEnabled = MutableStateFlow(false)
    val shuffleEnabled: StateFlow<Boolean> = _shuffleEnabled.asStateFlow()

    private val _selectedPlaylistId = MutableStateFlow<String?>(null)
    val selectedPlaylistId: StateFlow<String?> = _selectedPlaylistId.asStateFlow()

    private val _themeMode = MutableStateFlow(AppThemeMode.SYSTEM)
    val themeMode: StateFlow<AppThemeMode> = _themeMode.asStateFlow()

    private val _controlsVisibility = MutableStateFlow(ControlsVisibility())
    val controlsVisibility: StateFlow<ControlsVisibility> = _controlsVisibility.asStateFlow()

    private val _exportState = MutableStateFlow(ExportUiState())
    val exportState: StateFlow<ExportUiState> = _exportState.asStateFlow()

    private var exportJob: Job? = null

    @Volatile
    private var shuffledEntryIds: List<String> = emptyList()

    fun ensureInitialized(context: Context) {
        if (!initialized.compareAndSet(false, true)) return
        appContext = context.applicationContext
        engine = NativeEngine(SAMPLE_RATE)

        // Load persisted PSF BIOS (hebios.bin), SoundFont (.sf2), decoder settings, and player settings
        loadPersistedPsfBios()
        loadPersistedSoundFont()
        loadPersistedDecoderSettings()
        _favoriteIds.value = MusicLibrary.getFavoriteIds(appContext)
        _playlists.value = PlaylistRepository.loadPlaylists(appContext)
        loadPersistedPlaybackSettings()

        refreshCurrentFolder()
        startAudioThread()
        startUiTicker()

        // Restore last played track & position (paused), or fall back to built-in showcase demo
        restoreLastTrackOrDemo()
    }

    fun refreshCurrentFolder() {
        scope.launch(Dispatchers.IO) {
            _isScanningLibrary.value = true
            try {
                val stack = _browserStack.value
                val entries = if (stack.isEmpty()) {
                    MusicLibrary.listRootEntries(appContext)
                } else {
                    val top = stack.last()
                    if (top.containerItem != null) {
                        listContainerSubtracks(top.containerItem)
                    } else {
                        MusicLibrary.listDirectoryEntries(appContext, top, _showAllFiles.value)
                    }
                }
                _browserEntries.value = entries
                val tracks = entries.filterIsInstance<BrowserEntry.Track>().map { it.item }
                if (tracks.isNotEmpty()) {
                    _library.value = tracks
                }
            } finally {
                _isScanningLibrary.value = false
            }
        }
    }

    /**
     * Opens a multi-track container (NSF / NSFE / GBS / HES / AY / KSS / SAP / FSB / Built-in Demo)
     * inside the folder browser if it has >1 subtrack; otherwise plays it directly.
     */
    fun openOrPlayItem(item: LibraryItem, onPlayStarted: () -> Unit) {
        if (!MusicLibrary.isMultiTrackContainer(item)) {
            loadLibraryItem(item, autoPlay = true)
            onPlayStarted()
            return
        }
        scope.launch(Dispatchers.IO) {
            _isScanningLibrary.value = true
            try {
                val subEntries = listContainerSubtracks(item)
                if (subEntries.size > 1) {
                    val loc = BrowserLocation(
                        label = item.fileName,
                        containerItem = item,
                    )
                    _browserStack.value = _browserStack.value + loc
                    _browserEntries.value = subEntries
                    _library.value = subEntries.map { it.item }
                } else {
                    loadLibraryItem(item, autoPlay = true)
                    kotlinx.coroutines.withContext(Dispatchers.Main) {
                        onPlayStarted()
                    }
                }
            } finally {
                _isScanningLibrary.value = false
            }
        }
    }

    private fun listContainerSubtracks(container: LibraryItem): List<BrowserEntry.Track> {
        val subs = when (container.source) {
            is LibraryItem.Source.BuiltinDemo -> listOf(
                SubtrackSummary(0, "Skyline Pulse (8-bit Overworld)", 150_000),
                SubtrackSummary(1, "Boss Encounter (Arpeggio)", 150_000),
                SubtrackSummary(2, "Starlight Ending", 150_000),
            )
            is LibraryItem.Source.AssetSample -> {
                val bytes = runCatching {
                    appContext.assets.open(container.source.assetPath).use { it.readBytes() }
                }.getOrNull() ?: return emptyList()
                engine.inspectSubtracks(bytes, container.fileName)
            }
            is LibraryItem.Source.ContentUri -> {
                val bytes = runCatching {
                    appContext.contentResolver.openInputStream(container.source.uri)?.use { it.readBytes() }
                }.getOrNull() ?: return emptyList()
                val m3uLibs = if (MusicLibrary.isGmeM3uCapable(container.fileName)) {
                    MusicLibrary.loadCompanionM3u(
                        appContext,
                        container.source.treeUri,
                        container.source.parentDocumentId,
                        container.fileName,
                    )
                } else {
                    emptyMap()
                }
                engine.inspectSubtracksWithLibs(bytes, container.fileName, m3uLibs)
            }
        }
        return subs.map { sub ->
            val num = String.format(java.util.Locale.US, "%02d", sub.index + 1)
            val secs = (sub.durationMs / 1000L).coerceAtLeast(0L)
            val durStr = String.format(java.util.Locale.US, "%d:%02d", secs / 60L, secs % 60L)
            BrowserEntry.Track(
                LibraryItem(
                    id = "${container.id}#sub:${sub.index}",
                    title = "$num. ${sub.title}",
                    subtitle = "${container.fileName} • $durStr",
                    fileName = container.fileName,
                    formatBadge = container.formatBadge,
                    source = container.source,
                    subtrackIndex = sub.index,
                )
            )
        }
    }

    fun openFolder(folder: BrowserEntry.Folder) {
        val loc = BrowserLocation(
            label = folder.name,
            treeUri = folder.treeUri,
            documentId = folder.documentId,
            isBuiltinSamples = folder.isBuiltinSamples,
        )
        _browserStack.value = _browserStack.value + loc
        refreshCurrentFolder()
    }

    fun navigateUp(): Boolean {
        val stack = _browserStack.value
        if (stack.isEmpty()) return false
        _browserStack.value = stack.dropLast(1)
        refreshCurrentFolder()
        return true
    }

    fun navigateToRoot() {
        if (_browserStack.value.isNotEmpty()) {
            _browserStack.value = emptyList()
            refreshCurrentFolder()
        }
    }

    fun navigateToStackIndex(index: Int) {
        val stack = _browserStack.value
        if (index in stack.indices) {
            _browserStack.value = stack.take(index + 1)
            refreshCurrentFolder()
        }
    }

    fun setShowAllFiles(show: Boolean) {
        _showAllFiles.value = show
        persistPlaybackSettings()
        refreshCurrentFolder()
    }

    fun removeRootFolder(folder: BrowserEntry.Folder) {
        val uri = folder.treeUri ?: return
        scope.launch(Dispatchers.IO) {
            MusicLibrary.removePersistedFolder(appContext, uri)
            refreshCurrentFolder()
            _statusMessage.value = "Removed folder: ${folder.name}"
        }
    }

    fun addFolderUri(uri: android.net.Uri) {
        scope.launch(Dispatchers.IO) {
            _isScanningLibrary.value = true
            try {
                val loc = MusicLibrary.addPersistedFolder(appContext, uri)
                if (loc != null) {
                    _browserStack.value = listOf(loc)
                    val entries = MusicLibrary.listDirectoryEntries(appContext, loc, _showAllFiles.value)
                    _browserEntries.value = entries
                    val tracks = entries.filterIsInstance<BrowserEntry.Track>().map { it.item }
                    if (tracks.isNotEmpty()) {
                        _library.value = tracks
                    }
                    _statusMessage.value = "Added folder: ${loc.label}"
                } else {
                    refreshCurrentFolder()
                }
            } catch (e: Exception) {
                _statusMessage.value = "Failed to add folder: ${e.message}"
            } finally {
                _isScanningLibrary.value = false
            }
        }
    }

    fun openSingleFileUri(uri: android.net.Uri) {
        scope.launch(Dispatchers.IO) {
            val item = MusicLibrary.registerSingleFile(appContext, uri)
            if (_browserStack.value.isEmpty()) {
                refreshCurrentFolder()
            }
            if (item != null) {
                loadLibraryItem(item, autoPlay = true)
            } else {
                _statusMessage.value = "Could not open selected file"
            }
        }
    }

    fun updateDecoderSettings(settings: DecoderSettings) {
        engine.setDecoderSettings(settings)
        _snapshot.value = engine.getSnapshot()
        if (::appContext.isInitialized) {
            runCatching {
                val encoded = Json.encodeToString(settings)
                appContext.getSharedPreferences("formatune_decoder_settings", Context.MODE_PRIVATE)
                    .edit().putString("settings_json", encoded).apply()
            }
        }
    }

    private fun loadPersistedDecoderSettings() {
        val raw = appContext.getSharedPreferences("formatune_decoder_settings", Context.MODE_PRIVATE)
            .getString("settings_json", null) ?: return
        runCatching {
            val json = Json { ignoreUnknownKeys = true; coerceInputValues = true }
            val settings = json.decodeFromString<DecoderSettings>(raw)
            engine.setDecoderSettings(settings)
        }
    }

    fun importPsfBios(uri: android.net.Uri) {
        scope.launch(Dispatchers.IO) {
            val result = runCatching {
                val bytes = appContext.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: throw IllegalStateException("Cannot read BIOS file")
                val ok = engine.setPsfBios(bytes)
                if (!ok) throw IllegalStateException("Invalid PSF BIOS file")
                val dest = java.io.File(appContext.filesDir, "hebios.bin")
                dest.writeBytes(bytes)
            }
            result.fold(
                onSuccess = {
                    _snapshot.value = engine.getSnapshot()
                    _statusMessage.value = "PSF BIOS loaded (hebios.bin)"
                },
                onFailure = { err ->
                    _statusMessage.value = err.message ?: "Failed to load PSF BIOS"
                },
            )
        }
    }

    private fun loadPersistedPsfBios() {
        val file = java.io.File(appContext.filesDir, "hebios.bin")
        if (file.exists() && file.length() >= 1024) {
            runCatching { engine.setPsfBios(file.readBytes()) }
        }
    }

    fun importSoundFont(uri: android.net.Uri) {
        scope.launch(Dispatchers.IO) {
            val result = runCatching {
                val bytes = appContext.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    ?: throw IllegalStateException("Cannot read SoundFont file")
                val name = MusicLibrary.resolveDisplayName(appContext, uri) ?: "SoundFont.sf2"
                val ok = engine.setSoundFont(bytes, name)
                if (!ok) throw IllegalStateException("Invalid SoundFont (.sf2) file")
                java.io.File(appContext.filesDir, "default.sf2").writeBytes(bytes)
                appContext.getSharedPreferences("formatune_sf2", Context.MODE_PRIVATE)
                    .edit().putString("sf2_name", name).apply()
                name
            }
            result.fold(
                onSuccess = { name ->
                    _snapshot.value = engine.getSnapshot()
                    _statusMessage.value = "SoundFont loaded: $name"
                },
                onFailure = { err ->
                    _statusMessage.value = err.message ?: "Failed to load SoundFont"
                },
            )
        }
    }

    private fun loadPersistedSoundFont() {
        val file = java.io.File(appContext.filesDir, "default.sf2")
        if (file.exists() && file.length() >= 256) {
            val name = appContext.getSharedPreferences("formatune_sf2", Context.MODE_PRIVATE)
                .getString("sf2_name", "default.sf2") ?: "default.sf2"
            runCatching { engine.setSoundFont(file.readBytes(), name) }
        }
    }

    fun toggleFavorite(id: String) {
        if (!::appContext.isInitialized) return
        _favoriteIds.value = MusicLibrary.toggleFavorite(appContext, id)
    }

    fun setEchoEnabled(enabled: Boolean) {
        engine.setEchoEnabled(enabled)
        _snapshot.value = engine.getSnapshot()
        persistPlaybackSettings()
    }

    fun setEqConfig(config: EqConfig) {
        engine.setEqConfig(config.normalized())
        _snapshot.value = engine.getSnapshot()
        persistPlaybackSettings()
    }

    private fun persistPlaybackSettings(sync: Boolean = false) {
        if (!::appContext.isInitialized || !::engine.isInitialized) return
        val cfg = engine.getSnapshot().config
        val settings = PersistedPlayerSettings(
            tempo = cfg.tempo,
            pitchSemitones = cfg.pitchSemitones,
            linkTempoPitch = cfg.linkTempoPitch,
            loopInfinite = cfg.loopMode == LoopMode.INFINITE,
            loopCount = cfg.loopCount,
            defaultLengthSecs = cfg.defaultLengthSecs,
            fadeSecs = cfg.fadeSecs,
            stereoDepth = cfg.stereoDepth,
            echoEnabled = cfg.echoEnabled,
            eq = cfg.eq,
            showAllFiles = _showAllFiles.value,
            shuffleEnabled = _shuffleEnabled.value,
            selectedPlaylistId = _selectedPlaylistId.value,
            themeMode = _themeMode.value.prefValue,
            controlsVisibility = _controlsVisibility.value,
        )
        runCatching {
            val encoded = persistJson.encodeToString(settings)
            val editor = appContext.getSharedPreferences(PLAYER_PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_PLAYER_SETTINGS, encoded)
            if (sync) editor.commit() else editor.apply()
        }
    }

    private fun loadPersistedPlaybackSettings() {
        val raw = appContext.getSharedPreferences(PLAYER_PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_PLAYER_SETTINGS, null) ?: return
        runCatching {
            val settings = persistJson.decodeFromString<PersistedPlayerSettings>(raw)
            _showAllFiles.value = settings.showAllFiles
            _shuffleEnabled.value = settings.shuffleEnabled
            _selectedPlaylistId.value = settings.selectedPlaylistId?.takeIf { id ->
                _playlists.value.any { it.id == id }
            }
            _themeMode.value = AppThemeMode.fromPref(settings.themeMode)
            _controlsVisibility.value = settings.controlsVisibility
            engine.setLinkTempoPitch(settings.linkTempoPitch)
            if (settings.linkTempoPitch) {
                engine.setTempo(settings.tempo)
            } else {
                engine.setTempo(settings.tempo)
                engine.setPitchSemitones(settings.pitchSemitones)
            }
            engine.setLoopMode(settings.loopInfinite)
            engine.setLoopCount(settings.loopCount)
            engine.setDefaultLengthSecs(settings.defaultLengthSecs)
            engine.setFadeSecs(settings.fadeSecs)
            engine.setStereoDepth(settings.stereoDepth)
            engine.setEchoEnabled(settings.echoEnabled)
            engine.setEqConfig(settings.eq)
            _snapshot.value = engine.getSnapshot()
        }
    }

    fun persistPlaybackState(sync: Boolean = false) {
        if (!::appContext.isInitialized || !::engine.isInitialized) return
        val item = currentItem ?: return
        val snap = engine.getSnapshot()
        if (!snap.loaded) return
        val subIdx = snap.metadata.trackIndex
        val plId = _activePlaylistId.value
        val plEntryId = _activePlaylistEntryId.value
        val state = when (val src = item.source) {
            is LibraryItem.Source.BuiltinDemo -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "demo",
                subtrackIndex = subIdx,
                positionMs = snap.positionMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
            is LibraryItem.Source.AssetSample -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "asset",
                assetPath = src.assetPath,
                subtrackIndex = subIdx,
                positionMs = snap.positionMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
            is LibraryItem.Source.ContentUri -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "content",
                uri = src.uri.toString(),
                treeUri = src.treeUri?.toString(),
                parentDocumentId = src.parentDocumentId,
                subtrackIndex = subIdx,
                positionMs = snap.positionMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
        }
        runCatching {
            val encoded = persistJson.encodeToString(state)
            val editor = appContext.getSharedPreferences(PLAYER_PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_LAST_TRACK, encoded)
            if (sync) editor.commit() else editor.apply()
        }
        persistPlaybackSettings(sync = sync)
    }

    private fun persistPlaybackPositionOnly(posMs: Long = engine.getPositionMs()) {
        if (!::appContext.isInitialized || !::engine.isInitialized) return
        val item = currentItem ?: return
        val snap = _snapshot.value
        if (!snap.loaded) return
        val subIdx = snap.metadata.trackIndex
        val plId = _activePlaylistId.value
        val plEntryId = _activePlaylistEntryId.value
        val state = when (val src = item.source) {
            is LibraryItem.Source.BuiltinDemo -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "demo",
                subtrackIndex = subIdx,
                positionMs = posMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
            is LibraryItem.Source.AssetSample -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "asset",
                assetPath = src.assetPath,
                subtrackIndex = subIdx,
                positionMs = posMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
            is LibraryItem.Source.ContentUri -> PersistedTrackState(
                id = item.id,
                title = item.title,
                subtitle = item.subtitle,
                fileName = item.fileName,
                formatBadge = item.formatBadge,
                sourceType = "content",
                uri = src.uri.toString(),
                treeUri = src.treeUri?.toString(),
                parentDocumentId = src.parentDocumentId,
                subtrackIndex = subIdx,
                positionMs = posMs,
                activePlaylistId = plId,
                activePlaylistEntryId = plEntryId,
            )
        }
        runCatching {
            val encoded = persistJson.encodeToString(state)
            appContext.getSharedPreferences(PLAYER_PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_LAST_TRACK, encoded)
                .apply()
        }
    }

    private fun restoreLastTrackOrDemo() {
        val raw = appContext.getSharedPreferences(PLAYER_PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_LAST_TRACK, null)
        if (raw == null) {
            loadLibraryItem(MusicLibrary.BUILTIN_DEMO_ITEM, autoPlay = false)
            return
        }
        val state = runCatching {
            persistJson.decodeFromString<PersistedTrackState>(raw)
        }.getOrNull()
        val item = state?.let { s ->
            val src: LibraryItem.Source? = when (s.sourceType) {
                "demo" -> LibraryItem.Source.BuiltinDemo
                "asset" -> s.assetPath?.let { LibraryItem.Source.AssetSample(it) }
                "content" -> s.uri?.let { u ->
                    LibraryItem.Source.ContentUri(
                        uri = Uri.parse(u),
                        treeUri = s.treeUri?.let { Uri.parse(it) },
                        parentDocumentId = s.parentDocumentId,
                    )
                }
                else -> null
            }
            src?.let {
                LibraryItem(
                    id = s.id,
                    title = s.title,
                    subtitle = s.subtitle,
                    fileName = s.fileName,
                    formatBadge = s.formatBadge,
                    source = it,
                    subtrackIndex = s.subtrackIndex,
                )
            }
        }
        if (item == null) {
            loadLibraryItem(MusicLibrary.BUILTIN_DEMO_ITEM, autoPlay = false)
            return
        }
        val restoredPl = state.activePlaylistId?.let { plId ->
            _playlists.value.firstOrNull { it.id == plId }
        }
        val keepPlaylist = restoredPl != null && restoredPl.items.isNotEmpty()
        if (keepPlaylist && restoredPl != null) {
            val resolvedEntryId = state.activePlaylistEntryId
                ?.takeIf { eid -> restoredPl.items.any { it.entryId == eid } }
                ?: restoredPl.items.firstOrNull { it.itemId == item.id }?.entryId
                ?: restoredPl.items.first().entryId
            _activePlaylistId.value = restoredPl.id
            _activePlaylistEntryId.value = resolvedEntryId
            if (_selectedPlaylistId.value == null) {
                _selectedPlaylistId.value = restoredPl.id
                persistPlaybackSettings(sync = true)
            }
            if (_shuffleEnabled.value) {
                rebuildShuffleOrder(restoredPl, resolvedEntryId)
            }
        } else if (item.source is LibraryItem.Source.ContentUri &&
            item.source.treeUri != null &&
            item.source.parentDocumentId != null
        ) {
            val loc = BrowserLocation(
                label = item.fileName,
                treeUri = item.source.treeUri,
                documentId = item.source.parentDocumentId,
            )
            scope.launch(Dispatchers.IO) {
                val tracks = MusicLibrary.listDirectoryEntries(appContext, loc, _showAllFiles.value)
                    .filterIsInstance<BrowserEntry.Track>()
                    .map { it.item }
                if (tracks.isNotEmpty()) {
                    _library.value = tracks
                }
            }
        }
        loadLibraryItem(
            item = item,
            autoPlay = false,
            initialPositionMs = state.positionMs.coerceAtLeast(0L),
            fallbackToDemoOnFailure = true,
            preservePlaylistContext = keepPlaylist,
        )
    }

    fun loadLibraryItem(
        item: LibraryItem,
        autoPlay: Boolean = true,
        initialPositionMs: Long = 0L,
        fallbackToDemoOnFailure: Boolean = false,
        preservePlaylistContext: Boolean = false,
    ) {
        val gen = loadGeneration.incrementAndGet()
        val prevLibraryId = _activeLibraryId.value
        _activeLibraryId.value = item.id
        scope.launch(Dispatchers.IO) {
            try {
                if (loadGeneration.get() != gen) return@launch

                val prefetched: Any? = when (val src = item.source) {
                    is LibraryItem.Source.BuiltinDemo -> Unit
                    is LibraryItem.Source.AssetSample -> {
                        runCatching {
                            appContext.assets.open(src.assetPath).use { it.readBytes() }
                        }
                    }
                    is LibraryItem.Source.ContentUri -> {
                        runCatching {
                            val bytes = appContext.contentResolver.openInputStream(src.uri)?.use { it.readBytes() }
                                ?: throw IllegalStateException("Cannot read file stream")
                            val ext = item.fileName.substringAfterLast('.', "").lowercase()
                            val libs: Map<String, ByteArray>? = if (ext == "minipsf" || ext == "minipsf2" || ext == "psf" || ext == "psf2" ||
                                ext == "minigsf" || ext == "gsf" || ext == "mini2sf" || ext == "2sf" || ext == "usf" || ext == "miniusf"
                            ) {
                                MusicLibrary.loadSiblingPsfLibs(
                                    appContext,
                                    src.treeUri,
                                    src.parentDocumentId,
                                )
                            } else if (MusicLibrary.isGmeM3uCapable(item.fileName)) {
                                MusicLibrary.loadCompanionM3u(
                                    appContext,
                                    src.treeUri,
                                    src.parentDocumentId,
                                    item.fileName,
                                )
                            } else {
                                null
                            }
                            bytes to libs
                        }
                    }
                }

                if (loadGeneration.get() != gen) return@launch

                loadMutex.withLock {
                    if (loadGeneration.get() != gen) return@withLock
                    val result: Result<EngineSnapshot> = withAudioFlush {
                        val loadRes: Result<EngineSnapshot> = when (item.source) {
                            is LibraryItem.Source.BuiltinDemo -> engine.loadDemo()
                            is LibraryItem.Source.AssetSample -> {
                                @Suppress("UNCHECKED_CAST")
                                val byteRes = prefetched as Result<ByteArray>
                                byteRes.fold(
                                    onSuccess = { bytes -> engine.loadBytes(bytes, item.fileName) },
                                    onFailure = { err -> Result.failure(err) },
                                )
                            }
                            is LibraryItem.Source.ContentUri -> {
                                @Suppress("UNCHECKED_CAST")
                                val pairRes = prefetched as Result<Pair<ByteArray, Map<String, ByteArray>?>>
                                pairRes.fold(
                                    onSuccess = { (bytes, libs) ->
                                        if (libs != null) {
                                            engine.loadBytesWithLibs(bytes, item.fileName, libs)
                                        } else {
                                            engine.loadBytes(bytes, item.fileName)
                                        }
                                    },
                                    onFailure = { err -> Result.failure(err) },
                                )
                            }
                        }
                        if (loadRes.isSuccess) {
                            val targetSub = item.subtrackIndex
                            if (targetSub != null && targetSub > 0) {
                                engine.selectTrack(targetSub)
                            }
                            if (initialPositionMs > 0L) {
                                try {
                                    engine.seekMs(initialPositionMs)
                                } catch (_: Throwable) {
                                    runCatching { engine.seekMs(0L) }
                                }
                            }
                            engine.setPlaying(autoPlay)
                        }
                        loadRes
                    }

                    result.fold(
                        onSuccess = {
                            currentItem = item
                            _activeLibraryId.value = item.id
                            if (!preservePlaylistContext) {
                                _activePlaylistId.value = null
                                _activePlaylistEntryId.value = null
                                shuffledEntryIds = emptyList()
                            }
                            val snap = engine.getSnapshot()
                            _snapshot.value = snap
                            _statusMessage.value = null
                            updateForegroundService(snap)
                            persistPlaybackState(sync = true)
                        },
                        onFailure = { err ->
                            android.util.Log.e("FormatuneNative", "Failed to load ${item.fileName}: ${err.message}", err)
                            _activeLibraryId.value = prevLibraryId
                            if (fallbackToDemoOnFailure && item.source !is LibraryItem.Source.BuiltinDemo) {
                                loadLibraryItem(MusicLibrary.BUILTIN_DEMO_ITEM, autoPlay = false)
                            } else {
                                _statusMessage.value = err.message ?: "Failed to decode file"
                            }
                        },
                    )
                }
            } finally {
                if (loadGeneration.get() == gen) {
                    trackEndTransitioning.set(false)
                }
            }
        }
    }

    fun togglePlayPause() {
        val current = engine.getSnapshot()
        if (!current.loaded) {
            loadLibraryItem(MusicLibrary.BUILTIN_DEMO_ITEM, autoPlay = true)
            return
        }
        setPlaying(!current.isPlaying)
    }

    fun setPlaying(playing: Boolean) {
        val current = engine.getSnapshot()
        if (!current.loaded) {
            if (playing) {
                loadLibraryItem(MusicLibrary.BUILTIN_DEMO_ITEM, autoPlay = true)
            }
            return
        }
        if (current.isPlaying == playing) {
            if (playing) {
                playAudioTrackIfNeeded()
                wakeAudioThread()
                updateForegroundService(current)
            }
            return
        }
        if (playing) {
            engine.setPlaying(true)
            playAudioTrackIfNeeded()
            wakeAudioThread()
        } else {
            withAudioFlush {
                engine.setPlaying(false)
            }
        }
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackState()
    }

    fun stopPlaybackFromNotification() {
        if (!::engine.isInitialized) return
        withAudioFlush {
            engine.setPlaying(false)
        }
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        synchronized(mediaSessionSyncLock) {
            playbackSyncEpoch.incrementAndGet()
            mediaSessionSyncTracker.reset()
        }
        persistPlaybackState(sync = true)
    }

    fun selectSubtrack(index: Int) {
        withAudioFlush {
            engine.selectTrack(index)
        }.onSuccess { snap ->
            _snapshot.value = snap
            updateForegroundService(snap)
            persistPlaybackState()
        }
    }

    fun nextTrack() {
        if (advancePlaylist(+1)) return
        val snap = engine.getSnapshot()
        if (snap.loaded && snap.metadata.trackIndex + 1 < snap.metadata.trackCount) {
            selectSubtrack(snap.metadata.trackIndex + 1)
            return
        }
        val items = _library.value
        if (items.isNotEmpty()) {
            val curIdx = items.indexOfFirst { it.id == _activeLibraryId.value }
            val nextIdx = if (curIdx >= 0) (curIdx + 1) % items.size else 0
            loadLibraryItem(items[nextIdx], autoPlay = true)
        }
    }

    fun previousTrack() {
        val snap = engine.getSnapshot()
        if (snap.loaded && snap.positionMs > 3_000) {
            seekMs(0)
            return
        }
        if (advancePlaylist(-1)) return
        if (snap.loaded && snap.metadata.trackIndex > 0) {
            selectSubtrack(snap.metadata.trackIndex - 1)
            return
        }
        val items = _library.value
        if (items.isNotEmpty()) {
            val curIdx = items.indexOfFirst { it.id == _activeLibraryId.value }
            val prevIdx = if (curIdx > 0) curIdx - 1 else items.lastIndex
            loadLibraryItem(items[prevIdx], autoPlay = true)
        }
    }

    private fun rebuildShuffleOrder(playlist: Playlist, anchorEntryId: String?) {
        val ids = playlist.items.map { it.entryId }
        if (ids.isEmpty()) {
            shuffledEntryIds = emptyList()
            return
        }
        shuffledEntryIds = if (anchorEntryId != null && anchorEntryId in ids) {
            listOf(anchorEntryId) + ids.filter { it != anchorEntryId }.shuffled()
        } else {
            ids.shuffled()
        }
    }

    private fun orderedEntriesFor(playlist: Playlist): List<PlaylistEntry> {
        if (!_shuffleEnabled.value) return playlist.items
        val byId = playlist.items.associateBy { it.entryId }
        val valid = shuffledEntryIds.mapNotNull { byId[it] }
        if (valid.size == playlist.items.size) return valid
        rebuildShuffleOrder(playlist, _activePlaylistEntryId.value)
        return shuffledEntryIds.mapNotNull { byId[it] }
    }

    private fun advancePlaylist(delta: Int): Boolean {
        val plId = _activePlaylistId.value ?: return false
        val pl = _playlists.value.firstOrNull { it.id == plId }
        if (pl == null || pl.items.isEmpty()) {
            _activePlaylistId.value = null
            _activePlaylistEntryId.value = null
            shuffledEntryIds = emptyList()
            return false
        }
        val ordered = orderedEntriesFor(pl)
        val curIdx = ordered.indexOfFirst { it.entryId == _activePlaylistEntryId.value }
        val nextIdx = if (curIdx < 0) 0 else ((curIdx + delta) % ordered.size + ordered.size) % ordered.size
        val nextEntry = ordered[nextIdx]
        val nextItem = nextEntry.toLibraryItem() ?: return false
        _activePlaylistEntryId.value = nextEntry.entryId
        loadLibraryItem(nextItem, autoPlay = true, preservePlaylistContext = true)
        return true
    }

    fun setShuffleEnabled(enabled: Boolean) {
        _shuffleEnabled.value = enabled
        val pl = _activePlaylistId.value?.let { id -> _playlists.value.firstOrNull { it.id == id } }
        if (pl != null && enabled) {
            rebuildShuffleOrder(pl, _activePlaylistEntryId.value)
        } else if (!enabled) {
            shuffledEntryIds = emptyList()
        }
        persistPlaybackSettings()
    }

    fun playPlaylist(playlistId: String, startEntryIndex: Int = 0, shuffle: Boolean? = null) {
        val pl = _playlists.value.firstOrNull { it.id == playlistId } ?: return
        if (pl.items.isEmpty()) {
            _statusMessage.value = "Playlist \"${pl.name}\" is empty"
            return
        }
        val effectiveShuffle = shuffle ?: _shuffleEnabled.value
        _shuffleEnabled.value = effectiveShuffle
        val safeIdx = startEntryIndex.coerceIn(0, pl.items.lastIndex)
        val startEntry = if (shuffle == true && startEntryIndex == 0) {
            pl.items.random()
        } else {
            pl.items[safeIdx]
        }
        val item = startEntry.toLibraryItem() ?: return
        _activePlaylistId.value = pl.id
        _activePlaylistEntryId.value = startEntry.entryId
        _selectedPlaylistId.value = pl.id
        if (effectiveShuffle) {
            rebuildShuffleOrder(pl, startEntry.entryId)
        } else {
            shuffledEntryIds = emptyList()
        }
        persistPlaybackSettings(sync = true)
        loadLibraryItem(item, autoPlay = true, preservePlaylistContext = true)
    }

    fun selectPlaylist(playlistId: String?) {
        val validId = playlistId?.takeIf { id -> _playlists.value.any { it.id == id } }
        if (_selectedPlaylistId.value != validId) {
            _selectedPlaylistId.value = validId
            persistPlaybackSettings(sync = true)
        }
    }

    fun createPlaylist(name: String): Playlist? {
        if (!::appContext.isInitialized) return null
        val (updated, created) = PlaylistRepository.createPlaylist(_playlists.value, name)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
        return created
    }

    fun renamePlaylist(playlistId: String, newName: String) {
        if (!::appContext.isInitialized) return
        val updated = PlaylistRepository.renamePlaylist(_playlists.value, playlistId, newName)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
    }

    fun deletePlaylist(playlistId: String) {
        if (!::appContext.isInitialized) return
        val updated = PlaylistRepository.deletePlaylist(_playlists.value, playlistId)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
        if (_activePlaylistId.value == playlistId) {
            _activePlaylistId.value = null
            _activePlaylistEntryId.value = null
            shuffledEntryIds = emptyList()
            persistPlaybackState(sync = true)
        }
        if (_selectedPlaylistId.value == playlistId) {
            _selectedPlaylistId.value = null
            persistPlaybackSettings(sync = true)
        }
    }

    fun addLibraryItemToPlaylist(playlistId: String, item: LibraryItem) {
        addLibraryItemsToPlaylist(playlistId, listOf(item))
    }

    fun addLibraryItemsToPlaylist(playlistId: String, items: List<LibraryItem>) {
        if (!::appContext.isInitialized || items.isEmpty()) return
        val entries = items.map { PlaylistEntry.fromLibraryItem(it) }
        val updated = PlaylistRepository.addEntries(_playlists.value, playlistId, entries)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
        val plName = updated.firstOrNull { it.id == playlistId }?.name ?: "Playlist"
        _statusMessage.value = if (entries.size == 1) {
            "Added \"${entries.first().title}\" to $plName"
        } else {
            "Added ${entries.size} tracks to $plName"
        }
    }

    fun addCurrentTrackToPlaylist(playlistId: String) {
        if (!::appContext.isInitialized) return
        val item = currentItem ?: return
        val snap = engine.getSnapshot()
        val entry = if (snap.loaded && snap.metadata.trackCount > 1) {
            val sub = snap.metadata.trackIndex
            val songTitle = snap.metadata.song.ifBlank { item.title }
            val subDesc = listOfNotNull(
                snap.metadata.game.takeIf { it.isNotBlank() && it != songTitle },
                item.fileName,
            ).joinToString(" • ")
            PlaylistEntry.fromLibraryItem(
                item = item,
                overrideTitle = songTitle,
                overrideSubtitle = subDesc.ifBlank { item.subtitle },
                overrideSubtrackIndex = sub,
            )
        } else {
            PlaylistEntry.fromLibraryItem(item)
        }
        val updated = PlaylistRepository.addEntries(_playlists.value, playlistId, listOf(entry))
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
        val plName = updated.firstOrNull { it.id == playlistId }?.name ?: "Playlist"
        _statusMessage.value = "Added \"${entry.title}\" to $plName"
    }

    fun removePlaylistEntry(playlistId: String, entryId: String) {
        if (!::appContext.isInitialized) return
        val updated = PlaylistRepository.removeEntry(_playlists.value, playlistId, entryId)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
        if (_activePlaylistId.value == playlistId && _activePlaylistEntryId.value == entryId) {
            _activePlaylistEntryId.value = null
        }
    }

    fun movePlaylistEntry(playlistId: String, fromIndex: Int, toIndex: Int) {
        if (!::appContext.isInitialized) return
        val updated = PlaylistRepository.moveEntry(_playlists.value, playlistId, fromIndex, toIndex)
        _playlists.value = updated
        PlaylistRepository.savePlaylists(appContext, updated)
    }

    fun seekMs(ms: Long) {
        withAudioFlush {
            engine.seekMs(ms.coerceAtLeast(0L))
        }
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackState()
    }

    fun toggleVoiceMute(index: Int) {
        engine.toggleVoiceMute(index)
        _snapshot.value = engine.getSnapshot()
    }

    fun toggleVoiceSolo(index: Int) {
        engine.toggleVoiceSolo(index)
        _snapshot.value = engine.getSnapshot()
    }

    fun resetMixer() {
        engine.resetMixer()
        _snapshot.value = engine.getSnapshot()
    }

    fun setTempo(tempo: Double) {
        engine.setTempo(tempo)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setPitchSemitones(semitones: Double) {
        engine.setPitchSemitones(semitones)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        if (snap.config.linkTempoPitch) {
            updateForegroundService(snap)
        }
        persistPlaybackSettings()
    }

    fun setLinkTempoPitch(linked: Boolean) {
        engine.setLinkTempoPitch(linked)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun resetTempoPitch() {
        engine.resetTempoPitch()
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setLoopMode(infinite: Boolean) {
        engine.setLoopMode(infinite)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setLoopCount(count: Int) {
        engine.setLoopCount(count)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setDefaultLengthSecs(secs: Int) {
        engine.setDefaultLengthSecs(secs)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setFadeSecs(secs: Int) {
        engine.setFadeSecs(secs)
        val snap = engine.getSnapshot()
        _snapshot.value = snap
        updateForegroundService(snap)
        persistPlaybackSettings()
    }

    fun setStereoDepth(depth: Double) {
        engine.setStereoDepth(depth)
        _snapshot.value = engine.getSnapshot()
        persistPlaybackSettings()
    }

    fun setThemeMode(mode: AppThemeMode) {
        if (_themeMode.value != mode) {
            _themeMode.value = mode
            persistPlaybackSettings(sync = true)
        }
    }

    fun updateControlsVisibility(visibility: ControlsVisibility) {
        if (_controlsVisibility.value != visibility) {
            _controlsVisibility.value = visibility
            persistPlaybackSettings(sync = true)
        }
    }

    fun clearStatusMessage() {
        _statusMessage.value = null
    }

    private fun applyAudioTrackBufferSize(track: AudioTrack, visible: Boolean) {
        if (track.state != AudioTrack.STATE_INITIALIZED) return
        val targetFrames = if (visible) fgBufferFrames else bgBufferFrames
        runCatching {
            track.setBufferSizeInFrames(targetFrames)
        }
    }

    private fun createAudioTrack(): AudioTrack {
        val minBufBytes = AudioTrack.getMinBufferSize(
            SAMPLE_RATE,
            AudioFormat.CHANNEL_OUT_STEREO,
            AudioFormat.ENCODING_PCM_16BIT,
        ).coerceAtLeast(FG_CHUNK_FRAMES * 8)
        val minFrames = (minBufBytes / 4).coerceAtLeast(FG_CHUNK_FRAMES)
        // Allocate >= 250ms (and >= 6x minBuf) capacity for resilient background playback
        val capacityBytes = maxOf(minBufBytes * 6, (SAMPLE_RATE / 4) * 4)

        val track = AudioTrack.Builder()
            .setAudioAttributes(
                AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_MEDIA)
                    .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                    .build(),
            )
            .setAudioFormat(
                AudioFormat.Builder()
                    .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
                    .setSampleRate(SAMPLE_RATE)
                    .setChannelMask(AudioFormat.CHANNEL_OUT_STEREO)
                    .build(),
            )
            .setBufferSizeInBytes(capacityBytes)
            .setTransferMode(AudioTrack.MODE_STREAM)
            .setPerformanceMode(AudioTrack.PERFORMANCE_MODE_NONE)
            .build()

        val capacityFrames = track.bufferCapacityInFrames.coerceAtLeast(minFrames)
        fgBufferFrames = maxOf(minFrames * 2, SAMPLE_RATE / 10).coerceIn(1, capacityFrames)
        bgBufferFrames = capacityFrames
        applyAudioTrackBufferSize(track, uiVisible.get())
        return track
    }

    private fun pauseAndFlushAudioTrack() {
        synchronized(audioTrackLock) {
            audioTrack?.let { trk ->
                if (trk.state == AudioTrack.STATE_INITIALIZED) {
                    runCatching { trk.pause() }
                    runCatching { trk.flush() }
                    audioWrittenFrames.set(0L)
                }
            }
        }
    }

    private fun playAudioTrackIfNeeded() {
        synchronized(audioTrackLock) {
            audioTrack?.let { trk ->
                if (trk.state == AudioTrack.STATE_INITIALIZED && trk.playState != AudioTrack.PLAYSTATE_PLAYING) {
                    runCatching { trk.flush() }
                    audioWrittenFrames.set(0L)
                    runCatching { trk.play() }
                }
            }
        }
    }

    private fun <T> withAudioFlush(block: () -> T): T {
        playbackSyncEpoch.incrementAndGet()
        audioSuspended.set(true)
        pauseAndFlushAudioTrack()
        return try {
            block()
        } finally {
            playbackSyncEpoch.incrementAndGet()
            if (::engine.isInitialized && engine.getSnapshot().isPlaying) {
                playAudioTrackIfNeeded()
            } else {
                pauseAndFlushAudioTrack()
            }
            audioSuspended.set(false)
            wakeAudioThread()
        }
    }

    private fun wakeAudioThread() {
        audioWakeLock.lock()
        try {
            audioWakeCond.signalAll()
        } finally {
            audioWakeLock.unlock()
        }
    }

    private fun waitAudioSignal(timeoutMs: Long) {
        audioWakeLock.lock()
        try {
            audioWakeCond.await(timeoutMs, TimeUnit.MILLISECONDS)
        } catch (_: InterruptedException) {
            Thread.currentThread().interrupt()
        } finally {
            audioWakeLock.unlock()
        }
    }

    private fun rebuildAudioTrackOnError() {
        synchronized(audioTrackLock) {
            audioTrack?.let { old ->
                runCatching { old.pause() }
                runCatching { old.flush() }
                runCatching { old.stop() }
                runCatching { old.release() }
            }
            audioWrittenFrames.set(0L)
            audioTrack = runCatching {
                createAudioTrack().also { trk ->
                    if (::engine.isInitialized && engine.getSnapshot().isPlaying) {
                        trk.play()
                    }
                }
            }.getOrNull()
        }
    }

    private fun startAudioThread() {
        if (!running.compareAndSet(false, true)) return

        synchronized(audioTrackLock) {
            audioTrack = createAudioTrack()
        }

        audioThread = Thread({
            try {
                Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_AUDIO)
            } catch (_: Throwable) {
                Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
            }
            val fgPcm = ShortArray(FG_CHUNK_FRAMES * 2)
            val bgPcm = ShortArray(BG_CHUNK_FRAMES * 2)

            while (running.get()) {
                if (audioSuspended.get()) {
                    waitAudioSignal(15)
                    continue
                }
                val visible = uiVisible.get()
                val pcm = if (visible) fgPcm else bgPcm
                val status = engine.renderPcm(pcm, vizEnabled = visible)
                if (audioSuspended.get()) {
                    continue
                }
                when (status) {
                    NativeEngine.STATUS_PLAYING -> {
                        val trk = audioTrack
                        if (trk == null || trk.state != AudioTrack.STATE_INITIALIZED) {
                            waitAudioSignal(25)
                        } else {
                            val written = trk.write(pcm, 0, pcm.size, AudioTrack.WRITE_BLOCKING)
                            if (written > 0) {
                                val totalFrames = audioWrittenFrames.addAndGet((written / 2).toLong())
                                val nowNs = System.nanoTime()
                                if (nowNs - lastTimestampPollNs >= 45_000_000L) {
                                    lastTimestampPollNs = nowNs
                                    if (trk.getTimestamp(audioTimestamp) && audioTimestamp.framePosition > 0L && audioTimestamp.nanoTime > 0L) {
                                        val elapsedNs = (nowNs - audioTimestamp.nanoTime).coerceIn(-50_000_000L, 500_000_000L)
                                        val presented = audioTimestamp.framePosition.toDouble() +
                                            (elapsedNs.toDouble() * SAMPLE_RATE.toDouble() / 1_000_000_000.0)
                                        val rawLatMs = ((totalFrames.toDouble() - presented) * 1000.0 / SAMPLE_RATE.toDouble()).toFloat()
                                        if (rawLatMs in 10f..600f) {
                                            val prev = measuredOutputLatencyMs
                                            measuredOutputLatencyMs = if (prev <= 0f) rawLatMs else (prev * 0.78f + rawLatMs * 0.22f)
                                        }
                                    }
                                }
                            } else if (written < 0) {
                                if (written == AudioTrack.ERROR_DEAD_OBJECT) {
                                    rebuildAudioTrackOnError()
                                } else {
                                    waitAudioSignal(10)
                                }
                            }
                        }
                    }
                    NativeEngine.STATUS_TRACK_ENDED -> {
                        // Immediately pause engine so the audio thread won't re-emit STATUS_TRACK_ENDED
                        // while the next file/track loads asynchronously on Dispatchers.IO.
                        engine.setPlaying(false)
                        val trk = audioTrack
                        if (trk != null && trk.state == AudioTrack.STATE_INITIALIZED) {
                            trk.write(pcm, 0, pcm.size, AudioTrack.WRITE_BLOCKING)
                        }
                        onTrackEnded()
                    }
                    else -> {
                        waitAudioSignal(50)
                    }
                }
            }
        }, "FormatuneAudioThread").apply {
            priority = Thread.MAX_PRIORITY
            isDaemon = true
            start()
        }
    }

    private fun onTrackEnded() {
        if (!trackEndTransitioning.compareAndSet(false, true)) return
        if (advancePlaylist(+1)) return
        val snap = engine.getSnapshot()
        if (snap.metadata.trackIndex + 1 < snap.metadata.trackCount) {
            engine.selectTrack(snap.metadata.trackIndex + 1)
            engine.setPlaying(true)
            playAudioTrackIfNeeded()
            trackEndTransitioning.set(false)
            val updated = engine.getSnapshot()
            _snapshot.value = updated
            updateForegroundService(updated)
            persistPlaybackState()
        } else {
            val items = _library.value
            if (items.size > 1) {
                val curIdx = items.indexOfFirst { it.id == _activeLibraryId.value }
                val nextIdx = if (curIdx >= 0) (curIdx + 1) % items.size else 0
                loadLibraryItem(items[nextIdx], autoPlay = true)
            } else {
                engine.selectTrack(0)
                engine.setPlaying(true)
                playAudioTrackIfNeeded()
                trackEndTransitioning.set(false)
                val updated = engine.getSnapshot()
                _snapshot.value = updated
                updateForegroundService(updated)
                persistPlaybackState()
            }
        }
    }

    private fun startUiTicker() {
        tickerJob?.cancel()
        tickerJob = scope.launch {
            var elapsedSincePersistMs = 0L
            var elapsedSinceWakeLockRefreshMs = 0L
            while (true) {
                val visible = uiVisible.get()
                val intervalMs = when {
                    !visible -> 1000L
                    _snapshot.value.isPlaying -> 150L
                    else -> 200L
                }
                delay(intervalMs)
                if (!::engine.isInitialized) continue
                val epochBefore = playbackSyncEpoch.get()
                if (visible) {
                    val snap = engine.getSnapshot()
                    _snapshot.value = snap
                    if (snap.isPlaying) {
                        syncMediaSessionPositionIfNeeded(snap, epochBefore)
                        elapsedSincePersistMs += intervalMs
                        if (elapsedSincePersistMs >= 3000L) {
                            elapsedSincePersistMs = 0L
                            persistPlaybackState()
                        }
                    }
                } else if (_snapshot.value.isPlaying) {
                    val rawPosMs = engine.getPositionMs()
                    val bgSnap = _snapshot.value.copy(positionMs = rawPosMs)
                    syncMediaSessionPositionIfNeeded(bgSnap, epochBefore)
                    elapsedSincePersistMs += intervalMs
                    if (elapsedSincePersistMs >= 5000L) {
                        elapsedSincePersistMs = 0L
                        persistPlaybackPositionOnly(rawPosMs)
                    }
                    elapsedSinceWakeLockRefreshMs += intervalMs
                    if (elapsedSinceWakeLockRefreshMs >= 10 * 60 * 1000L) {
                        elapsedSinceWakeLockRefreshMs = 0L
                        FormatunePlaybackService.activeInstance?.refreshWakeLockIfPlaying()
                    }
                }
            }
        }
    }

    private fun syncMediaSessionPositionIfNeeded(snap: EngineSnapshot, epochBefore: Long) {
        if (!::appContext.isInitialized || !snap.loaded || !snap.isPlaying) return
        val svc = FormatunePlaybackService.activeInstance
        val now = SystemClock.elapsedRealtime()
        val action = synchronized(mediaSessionSyncLock) {
            if (playbackSyncEpoch.get() != epochBefore) {
                MediaSessionSyncAction.NONE
            } else {
                mediaSessionSyncTracker.evaluateTick(
                    snapshot = snap,
                    nowElapsedMs = now,
                    serviceReady = svc != null,
                )
            }
        }
        when (action) {
            MediaSessionSyncAction.NONE -> Unit
            MediaSessionSyncAction.POSITION_ONLY -> svc?.syncPlaybackPosition(snap)
            MediaSessionSyncAction.FULL_SYNC -> updateForegroundService(snap)
        }
    }

    fun shutdownForTaskKill(context: Context) {
        if (!::appContext.isInitialized) {
            appContext = context.applicationContext
        }
        persistPlaybackState(sync = true)
        synchronized(mediaSessionSyncLock) {
            playbackSyncEpoch.incrementAndGet()
            mediaSessionSyncTracker.reset()
        }
        running.set(false)
        audioSuspended.set(true)
        if (::engine.isInitialized) {
            runCatching { engine.setPlaying(false) }
        }
        tickerJob?.cancel()
        tickerJob = null
        wakeAudioThread()
        audioThread?.interrupt()
        audioThread = null
        synchronized(audioTrackLock) {
            audioTrack?.let { trk ->
                runCatching { trk.pause() }
                runCatching { trk.flush() }
                runCatching { trk.stop() }
                runCatching { trk.release() }
            }
            audioTrack = null
        }
        runCatching {
            File(appContext.cacheDir, "export_clipboard").deleteRecursively()
        }
        initialized.set(false)
    }

    private fun updateForegroundService(snap: EngineSnapshot) {
        if (!::appContext.isInitialized) return
        val now = SystemClock.elapsedRealtime()
        synchronized(mediaSessionSyncLock) {
            playbackSyncEpoch.incrementAndGet()
            mediaSessionSyncTracker.recordFullSync(snap, now)
        }
        val svc = FormatunePlaybackService.activeInstance
        if (snap.isPlaying) {
            if (svc != null && FormatunePlaybackService.isInForeground) {
                svc.syncWithSnapshot(snap)
            } else {
                val intent = Intent(appContext, FormatunePlaybackService::class.java).apply {
                    action = FormatunePlaybackService.ACTION_SYNC
                    putExtra(FormatunePlaybackService.EXTRA_STARTED_FOREGROUND, true)
                }
                runCatching { ContextCompat.startForegroundService(appContext, intent) }
            }
        } else if (svc != null) {
            svc.syncWithSnapshot(snap)
        }
    }

    // --- Track Audio Export / Conversion ---

    fun getCurrentExportItem(): LibraryItem? {
        val snap = _snapshot.value
        val cur = currentItem ?: if (snap.loaded) MusicLibrary.BUILTIN_DEMO_ITEM else return null
        val displayTitle = snap.metadata.song.ifBlank { cur.title }
        return cur.copy(
            title = displayTitle,
            subtrackIndex = if (snap.metadata.trackCount > 1) snap.metadata.trackIndex else cur.subtrackIndex,
        )
    }

    fun clearExportStatus() {
        val cur = _exportState.value
        if (!cur.isExporting) {
            _exportState.value = ExportUiState()
        }
    }

    fun cancelExport() {
        if (::engine.isInitialized) {
            engine.cancelExport()
        }
    }

    fun startExport(
        item: LibraryItem,
        format: ExportFormat = ExportFormat.MP3,
        loopCount: Int = 2,
        fadeOut: Boolean = true,
        fadeSecs: Int = 8,
        copyToClipboardOnly: Boolean = false,
    ) {
        if (!::appContext.isInitialized || !::engine.isInitialized) return
        if (_exportState.value.isExporting) return

        val clampedLoops = loopCount.coerceIn(1, 10)
        val clampedFadeSecs = fadeSecs.coerceIn(1, 30)
        val snapCfg = _snapshot.value.config

        _exportState.value = ExportUiState(
            isExporting = true,
            trackTitle = item.title,
            format = format,
            progress = 0f,
            savedDisplayPath = null,
            copiedToClipboard = false,
            clipboardShareUri = null,
            clipboardMimeType = null,
            errorMessage = null,
        )

        exportJob = scope.launch(Dispatchers.IO) {
            val tmpFile = File(
                appContext.cacheDir,
                "formatune_export_${System.currentTimeMillis()}.${format.extension}",
            )
            val pollJob = launch {
                while (true) {
                    delay(100L)
                    val p = runCatching { engine.getExportProgress() }.getOrDefault(0f)
                    val cur = _exportState.value
                    if (cur.isExporting) {
                        _exportState.value = cur.copy(progress = p.coerceIn(0f, 0.99f))
                    }
                }
            }
            try {
                val (rawBytes, libs, isDemo) = when (val src = item.source) {
                    is LibraryItem.Source.BuiltinDemo -> Triple(null, emptyMap<String, ByteArray>(), true)
                    is LibraryItem.Source.AssetSample -> {
                        val b = appContext.assets.open(src.assetPath).use { it.readBytes() }
                        Triple(b, emptyMap(), false)
                    }
                    is LibraryItem.Source.ContentUri -> {
                        val b = appContext.contentResolver.openInputStream(Uri.parse(src.uri))
                            ?.use { it.readBytes() }
                            ?: throw IllegalStateException("Cannot read source audio file")
                        val ext = item.fileName.substringAfterLast('.', "").lowercase()
                        val companionLibs: Map<String, ByteArray> = if (
                            ext == "minipsf" || ext == "minipsf2" || ext == "psf" || ext == "psf2" ||
                            ext == "minigsf" || ext == "gsf" || ext == "mini2sf" || ext == "2sf" ||
                            ext == "usf" || ext == "miniusf"
                        ) {
                            MusicLibrary.loadSiblingPsfLibs(
                                appContext,
                                src.treeUri,
                                src.parentDocumentId,
                            ) ?: emptyMap()
                        } else if (MusicLibrary.isGmeM3uCapable(item.fileName)) {
                            MusicLibrary.loadCompanionM3u(
                                appContext,
                                src.treeUri,
                                src.parentDocumentId,
                                item.fileName,
                            ) ?: emptyMap()
                        } else {
                            emptyMap()
                        }
                        Triple(b, companionLibs, false)
                    }
                }

                val options = ExportOptions(
                    format = format,
                    loopCount = clampedLoops,
                    fadeOut = fadeOut,
                    fadeSecs = clampedFadeSecs,
                    defaultLengthSecs = snapCfg.defaultLengthSecs,
                    sampleRate = SAMPLE_RATE,
                    trackIndex = item.subtrackIndex ?: 0,
                    echoEnabled = snapCfg.echoEnabled,
                    stereoDepth = snapCfg.stereoDepth,
                    decoderSettings = snapCfg.decoderSettings,
                )

                val response = engine.exportTrack(
                    data = rawBytes,
                    fileName = item.fileName,
                    libs = libs,
                    isDemo = isDemo,
                    options = options,
                    outputPath = tmpFile.absolutePath,
                )

                pollJob.cancel()

                if (response.cancelled) {
                    _exportState.value = ExportUiState()
                    _statusMessage.value = appContext.getString(R.string.export_cancelled)
                    return@launch
                }
                if (!response.ok || !tmpFile.exists() || tmpFile.length() == 0L) {
                    val err = response.error ?: appContext.getString(R.string.export_failed_generic)
                    _exportState.value = ExportUiState(
                        isExporting = false,
                        trackTitle = item.title,
                        format = format,
                        progress = 0f,
                        errorMessage = err,
                    )
                    _statusMessage.value = appContext.getString(R.string.export_failed_with_reason, err)
                    return@launch
                }

                val baseName = sanitizeExportFileName(item.title.ifBlank { item.fileName.substringBeforeLast('.') })
                if (copyToClipboardOnly) {
                    val (clipUri, clipFileName) = copyExportedAudioToClipboardCache(tmpFile, baseName, format)
                    kotlinx.coroutines.withContext(Dispatchers.Main) {
                        val clipboard = appContext.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
                        val clip = ClipData.newUri(appContext.contentResolver, clipFileName, clipUri)
                        clipboard?.setPrimaryClip(clip)
                    }
                    _exportState.value = ExportUiState(
                        isExporting = false,
                        trackTitle = item.title,
                        format = format,
                        progress = 1f,
                        savedDisplayPath = null,
                        copiedToClipboard = true,
                        clipboardShareUri = clipUri.toString(),
                        clipboardMimeType = format.mimeType,
                        errorMessage = null,
                    )
                    _statusMessage.value = appContext.getString(R.string.export_copied_to_clipboard, clipFileName)
                } else {
                    val savedPath = saveExportedAudioToStorage(tmpFile, baseName, format)
                    _exportState.value = ExportUiState(
                        isExporting = false,
                        trackTitle = item.title,
                        format = format,
                        progress = 1f,
                        savedDisplayPath = savedPath,
                        copiedToClipboard = false,
                        errorMessage = null,
                    )
                    _statusMessage.value = appContext.getString(R.string.export_saved_to, savedPath)
                }
            } catch (t: Throwable) {
                pollJob.cancel()
                val err = t.message ?: appContext.getString(R.string.export_failed_generic)
                _exportState.value = ExportUiState(
                    isExporting = false,
                    trackTitle = item.title,
                    format = format,
                    progress = 0f,
                    errorMessage = err,
                )
                _statusMessage.value = appContext.getString(R.string.export_failed_with_reason, err)
            } finally {
                pollJob.cancel()
                runCatching { tmpFile.delete() }
            }
        }
    }

    private fun copyExportedAudioToClipboardCache(
        sourceFile: File,
        baseName: String,
        format: ExportFormat,
    ): Pair<Uri, String> {
        val clipDir = File(appContext.cacheDir, "export_clipboard")
        if (clipDir.exists()) {
            clipDir.listFiles()?.forEach { old -> runCatching { old.delete() } }
        } else {
            clipDir.mkdirs()
        }
        val fileName = "$baseName.${format.extension}"
        val target = File(clipDir, fileName)
        sourceFile.inputStream().use { inp ->
            target.outputStream().use { out -> inp.copyTo(out) }
        }
        val uri = FileProvider.getUriForFile(
            appContext,
            "${appContext.packageName}.fileprovider",
            target,
        )
        return uri to fileName
    }

    private fun sanitizeExportFileName(raw: String): String {
        val cleaned = raw
            .replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_")
            .trim()
            .trim('.')
            .take(80)
        return cleaned.ifBlank { "Formatune_Export" }
    }

    private fun saveExportedAudioToStorage(
        sourceFile: File,
        baseName: String,
        format: ExportFormat,
    ): String {
        val fileName = "$baseName.${format.extension}"
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            val relPath = "${Environment.DIRECTORY_MUSIC}/Formatune"
            val values = ContentValues().apply {
                put(MediaStore.Audio.Media.DISPLAY_NAME, fileName)
                put(MediaStore.Audio.Media.MIME_TYPE, format.mimeType)
                put(MediaStore.Audio.Media.RELATIVE_PATH, relPath)
                put(MediaStore.Audio.Media.IS_PENDING, 1)
            }
            val resolver = appContext.contentResolver
            val collection = MediaStore.Audio.Media.getContentUri(MediaStore.VOLUME_EXTERNAL_PRIMARY)
            val uri = resolver.insert(collection, values)
                ?: throw IllegalStateException("Failed to create MediaStore entry")
            try {
                resolver.openOutputStream(uri)?.use { out ->
                    sourceFile.inputStream().use { inp -> inp.copyTo(out) }
                } ?: throw IllegalStateException("Failed to open output stream")
                val publish = ContentValues().apply {
                    put(MediaStore.Audio.Media.IS_PENDING, 0)
                }
                resolver.update(uri, publish, null, null)
                val actualName = resolver.query(
                    uri,
                    arrayOf(MediaStore.Audio.Media.DISPLAY_NAME),
                    null,
                    null,
                    null,
                )?.use { c ->
                    if (c.moveToFirst()) c.getString(0) else null
                } ?: fileName
                return "$relPath/$actualName"
            } catch (t: Throwable) {
                runCatching { resolver.delete(uri, null, null) }
                throw t
            }
        } else {
            val dir = File(
                appContext.getExternalFilesDir(Environment.DIRECTORY_MUSIC) ?: appContext.filesDir,
                "Formatune",
            )
            if (!dir.exists()) dir.mkdirs()
            var target = File(dir, fileName)
            var suffix = 1
            while (target.exists() && suffix < 1000) {
                target = File(dir, "${baseName}_($suffix).${format.extension}")
                suffix++
            }
            sourceFile.inputStream().use { inp ->
                target.outputStream().use { out -> inp.copyTo(out) }
            }
            return "Music/Formatune/${target.name}"
        }
    }
}
