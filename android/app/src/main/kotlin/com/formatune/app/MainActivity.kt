package com.formatune.app

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Color as AndroidColor
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.core.content.ContextCompat
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.ui.FormatuneApp
import com.formatune.app.ui.settings.AppLanguageManager
import com.formatune.app.ui.theme.AppThemeMode
import com.formatune.app.ui.theme.FormatuneTheme

class MainActivity : ComponentActivity() {
    private val notificationPermissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestPermission()) { _ -> }

    override fun attachBaseContext(newBase: Context) {
        super.attachBaseContext(AppLanguageManager.wrapContext(newBase))
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AudioPlayerController.ensureInitialized(this)
        requestNotificationPermissionIfNeeded()

        enableEdgeToEdge()
        setContent {
            val themeMode by AudioPlayerController.themeMode.collectAsStateWithLifecycle()
            val systemDark = isSystemInDarkTheme()
            val darkTheme = when (themeMode) {
                AppThemeMode.SYSTEM -> systemDark
                AppThemeMode.LIGHT -> false
                AppThemeMode.DARK -> true
            }

            DisposableEffect(darkTheme) {
                enableEdgeToEdge(
                    statusBarStyle = SystemBarStyle.auto(
                        AndroidColor.TRANSPARENT,
                        AndroidColor.TRANSPARENT,
                    ) { darkTheme },
                    navigationBarStyle = SystemBarStyle.auto(
                        DefaultLightScrim,
                        DefaultDarkScrim,
                    ) { darkTheme },
                )
                onDispose {}
            }

            FormatuneTheme(darkTheme = darkTheme) {
                val notifThemeColor = MaterialTheme.colorScheme.primaryContainer.toArgb()
                LaunchedEffect(notifThemeColor) {
                    AudioPlayerController.setNotificationThemeColor(notifThemeColor)
                }
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    FormatuneApp()
                }
            }
        }
    }

    override fun onStart() {
        super.onStart()
        AudioPlayerController.setUiVisible(true)
    }

    override fun onStop() {
        AudioPlayerController.setUiVisible(false)
        super.onStop()
        AudioPlayerController.persistPlaybackState(sync = true)
    }

    private fun requestNotificationPermissionIfNeeded() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
        if (
            ContextCompat.checkSelfPermission(
                this,
                Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED
        ) {
            return
        }
        val prefs = getSharedPreferences(UI_PREFS_NAME, MODE_PRIVATE)
        if (!prefs.getBoolean(KEY_ASKED_POST_NOTIFICATIONS, false)) {
            prefs.edit().putBoolean(KEY_ASKED_POST_NOTIFICATIONS, true).apply()
            notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    private companion object {
        private const val UI_PREFS_NAME = "formatune_ui_prefs"
        private const val KEY_ASKED_POST_NOTIFICATIONS = "asked_post_notifications"
        private val DefaultLightScrim = AndroidColor.argb(0xe6, 0xFF, 0xFF, 0xFF)
        private val DefaultDarkScrim = AndroidColor.argb(0x80, 0x1b, 0x1b, 0x1b)
    }
}
