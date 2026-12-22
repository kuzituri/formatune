package com.formatune.app.audio

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import androidx.core.content.FileProvider
import java.io.File

private const val EXPORT_CLIPBOARD_DIR = "export_clipboard"

internal fun clearExportClipboardCache(context: Context) {
    runCatching {
        File(context.cacheDir, EXPORT_CLIPBOARD_DIR).deleteRecursively()
    }
}

internal fun copyExportedAudioToClipboardCache(
    context: Context,
    sourceFile: File,
    baseName: String,
    format: ExportFormat,
): Pair<Uri, String> {
    val clipDir = File(context.cacheDir, EXPORT_CLIPBOARD_DIR)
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
        context,
        "${context.packageName}.fileprovider",
        target,
    )
    return uri to fileName
}

internal fun sanitizeExportFileName(raw: String): String {
    val cleaned = raw
        .replace(Regex("[\\\\/:*?\"<>|\\p{Cntrl}]"), "_")
        .trim()
        .trim('.')
        .take(80)
    return cleaned.ifBlank { "Formatune_Export" }
}

internal fun saveExportedAudioToStorage(
    context: Context,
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
        val resolver = context.contentResolver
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
            context.getExternalFilesDir(Environment.DIRECTORY_MUSIC) ?: context.filesDir,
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
