package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DirectoryGroupsTest {

    private fun track(dir: String, name: String, title: String = name): Track = Track(
        path = "$dir/$name.mp3",
        title = title,
        fileName = "$name.mp3",
        directory = dir,
    )

    @Test
    fun groupsTracksByFolderAndSortsByCount() {
        val tracks = listOf(
            track("/storage/emulated/0/Music/Jay", "稻香"),
            track("/storage/emulated/0/Music/Jay", "晴天"),
            track("/storage/emulated/0/Music/JJ", "江南"),
            track("/storage/emulated/0/Music/JJ", "曹操"),
            track("/storage/emulated/0/Music/JJ", "背对背拥抱"),
        )
        val dirs = DirectoryGroups.directories(tracks)
        assertEquals(2, dirs.size)
        assertEquals("JJ", dirs[0].name)
        assertEquals(3, dirs[0].tracks.size)
        assertEquals("Jay", dirs[1].name)
        assertEquals("/storage/emulated/0/Music/Jay", dirs[1].path)
        assertEquals("内部存储/Music/Jay", dirs[1].displayPath)
    }

    @Test
    fun rootFolderAndContentUrisGetFriendlyNames() {
        val tracks = listOf(
            track("/storage/emulated/0", "晴天", "晴天"),
            Track(path = "content://media/external/audio/media/42", title = "稻香", fileName = "稻香.mp3"),
        )
        val dirs = DirectoryGroups.directories(tracks)
        assertEquals(2, dirs.size)
        val root = dirs.firstOrNull { it.path == "/storage/emulated/0" }
        assertNotNull(root)
        assertEquals("内部存储", root!!.name)
        val media = dirs.firstOrNull { it.path.isEmpty() }
        assertNotNull(media)
        assertEquals(DirectoryGroups.UNKNOWN_DIR_NAME, media!!.name)
        assertEquals("系统媒体库", media.displayPath)
    }

    @Test
    fun derivesFolderFromPathWhenDirectoryFieldIsMissing() {
        val t = Track(path = "/storage/emulated/0/Music/Album/song.mp3", title = "song")
        assertEquals("/storage/emulated/0/Music/Album", DirectoryGroups.directoryOf(t))
        val uri = Track(path = "content://media/external/audio/media/1", title = "song")
        assertEquals("", DirectoryGroups.directoryOf(uri))
    }

    @Test
    fun buildsAndRestoresDirectoryPlaylists() {
        val tracks = listOf(
            track("/storage/emulated/0/Music/Jay", "稻香"),
            track("/storage/emulated/0/Music/JJ", "江南"),
        )
        val group = DirectoryGroups.directories(tracks).first { it.name == "Jay" }
        val playlist = DirectoryGroups.playlistFor(group)
        assertEquals("dir:/storage/emulated/0/Music/Jay", playlist.id)
        assertEquals(1, playlist.tracks.size)
        assertTrue(playlist.subtitle.startsWith("目录 · "))

        val restored = DirectoryGroups.groupPlaylist(playlist.id, tracks)
        assertNotNull(restored)
        assertEquals(playlist.id, restored!!.id)
        assertEquals("稻香", restored.tracks.single().title)
        assertNull(DirectoryGroups.groupPlaylist("artist:jay", tracks))
    }
}
