package app.amber.car

import app.amber.car.data.M3u
import app.amber.car.data.Track
import app.amber.car.data.TrackIndex
import app.amber.car.data.formatTime
import app.amber.car.data.formatTotalDuration
import app.amber.car.data.normalizeRelativePath
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import java.nio.charset.Charset
import java.nio.file.Files

class M3uTest {

    @Test
    fun parsesDesktopExportAndResolvesRelativePaths() {
        val dir = Files.createTempDirectory("amber-m3u").toFile()
        val trackPath = File(dir, "周末车途/01-七里香.flac").path
        val index = TrackIndex(
            listOf(
                Track(path = trackPath, title = "01-七里香", artist = "", durationMs = 0L),
            ),
        )
        val text = """
            #EXTM3U
            #PLAYLIST:周末车途
            # 琥珀 Amber 音频导出歌单（相对路径相对于本文件所在目录）
            #EXTINF:245, 周杰伦 - 七里香
            周末车途/01-七里香.flac
        """.trimIndent()
        val parsed = M3u.parse(text)
        assertEquals("周末车途", parsed.name)
        val resolved = M3u.resolve(dir, parsed, index)
        assertEquals(0, resolved.missingCount)
        assertEquals(1, resolved.tracks.size)
        assertEquals("七里香", resolved.tracks[0].title)
        assertEquals("周杰伦", resolved.tracks[0].artist)
        assertEquals(245_000L, resolved.tracks[0].durationMs)
    }

    @Test
    fun matchesStaleWindowsPathsByFileNameAndKeepsExtinfFallback() {
        val dir = Files.createTempDirectory("amber-m3u").toFile()
        val usb = Files.createTempDirectory("amber-usb").toFile()
        val trackPath = File(usb, "music/Only Title.flac").path
        val index = TrackIndex(listOf(Track(path = trackPath, title = "Only Title", artist = "")))
        val text = """
            #EXTM3U
            #PLAYLIST:迁移测试
            #EXTINF:210, 某歌手 - Only Title
            Z:\old\music\Only Title.flac
            #EXTINF:180, Missing Song
            Z:\old\missing\gone.mp3
            http://example.com/stream.mp3
            # 缺失: 不存在 - 的歌
        """.trimIndent()
        val parsed = M3u.parse(text)
        assertEquals(3, parsed.entries.size)
        val resolved = M3u.resolve(dir, parsed, index)
        assertEquals(1, resolved.tracks.size)
        assertEquals(2, resolved.missingCount)
        assertEquals("Only Title", resolved.tracks[0].title)
        assertEquals("某歌手", resolved.tracks[0].artist)
        assertEquals(210_000L, resolved.tracks[0].durationMs)
    }

    @Test
    fun keepsOrderAndDuplicatesAndToleratesGbkEncoding() {
        val dir = Files.createTempDirectory("amber-m3u").toFile()
        val a = File(dir, "a.mp3").path
        val b = File(dir, "b.mp3").path
        val index = TrackIndex(
            listOf(
                Track(path = a, title = "A", artist = "X"),
                Track(path = b, title = "B", artist = "Y"),
            ),
        )
        val text = "#EXTM3U\r\n#PLAYLIST:顺序\r\nb.mp3\r\na.mp3\r\nb.mp3\r\n"
        val parsed = M3u.parseBytes(text.toByteArray(Charsets.UTF_8))
        val resolved = M3u.resolve(dir, parsed, index)
        assertEquals(listOf("B", "A", "B"), resolved.tracks.map { it.title })
        assertEquals(0, resolved.missingCount)

        val gbk = "#EXTM3U\n#EXTINF:12,歌手 - 歌曲\nmissing.mp3\n"
        val parsedGbk = M3u.parseBytes(gbk.toByteArray(Charset.forName("GBK")))
        assertEquals("歌曲", parsedGbk.entries[0].title)
        assertEquals("歌手", parsedGbk.entries[0].artist)

        val bom = M3u.parseBytes(byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) + "#EXTM3U\n#PLAYLIST:带BOM\n".toByteArray())
        assertEquals("带BOM", bom.name)
    }

    @Test
    fun resolvesAbsolutePathsExactlyAndNormalizesRelativeSegments() {
        val dir = Files.createTempDirectory("amber-m3u").toFile()
        val nested = File(dir, "sub/x/../y/02.mp3")
        val index = TrackIndex(listOf(Track(path = nested.path, title = "02", artist = "")))
        val parsed = M3u.parse("#EXTM3U\nsub/y/02.mp3\n")
        val resolved = M3u.resolve(dir, parsed, index)
        assertEquals(1, resolved.tracks.size)

        assertEquals("a/c/d.mp3", normalizeRelativePath("a\\b\\..\\c/./d.mp3"))
        assertEquals("x/y.mp3", normalizeRelativePath("../x//y.mp3"))
    }

    @Test
    fun parsesDefaultNameAndSkipsBlankEntries() {
        val file = File("My List.m3u8")
        assertEquals("My List", M3u.playlistName(file, M3u.parse("#EXTM3U\n\n#EXTINF:-1,Only Title\n")))
        val parsed = M3u.parse("#EXTM3U\n#PLAYLIST:  \nonly.mp3\n#EXTINF:33,Artist - Title\nsecond.flac\n")
        assertEquals(2, parsed.entries.size)
        assertEquals(null, parsed.name)
        assertEquals(null, parsed.entries[0].title)
        assertEquals("Title", parsed.entries[1].title)
        assertEquals("Artist", parsed.entries[1].artist)
    }

    @Test
    fun indexPrefersExactSuffixOverFirstFilenameMatch() {
        val index = TrackIndex(
            listOf(
                Track(path = "/storage/A/music/01.mp3", title = "A1"),
                Track(path = "/storage/Usb/music/01.mp3", title = "USB1"),
            ),
        )
        // Suffix matching picks the USB copy, not merely the first file with that name.
        assertEquals("USB1", index.findBySuffix("Usb/music/01.mp3")?.title)
        assertEquals("A1", index.findBySuffix("01.mp3")?.title)
        assertEquals("USB1", index.findExact("/storage/Usb/music/01.mp3")?.title)
        assertFalse(index.findBySuffix("music/02.mp3") != null)
    }

    @Test
    fun resolvesPlaylistEntriesAgainstMediaStoreContentUris() {
        val dir = Files.createTempDirectory("amber-m3u").toFile()
        val index = TrackIndex(
            listOf(
                Track(
                    path = "content://media/external_audio/media/101",
                    title = "七里香",
                    artist = "周杰伦",
                    fileName = "01-七里香.mp3",
                ),
                Track(
                    path = "content://media/external_audio/media/102",
                    title = "十年",
                    artist = "陈奕迅",
                    fileName = "02-十年.flac",
                ),
            ),
        )
        val text = """
            #EXTM3U
            #PLAYLIST:电视测试歌单
            #EXTINF:30, 周杰伦 - 七里香
            Music/TVTest/01-七里香.mp3
            #EXTINF:36, 陈奕迅 - 十年
            /storage/emulated/0/Music/TVTest/02-十年.flac
            #EXTINF:10, 不存在的歌手 - 消失的歌
            Music/TVTest/04-不存在.mp3
        """.trimIndent()
        val resolved = M3u.resolve(dir, M3u.parse(text), index)
        assertEquals(
            listOf("content://media/external_audio/media/101", "content://media/external_audio/media/102"),
            resolved.tracks.map { it.path },
        )
        assertEquals(1, resolved.missingCount)
    }

    @Test
    fun formatsTimesAndDurations() {
        assertEquals("0:00", formatTime(0))
        assertEquals("4:05", formatTime(245_000))
        assertEquals("1:02:03", formatTime(3_723_000))
        assertEquals("不到 1 分钟", formatTotalDuration(30_000))
        assertEquals("42 分钟", formatTotalDuration(42 * 60_000L))
        assertEquals("1 小时 12 分", formatTotalDuration(72 * 60_000L))
    }
}
