package com.formatune.app.data

import android.content.Context
import android.net.Uri
import kotlinx.serialization.Serializable
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.Json
import java.util.UUID

@Serializable
data class PlaylistEntry(
    val entryId: String,
    val itemId: String,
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
) {
    fun toLibraryItem(): LibraryItem? {
        val source: LibraryItem.Source = when (sourceType) {
            SOURCE_DEMO -> LibraryItem.Source.BuiltinDemo
            SOURCE_ASSET -> {
                val path = assetPath?.takeIf { it.isNotBlank() } ?: return null
                LibraryItem.Source.AssetSample(path)
            }
            SOURCE_CONTENT -> {
                val uriStr = uri?.takeIf { it.isNotBlank() } ?: return null
                LibraryItem.Source.ContentUri(
                    uri = Uri.parse(uriStr),
                    treeUri = treeUri?.takeIf { it.isNotBlank() }?.let { Uri.parse(it) },
                    parentDocumentId = parentDocumentId,
                )
            }
            else -> return null
        }
        return LibraryItem(
            id = itemId,
            title = title,
            subtitle = subtitle,
            fileName = fileName,
            formatBadge = formatBadge,
            source = source,
            subtrackIndex = subtrackIndex,
        )
    }

    companion object {
        const val SOURCE_DEMO = "demo"
        const val SOURCE_ASSET = "asset"
        const val SOURCE_CONTENT = "content"

        fun fromLibraryItem(
            item: LibraryItem,
            overrideTitle: String? = null,
            overrideSubtitle: String? = null,
            overrideSubtrackIndex: Int? = null,
        ): PlaylistEntry {
            val effectiveSub = overrideSubtrackIndex ?: item.subtrackIndex
            val effectiveItemId = if (overrideSubtrackIndex != null) {
                val baseId = item.id.substringBefore("#sub:")
                "$baseId#sub:$overrideSubtrackIndex"
            } else {
                item.id
            }
            val effectiveTitle = overrideTitle?.takeIf { it.isNotBlank() } ?: item.title
            val effectiveSubtitle = overrideSubtitle?.takeIf { it.isNotBlank() } ?: item.subtitle
            return when (val src = item.source) {
                is LibraryItem.Source.BuiltinDemo -> PlaylistEntry(
                    entryId = UUID.randomUUID().toString(),
                    itemId = effectiveItemId,
                    title = effectiveTitle,
                    subtitle = effectiveSubtitle,
                    fileName = item.fileName,
                    formatBadge = item.formatBadge,
                    sourceType = SOURCE_DEMO,
                    subtrackIndex = effectiveSub,
                )
                is LibraryItem.Source.AssetSample -> PlaylistEntry(
                    entryId = UUID.randomUUID().toString(),
                    itemId = effectiveItemId,
                    title = effectiveTitle,
                    subtitle = effectiveSubtitle,
                    fileName = item.fileName,
                    formatBadge = item.formatBadge,
                    sourceType = SOURCE_ASSET,
                    assetPath = src.assetPath,
                    subtrackIndex = effectiveSub,
                )
                is LibraryItem.Source.ContentUri -> PlaylistEntry(
                    entryId = UUID.randomUUID().toString(),
                    itemId = effectiveItemId,
                    title = effectiveTitle,
                    subtitle = effectiveSubtitle,
                    fileName = item.fileName,
                    formatBadge = item.formatBadge,
                    sourceType = SOURCE_CONTENT,
                    uri = src.uri.toString(),
                    treeUri = src.treeUri?.toString(),
                    parentDocumentId = src.parentDocumentId,
                    subtrackIndex = effectiveSub,
                )
            }
        }
    }
}

@Serializable
data class Playlist(
    val id: String,
    val name: String,
    val createdAtMs: Long,
    val items: List<PlaylistEntry> = emptyList(),
)

object PlaylistRepository {
    private const val PREFS_NAME = "formatune_playlists_prefs"
    private const val KEY_PLAYLISTS = "playlists_json"

    private val json = Json {
        ignoreUnknownKeys = true
        coerceInputValues = true
    }

    fun encodeJson(playlists: List<Playlist>): String = json.encodeToString(playlists)

    fun decodeJson(raw: String?): List<Playlist> {
        if (raw.isNullOrBlank()) return emptyList()
        return runCatching { json.decodeFromString<List<Playlist>>(raw) }
            .getOrDefault(emptyList())
    }

    fun loadPlaylists(context: Context): List<Playlist> {
        val raw = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_PLAYLISTS, null)
        return decodeJson(raw)
    }

    fun savePlaylists(context: Context, playlists: List<Playlist>, sync: Boolean = false) {
        runCatching {
            val encoded = encodeJson(playlists)
            val editor = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
                .edit()
                .putString(KEY_PLAYLISTS, encoded)
            if (sync) editor.commit() else editor.apply()
        }
    }

    fun createPlaylist(
        playlists: List<Playlist>,
        name: String,
        nowMs: Long = System.currentTimeMillis(),
    ): Pair<List<Playlist>, Playlist> {
        val cleanName = name.trim().ifBlank { "Playlist ${playlists.size + 1}" }
        val created = Playlist(
            id = UUID.randomUUID().toString(),
            name = cleanName,
            createdAtMs = nowMs,
            items = emptyList(),
        )
        return (playlists + created) to created
    }

    fun renamePlaylist(
        playlists: List<Playlist>,
        playlistId: String,
        newName: String,
    ): List<Playlist> {
        val cleanName = newName.trim()
        if (cleanName.isBlank()) return playlists
        return playlists.map { pl ->
            if (pl.id == playlistId) pl.copy(name = cleanName) else pl
        }
    }

    fun deletePlaylist(
        playlists: List<Playlist>,
        playlistId: String,
    ): List<Playlist> = playlists.filterNot { it.id == playlistId }

    fun addEntries(
        playlists: List<Playlist>,
        playlistId: String,
        entries: List<PlaylistEntry>,
    ): List<Playlist> {
        if (entries.isEmpty()) return playlists
        return playlists.map { pl ->
            if (pl.id == playlistId) pl.copy(items = pl.items + entries) else pl
        }
    }

    fun removeEntry(
        playlists: List<Playlist>,
        playlistId: String,
        entryId: String,
    ): List<Playlist> = playlists.map { pl ->
        if (pl.id == playlistId) {
            pl.copy(items = pl.items.filterNot { it.entryId == entryId })
        } else {
            pl
        }
    }

    fun moveEntry(
        playlists: List<Playlist>,
        playlistId: String,
        fromIndex: Int,
        toIndex: Int,
    ): List<Playlist> = playlists.map { pl ->
        if (pl.id != playlistId) return@map pl
        if (fromIndex !in pl.items.indices || toIndex !in pl.items.indices || fromIndex == toIndex) {
            return@map pl
        }
        val mutable = pl.items.toMutableList()
        val moved = mutable.removeAt(fromIndex)
        mutable.add(toIndex, moved)
        pl.copy(items = mutable)
    }
}
