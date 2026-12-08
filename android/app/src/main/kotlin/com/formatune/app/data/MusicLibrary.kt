package com.formatune.app.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.documentfile.provider.DocumentFile

data class LibraryItem(
    val id: String,
    val title: String,
    val subtitle: String,
    val fileName: String,
    val formatBadge: String,
    val source: Source,
) {
    sealed interface Source {
        data object BuiltinDemo : Source
        data class AssetSample(val assetPath: String) : Source
        data class ContentUri(val uri: Uri, val parentFolderUri: Uri? = null) : Source
    }
}

object MusicLibrary {
    private const val PREFS_NAME = "formatune_library_prefs"
    private const val KEY_FOLDERS = "persisted_folder_uris"
    private const val KEY_FILES = "persisted_file_uris"
    private const val KEY_FAVORITES = "favorite_item_ids"

    val SUPPORTED_EXTENSIONS = setOf(
        // GME (Console chiptunes & SNES SPC)
        "nsf", "nsfe", "spc", "gbs", "vgm", "vgz", "hes", "ay", "gym", "kss", "sap",
        // Highly Experimental (PS1 / PS2)
        "psf", "minipsf", "psf2", "minipsf2",
        // viogsf (GBA)
        "gsf", "minigsf",
        // libxmp (Tracker Modules)
        "mod", "xm", "s3m", "it", "med", "stm", "mtm", "ult", "669", "far", "okt",
        "ptm", "mdl", "imf", "amf", "dbm", "umx",
        // RustySynth (MIDI)
        "mid", "midi", "smf", "rmi",
        // VGMStream (Console stream audio)
        "brstm", "bcstm", "bfstm", "adx", "hca", "dsp", "idsp", "vag", "xa", "wav",
        "fsb", "wem", "str", "aix", "genh", "hps", "ast", "rsd", "rwsd", "lwav",
    )

    val BUILTIN_DEMO_ITEM = LibraryItem(
        id = "builtin:demo",
        title = "Formatune Chiptune Showcase",
        subtitle = "3 Tracks • Built-in 4ch 8-bit APU",
        fileName = "Formatune Demo.chip",
        formatBadge = "DEMO",
        source = LibraryItem.Source.BuiltinDemo,
    )

    private val BUNDLED_SAMPLES = listOf(
        LibraryItem(
            id = "asset:cyber_amiga.mod",
            title = "Cyber Amiga Dream (ProTracker)",
            subtitle = "4ch Amiga Module • libxmp",
            fileName = "cyber_amiga.mod",
            formatBadge = "MOD",
            source = LibraryItem.Source.AssetSample("samples/cyber_amiga.mod"),
        ),
        LibraryItem(
            id = "asset:crystal_echo.spc",
            title = "Crystal Echo (SNES SPC700)",
            subtitle = "Super Famicom 8ch DSP + Echo • libgme",
            fileName = "crystal_echo.spc",
            formatBadge = "SPC",
            source = LibraryItem.Source.AssetSample("samples/crystal_echo.spc"),
        ),
        LibraryItem(
            id = "asset:arcade_loop_4ch.wav",
            title = "Arcade Loop (4ch Stream)",
            subtitle = "Multi-channel Looping Stream • vgmstream",
            fileName = "arcade_loop_4ch.wav",
            formatBadge = "STM",
            source = LibraryItem.Source.AssetSample("samples/arcade_loop_4ch.wav"),
        ),
        LibraryItem(
            id = "asset:neon_drive.vgm",
            title = "Neon Drive (SN76489 PSG)",
            subtitle = "Sega Master System VGM • libgme",
            fileName = "neon_drive.vgm",
            formatBadge = "VGM",
            source = LibraryItem.Source.AssetSample("samples/neon_drive.vgm"),
        ),
        LibraryItem(
            id = "asset:sky_fortress.vgm",
            title = "Sky Fortress (SN76489 PSG)",
            subtitle = "Sega Master System VGM • libgme",
            fileName = "sky_fortress.vgm",
            formatBadge = "VGM",
            source = LibraryItem.Source.AssetSample("samples/sky_fortress.vgm"),
        ),
    )

    fun loadAllItems(context: Context): List<LibraryItem> {
        val result = mutableListOf<LibraryItem>()
        result += BUILTIN_DEMO_ITEM
        result += BUNDLED_SAMPLES

        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val seenIds = result.map { it.id }.toMutableSet()

        // Individual opened files
        val fileUris = prefs.getStringSet(KEY_FILES, emptySet()).orEmpty()
        for (uriStr in fileUris) {
            val uri = runCatching { Uri.parse(uriStr) }.getOrNull() ?: continue
            val name = resolveDisplayName(context, uri) ?: continue
            val ext = name.substringAfterLast('.', "").lowercase()
            if (ext !in SUPPORTED_EXTENSIONS) continue
            val id = "uri:$uriStr"
            if (seenIds.add(id)) {
                result += LibraryItem(
                    id = id,
                    title = name.substringBeforeLast('.'),
                    subtitle = "Local File • ${ext.uppercase()}",
                    fileName = name,
                    formatBadge = ext.uppercase(),
                    source = LibraryItem.Source.ContentUri(uri),
                )
            }
        }

        // Persisted folders via SAF
        val folderUris = prefs.getStringSet(KEY_FOLDERS, emptySet()).orEmpty()
        for (folderStr in folderUris) {
            val treeUri = runCatching { Uri.parse(folderStr) }.getOrNull() ?: continue
            val root = DocumentFile.fromTreeUri(context, treeUri) ?: continue
            val folderName = root.name ?: "Music Folder"
            collectFolderFiles(root, folderName, result, seenIds, depth = 0)
        }

        return result
    }

    private fun collectFolderFiles(
        dir: DocumentFile,
        folderLabel: String,
        out: MutableList<LibraryItem>,
        seenIds: MutableSet<String>,
        depth: Int,
    ) {
        if (depth > 3) return
        val children = runCatching { dir.listFiles() }.getOrNull() ?: return
        for (doc in children.sortedBy { it.name?.lowercase() ?: "" }) {
            if (doc.isDirectory) {
                collectFolderFiles(doc, doc.name ?: folderLabel, out, seenIds, depth + 1)
            } else {
                val name = doc.name ?: continue
                val ext = name.substringAfterLast('.', "").lowercase()
                if (ext !in SUPPORTED_EXTENSIONS) continue
                val id = "uri:${doc.uri}"
                if (seenIds.add(id)) {
                    out += LibraryItem(
                        id = id,
                        title = name.substringBeforeLast('.'),
                        subtitle = "$folderLabel • ${ext.uppercase()}",
                        fileName = name,
                        formatBadge = ext.uppercase(),
                        source = LibraryItem.Source.ContentUri(doc.uri, dir.uri),
                    )
                }
            }
        }
    }

    fun addPersistedFolder(context: Context, treeUri: Uri) {
        runCatching {
            context.contentResolver.takePersistableUriPermission(
                treeUri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        }
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val updated = prefs.getStringSet(KEY_FOLDERS, emptySet()).orEmpty().toMutableSet()
        updated.add(treeUri.toString())
        prefs.edit().putStringSet(KEY_FOLDERS, updated).apply()
    }

    fun registerSingleFile(context: Context, uri: Uri): LibraryItem? {
        runCatching {
            context.contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        }
        val name = resolveDisplayName(context, uri) ?: "track.nsf"
        val ext = name.substringAfterLast('.', "gme").lowercase()
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val updated = prefs.getStringSet(KEY_FILES, emptySet()).orEmpty().toMutableSet()
        updated.add(uri.toString())
        prefs.edit().putStringSet(KEY_FILES, updated).apply()

        return LibraryItem(
            id = "uri:$uri",
            title = name.substringBeforeLast('.'),
            subtitle = "Local File • ${ext.uppercase()}",
            fileName = name,
            formatBadge = ext.uppercase(),
            source = LibraryItem.Source.ContentUri(uri),
        )
    }

    fun loadSiblingPsfLibs(context: Context, folderUri: Uri?): Map<String, ByteArray> {
        if (folderUri == null) return emptyMap()
        val dir = DocumentFile.fromTreeUri(context, folderUri) ?: return emptyMap()
        val libs = mutableMapOf<String, ByteArray>()
        val children = runCatching { dir.listFiles() }.getOrNull() ?: return emptyMap()
        for (doc in children) {
            if (doc.isDirectory) continue
            val name = doc.name ?: continue
            val ext = name.substringAfterLast('.', "").lowercase()
            if (ext == "psflib" || ext == "psf2lib" || ext == "gsflib") {
                val bytes = runCatching {
                    context.contentResolver.openInputStream(doc.uri)?.use { it.readBytes() }
                }.getOrNull()
                if (bytes != null) {
                    libs[name] = bytes
                }
            }
        }
        return libs
    }

    fun getFavoriteIds(context: Context): Set<String> {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        return prefs.getStringSet(KEY_FAVORITES, emptySet()).orEmpty().toSet()
    }

    fun toggleFavorite(context: Context, id: String): Set<String> {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val updated = prefs.getStringSet(KEY_FAVORITES, emptySet()).orEmpty().toMutableSet()
        if (!updated.add(id)) {
            updated.remove(id)
        }
        prefs.edit().putStringSet(KEY_FAVORITES, updated).apply()
        return updated.toSet()
    }

    fun resolveDisplayName(context: Context, uri: Uri): String? {
        return runCatching {
            context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                ?.use { cursor ->
                    if (cursor.moveToFirst()) cursor.getString(0) else null
                }
        }.getOrNull() ?: uri.lastPathSegment?.substringAfterLast('/')
    }
}
