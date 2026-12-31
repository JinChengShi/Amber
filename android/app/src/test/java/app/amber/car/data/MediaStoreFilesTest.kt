package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class MediaStoreFilesTest {

    private fun row(path: String, size: Long = 10L) = MediaStoreFiles.Row(path, size, null)

    /** Android paths always use '/', while the JVM running this test may be on Windows. */
    private fun prefixOf(dir: File): String = dir.absolutePath.replace('\\', '/').trimEnd('/')

    @Test
    fun directChildrenKeepsDirectFilesAndSynthesizesFolders() {
        val dir = File("/mnt/knox")
        val p = prefixOf(dir)
        val rows = listOf(
            row("$p/amber.lic", 120L),
            row("$p/Music/a.mp3", 4_000_000L),
            row("$p/Music/Sub/b.mp3", 5_000_000L),
            row("$p/Notes/sub/c.txt", 5L),
            row(p, 0L),
        )
        val out = MediaStoreFiles.directChildren(dir, rows)
        assertEquals(setOf("Music", "Notes"), out.filter { it.isDir }.map { it.file.name }.toSet())
        assertEquals(listOf("amber.lic"), out.filter { !it.isDir }.map { it.file.name })
        assertEquals(120L, out.first { !it.isDir }.size)
    }

    @Test
    fun directChildrenIgnoresSiblingPrefixesAndOtherVolumes() {
        val dir = File("/mnt/knox")
        val p = prefixOf(dir)
        val rows = listOf(
            row("${p}2/other.lic", 1L),
            row("/storage/emulated/0/knox/x.lic", 1L),
            row(p, 0L),
        )
        assertTrue(MediaStoreFiles.directChildren(dir, rows).isEmpty())
    }

    @Test
    fun directChildrenMatchesPathsCaseSensitively() {
        val dir = File("/mnt/knox")
        val p = prefixOf(dir)
        val rows = listOf(row(p.replace("/knox", "/Knox") + "/amber.lic", 1L))
        assertTrue(MediaStoreFiles.directChildren(dir, rows).isEmpty())
    }
}
