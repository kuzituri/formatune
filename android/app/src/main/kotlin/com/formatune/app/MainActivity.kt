package com.formatune.app

import android.graphics.Color as AndroidColor
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.ui.FormatuneApp
import com.formatune.app.ui.theme.AppThemeMode
import com.formatune.app.ui.theme.FormatuneTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AudioPlayerController.ensureInitialized(this)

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
                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    FormatuneApp()
                }
            }
        }
    }

    override fun onStop() {
        super.onStop()
        AudioPlayerController.persistPlaybackState(sync = true)
    }

    private companion object {
        private val DefaultLightScrim = AndroidColor.argb(0xe6, 0xFF, 0xFF, 0xFF)
        private val DefaultDarkScrim = AndroidColor.argb(0x80, 0x1b, 0x1b, 0x1b)
    }
}
