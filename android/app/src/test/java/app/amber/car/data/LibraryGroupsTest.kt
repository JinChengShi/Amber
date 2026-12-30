package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LibraryGroupsTest {
    private fun track(
        path: String,
        title: String = path.substringAfterLast('/'),
        artist: String = "",
        album: String = "",
    ) = Track(path = "/music/$path", title = title, artist = artist, album = album, fileName = path)

    @Test
    fun groupsByArtistAndSplitsCollaborations() {
        val tracks = listOf(
            track("a.mp3", "七里香", "周杰伦", "七里香"),
            track("b.mp3", "千里之外", "周杰伦/费玉清", "依然范特西"),
            track("c.mp3", "传奇", "王菲", "传奇"),
            track("d.mp3", "因为爱情", "陈奕迅、王菲", "？"),
            track("e.mp3", "无标签", "", ""),
        )
        val groups = LibraryGroups.artists(tracks)
        val byName = groups.associateBy { it.name }
        assertEquals(setOf("周杰伦", "费玉清", "王菲", "陈奕迅", "未知艺人"), byName.keys)
        assertEquals(2, byName.getValue("周杰伦").tracks.size)
        assertEquals(listOf("b.mp3"), byName.getValue("费玉清").tracks.map { it.fileName })
        assertEquals(2, byName.getValue("王菲").tracks.size)
        assertEquals(1, byName.getValue("陈奕迅").tracks.size)
        assertEquals(1, byName.getValue("未知艺人").tracks.size)
        // Biggest groups come first.
        assertEquals("周杰伦", groups.first().name)
        assertEquals("王菲", groups[1].name)
    }

    @Test
    fun mergesArtistSpellingsThatDifferOnlyInCase() {
        val tracks = listOf(
            track("1.mp3", artist = "A-Lin"),
            track("2.mp3", artist = "a-lin"),
            track("3.mp3", artist = "A-Lin"),
        )
        val groups = LibraryGroups.artists(tracks)
        assertEquals(1, groups.size)
        assertEquals(3, groups[0].tracks.size)
    }

    @Test
    fun groupsAlbumsWithMostCommonArtist() {
        val tracks = listOf(
            track("1.mp3", artist = "周杰伦", album = "七里香"),
            track("2.mp3", artist = "周杰伦", album = "七里香 "),
            track("3.mp3", artist = "周杰伦/费玉清", album = "七里香"),
            track("4.mp3", artist = "", album = ""),
            track("5.mp3", artist = "王菲", album = ""),
        )
        val albums = LibraryGroups.albums(tracks)
        val byName = albums.associateBy { it.name }
        assertEquals(2, albums.size)
        assertEquals(3, byName.getValue("七里香").tracks.size)
        assertEquals("周杰伦", byName.getValue("七里香").artist)
        assertEquals(2, byName.getValue(LibraryGroups.UNKNOWN_ALBUM).tracks.size)
        assertEquals("王菲", byName.getValue(LibraryGroups.UNKNOWN_ALBUM).artist)
    }

    @Test
    fun mergesAlbumSpellingsThatDifferOnlyInCase() {
        val tracks = listOf(
            track("1.mp3", album = "1989"),
            track("2.mp3", album = "1989"),
            track("3.mp3", album = "1989 (Deluxe)"),
        )
        val albums = LibraryGroups.albums(tracks)
        assertEquals(2, albums.size)
        assertEquals(2, albums[0].tracks.size)
    }

    @Test
    fun trackSearchMatchesTitleArtistAndAlbum() {
        val t = track("1.mp3", title = "七里香", artist = "周杰伦", album = "七里香")
        assertTrue(LibraryGroups.trackMatches(t, ""))
        assertTrue(LibraryGroups.trackMatches(t, "七里"))
        assertTrue(LibraryGroups.trackMatches(t, "周杰"))
        assertTrue(LibraryGroups.trackMatches(t, "里香"))
        assertFalse(LibraryGroups.trackMatches(t, "王菲"))

        val blank = track("2.mp3", title = "无标签", artist = "", album = "")
        assertTrue(LibraryGroups.trackMatches(blank, "未知艺人"))
        assertFalse(LibraryGroups.trackMatches(blank, "周杰伦"))
    }

    @Test
    fun rebuildsGroupPlaylistsFromSyntheticIds() {
        val tracks = listOf(
            track("a.mp3", "七里香", "周杰伦", "七里香"),
            track("b.mp3", "青花瓷", "周杰伦", "我很忙"),
        )
        val artistId = LibraryGroups.ARTIST_ID_PREFIX + "周杰伦"
        val byArtist = LibraryGroups.groupPlaylist(artistId, tracks)
        assertEquals(artistId, byArtist?.id)
        assertEquals("周杰伦", byArtist?.name)
        assertEquals(2, byArtist?.tracks?.size)
        assertEquals(PlaylistKind.GROUP, byArtist?.kind)

        val albumId = LibraryGroups.ALBUM_ID_PREFIX + "我很忙"
        val byAlbum = LibraryGroups.groupPlaylist(albumId, tracks)
        assertEquals("我很忙", byAlbum?.name)
        assertEquals("专辑 · 周杰伦", byAlbum?.subtitle)
        assertEquals(1, byAlbum?.tracks?.size)

        assertEquals(null, LibraryGroups.groupPlaylist("artist:不存在", tracks))
        assertEquals(null, LibraryGroups.groupPlaylist("user:1", tracks))
    }

    @Test
    fun artistAndAlbumSearch() {
        val artist = ArtistGroup("周杰伦", "周杰伦", emptyList())
        assertTrue(LibraryGroups.artistMatches(artist, "杰伦"))
        assertFalse(LibraryGroups.artistMatches(artist, "王菲"))

        val album = AlbumGroup("七里香", "七里香", "周杰伦", emptyList())
        assertTrue(LibraryGroups.albumMatches(album, "七里"))
        assertTrue(LibraryGroups.albumMatches(album, "周杰"))
        assertFalse(LibraryGroups.albumMatches(album, "王菲"))
    }
}
