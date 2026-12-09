package com.formatune.app.audio

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import com.formatune.app.MainActivity

class FormatunePlaybackService : Service() {

    private var stoppedByUserAction = false
    private var terminatedForTaskKill = false

    override fun onCreate() {
        super.onCreate()
        createNotificationChannel()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        when (intent?.action) {
            ACTION_STOP -> {
                stoppedByUserAction = true
                stopForeground(STOP_FOREGROUND_REMOVE)
                stopSelf()
            }
            ACTION_START_OR_UPDATE -> {
                stoppedByUserAction = false
                val title = intent.getStringExtra(EXTRA_TITLE).orEmpty().ifBlank { "Formatune" }
                val subtitle = intent.getStringExtra(EXTRA_SUBTITLE).orEmpty().ifBlank { "Retro Game Music" }
                val notification = buildNotification(title, subtitle)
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
        }
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onTaskRemoved(rootIntent: Intent?) {
        super.onTaskRemoved(rootIntent)
        terminateAppForTaskKill()
    }

    override fun onDestroy() {
        if (!stoppedByUserAction) {
            terminateAppForTaskKill()
        }
        super.onDestroy()
    }

    private fun terminateAppForTaskKill() {
        if (terminatedForTaskKill) return
        terminatedForTaskKill = true
        runCatching { AudioPlayerController.shutdownForTaskKill(applicationContext) }
        runCatching {
            val manager = getSystemService(NotificationManager::class.java)
            manager?.cancel(NOTIFICATION_ID)
        }
        runCatching { stopForeground(STOP_FOREGROUND_REMOVE) }
        runCatching { stopSelf() }
        android.os.Process.killProcess(android.os.Process.myPid())
    }

    private fun buildNotification(title: String, subtitle: String): Notification {
        val openIntent = PendingIntent.getActivity(
            this,
            0,
            Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setSmallIcon(android.R.drawable.ic_media_play)
            .setContentTitle(title)
            .setContentText(subtitle)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .setContentIntent(openIntent)
            .setCategory(NotificationCompat.CATEGORY_TRANSPORT)
            .build()
    }

    private fun createNotificationChannel() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                CHANNEL_ID,
                "Formatune Playback",
                NotificationManager.IMPORTANCE_LOW,
            ).apply {
                description = "Background playback for retro game music"
            }
            val manager = getSystemService(NotificationManager::class.java)
            manager?.createNotificationChannel(channel)
        }
    }

    companion object {
        const val CHANNEL_ID = "formatune_playback"
        const val NOTIFICATION_ID = 1001
        const val ACTION_START_OR_UPDATE = "com.formatune.app.action.START_OR_UPDATE"
        const val ACTION_STOP = "com.formatune.app.action.STOP"
        const val EXTRA_TITLE = "extra_title"
        const val EXTRA_SUBTITLE = "extra_subtitle"
    }
}
