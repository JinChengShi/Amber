package app.amber.car.data

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class TagCacheTest {

    @get:Rule
    val tmp = TemporaryFolder()

    private fun cacheFile() = File(tmp.root, TagCache.FILE_NAME)

    @Test
    fun returnsTagsOnlyForMatchingSignature() {
        val cache = TagCache(cacheFile())
        cache.put("/music/a.mp3", "100:5", TagInfo("晴天", "周杰伦", "叶惠美"))
        val hit = cache.get("/music/a.mp3", "100:5")
        assertNotNull(hit)
        assertEquals("晴天", hit!!.title)
        assertEquals("周杰伦", hit.artist)
        assertEquals("叶惠美", hit.album)
        // File replaced (size / mtime changed) or never seen: cache miss.
        assertNull(cache.get("/music/a.mp3", "101:5"))
        assertNull(cache.get("/music/b.mp3", "100:5"))
    }

    @Test
    fun cachesTracksWithoutTagsAsEmptyEntry() {
        val cache = TagCache(cacheFile())
        cache.put("/music/plain.mp3", "2048:7", TagInfo())
        val hit = cache.get("/music/plain.mp3", "2048:7")
        assertNotNull(hit)
        assertEquals("", hit!!.title)
        assertEquals("", hit.artist)
        assertEquals("", hit.album)
    }

    @Test
    fun persistsAndReloadsAcrossInstances() {
        val file = cacheFile()
        val first = TagCache(file)
        first.put("/u/a.mp3", "10:1", TagInfo("稻香", "周杰伦", "魔杰座"))
        first.put("/u/b.flac", "20:2", TagInfo("", "", ""))
        first.flush()

        val second = TagCache(file)
        assertEquals("稻香", second.get("/u/a.mp3", "10:1")?.title)
        assertEquals("魔杰座", second.get("/u/a.mp3", "10:1")?.album)
        val empty = second.get("/u/b.flac", "20:2")
        assertNotNull(empty)
        assertEquals("", empty!!.artist)
    }

    @Test
    fun escapesTabsNewlinesAndBackslashes() {
        val file = cacheFile()
        val tricky = TagInfo("a\tb", "c\nd", "e\\f\r")
        val first = TagCache(file)
        first.put("/music/weird.mp3", "5:6", tricky)
        first.flush()

        val hit = TagCache(file).get("/music/weird.mp3", "5:6")
        assertNotNull(hit)
        assertEquals(tricky.title, hit!!.title)
        assertEquals(tricky.artist, hit.artist)
        assertEquals(tricky.album, hit.album)
    }

    @Test
    fun ignoresForeignOrCorruptCacheFile() {
        val file = cacheFile()
        file.writeText("not a tag cache\nT\tgarbage without fields\n")
        val cache = TagCache(file)
        assertNull(cache.get("/music/a.mp3", "1:1"))
        cache.put("/music/a.mp3", "1:1", TagInfo("七里香", "周杰伦", ""))
        cache.flush()
        assertEquals("七里香", TagCache(file).get("/music/a.mp3", "1:1")?.title)
    }
}
