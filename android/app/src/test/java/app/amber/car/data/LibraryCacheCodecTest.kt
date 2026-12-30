package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.BufferedReader
import java.io.StringReader
import java.io.StringWriter

class LibraryCacheCodecTest {

    private fun encode(snapshot: LibraryCacheSnapshot, version: String = "1.2.3"): String {
        val out = StringWriter()
        LibraryCacheCodec.write(out, snapshot, version)
        return out.toString()
    }

    private fun decode(text: String, version: String = "1.2.3"): LibraryCacheSnapshot? =
        LibraryCacheCodec.read(BufferedReader(StringReader(text)), version)

    private fun sampleSnapshot() = LibraryCacheSnapshot(
        tracks = listOf(
            Track(
                path = "/storage/emulated/0/Music/周杰伦/七里香.flac",
                title = "七里香",
                artist = "周杰伦",
                album = "七里香",
                durationMs = 299_000L,
                fileName = "01-七里香.flac",
                directory = "/storage/emulated/0/Music/周杰伦",
            ),
            Track(
                path = "/mnt/usb_disk/tab\there\\slash\nnewline.mp3",
                title = "line1\nline2\ttabbed\\back",
                artist = "",
                album = "",
                durationMs = 0L,
                fileName = "weird.mp3",
                directory = "/mnt/usb_disk",
            ),
        ),
        m3uImports = listOf(
            M3uImport(
                path = "/mnt/usb_disk/list.m3u8",
                name = "车途歌单",
                tracks = listOf(
                    Track(path = "/mnt/usb_disk/a.mp3", title = "A", artist = "歌手", durationMs = 1_000L),
                ),
                missingCount = 2,
                imported = true,
            ),
            M3uImport(path = "/storage/imported_playlists/空.m3u", name = "空", tracks = emptyList(), missingCount = 0),
        ),
        scannedRoots = listOf("/storage/emulated/0", "/mnt/usb_disk"),
        diagnostics = "第一行\n第二行\t带制表符\\反斜杠",
        safTrees = listOf("content://com.android.externalstorage.documents/tree/primary%3AMusic"),
        walkFound = 12,
        mediaStoreFound = 3,
        safFound = 1,
        manualFolders = true,
        manualDirs = listOf("/storage/emulated/0/Music", "/mnt/usb_disk"),
    )

    @Test
    fun roundTripPreservesEverything() {
        val snapshot = sampleSnapshot()
        val decoded = decode(encode(snapshot))
        assertNotNull(decoded)
        assertEquals(snapshot, decoded)
    }

    @Test
    fun emptyLibraryRoundTrips() {
        val snapshot = LibraryCacheSnapshot(
            tracks = emptyList(),
            m3uImports = emptyList(),
            scannedRoots = emptyList(),
            diagnostics = "",
            safTrees = emptyList(),
            walkFound = 0,
            mediaStoreFound = 0,
            safFound = 0,
            manualFolders = false,
            manualDirs = emptyList(),
        )
        assertEquals(snapshot, decode(encode(snapshot)))
    }

    @Test
    fun headerAndEscapedLinesStaySingleLine() {
        val text = encode(sampleSnapshot())
        val lines = text.split('\n')
        assertEquals(LibraryCacheCodec.HEADER, lines[0])
        // Every record is exactly one physical line; the newline inside a title must be escaped.
        assertTrue(lines.dropLast(1).none { it.isEmpty() })
        assertTrue(text.contains("line1\\nline2\\ttabbed\\\\back"))
    }

    @Test
    fun versionMismatchInvalidatesCache() {
        val text = encode(sampleSnapshot(), version = "0.4.11")
        assertNull(decode(text, version = "0.4.12"))
        assertNotNull(decode(text, version = "0.4.11"))
    }

    @Test
    fun corruptFileReturnsNull() {
        assertNull(decode(""))
        assertNull(decode("{}"))
        assertNull(decode("AMBERLIB2\n"))
        assertNull(decode("AMBERLIB2\nV\t1.2.3\tnot-a-number\t0\t0\t0\n"))
        val brokenTrack = encode(sampleSnapshot()).lineSequence().filterNot { it.startsWith("IT\t") }
            .joinToString("\n") + "\nT\ttoo\tfew\n"
        assertNull(decode(brokenTrack))
    }

    @Test
    fun streamedRoundTripMatchesForLargeLibrary() {
        val tracks = List(5000) { i ->
            Track(
                path = "/storage/emulated/0/Music/歌手${i % 50}/歌曲$i.flac",
                title = "歌曲$i",
                artist = "歌手${i % 50}",
                album = "专辑${i % 100}",
                durationMs = 200_000L + i,
                fileName = "歌曲$i.flac",
                directory = "/storage/emulated/0/Music/歌手${i % 50}",
            )
        }
        val snapshot = LibraryCacheSnapshot(
            tracks = tracks,
            m3uImports = emptyList(),
            scannedRoots = listOf("/storage/emulated/0"),
            diagnostics = "",
            safTrees = emptyList(),
            walkFound = tracks.size,
            mediaStoreFound = 0,
            safFound = 0,
            manualFolders = false,
            manualDirs = emptyList(),
        )
        val decoded = decode(encode(snapshot))
        assertEquals(5000, decoded?.tracks?.size)
        assertEquals(tracks, decoded?.tracks)
    }
}
