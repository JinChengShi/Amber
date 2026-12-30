package app.amber.car.data

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ArtistImagesTest {
    private fun hit(name: String, pic: String) = ArtistImages.SingerHit(name, pic)

    @Test
    fun skipsPlaceholderNames() {
        assertTrue(ArtistImages.shouldSkip("未知艺人"))
        assertTrue(ArtistImages.shouldSkip("群星"))
        assertTrue(ArtistImages.shouldSkip("Various Artists"))
        assertTrue(ArtistImages.shouldSkip("  "))
        assertFalse(ArtistImages.shouldSkip("刀郎"))
        assertFalse(ArtistImages.shouldSkip("Taylor Swift"))
    }

    @Test
    fun picksExactMatchFirst() {
        val hits = listOf(
            hit("云朵", "https://x/yun.jpg"),
            hit("刀郎", "https://x/dao.jpg"),
            hit("刀郎抖音热播版", "https://x/fake.jpg"),
        )
        val best = ArtistImages.pickSinger(hits, "刀郎")
        assertEquals("刀郎", best?.name)
        assertEquals("https://x/dao.jpg", best?.pic)
    }

    @Test
    fun acceptsLongerStageNamesWhenExactMissing() {
        val hits = listOf(
            hit("周杰伦战队", "https://x/b.jpg"),
            hit("周杰伦 (Jay Chou)", "https://x/a.jpg"),
        )
        val best = ArtistImages.pickSinger(hits, "周杰伦")
        assertEquals("周杰伦战队", best?.name)
    }

    @Test
    fun ignoresCaseSpacesAndPunctuation() {
        val hits = listOf(hit("A Lin", "https://x/a.jpg"))
        assertEquals("A Lin", ArtistImages.pickSinger(hits, "a-lin")?.name)
    }

    @Test
    fun rejectsUnrelatedResults() {
        val hits = listOf(hit("Lana Del Rey", "https://x/l.jpg"))
        assertNull(ArtistImages.pickSinger(hits, "Taylor Swift"))
        assertNull(ArtistImages.pickSinger(hits, ""))
        assertNull(ArtistImages.pickSinger(listOf(hit("", "")), "周杰伦"))
    }

    @Test
    fun upgradesThumbnailTo500AndHttps() {
        assertEquals(
            "https://y.gtimg.cn/music/photo_new/T001R500x500M000000iZroE1VWLJG_7.jpg",
            ArtistImages.largePicUrl(
                "http://y.gtimg.cn/music/photo_new/T001R150x150M000000iZroE1VWLJG_7.jpg",
            ),
        )
        assertEquals(
            "https://y.gtimg.cn/music/photo_new/T001R500x500M000abc.jpg",
            ArtistImages.largePicUrl("https://y.gtimg.cn/music/photo_new/T001R500x500M000abc.jpg"),
        )
    }

    @Test
    fun recognisesImagePayloads() {
        assertTrue(ArtistImages.looksLikeImage(byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte())))
        assertTrue(ArtistImages.looksLikeImage(byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 0, 0)))
        val webp = "RIFF\u0000\u0000\u0000\u0000WEBP".toByteArray(Charsets.ISO_8859_1)
        assertTrue(ArtistImages.looksLikeImage(webp))
        assertFalse(ArtistImages.looksLikeImage("<html>error</html>".toByteArray()))
        assertFalse(ArtistImages.looksLikeImage(ByteArray(0)))
    }

    @Test
    fun parsesSmartBoxResponse() {
        val json = """
            {"code":0,"data":{"singer":{"itemlist":[
              {"name":"周杰伦","pic":"http://y.gtimg.cn/music/photo_new/T001R150x150M000000iZroE1VWLJG_7.jpg","singername":"周杰伦"}
            ]}}}
        """.trimIndent()
        val hits = ArtistImages.parseSingerHits(json)
        assertNotNull(hits)
        assertEquals(1, hits!!.size)
        assertEquals("周杰伦", hits[0].name)
        assertTrue(hits[0].pic.contains("T001R150x150"))
        assertNull(ArtistImages.parseSingerHits("""{"code":-1}"""))
        assertNull(ArtistImages.parseSingerHits("not json"))
        assertEquals(emptyList<ArtistImages.SingerHit>(), ArtistImages.parseSingerHits("""{"code":0,"data":{}}"""))
    }
}
