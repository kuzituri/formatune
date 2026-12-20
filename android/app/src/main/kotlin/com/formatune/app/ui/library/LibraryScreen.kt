package com.formatune.app.ui.library

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.AudioFile
import androidx.compose.material.icons.rounded.ChevronRight
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.DeleteOutline
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.FileDownload
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.FolderSpecial
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Home
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Search
import androidx.compose.material3.AssistChip
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ElevatedCard
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.formatune.app.R
import com.formatune.app.data.BrowserEntry
import com.formatune.app.data.BrowserLocation
import com.formatune.app.data.LibraryItem
import com.formatune.app.data.MusicLibrary
import com.formatune.app.ui.common.HoldToPreviewTitleBox

@Composable
fun LibraryScreen(
    browserStack: List<BrowserLocation>,
    entries: List<BrowserEntry>,
    activeItemId: String?,
    favoriteIds: Set<String>,
    isPlaying: Boolean,
    isScanning: Boolean,
    showAllFiles: Boolean,
    onOpenFolder: (BrowserEntry.Folder) -> Unit,
    onRemoveRootFolder: (BrowserEntry.Folder) -> Unit,
    onNavigateUp: () -> Unit,
    onNavigateToRoot: () -> Unit,
    onNavigateToStackIndex: (Int) -> Unit,
    onToggleShowAllFiles: (Boolean) -> Unit,
    onSelectItem: (LibraryItem) -> Unit,
    onToggleFavorite: (String) -> Unit,
    onAddToPlaylist: (LibraryItem) -> Unit = {},
    onAddAllToPlaylist: (List<LibraryItem>) -> Unit = {},
    onExportItem: (LibraryItem) -> Unit = {},
    onOpenFile: () -> Unit,
    onAddFolder: () -> Unit,
) {
    var searchQuery by rememberSaveable { mutableStateOf("") }
    var favoritesOnly by rememberSaveable { mutableStateOf(false) }

    val filteredEntries = remember(entries, searchQuery, favoritesOnly, favoriteIds) {
        val q = searchQuery.trim().lowercase()
        entries.filter { entry ->
            when (entry) {
                is BrowserEntry.Folder -> {
                    !favoritesOnly && (q.isEmpty() || entry.name.lowercase().contains(q))
                }
                is BrowserEntry.Track -> {
                    val item = entry.item
                    val favOk = !favoritesOnly || item.id in favoriteIds
                    val queryOk = q.isEmpty() ||
                        item.title.lowercase().contains(q) ||
                        item.fileName.lowercase().contains(q) ||
                        item.formatBadge.lowercase().contains(q)
                    favOk && queryOk
                }
            }
        }
    }

    val folderCount = remember(filteredEntries) {
        filteredEntries.count { it is BrowserEntry.Folder }
    }
    val trackCount = remember(filteredEntries) {
        filteredEntries.count { it is BrowserEntry.Track }
    }
    val visibleTracks = remember(filteredEntries) {
        filteredEntries.filterIsInstance<BrowserEntry.Track>().map { it.item }
    }

    LazyColumn(
        modifier = Modifier.fillMaxSize(),
        contentPadding = PaddingValues(horizontal = 16.dp, vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        // Import Actions
        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    FilledTonalButton(
                        onClick = onAddFolder,
                        modifier = Modifier.weight(1f),
                        shape = RoundedCornerShape(14.dp),
                    ) {
                        Icon(Icons.Rounded.CreateNewFolder, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(stringResource(R.string.library_add_folder))
                    }

                    OutlinedButton(
                        onClick = onOpenFile,
                        modifier = Modifier.weight(1f),
                        shape = RoundedCornerShape(14.dp),
                    ) {
                        Icon(Icons.Rounded.AudioFile, contentDescription = null, modifier = Modifier.size(18.dp))
                        Spacer(modifier = Modifier.size(6.dp))
                        Text(stringResource(R.string.library_open_file))
                    }
                }
                if (isScanning) {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
            }
        }

        // Folder Breadcrumb Navigation Bar
        if (browserStack.isNotEmpty()) {
            item {
                Surface(
                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(horizontal = 6.dp, vertical = 4.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onNavigateUp, modifier = Modifier.size(36.dp)) {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.ArrowBack,
                                contentDescription = stringResource(R.string.cd_up_folder),
                            )
                        }
                        Row(
                            modifier = Modifier
                                .weight(1f)
                                .horizontalScroll(rememberScrollState()),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Surface(
                                color = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.6f),
                                shape = RoundedCornerShape(8.dp),
                                modifier = Modifier.clickable(onClick = onNavigateToRoot),
                            ) {
                                Row(
                                    modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Icon(
                                        imageVector = Icons.Rounded.Home,
                                        contentDescription = stringResource(R.string.library_root_folders),
                                        modifier = Modifier.size(15.dp),
                                    )
                                    Text(
                                        text = stringResource(R.string.library_root_folders),
                                        style = MaterialTheme.typography.labelMedium,
                                    )
                                }
                            }
                            browserStack.forEachIndexed { idx, loc ->
                                Icon(
                                    imageVector = Icons.Rounded.ChevronRight,
                                    contentDescription = null,
                                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                                    modifier = Modifier.size(16.dp),
                                )
                                val isCurrent = idx == browserStack.lastIndex
                                Surface(
                                    color = if (isCurrent) {
                                        MaterialTheme.colorScheme.primaryContainer
                                    } else {
                                        MaterialTheme.colorScheme.surfaceContainerHigh
                                    },
                                    shape = RoundedCornerShape(8.dp),
                                    modifier = Modifier.clickable {
                                        if (!isCurrent) onNavigateToStackIndex(idx)
                                    },
                                ) {
                                    Text(
                                        text = loc.label,
                                        style = MaterialTheme.typography.labelMedium,
                                        fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Normal,
                                        color = if (isCurrent) {
                                            MaterialTheme.colorScheme.onPrimaryContainer
                                        } else {
                                            MaterialTheme.colorScheme.onSurface
                                        },
                                        maxLines = 1,
                                        modifier = Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                    )
                                }
                            }
                        }
                    }
                }
            }
        }

        // Search Bar & Filter Chips
        item {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = searchQuery,
                    onValueChange = { searchQuery = it },
                    placeholder = {
                        Text(
                            if (browserStack.isEmpty()) stringResource(R.string.library_search_root)
                            else stringResource(R.string.library_search_folder, browserStack.last().label)
                        )
                    },
                    leadingIcon = { Icon(Icons.Rounded.Search, contentDescription = null) },
                    trailingIcon = {
                        if (searchQuery.isNotEmpty()) {
                            IconButton(onClick = { searchQuery = "" }) {
                                Icon(Icons.Rounded.Close, contentDescription = stringResource(R.string.cd_clear_search))
                            }
                        }
                    },
                    singleLine = true,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier.fillMaxWidth(),
                )
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    FilterChip(
                        selected = !favoritesOnly,
                        onClick = { favoritesOnly = false },
                        label = {
                            Text(
                                if (folderCount > 0 && trackCount > 0) {
                                    stringResource(R.string.library_count_both, folderCount, trackCount)
                                } else if (folderCount > 0) {
                                    stringResource(R.string.library_count_dirs, folderCount)
                                } else {
                                    stringResource(R.string.library_count_tracks, trackCount)
                                }
                            )
                        },
                    )
                    FilterChip(
                        selected = favoritesOnly,
                        onClick = { favoritesOnly = !favoritesOnly },
                        leadingIcon = {
                            Icon(
                                imageVector = if (favoritesOnly) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = null,
                                modifier = Modifier.size(16.dp),
                            )
                        },
                        label = { Text(stringResource(R.string.library_favorites)) },
                    )
                    if (browserStack.isNotEmpty() && !browserStack.last().isBuiltinSamples && browserStack.last().containerItem == null) {
                        FilterChip(
                            selected = showAllFiles,
                            onClick = { onToggleShowAllFiles(!showAllFiles) },
                            label = { Text(stringResource(R.string.library_all_files)) },
                        )
                    }
                    if (visibleTracks.isNotEmpty()) {
                        AssistChip(
                            onClick = { onAddAllToPlaylist(visibleTracks) },
                            leadingIcon = {
                                Icon(
                                    imageVector = Icons.AutoMirrored.Rounded.PlaylistAdd,
                                    contentDescription = stringResource(R.string.cd_add_to_playlist),
                                    modifier = Modifier.size(18.dp),
                                )
                            },
                            label = { Text(stringResource(R.string.library_add_all_to_playlist)) },
                        )
                    }
                }
            }
        }

        // Empty state
        if (filteredEntries.isEmpty() && !isScanning) {
            item {
                Surface(
                    color = MaterialTheme.colorScheme.surfaceContainerLow,
                    shape = RoundedCornerShape(16.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Column(
                        modifier = Modifier.padding(24.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                        verticalArrangement = Arrangement.spacedBy(6.dp),
                    ) {
                        Text(
                            text = stringResource(
                                if (browserStack.isEmpty()) R.string.library_empty_root_title
                                else R.string.library_empty_folder_title
                            ),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.Medium,
                        )
                        Text(
                            text = stringResource(
                                if (browserStack.isEmpty()) R.string.library_empty_root_desc
                                else R.string.library_empty_folder_desc
                            ),
                            style = MaterialTheme.typography.bodySmall,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        }

        // Folder & Track Rows
        items(filteredEntries, key = { entry ->
            when (entry) {
                is BrowserEntry.Folder -> entry.id
                is BrowserEntry.Track -> entry.item.id
            }
        }) { entry ->
            when (entry) {
                is BrowserEntry.Folder -> {
                    FolderRowCard(
                        folder = entry,
                        onClick = {
                            searchQuery = ""
                            onOpenFolder(entry)
                        },
                        onRemove = if (entry.isRootFolder) {
                            { onRemoveRootFolder(entry) }
                        } else {
                            null
                        },
                    )
                }

                is BrowserEntry.Track -> {
                    val item = entry.item
                    val isContainer = MusicLibrary.isMultiTrackContainer(item)
                    TrackRowCard(
                        item = item,
                        isActive = item.id == activeItemId,
                        isFavorite = item.id in favoriteIds,
                        isPlaying = isPlaying && item.id == activeItemId,
                        isContainer = isContainer,
                        onClick = {
                            if (isContainer) searchQuery = ""
                            onSelectItem(item)
                        },
                        onToggleFavorite = { onToggleFavorite(item.id) },
                        onAddToPlaylist = { onAddToPlaylist(item) },
                        onExport = if (!isContainer) { { onExportItem(item) } } else null,
                    )
                }
            }
        }
    }
}

@Composable
private fun FolderRowCard(
    folder: BrowserEntry.Folder,
    onClick: () -> Unit,
    onRemove: (() -> Unit)?,
) {
    ElevatedCard(
        shape = RoundedCornerShape(16.dp),
        colors = CardDefaults.elevatedCardColors(
            containerColor = MaterialTheme.colorScheme.surfaceContainerLow,
        ),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 14.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Surface(
                color = if (folder.isBuiltinSamples) {
                    MaterialTheme.colorScheme.tertiaryContainer
                } else {
                    MaterialTheme.colorScheme.primaryContainer
                },
                shape = RoundedCornerShape(10.dp),
            ) {
                Icon(
                    imageVector = if (folder.isBuiltinSamples) Icons.Rounded.FolderSpecial else Icons.Rounded.Folder,
                    contentDescription = null,
                    tint = if (folder.isBuiltinSamples) {
                        MaterialTheme.colorScheme.onTertiaryContainer
                    } else {
                        MaterialTheme.colorScheme.onPrimaryContainer
                    },
                    modifier = Modifier.padding(8.dp).size(22.dp),
                )
            }

            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = folder.name,
                    style = MaterialTheme.typography.titleSmall,
                    fontWeight = FontWeight.SemiBold,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = folder.subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }

            if (onRemove != null) {
                IconButton(onClick = onRemove, modifier = Modifier.size(34.dp)) {
                    Icon(
                        imageVector = Icons.Rounded.DeleteOutline,
                        contentDescription = "Remove folder",
                        tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.size(18.dp),
                    )
                }
            }

            Icon(
                imageVector = Icons.Rounded.ChevronRight,
                contentDescription = null,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(20.dp),
            )
        }
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun TrackRowCard(
    item: LibraryItem,
    isActive: Boolean,
    isFavorite: Boolean,
    isPlaying: Boolean,
    isContainer: Boolean = false,
    onClick: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onExport: (() -> Unit)? = null,
) {
    val haptics = LocalHapticFeedback.current
    var showActionMenu by remember { mutableStateOf(false) }

    ElevatedCard(
        shape = RoundedCornerShape(16.dp),
        colors = CardDefaults.elevatedCardColors(
            containerColor = if (isActive) {
                MaterialTheme.colorScheme.primaryContainer
            } else {
                MaterialTheme.colorScheme.surfaceContainerLow
            },
            contentColor = if (isActive) {
                MaterialTheme.colorScheme.onPrimaryContainer
            } else {
                MaterialTheme.colorScheme.onSurface
            },
        ),
        modifier = Modifier.fillMaxWidth(),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp)),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            HoldToPreviewTitleBox(
                title = item.title,
                subtitle = item.fileName,
                formatBadge = item.formatBadge,
                onClick = onClick,
            ) {
                Box(
                    modifier = Modifier.padding(
                        start = 14.dp,
                        top = 11.dp,
                        bottom = 11.dp,
                        end = 6.dp,
                    ),
                ) {
                    Surface(
                        color = if (isActive) {
                            MaterialTheme.colorScheme.primary
                        } else {
                            MaterialTheme.colorScheme.secondaryContainer
                        },
                        shape = RoundedCornerShape(10.dp),
                    ) {
                        Text(
                            text = item.formatBadge.take(5),
                            style = MaterialTheme.typography.labelMedium,
                            fontWeight = FontWeight.Bold,
                            color = if (isActive) {
                                MaterialTheme.colorScheme.onPrimary
                            } else {
                                MaterialTheme.colorScheme.onSecondaryContainer
                            },
                            modifier = Modifier.padding(horizontal = 9.dp, vertical = 7.dp),
                        )
                    }
                }
            }

            Box(
                modifier = Modifier
                    .weight(1f)
                    .combinedClickable(
                        onClick = onClick,
                        onLongClick = {
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            showActionMenu = true
                        },
                    ),
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(
                            start = 6.dp,
                            top = 11.dp,
                            bottom = 11.dp,
                            end = 14.dp,
                        ),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = item.title,
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = if (isActive) FontWeight.Bold else FontWeight.Medium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                        Text(
                            text = item.subtitle,
                            style = MaterialTheme.typography.bodySmall,
                            color = if (isActive) {
                                MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.78f)
                            } else {
                                MaterialTheme.colorScheme.onSurfaceVariant
                            },
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }

                    Icon(
                        imageVector = if (isPlaying) {
                            Icons.Rounded.GraphicEq
                        } else if (isContainer) {
                            Icons.Rounded.ChevronRight
                        } else {
                            Icons.Rounded.PlayArrow
                        },
                        contentDescription = null,
                        tint = if (isActive) {
                            MaterialTheme.colorScheme.onPrimaryContainer
                        } else {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        },
                        modifier = Modifier.size(22.dp),
                    )
                }

                DropdownMenu(
                    expanded = showActionMenu,
                    onDismissRequest = { showActionMenu = false },
                ) {
                    if (onExport != null) {
                        DropdownMenuItem(
                            text = { Text(stringResource(R.string.track_menu_convert)) },
                            leadingIcon = {
                                Icon(
                                    imageVector = Icons.Rounded.FileDownload,
                                    contentDescription = null,
                                )
                            },
                            onClick = {
                                showActionMenu = false
                                onExport()
                            },
                        )
                    }
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.track_menu_add_to_playlist)) },
                        leadingIcon = {
                            Icon(
                                imageVector = Icons.AutoMirrored.Rounded.PlaylistAdd,
                                contentDescription = null,
                            )
                        },
                        onClick = {
                            showActionMenu = false
                            onAddToPlaylist()
                        },
                    )
                    DropdownMenuItem(
                        text = {
                            Text(
                                stringResource(
                                    if (isFavorite) {
                                        R.string.track_menu_favorite_remove
                                    } else {
                                        R.string.track_menu_favorite_add
                                    },
                                ),
                            )
                        },
                        leadingIcon = {
                            Icon(
                                imageVector = if (isFavorite) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                                contentDescription = null,
                                tint = if (isFavorite) {
                                    MaterialTheme.colorScheme.primary
                                } else {
                                    MaterialTheme.colorScheme.onSurfaceVariant
                                },
                            )
                        },
                        onClick = {
                            showActionMenu = false
                            onToggleFavorite()
                        },
                    )
                }
            }
        }
    }
}
