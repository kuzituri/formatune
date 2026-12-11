package com.formatune.app.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns

data class LibraryItem(
    val id: String,
    val title: String,
    val subtitle: String,
    val fileName: String,
    val formatBadge: String,
    val source: Source,
    val subtrackIndex: Int? = null,
) {
    sealed interface Source {
        data object BuiltinDemo : Source
        data class AssetSample(val assetPath: String) : Source
        data class ContentUri(
            val uri: Uri,
            val treeUri: Uri? = null,
            val parentDocumentId: String? = null,
        ) : Source
    }
}

data class BrowserLocation(
    val label: String,
    val treeUri: Uri? = null,
    val documentId: String? = null,
    val isBuiltinSamples: Boolean = false,
    val containerItem: LibraryItem? = null,
)

sealed interface BrowserEntry {
    data class Folder(
        val id: String,
        val name: String,
        val subtitle: String,
        val treeUri: Uri? = null,
        val documentId: String? = null,
        val isRootFolder: Boolean = false,
        val isBuiltinSamples: Boolean = false,
    ) : BrowserEntry

    data class Track(val item: LibraryItem) : BrowserEntry
}

object MusicLibrary {
    private const val PREFS_NAME = "formatune_library_prefs"
    private const val KEY_FOLDERS = "persisted_folder_uris"
    private const val KEY_FILES = "persisted_file_uris"
    private const val KEY_FAVORITES = "favorite_item_ids"

    val SUPPORTED_EXTENSIONS = setOf(
        // GME (Console chiptunes & SNES SPC)
        "nsf", "nsfe", "spc", "gbs", "vgm", "vgz", "hes", "ay", "gym", "kss", "sap",
        // PlayStation PSF1 (sexypsf Built-in HLE BIOS) & PSF1/PSF2 (Highly Experimental)
        "psf", "minipsf", "psf2", "minipsf2",
        // GBA (viogsf), Nintendo DS (vio2sf), Nintendo 64 (lazyusf2)
        "gsf", "minigsf", "2sf", "mini2sf", "usf", "miniusf",
        // FamiTracker & derivatives (famitracker-cx: FTM / 0CC-FamiTracker / Dn-FamiTracker)
        "ftm", "0cc", "dnm",
        // OpenMPT (.mptm) & Tracker Modules (libxmp)
        "mptm", "mod", "xm", "s3m", "it", "med", "stm", "mtm", "ult", "669", "far", "okt",
        "ptm", "mdl", "imf", "amf", "dbm", "umx", "sfx", "m15", "digi", "gdm", "j2b",
        // MIDI (RustySynth)
        "mid", "midi", "smf", "rmi",
        // Standard & Lossless Audio (FFmpeg / libvorbis / vgmstream)
        "mp3", "mp2", "mp1", "flac", "fla", "m4a", "m4b", "mp4", "aac", "alac",
        "opus", "oga", "spx", "ogg", "logg", "wav", "lwav", "wma",
        "aiff", "aif", "aifc", "caf", "ape", "wv", "tta", "tak", "mpc", "mka", "webm", "ac3", "eac3", "dts",
        // VGMStream (Console & PC game stream audio — FMOD, Wwise, CRI, Sony, Nintendo, Square Enix, etc.)
        "fsb", "wem", "svs", "psh", "vsv", "scd", "awb", "acb", "adx", "hca", "aix",
        "brstm", "bcstm", "bfstm", "bfwav", "bcwav", "brwav", "bwav", "dsp", "idsp",
        "vag", "svag", "xa", "str", "msf", "ss2", "ads", "genh", "txth", "hps", "ast",
        "rsd", "rwsd", "rws", "snd", "xwb", "xma", "at3", "aa3", "oma", "bnsf", "bns",
        "ktss", "bgw", "sfd", "thp", "baf", "asf", "ckd", "csb", "eaac", "g1l", "ikm",
        "isd", "mus", "nxa", "p3d", "sab", "sad", "sd9", "sgb", "sgd", "smh", "sng",
        "sps", "stma", "swav", "vgs", "vs", "mib", "mih", "int", "raw", "pcm", "adp",
    )

    val MULTI_TRACK_EXTENSIONS = setOf(
        "nsf", "nsfe", "gbs", "hes", "ay", "kss", "sap", "ftm", "0cc", "dnm", "mptm",
        "fsb", "awb", "acb", "xwb", "rwsd", "sab", "bnk",
    )

    val GME_M3U_EXTENSIONS = setOf(
        "nsf", "nsfe", "gbs", "hes", "ay", "kss", "sap", "spc", "vgm", "vgz", "gym",
    )

    fun isGmeM3uCapable(fileName: String): Boolean {
        val ext = fileName.substringAfterLast('.', "").lowercase()
        return ext in GME_M3U_EXTENSIONS
    }

    fun isMultiTrackContainer(item: LibraryItem): Boolean {
        if (item.subtrackIndex != null) return false
        if (item.source is LibraryItem.Source.BuiltinDemo) return true
        val ext = item.fileName.substringAfterLast('.', "").lowercase()
        return ext in MULTI_TRACK_EXTENSIONS
    }

    private val NON_AUDIO_EXTENSIONS = setOf(
        "psflib", "psf2lib", "gsflib", "ncsf", "sseq",
        "txt", "md", "nfo", "diz", "log", "ini", "cfg", "xml", "json", "csv",
        "jpg", "jpeg", "png", "gif", "bmp", "webp", "svg", "ico",
        "pdf", "doc", "docx", "apk", "zip", "7z", "rar", "tar", "gz", "bin", "sf2",
    )

    val BUILTIN_DEMO_ITEM = LibraryItem(
        id = "builtin:demo",
        title = "Formatune Chiptune Showcase",
        subtitle = "3 Tracks • Built-in 4ch 8-bit APU",
        fileName = "Formatune Demo.chip",
        formatBadge = "DEMO",
        source = LibraryItem.Source.BuiltinDemo,
    )

    val BUNDLED_ITEMS: List<LibraryItem> = listOf(
        BUILTIN_DEMO_ITEM,
        LibraryItem(
            id = "asset:starlight_horizon.mptm",
            title = "Starlight Horizon (OpenMPT)",
            subtitle = "6ch OpenMPT Module • libopenmpt",
            fileName = "starlight_horizon.mptm",
            formatBadge = "MPTM",
            source = LibraryItem.Source.AssetSample("samples/starlight_horizon.mptm"),
        ),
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

    /**
     * Lists root entries for the real folder browser:
     * - User-added SAF folders
     * - Built-in Samples virtual folder
     * - Individually opened recent files
     */
    fun listRootEntries(context: Context): List<BrowserEntry> {
        val entries = mutableListOf<BrowserEntry>()
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

        // 1. User-added SAF root folders (sorted alphabetically)
        val folderUris = prefs.getStringSet(KEY_FOLDERS, emptySet()).orEmpty()
        val folders = mutableListOf<BrowserEntry.Folder>()
        for (folderStr in folderUris) {
            val treeUri = runCatching { Uri.parse(folderStr) }.getOrNull() ?: continue
            val rootDocId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: continue
            val label = rootDocId.substringAfterLast('/').substringAfterLast(':').ifBlank { "Music Folder" }
            val pathHint = rootDocId.substringAfter(':', label)
            folders += BrowserEntry.Folder(
                id = "folder:$folderStr",
                name = label,
                subtitle = pathHint,
                treeUri = treeUri,
                documentId = rootDocId,
                isRootFolder = true,
            )
        }
        folders.sortBy { it.name.lowercase() }
        entries.addAll(folders)

        // 2. Built-in Samples virtual folder
        entries += BrowserEntry.Folder(
            id = "builtin:samples",
            name = "Built-in Samples",
            subtitle = "${BUNDLED_ITEMS.size} bundled showcase tracks",
            isBuiltinSamples = true,
        )

        // 3. Individually opened single files
        val fileUris = prefs.getStringSet(KEY_FILES, emptySet()).orEmpty()
        val recentTracks = mutableListOf<BrowserEntry.Track>()
        for (uriStr in fileUris) {
            val uri = runCatching { Uri.parse(uriStr) }.getOrNull() ?: continue
            val name = resolveDisplayName(context, uri) ?: continue
            val ext = name.substringAfterLast('.', "").lowercase()
            recentTracks += BrowserEntry.Track(
                LibraryItem(
                    id = "uri:$uriStr",
                    title = name.substringBeforeLast('.'),
                    subtitle = "Opened File • ${ext.uppercase().ifBlank { "AUDIO" }}",
                    fileName = name,
                    formatBadge = ext.uppercase().ifBlank { "AUDIO" },
                    source = LibraryItem.Source.ContentUri(uri),
                )
            )
        }
        recentTracks.sortBy { it.item.title.lowercase() }
        entries.addAll(recentTracks)

        return entries
    }

    /**
     * Lists immediate children (subfolders + audio files) of a single SAF directory.
     * Executes in one fast ContentResolver query (no recursive traversal).
     */
    fun listDirectoryEntries(
        context: Context,
        location: BrowserLocation,
        showAllFiles: Boolean = false,
    ): List<BrowserEntry> {
        if (location.isBuiltinSamples) {
            return BUNDLED_ITEMS.map { BrowserEntry.Track(it) }
        }
        val treeUri = location.treeUri ?: return emptyList()
        val parentDocId = location.documentId ?: return emptyList()

        val folders = mutableListOf<BrowserEntry.Folder>()
        val tracks = mutableListOf<BrowserEntry.Track>()

        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
        )

        runCatching {
            context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)

                while (cursor.moveToNext()) {
                    if (idIdx < 0 || nameIdx < 0) continue
                    val docId = cursor.getString(idIdx) ?: continue
                    val name = cursor.getString(nameIdx) ?: continue
                    if (name.startsWith(".")) continue
                    val mime = if (mimeIdx >= 0) cursor.getString(mimeIdx) else null

                    if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                        folders += BrowserEntry.Folder(
                            id = "dir:$docId",
                            name = name,
                            subtitle = "Folder",
                            treeUri = treeUri,
                            documentId = docId,
                        )
                    } else {
                        val ext = name.substringAfterLast('.', "").lowercase()
                        val allowed = if (showAllFiles) {
                            ext !in NON_AUDIO_EXTENSIONS
                        } else {
                            ext in SUPPORTED_EXTENSIONS
                        }
                        if (!allowed) continue

                        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                        tracks += BrowserEntry.Track(
                            LibraryItem(
                                id = "uri:$docUri",
                                title = name.substringBeforeLast('.'),
                                subtitle = "${location.label} • ${ext.uppercase().ifBlank { "FILE" }}",
                                fileName = name,
                                formatBadge = ext.uppercase().ifBlank { "FILE" },
                                source = LibraryItem.Source.ContentUri(
                                    uri = docUri,
                                    treeUri = treeUri,
                                    parentDocumentId = parentDocId,
                                ),
                            )
                        )
                    }
                }
            }
        }

        folders.sortBy { it.name.lowercase() }
        tracks.sortBy { it.item.title.lowercase() }
        return folders + tracks
    }

    fun addPersistedFolder(context: Context, treeUri: Uri): BrowserLocation? {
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

        val rootDocId = runCatching { DocumentsContract.getTreeDocumentId(treeUri) }.getOrNull() ?: return null
        val label = rootDocId.substringAfterLast('/').substringAfterLast(':').ifBlank { "Music Folder" }
        return BrowserLocation(label = label, treeUri = treeUri, documentId = rootDocId)
    }

    fun removePersistedFolder(context: Context, treeUri: Uri) {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val updated = prefs.getStringSet(KEY_FOLDERS, emptySet()).orEmpty().toMutableSet()
        updated.remove(treeUri.toString())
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
            subtitle = "Opened File • ${ext.uppercase()}",
            fileName = name,
            formatBadge = ext.uppercase(),
            source = LibraryItem.Source.ContentUri(uri),
        )
    }

    /**
     * Loads sibling `.psflib`, `.psf2lib`, and `.gsflib` files from the same SAF directory
     * using a single fast DocumentsContract query.
     */
    fun loadSiblingPsfLibs(
        context: Context,
        treeUri: Uri?,
        parentDocumentId: String?,
    ): Map<String, ByteArray> {
        if (treeUri == null || parentDocumentId == null) return emptyMap()
        val libs = mutableMapOf<String, ByteArray>()
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocumentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
        )
        runCatching {
            context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                while (cursor.moveToNext()) {
                    if (idIdx < 0 || nameIdx < 0) continue
                    val docId = cursor.getString(idIdx) ?: continue
                    val name = cursor.getString(nameIdx) ?: continue
                    val ext = name.substringAfterLast('.', "").lowercase()
                    if (ext == "psflib" || ext == "psf2lib" || ext == "gsflib" || ext == "2sflib" || ext == "usflib") {
                        val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, docId)
                        val bytes = runCatching {
                            context.contentResolver.openInputStream(docUri)?.use { it.readBytes() }
                        }.getOrNull()
                        if (bytes != null) {
                            libs[name] = bytes
                        }
                    }
                }
            }
        }
        return libs
    }

    /**
     * Loads companion `.m3u` / `.m3u8` playlist(s) from the same SAF directory for GME files
     * (NSF, NSFE, GBS, HES, AY, KSS, SAP, SPC, VGM, VGZ, GYM).
     */
    fun loadCompanionM3u(
        context: Context,
        treeUri: Uri?,
        parentDocumentId: String?,
        fileName: String,
    ): Map<String, ByteArray> {
        if (treeUri == null || parentDocumentId == null) return emptyMap()
        val baseName = fileName.substringAfterLast('/').substringAfterLast('\\')
        val stem = baseName.substringBeforeLast('.', baseName)
        val exactM3u = "$stem.m3u".lowercase()
        val exactM3u8 = "$stem.m3u8".lowercase()

        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentDocumentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_SIZE,
        )
        data class M3uCandidate(val docId: String, val name: String, val size: Long)

        val candidates = mutableListOf<M3uCandidate>()
        runCatching {
            context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val sizeIdx = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
                while (cursor.moveToNext()) {
                    if (idIdx < 0 || nameIdx < 0) continue
                    val docId = cursor.getString(idIdx) ?: continue
                    val name = cursor.getString(nameIdx) ?: continue
                    val lower = name.lowercase()
                    if (!lower.endsWith(".m3u") && !lower.endsWith(".m3u8")) continue
                    val size = if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) cursor.getLong(sizeIdx) else -1L
                    if (size > 512L * 1024L) continue
                    candidates += M3uCandidate(docId, name, size)
                }
            }
        }
        if (candidates.isEmpty()) return emptyMap()

        // Fast path: exact <stem>.m3u or <stem>.m3u8
        val exactMatch = candidates.firstOrNull { it.name.lowercase() == exactM3u }
            ?: candidates.firstOrNull { it.name.lowercase() == exactM3u8 }
        if (exactMatch != null) {
            val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, exactMatch.docId)
            val bytes = runCatching {
                context.contentResolver.openInputStream(docUri)?.use { it.readBytes() }
            }.getOrNull()
            if (bytes != null) {
                return mapOf(exactMatch.name to bytes)
            }
        }

        // Fallback: multi-file or per-track .m3u/.m3u8 referencing baseName (case-insensitive)
        val sortedCandidates = candidates.sortedBy { it.name.lowercase() }.take(256)
        val baseLower = baseName.lowercase()
        val headerLines = mutableListOf<String>()
        val entryLines = mutableListOf<String>()
        var capturedHeaders = false

        for (candidate in sortedCandidates) {
            if (candidate.size > 256L * 1024L) continue
            val docUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, candidate.docId)
            val bytes = runCatching {
                context.contentResolver.openInputStream(docUri)?.use { it.readBytes() }
            }.getOrNull() ?: continue
            if (bytes.size > 256 * 1024) continue

            val text = decodeM3uTextForSearch(bytes)
            if (!text.lowercase().contains(baseLower)) continue

            val fileHeaders = mutableListOf<String>()
            val fileEntries = mutableListOf<String>()
            for (rawLine in text.lineSequence()) {
                val trimmed = rawLine.trim()
                if (trimmed.isEmpty()) continue
                if (trimmed.startsWith('#')) {
                    fileHeaders += trimmed
                } else if (trimmed.lowercase().contains(baseLower)) {
                    fileEntries += trimmed
                }
            }
            if (fileEntries.isNotEmpty()) {
                if (!capturedHeaders && fileHeaders.isNotEmpty()) {
                    headerLines.addAll(fileHeaders)
                    capturedHeaders = true
                }
                entryLines.addAll(fileEntries)
            }
        }

        if (entryLines.isEmpty()) return emptyMap()
        val merged = buildString {
            for (h in headerLines) {
                append(h).append('\n')
            }
            for (e in entryLines) {
                append(e).append('\n')
            }
        }
        return mapOf("$stem.m3u" to merged.toByteArray(Charsets.UTF_8))
    }

    private fun decodeM3uTextForSearch(bytes: ByteArray): String {
        if (bytes.size >= 2) {
            if (bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
            }
            if (bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
                return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
            }
        }
        val offset = if (bytes.size >= 3 &&
            bytes[0] == 0xEF.toByte() &&
            bytes[1] == 0xBB.toByte() &&
            bytes[2] == 0xBF.toByte()
        ) 3 else 0

        val utf8Attempt = runCatching {
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(java.nio.charset.CodingErrorAction.REPORT)
                .onUnmappableCharacter(java.nio.charset.CodingErrorAction.REPORT)
            decoder.decode(java.nio.ByteBuffer.wrap(bytes, offset, bytes.size - offset)).toString()
        }.getOrNull()
        if (utf8Attempt != null) return utf8Attempt

        val sjisCharset = runCatching { java.nio.charset.Charset.forName("MS932") }.getOrNull()
            ?: runCatching { java.nio.charset.Charset.forName("Shift_JIS") }.getOrNull()
            ?: Charsets.UTF_8
        return String(bytes, offset, bytes.size - offset, sjisCharset)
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
