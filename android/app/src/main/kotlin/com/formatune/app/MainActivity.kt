package com.formatune.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.ui.Modifier
import com.formatune.app.audio.AudioPlayerController
import com.formatune.app.ui.FormatuneApp
import com.formatune.app.ui.theme.FormatuneTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AudioPlayerController.ensureInitialized(this)

        enableEdgeToEdge()
        setContent {
            FormatuneTheme {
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
        AudioPlayerController.persistPlaybackState(sync = false)
    }
}
