package com.formatune.app.audio

import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ExportModelsTest {
    private val json = Json {
        encodeDefaults = true
        ignoreUnknownKeys = true
    }

    @Test
    fun defaultOptionsMatchUserSpecification() {
        val opts = ExportOptions()
        assertEquals(ExportFormat.MP3, opts.format)
        assertEquals(2, opts.loopCount)
        assertTrue(opts.fadeOut)
        assertEquals(8, opts.fadeSecs)

        val uiState = ExportUiState()
        assertEquals(false, uiState.copiedToClipboard)
        assertEquals(null, uiState.clipboardShareUri)
    }

    @Test
    fun allFourFormatsSerializeToLowercaseForRust() {
        val cases = listOf(
            ExportFormat.MP3 to "mp3",
            ExportFormat.WAV to "wav",
            ExportFormat.OGG to "ogg",
            ExportFormat.FLAC to "flac",
        )
        for ((format, expectedWire) in cases) {
            val encoded = json.encodeToString(ExportOptions(format = format))
            assertTrue(
                "Expected \"format\":\"$expectedWire\" in $encoded",
                encoded.contains("\"format\":\"$expectedWire\""),
            )
            assertEquals(expectedWire, format.extension)
        }
    }
}
