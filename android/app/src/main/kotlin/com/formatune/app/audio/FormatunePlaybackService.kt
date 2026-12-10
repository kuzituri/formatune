package com.formatune.app.audio

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.drawable.Icon
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.Process
import androidx.core.content.ContextCompat
import com.formatune.app.MainActivity
import com.formatune.app.R
import com.formatune.app.ui.player.computeSeekTimeline

class FormatunePlaybackService : Service() {

    private var stoppedByUserAction = false
    private var terminatedForTaskKill = false
    private val mainHandler = Handler(Looper.getMainLooper())

    private lateinit var mediaSession: MediaSession
    private var wakeLock: PowerManager.WakeLock? = null
    private var cachedThemeColorArgb: Int = 0
    private var solidThemeBitmap: Bitmap? = null
    private var noisyReceiverRegistered = false
    private var lastSyncedMetadataDurationMs: Long = -1L

    private val noisyReceiver = object : BroadcastReceiver() {
        override fun onReceive(context: Context?, intent: Intent?) {
            if (intent?.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                AudioPlayerController.setPlaying(false)
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        activeInstance = this
        createNotificationChannel()
        resolveSolidThemeColorAndBitmap()

        val pm = getSystemService(PowerManager::class.java)
        wakeLock = pm?.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "Formatune::PlaybackWakeLock")?.apply {
            setReferenceCounted(false)
        }

        mediaSession = MediaSession(this, "FormatuneMediaSession").apply {
            setSessionActivity(openActivityPendingIntent())
            setCallback(
                object : MediaSession.Callback() {
                    override fun onPlay() {
                        AudioPlayerController.setPlaying(true)
                    }

                    override fun onPause() {
                        AudioPlayerController.setPlaying(false)
                    }

                    override fun onSkipToNext() {
                        AudioPlayerController.nextTrack()
                    }

                    override fun onSkipToPrevious() {
                        AudioPlayerController.previousTrack()
                    }

                    override fun onSeekTo(pos: Long) {
                        AudioPlayerController.seekMs(pos)
                    }

                    override fun onStop() {
                        dismissFromUserAction()
                    }
                },
            )
            isActive = true
        }

        runCatching {
            ContextCompat.registerReceiver(
                this,
                noisyReceiver,
                IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY),
                ContextCompat.RECEIVER_NOT_EXPORTED,
            )
            noisyReceiverRegistered = true
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val startedFg = intent?.getBooleanExtra(EXTRA_STARTED_FOREGROUND, false) == true
        when (intent?.action) {
            ACTION_PLAY_PAUSE -> {
                if (startedFg) {
                    syncWithSnapshot(AudioPlayerController.snapshot.value, forceForegroundFirst = true)
                }
                AudioPlayerController.togglePlayPause()
            }
            ACTION_PREV -> {
                if (startedFg) {
                    syncWithSnapshot(AudioPlayerController.snapshot.value, forceForegroundFirst = true)
                }
                AudioPlayerController.previousTrack()
            }
            ACTION_NEXT -> {
                if (startedFg) {
                    syncWithSnapshot(AudioPlayerController.snapshot.value, forceForegroundFirst = true)
                }
                AudioPlayerController.nextTrack()
            }
            ACTION_DISMISS, ACTION_STOP -> {
                if (startedFg) {
                    startForegroundWithNotification(buildNotification(AudioPlayerController.snapshot.value))
                }
                dismissFromUserAction()
            }
            ACTION_SYNC, null -> {
                syncWithSnapshot(AudioPlayerController.snapshot.value, forceForegroundFirst = startedFg)
            }
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onTaskRemoved(rootIntent: Intent?) {
        super.onTaskRemoved(rootIntent)
        terminateAppForTaskKill()
    }

    override fun onDestroy() {
        if (activeInstance === this) {
            activeInstance = null
        }
        isInForeground = false
        updateWakeLock(false)
        if (noisyReceiverRegistered) {
            runCatching { unregisterReceiver(noisyReceiver) }
            noisyReceiverRegistered = false
        }
        if (::mediaSession.isInitialized) {
            runCatching {
                mediaSession.isActive = false
                mediaSession.release()
            }
        }
        runCatching { solidThemeBitmap?.recycle() }
        solidThemeBitmap = null
        cachedThemeColorArgb = 0
        lastSyncedMetadataDurationMs = -1L

        if (!stoppedByUserAction) {
            terminateAppForTaskKill()
        }
        super.onDestroy()
    }

    fun syncWithSnapshot(snap: EngineSnapshot, forceForegroundFirst: Boolean = false) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post { syncWithSnapshot(snap, forceForegroundFirst) }
            return
        }
        if (!::mediaSession.isInitialized) return

        if (!snap.loaded) {
            if (forceForegroundFirst) {
                startForegroundWithNotification(buildNotification(snap))
            }
            dismissFromUserAction()
            return
        }

        val (posMs, durationMs) = computeSeekTimeline(snap)
        lastSyncedMetadataDurationMs = durationMs
        val title = snap.metadata.song.ifBlank { snap.fileName.ifBlank { "Formatune" } }
        val artistLine = buildArtistSubtitle(snap)
        val album = snap.metadata.game.ifBlank { snap.metadata.system }
        val (themeColorArgb, solidBmp) = resolveSolidThemeColorAndBitmap()

        val metadata = MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, artistLine)
            .putString(MediaMetadata.METADATA_KEY_ALBUM, album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, durationMs)
            .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, solidBmp)
            .build()
        mediaSession.setMetadata(metadata)

        val state = if (snap.isPlaying) {
            PlaybackState.STATE_PLAYING
        } else {
            PlaybackState.STATE_PAUSED
        }
        val speed = if (snap.isPlaying) {
            snap.config.tempo.toFloat().coerceIn(0.25f, 4.0f)
        } else {
            0f
        }
        val playbackState = PlaybackState.Builder()
            .setActions(MEDIA_SESSION_ACTIONS)
            .setState(state, posMs, speed)
            .build()
        mediaSession.setPlaybackState(playbackState)
        mediaSession.isActive = true

        val notification = buildNotification(snap)
        if (snap.isPlaying) {
            stoppedByUserAction = false
            updateWakeLock(true)
            startForegroundWithNotification(notification)
            isInForeground = true
        } else {
            updateWakeLock(false)
            if (forceForegroundFirst) {
                startForegroundWithNotification(notification)
            }
            stopForeground(STOP_FOREGROUND_DETACH)
            isInForeground = false
            if (canPostNotifications()) {
                runCatching {
                    val manager = getSystemService(NotificationManager::class.java)
                    manager?.notify(NOTIFICATION_ID, notification)
                }
            }
        }
    }

    fun syncPlaybackPosition(snap: EngineSnapshot) {
        if (Looper.myLooper() != Looper.getMainLooper()) {
            mainHandler.post { syncPlaybackPosition(snap) }
            return
        }
        if (!::mediaSession.isInitialized || !snap.loaded || !snap.isPlaying) return
        val (posMs, durationMs) = computeSeekTimeline(snap)
        if (lastSyncedMetadataDurationMs != durationMs) {
            syncWithSnapshot(snap)
            return
        }
        val speed = snap.config.tempo.toFloat().coerceIn(0.25f, 4.0f)
        val playbackState = PlaybackState.Builder()
            .setActions(MEDIA_SESSION_ACTIONS)
            .setState(PlaybackState.STATE_PLAYING, posMs, speed)
            .build()
        mediaSession.setPlaybackState(playbackState)
    }

    fun refreshWakeLockIfPlaying() {
        if (isInForeground) {
            updateWakeLock(true)
        }
    }

    private fun updateWakeLock(hold: Boolean) {
        val wl = wakeLock ?: return
        runCatching {
            if (hold) {
                wl.acquire(WAKE_LOCK_TIMEOUT_MS)
            } else if (wl.isHeld) {
                wl.release()
            }
        }
    }

    private fun dismissFromUserAction() {
        stoppedByUserAction = true
        isInForeground = false
        updateWakeLock(false)
        runCatching { AudioPlayerController.stopPlaybackFromNotification() }
        if (::mediaSession.isInitialized) {
            runCatching {
                val stoppedState = PlaybackState.Builder()
                    .setState(PlaybackState.STATE_STOPPED, 0L, 0f)
                    .build()
                mediaSession.setPlaybackState(stoppedState)
                mediaSession.isActive = false
            }
        }
        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
        runCatching {
            val manager = getSystemService(NotificationManager::class.java)
            manager?.cancel(NOTIFICATION_ID)
        }
        stopSelf()
    }

    private fun terminateAppForTaskKill() {
        if (terminatedForTaskKill) return
        terminatedForTaskKill = true
        isInForeground = false
        updateWakeLock(false)
        if (::mediaSession.isInitialized) {
            runCatching {
                mediaSession.isActive = false
                mediaSession.release()
            }
        }
        runCatching { AudioPlayerController.shutdownForTaskKill(applicationContext) }
        runCatching {
            val manager = getSystemService(NotificationManager::class.java)
            manager?.cancel(NOTIFICATION_ID)
        }
        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
        runCatching { stopSelf() }
        Process.killProcess(Process.myPid())
    }

    private fun startForegroundWithNotification(notification: Notification) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            startForeground(
                NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK,
            )
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun buildNotification(snap: EngineSnapshot): Notification {
        val title = snap.metadata.song.ifBlank { snap.fileName.ifBlank { "Formatune" } }
        val artistLine = buildArtistSubtitle(snap)

        val prevAction = Notification.Action.Builder(
            Icon.createWithResource(this, android.R.drawable.ic_media_previous),
            getString(R.string.notification_action_prev),
            servicePendingIntent(ACTION_PREV, 101),
        ).build()

        val playPauseAction = Notification.Action.Builder(
            Icon.createWithResource(
                this,
                if (snap.isPlaying) android.R.drawable.ic_media_pause else android.R.drawable.ic_media_play,
            ),
            getString(
                if (snap.isPlaying) R.string.notification_action_pause else R.string.notification_action_play,
            ),
            servicePendingIntent(ACTION_PLAY_PAUSE, 102),
        ).build()

        val nextAction = Notification.Action.Builder(
            Icon.createWithResource(this, android.R.drawable.ic_media_next),
            getString(R.string.notification_action_next),
            servicePendingIntent(ACTION_NEXT, 103),
        ).build()

        val mediaStyle = Notification.MediaStyle()
            .setMediaSession(mediaSession.sessionToken)
            .setShowActionsInCompactView(0, 1, 2)
        val (themeColorArgb, solidBmp) = resolveSolidThemeColorAndBitmap()

        return Notification.Builder(this, CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification_music)
            .setLargeIcon(solidBmp)
            .setColor(themeColorArgb)
            .setColorized(true)
            .apply {
                snap.metadata.format.takeIf { it.isNotBlank() }?.let { setSubText(it) }
            }
            .setContentTitle(title)
            .setContentText(artistLine)
            .setOngoing(snap.isPlaying)
            .setOnlyAlertOnce(true)
            .setShowWhen(false)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setCategory(Notification.CATEGORY_TRANSPORT)
            .setContentIntent(openActivityPendingIntent())
            .setDeleteIntent(servicePendingIntent(ACTION_DISMISS, 104))
            .addAction(prevAction)
            .addAction(playPauseAction)
            .addAction(nextAction)
            .setStyle(mediaStyle)
            .build()
    }

    private fun buildArtistSubtitle(snap: EngineSnapshot): String =
        listOfNotNull(
            snap.metadata.author.takeIf { it.isNotBlank() },
            snap.metadata.game.takeIf { it.isNotBlank() && it != snap.metadata.song },
            snap.metadata.format.takeIf { it.isNotBlank() },
        ).joinToString(" • ").ifBlank {
            snap.metadata.system.ifBlank { "Retro Game Music" }
        }

    private fun openActivityPendingIntent(): PendingIntent =
        PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_SINGLE_TOP or Intent.FLAG_ACTIVITY_CLEAR_TOP
            },
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun servicePendingIntent(action: String, requestCode: Int): PendingIntent =
        PendingIntent.getService(
            this,
            requestCode,
            Intent(this, FormatunePlaybackService::class.java).setAction(action),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

    private fun resolveSolidThemeColorAndBitmap(): Pair<Int, Bitmap> {
        val explicit = AudioPlayerController.getNotificationThemeColor()
        val colorArgb = if (explicit != 0) {
            explicit
        } else {
            val isNight = (resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
                Configuration.UI_MODE_NIGHT_YES
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val resId = if (isNight) {
                    android.R.color.system_accent1_700
                } else {
                    android.R.color.system_accent1_100
                }
                ContextCompat.getColor(this, resId)
            } else {
                if (isNight) 0xFF2E3F9F.toInt() else 0xFFDEE1FF.toInt()
            }
        }
        val existing = solidThemeBitmap
        if (existing != null && !existing.isRecycled && cachedThemeColorArgb == colorArgb) {
            return colorArgb to existing
        }
        val bmp = Bitmap.createBitmap(128, 128, Bitmap.Config.ARGB_8888).apply {
            eraseColor(colorArgb)
        }
        if (existing != null && !existing.isRecycled) {
            runCatching { existing.recycle() }
        }
        cachedThemeColorArgb = colorArgb
        solidThemeBitmap = bmp
        return colorArgb to bmp
    }

    private fun canPostNotifications(): Boolean =
        Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU ||
            ContextCompat.checkSelfPermission(this, Manifest.permission.POST_NOTIFICATIONS) ==
            PackageManager.PERMISSION_GRANTED

    private fun createNotificationChannel() {
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.notification_channel_name),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            description = getString(R.string.notification_channel_desc)
            setShowBadge(false)
            lockscreenVisibility = Notification.VISIBILITY_PUBLIC
        }
        val manager = getSystemService(NotificationManager::class.java)
        manager?.createNotificationChannel(channel)
    }

    companion object {
        const val CHANNEL_ID = "formatune_playback"
        const val NOTIFICATION_ID = 1001
        private const val WAKE_LOCK_TIMEOUT_MS = 30L * 60L * 1000L // 30 min, refreshed while playing
        private const val MEDIA_SESSION_ACTIONS =
            PlaybackState.ACTION_PLAY or
                PlaybackState.ACTION_PAUSE or
                PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_PREVIOUS or
                PlaybackState.ACTION_SKIP_TO_NEXT or
                PlaybackState.ACTION_SEEK_TO or
                PlaybackState.ACTION_STOP
        const val ACTION_SYNC = "com.formatune.app.action.SYNC"
        const val ACTION_PLAY_PAUSE = "com.formatune.app.action.PLAY_PAUSE"
        const val ACTION_PREV = "com.formatune.app.action.PREV"
        const val ACTION_NEXT = "com.formatune.app.action.NEXT"
        const val ACTION_DISMISS = "com.formatune.app.action.DISMISS"
        const val ACTION_STOP = "com.formatune.app.action.STOP"
        const val EXTRA_STARTED_FOREGROUND = "extra_started_foreground"

        @Volatile
        var activeInstance: FormatunePlaybackService? = null
            private set

        @Volatile
        var isInForeground: Boolean = false
            private set
    }
}
