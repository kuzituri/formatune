package com.formatune.app.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaylistRepositoryTest {

    private fun sampleEntry(
        entryId: String,
        title: String,
        subtrackIndex: Int? = null,
    ): PlaylistEntry = PlaylistEntry(
        entryId = entryId,
        itemId = "item:$entryId",
        title = title,
        subtitle = "Test Subtitle",
        fileName = "sample.nsf",
        formatBadge = "NSF",
        sourceType = PlaylistEntry.SOURCE_ASSET,
        assetPath = "samples/test.nsf",
        uri = null,
        treeUri = "content://com.android.externalstorage.documents/tree/primary%3AMusic",
        parentDocumentId = "primary:Music/NES",
        subtrackIndex = subtrackIndex,
    )

    @Test
    fun createRenameAndDeletePlaylist() {
        val (afterCreate, created) = PlaylistRepository.createPlaylist(
            playlists = emptyList(),
            name = "  SNES Favorites  ",
            nowMs = 12345L,
        )
        assertEquals(1, afterCreate.size)
        assertEquals("SNES Favorites", created.name)
        assertEquals(12345L, created.createdAtMs)

        val afterRename = PlaylistRepository.renamePlaylist(afterCreate, created.id, "SPC Classics")
        assertEquals("SPC Classics", afterRename.first().name)

        val afterBlankRename = PlaylistRepository.renamePlaylist(afterRename, created.id, "   ")
        assertEquals("SPC Classics", afterBlankRename.first().name)

        val afterDelete = PlaylistRepository.deletePlaylist(afterRename, created.id)
        assertTrue(afterDelete.isEmpty())
    }

    @Test
    fun addRemoveAndMoveEntriesRespectsBounds() {
        val (list0, pl) = PlaylistRepository.createPlaylist(emptyList(), "Queue", nowMs = 1L)
        val e1 = sampleEntry("e1", "Track 1", subtrackIndex = 0)
        val e2 = sampleEntry("e2", "Track 2", subtrackIndex = 1)
        val e3 = sampleEntry("e3", "Track 3", subtrackIndex = 2)

        val list1 = PlaylistRepository.addEntries(list0, pl.id, listOf(e1))
        val list2 = PlaylistRepository.addEntries(list1, pl.id, listOf(e2, e3))
        assertEquals(listOf("e1", "e2", "e3"), list2.first().items.map { it.entryId })

        val moved = PlaylistRepository.moveEntry(list2, pl.id, 0, 2)
        assertEquals(listOf("e2", "e3", "e1"), moved.first().items.map { it.entryId })

        val outOfBounds = PlaylistRepository.moveEntry(moved, pl.id, 0, 99)
        assertEquals(listOf("e2", "e3", "e1"), outOfBounds.first().items.map { it.entryId })

        val removed = PlaylistRepository.removeEntry(moved, pl.id, "e3")
        assertEquals(listOf("e2", "e1"), removed.first().items.map { it.entryId })
    }

    @Test
    fun jsonRoundTripPreservesSubtrackAndLibraryFields() {
        val original = listOf(
            Playlist(
                id = "pl-1",
                name = "VGM Mix",
                createdAtMs = 9999L,
                items = listOf(
                    sampleEntry("e1", "Stage 1", subtrackIndex = 4),
                    PlaylistEntry(
                        entryId = "e2",
                        itemId = "builtin:demo#sub:1",
                        title = "Boss Encounter",
                        subtitle = "Demo • 2:30",
                        fileName = "Formatune Demo.chip",
                        formatBadge = "DEMO",
                        sourceType = PlaylistEntry.SOURCE_DEMO,
                        subtrackIndex = 1,
                    ),
                ),
            )
        )

        val encoded = PlaylistRepository.encodeJson(original)
        val decoded = PlaylistRepository.decodeJson(encoded)
        assertEquals(original, decoded)

        val restoredFirst = decoded.first().items[0].toLibraryItem()
        assertNotNull(restoredFirst)
        assertEquals(4, restoredFirst!!.subtrackIndex)

        val restoredDemo = decoded.first().items[1].toLibraryItem()
        assertNotNull(restoredDemo)
        assertEquals(LibraryItem.Source.BuiltinDemo, restoredDemo!!.source)
        assertEquals(1, restoredDemo.subtrackIndex)
    }
}
