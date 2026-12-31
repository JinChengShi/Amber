package app.amber.car.data

import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.charset.Charset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class AudioTagsTest {

    @get:Rule
    val tmp = TemporaryFolder()

    private fun write(name: String, bytes: ByteArray): File {
        val f = File(tmp.root, name)
        f.writeBytes(bytes)
        return f
    }

    // ------------------------------------------------------------------ helpers

    private fun be32(v: Int): ByteArray = byteArrayOf(
        (v ushr 24).toByte(), (v ushr 16).toByte(), (v ushr 8).toByte(), v.toByte(),
    )

    private fun le32(v: Int): ByteArray = byteArrayOf(
        v.toByte(), (v ushr 8).toByte(), (v ushr 16).toByte(), (v ushr 24).toByte(),
    )

    private fun synchsafe(v: Int): ByteArray = byteArrayOf(
        ((v ushr 21) and 0x7F).toByte(), ((v ushr 14) and 0x7F).toByte(),
        ((v ushr 7) and 0x7F).toByte(), (v and 0x7F).toByte(),
    )

    private fun id3v23Frame(id: String, encoding: Int, text: String): ByteArray {
        val payload = when (encoding) {
            1 -> byteArrayOf(0xFF.toByte(), 0xFE.toByte()) + text.toByteArray(Charsets.UTF_16LE)
            3 -> text.toByteArray(Charsets.UTF_8)
            else -> text.toByteArray(Charsets.ISO_8859_1)
        }
        val body = byteArrayOf(encoding.toByte()) + payload
        return id.toByteArray() + be32(body.size) + byteArrayOf(0, 0) + body
    }

    private fun id3v24Frame(id: String, text: String): ByteArray {
        val body = byteArrayOf(3) + text.toByteArray(Charsets.UTF_8)
        return id.toByteArray() + synchsafe(body.size) + byteArrayOf(0, 0) + body
    }

    private fun id3v2(frames: ByteArray, major: Int): ByteArray {
        val header = "ID3".toByteArray() + byteArrayOf(major.toByte(), 0, 0) + synchsafe(frames.size)
        return header + frames + ByteArray(200) { 0xFF.toByte() } // trailing junk like audio data
    }

    private fun vorbisComment(entries: List<String>): ByteArray {
        val out = ByteArrayOutputStream()
        out.write(le32(0)) // vendor string length
        out.write(le32(entries.size))
        for (e in entries) {
            val b = e.toByteArray(Charsets.UTF_8)
            out.write(le32(b.size))
            out.write(b)
        }
        return out.toByteArray()
    }

    private fun mp4Box(type: String, body: ByteArray): ByteArray {
        val out = ByteArrayOutputStream()
        out.write(be32(8 + body.size))
        out.write(type.toByteArray(Charsets.ISO_8859_1))
        out.write(body)
        return out.toByteArray()
    }

    private fun ilstData(text: String): ByteArray =
        be32(0) + be32(0) + text.toByteArray(Charsets.UTF_8)

    private fun ilstItem(type: String, text: String): ByteArray {
        val dataBox = mp4Box("data", ilstData(text))
        return mp4Box(type, dataBox)
    }

    private val jpeg = byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(), 1, 2, 3, 4)

    private fun id3v23ApicFrame(pictureType: Int, mime: String, desc: ByteArray, image: ByteArray): ByteArray {
        val body = ByteArrayOutputStream().apply {
            write(0) // ISO-8859-1
            write(mime.toByteArray(Charsets.ISO_8859_1))
            write(0)
            write(pictureType)
            write(desc)
            write(0)
            write(image)
        }.toByteArray()
        return "APIC".toByteArray() + be32(body.size) + byteArrayOf(0, 0) + body
    }

    private fun id3v22PicFrame(desc: String, image: ByteArray): ByteArray {
        val body = ByteArrayOutputStream().apply {
            write(0)
            write("JPG".toByteArray(Charsets.ISO_8859_1))
            write(3)
            write(desc.toByteArray(Charsets.ISO_8859_1))
            write(0)
            write(image)
        }.toByteArray()
        val len = body.size
        val header = "PIC".toByteArray() + byteArrayOf(((len ushr 16) and 0xFF).toByte(), ((len ushr 8) and 0xFF).toByte(), (len and 0xFF).toByte())
        return header + body
    }

    private fun flacPictureBlock(type: Int, mime: String, image: ByteArray): ByteArray {
        val body = ByteArrayOutputStream().apply {
            write(be32(type))
            write(be32(mime.length))
            write(mime.toByteArray(Charsets.ISO_8859_1))
            write(be32(0)) // description length
            write(be32(500)); write(be32(500)); write(be32(24)); write(be32(0))
            write(be32(image.size))
            write(image)
        }.toByteArray()
        val len = body.size
        val header = byteArrayOf(6, ((len ushr 16) and 0xFF).toByte(), ((len ushr 8) and 0xFF).toByte(), (len and 0xFF).toByte())
        return header + body
    }

    // ------------------------------------------------------------------ tests

    @Test
    fun readsId3v23Utf16Tags() {
        val frames = id3v23Frame("TIT2", 1, "七里香") +
            id3v23Frame("TPE1", 1, "周杰伦") +
            id3v23Frame("TALB", 1, "七里香")
        val f = write("song.mp3", id3v2(frames, 3))
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("七里香", info!!.title)
        assertEquals("周杰伦", info.artist)
        assertEquals("七里香", info.album)
    }

    @Test
    fun readsId3v24Utf8Tags() {
        val frames = id3v24Frame("TIT2", "晴天") + id3v24Frame("TPE1", "周杰伦")
        val f = write("song24.mp3", id3v2(frames, 4))
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("晴天", info!!.title)
        assertEquals("周杰伦", info.artist)
    }

    @Test
    fun readsGbkInId3v23EncodingZero() {
        val body = byteArrayOf(0) + "李健".toByteArray(Charset.forName("GBK"))
        val frame = "TPE1".toByteArray() + be32(body.size) + byteArrayOf(0, 0) + body
        val f = write("gbk.mp3", id3v2(frame, 3))
        assertEquals("李健", AudioTags.read(f)?.artist)
    }

    @Test
    fun fallsBackToId3v1() {
        val out = ByteArrayOutputStream()
        out.write(ByteArray(300) { 0x55 })
        val tag = ByteArray(128)
        "TAG".toByteArray().copyInto(tag, 0)
        "老歌".toByteArray(Charset.forName("GBK")).copyInto(tag, 3)
        "邓丽君".toByteArray(Charset.forName("GBK")).copyInto(tag, 33)
        "经典".toByteArray(Charset.forName("GBK")).copyInto(tag, 63)
        out.write(tag)
        val f = write("v1.mp3", out.toByteArray())
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("老歌", info!!.title)
        assertEquals("邓丽君", info.artist)
        assertEquals("经典", info.album)
    }

    @Test
    fun readsFlacVorbisComment() {
        val out = ByteArrayOutputStream()
        out.write("fLaC".toByteArray())
        // STREAMINFO block (type 0, 34 bytes, not last)
        out.write(byteArrayOf(0x00, 0x00, 0x00, 0x22))
        out.write(ByteArray(34))
        val comment = vorbisComment(listOf("TITLE=贝加尔湖畔", "ARTIST=李健", "ALBUM=依然"))
        out.write(byteArrayOf(0x84.toByte(), ((comment.size ushr 16) and 0xFF).toByte(),
            ((comment.size ushr 8) and 0xFF).toByte(), (comment.size and 0xFF).toByte()))
        out.write(comment)
        val f = write("song.flac", out.toByteArray())
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("贝加尔湖畔", info!!.title)
        assertEquals("李健", info.artist)
        assertEquals("依然", info.album)
    }

    @Test
    fun readsOggOpusTags() {
        val out = ByteArrayOutputStream()
        out.write("OggS".toByteArray())
        out.write(ByteArray(22))
        out.write("OpusHead".toByteArray())
        out.write(ByteArray(19))
        out.write("OggS".toByteArray())
        out.write(ByteArray(22))
        out.write("OpusTags".toByteArray())
        out.write(vorbisComment(listOf("ARTIST=朴树", "TITLE=平凡之路")))
        val f = write("song.opus", out.toByteArray())
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("朴树", info!!.artist)
        assertEquals("平凡之路", info.title)
    }

    @Test
    fun readsM4aIlstAtoms() {
        val ilst = mp4Box(
            "ilst",
            ilstItem("\u00A9nam", "告白气球") + ilstItem("\u00A9ART", "周杰伦") + ilstItem("\u00A9alb", "周杰伦的床边故事"),
        )
        val meta = mp4Box("meta", ByteArray(4) + ilst)
        val udta = mp4Box("udta", meta)
        val moov = mp4Box("moov", udta)
        val ftyp = mp4Box("ftyp", "M4A ".toByteArray() + ByteArray(8))
        val f = write("song.m4a", ftyp + moov)
        val info = AudioTags.read(f)
        assertNotNull(info)
        assertEquals("告白气球", info!!.title)
        assertEquals("周杰伦", info.artist)
        assertEquals("周杰伦的床边故事", info.album)
    }

    @Test
    fun readsWavInfoChunk() {
        val info = ByteArrayOutputStream()
        info.write("INFO".toByteArray())
        fun chunk(id: String, text: String) {
            val b = text.toByteArray(Charsets.UTF_8) + byteArrayOf(0)
            info.write(id.toByteArray())
            info.write(le32(b.size))
            info.write(b)
            if (b.size and 1 == 1) info.write(0)
        }
        chunk("IART", "陈奕迅")
        chunk("INAM", "十年")
        chunk("IPRD", "黑白灰")
        val listBody = info.toByteArray()
        val out = ByteArrayOutputStream()
        out.write("RIFF".toByteArray())
        out.write(le32(4 + 8 + listBody.size))
        out.write("WAVE".toByteArray())
        out.write("LIST".toByteArray())
        out.write(le32(listBody.size))
        out.write(listBody)
        val f = write("song.wav", out.toByteArray())
        val got = AudioTags.read(f)
        assertNotNull(got)
        assertEquals("陈奕迅", got!!.artist)
        assertEquals("十年", got.title)
        assertEquals("黑白灰", got.album)
    }

    @Test
    fun returnsNullForUntaggedOrUnknownFiles() {
        val plain = write("tone.mp3", ByteArray(2048) { 0xFF.toByte() })
        assertNull(AudioTags.read(plain))
        val empty = write("empty.mp3", ByteArray(0))
        assertNull(AudioTags.read(empty))
    }

    @Test
    fun readsId3v23FrontCoverPreferringType3() {
        val back = jpeg + byteArrayOf(9)
        val frames = id3v23ApicFrame(4, "image/jpeg", "back".toByteArray(), back) +
            id3v23ApicFrame(3, "image/jpeg", "cover".toByteArray(), jpeg)
        val f = write("cover.mp3", id3v2(frames, 3))
        val cover = AudioTags.readCover(f)
        assertNotNull(cover)
        assertEquals(jpeg.toList(), cover!!.toList())
    }

    @Test
    fun fallsBackToAnyApicFrame() {
        val frames = id3v23ApicFrame(4, "image/jpeg", ByteArray(0), jpeg)
        val f = write("other.mp3", id3v2(frames, 3))
        assertEquals(jpeg.toList(), AudioTags.readCover(f)!!.toList())
    }

    @Test
    fun readsId3v22PicFrame() {
        val frames = id3v22PicFrame("", jpeg)
        val f = write("pic22.mp3", id3v2(frames, 2))
        assertEquals(jpeg.toList(), AudioTags.readCover(f)!!.toList())
    }

    @Test
    fun readsFlacPictureBlock() {
        val out = ByteArrayOutputStream()
        out.write("fLaC".toByteArray())
        out.write(byteArrayOf(0x00, 0x00, 0x00, 0x22))
        out.write(ByteArray(34))
        out.write(flacPictureBlock(3, "image/jpeg", jpeg))
        val f = write("cover.flac", out.toByteArray())
        assertEquals(jpeg.toList(), AudioTags.readCover(f)!!.toList())
    }

    @Test
    fun readsMp4CovrAtom() {
        val dataBox = mp4Box("data", byteArrayOf(0, 0, 0, 13.toByte(), 0, 0, 0, 0) + jpeg)
        val ilst = mp4Box("ilst", mp4Box("covr", dataBox))
        val meta = mp4Box("meta", ByteArray(4) + ilst)
        val udta = mp4Box("udta", meta)
        val moov = mp4Box("moov", udta)
        val ftyp = mp4Box("ftyp", "M4A ".toByteArray() + ByteArray(8))
        val f = write("cover.m4a", ftyp + moov)
        assertEquals(jpeg.toList(), AudioTags.readCover(f)!!.toList())
    }

    @Test
    fun returnsNullWhenNoEmbeddedCover() {
        val frames = id3v23Frame("TIT2", 1, "无封面") + id3v23Frame("TPE1", 1, "歌手")
        val f = write("nocover.mp3", id3v2(frames, 3))
        assertNull(AudioTags.readCover(f))
        assertNull(AudioTags.readCover(write("plain.flac", "fLaC".toByteArray() + ByteArray(4096))))
    }

    // ------------------------------------------------------------------ stream reader (SAF content:// tracks)

    @Test
    fun streamReaderReadsId3v23() {
        val frames = id3v23Frame("TIT2", 3, "稻香") + id3v23Frame("TPE1", 3, "周杰伦") +
            id3v23Frame("TALB", 3, "魔杰座")
        val info = AudioTags.readStream(id3v2(frames, 3).inputStream(), "mp3")
        assertNotNull(info)
        assertEquals("稻香", info!!.title)
        assertEquals("周杰伦", info.artist)
        assertEquals("魔杰座", info.album)
    }

    @Test
    fun streamReaderReadsFlacVorbisComment() {
        val out = ByteArrayOutputStream()
        out.write("fLaC".toByteArray())
        out.write(byteArrayOf(0x00, 0x00, 0x00, 0x22))
        out.write(ByteArray(34))
        val comment = vorbisComment(listOf("TITLE=贝加尔湖畔", "ARTIST=李健", "ALBUM=依然"))
        out.write(byteArrayOf(0x84.toByte(), ((comment.size ushr 16) and 0xFF).toByte(),
            ((comment.size ushr 8) and 0xFF).toByte(), (comment.size and 0xFF).toByte()))
        out.write(comment)
        out.write(ByteArray(500) { 0x11 }) // audio frames after the metadata blocks
        val info = AudioTags.readStream(out.toByteArray().inputStream(), "flac")
        assertNotNull(info)
        assertEquals("贝加尔湖畔", info!!.title)
        assertEquals("李健", info.artist)
        assertEquals("依然", info.album)
    }

    @Test
    fun streamReaderReadsOggOpusTags() {
        val out = ByteArrayOutputStream()
        out.write("OggS".toByteArray())
        out.write(ByteArray(22))
        out.write("OpusHead".toByteArray())
        out.write(ByteArray(19))
        out.write("OggS".toByteArray())
        out.write(ByteArray(22))
        out.write("OpusTags".toByteArray())
        out.write(vorbisComment(listOf("ARTIST=朴树", "TITLE=平凡之路")))
        val info = AudioTags.readStream(out.toByteArray().inputStream(), "opus")
        assertNotNull(info)
        assertEquals("朴树", info!!.artist)
        assertEquals("平凡之路", info.title)
    }

    @Test
    fun streamReaderReadsWavInfoChunk() {
        val info = ByteArrayOutputStream()
        info.write("INFO".toByteArray())
        fun chunk(id: String, text: String) {
            val b = text.toByteArray(Charsets.UTF_8) + byteArrayOf(0)
            info.write(id.toByteArray())
            info.write(le32(b.size))
            info.write(b)
            if (b.size and 1 == 1) info.write(0)
        }
        chunk("IART", "陈奕迅")
        chunk("INAM", "十年")
        chunk("IPRD", "黑白灰")
        val listBody = info.toByteArray()
        val out = ByteArrayOutputStream()
        out.write("RIFF".toByteArray())
        out.write(le32(4 + 8 + listBody.size))
        out.write("WAVE".toByteArray())
        out.write("fmt ".toByteArray())
        out.write(le32(16))
        out.write(ByteArray(16))
        out.write("LIST".toByteArray())
        out.write(le32(listBody.size))
        out.write(listBody)
        val got = AudioTags.readStream(out.toByteArray().inputStream(), "wav")
        assertNotNull(got)
        assertEquals("陈奕迅", got!!.artist)
        assertEquals("十年", got.title)
        assertEquals("黑白灰", got.album)
    }

    @Test
    fun streamReaderSkipsUntaggedAndMp4() {
        assertNull(AudioTags.readStream(ByteArray(2048) { 0xFF.toByte() }.inputStream(), "mp3"))
        val ilst = mp4Box("ilst", ilstItem("\u00A9nam", "告白气球"))
        val moov = mp4Box("moov", mp4Box("udta", mp4Box("meta", ByteArray(4) + ilst)))
        val ftyp = mp4Box("ftyp", "M4A ".toByteArray() + ByteArray(8))
        // MP4 metadata lives in the moov box wherever it lands: handled by MediaMetadataRetriever.
        assertNull(AudioTags.readStream((ftyp + moov).inputStream(), "m4a"))
    }
}
