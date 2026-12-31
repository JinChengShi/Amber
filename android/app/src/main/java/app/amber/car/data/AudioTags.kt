package app.amber.car.data

import java.io.BufferedInputStream
import java.io.File
import java.io.InputStream
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction

/** Embedded title / artist / album read straight from an audio file. */
data class TagInfo(
    val title: String = "",
    val artist: String = "",
    val album: String = "",
) {
    fun isEmpty(): Boolean = title.isBlank() && artist.isBlank() && album.isBlank()
}

/**
 * Pure-Kotlin tag reader used by [StorageScanner], mirroring what the desktop scanner gets from
 * lofty: ID3v2 / ID3v1 for MP3, VORBIS_COMMENT for FLAC / Ogg Vorbis / Opus, `ilst` atoms for
 * M4A / MP4 and RIFF INFO chunks for WAV. Reading tags directly means walked USB files and SAF
 * folders no longer depend on MediaStore having indexed the track (which on TVs often leaves the
 * artist empty → 「未知艺人」).
 */
object AudioTags {
    private const val MAX_TAG_BYTES = 8 * 1024 * 1024
    private const val MAX_MOOV_BYTES = 32 * 1024 * 1024
    private const val MAX_OGG_SCAN = 256 * 1024
    private const val MAX_VORBIS_ENTRIES = 4096

    /**
     * Reads embedded tags from [file]; returns null when the format is unknown or nothing is tagged.
     * The file is opened exactly once (a USB drive or FUSE mount can take tens of milliseconds per
     * open, so scanning thousands of tracks must not reopen each file per tag block).
     */
    fun read(file: File): TagInfo? {
        val ext = file.extension.lowercase()
        return runCatching {
            RandomAccessFile(file, "r").use { raf ->
                if (raf.length() <= 0L) return@use null
                val head = ByteArray(12)
                val n = raf.read(head)
                if (n <= 0) return@use null
                val h = if (n >= 12) head else head.copyOf(n)
                raf.seek(0)
                when {
                    startsWith(h, 0, "ID3") -> readMp3(raf)
                    startsWith(h, 0, "fLaC") -> readFlac(raf)
                    startsWith(h, 4, "ftyp") || ext == "m4a" || ext == "mp4" -> readMp4(raf)
                    startsWith(h, 0, "OggS") -> readOgg(raf)
                    startsWith(h, 0, "RIFF") -> readWav(raf)
                    ext == "mp3" -> readMp3(raf)
                    else -> null
                }
            }
        }.getOrNull()?.takeUnless { it.isEmpty() }
    }

    /**
     * Reads tags from a (non-seekable) stream, used for `content://` documents granted through the
     * system folder picker: opening every SAF track through MediaMetadataRetriever is painfully
     * slow over USB, while these formats keep their tag block right at the start of the file.
     * MP4 / M4A are not handled here — callers fall back to MediaMetadataRetriever for them.
     */
    fun readStream(input: InputStream, ext: String): TagInfo? {
        val bis = BufferedInputStream(input, 16 * 1024)
        bis.mark(16)
        val head = ByteArray(12)
        var n = 0
        while (n < 12) {
            val r = bis.read(head, n, 12 - n)
            if (r < 0) break
            n += r
        }
        if (n <= 0) return null
        runCatching { bis.reset() }
        val h = if (n >= 12) head else head.copyOf(n)
        val info = runCatching {
            when {
                startsWith(h, 0, "ID3") -> readId3v2Stream(bis)
                startsWith(h, 0, "fLaC") -> readFlacStream(bis)
                startsWith(h, 0, "OggS") -> readOggStream(bis)
                startsWith(h, 0, "RIFF") -> readWavStream(bis)
                ext == "mp3" -> readId3v2Stream(bis)
                else -> null
            }
        }.getOrNull()
        return info?.takeUnless { it.isEmpty() }
    }

    // ---------------------------------------------------------------- MP3 / ID3

    private fun readMp3(raf: RandomAccessFile): TagInfo? {
        val v2 = readId3v2(raf)
        if (v2 != null && v2.artist.isNotBlank() && v2.title.isNotBlank()) return v2
        val v1 = readId3v1(raf)
        if (v2 == null) return v1
        if (v1 == null) return v2
        return TagInfo(
            title = v2.title.ifBlank { v1.title },
            artist = v2.artist.ifBlank { v1.artist },
            album = v2.album.ifBlank { v1.album },
        )
    }

    private fun readId3v2(raf: RandomAccessFile): TagInfo? {
        raf.seek(0)
        if (raf.length() < 10) return null
        val head = ByteArray(10)
        raf.readFully(head)
        if (!startsWith(head, 0, "ID3")) return null
        val major = head[3].toInt() and 0xFF
        val flags = head[5].toInt() and 0xFF
        val size = synchsafe(head, 6)
        if (size <= 0) return null
        val readSize = minOf(size, MAX_TAG_BYTES)
        val body = ByteArray(readSize)
        raf.readFully(body)
        return parseId3v2(body, major, flags)
    }

    private fun parseId3v2(raw: ByteArray, major: Int, flags: Int): TagInfo {
        // ID3v2.2 / 2.3 use a single tag-level unsynchronisation flag.
        val data = if (major <= 3 && (flags and 0x80) != 0) removeUnsync(raw) else raw
        var pos = 0
        // Extended header: v2.3 size excludes the 4 size bytes; v2.4 size is synchsafe & includes itself.
        if ((flags and 0x40) != 0 && data.size >= 4) {
            pos = if (major == 4) synchsafe(data, 0) else be32(data, 0) + 4
        }
        var title = ""
        var artist = ""
        var album = ""
        val idLen = if (major == 2) 3 else 4
        val headerLen = if (major == 2) 6 else 10
        val limit = data.size
        while (pos >= 0 && pos + headerLen <= limit) {
            val id = String(data, pos, idLen, Charsets.ISO_8859_1)
            if (id.isBlank() || !id.all { it.isLetterOrDigit() }) break
            val frameSize = when {
                major == 2 -> ((data[pos + 3].toInt() and 0xFF) shl 16) or
                    ((data[pos + 4].toInt() and 0xFF) shl 8) or
                    (data[pos + 5].toInt() and 0xFF)
                major == 4 -> synchsafe(data, pos + 4)
                else -> be32(data, pos + 4)
            }
            val bodyStart = pos + headerLen
            if (frameSize <= 0 || bodyStart + frameSize > limit) break
            when (id) {
                "TPE1", "TP1" -> if (artist.isBlank()) artist = decodeTextFrame(data, bodyStart, frameSize)
                "TIT2", "TT2" -> if (title.isBlank()) title = decodeTextFrame(data, bodyStart, frameSize)
                "TALB", "TAL" -> if (album.isBlank()) album = decodeTextFrame(data, bodyStart, frameSize)
            }
            pos = bodyStart + frameSize
        }
        return TagInfo(title, artist, album)
    }

    private fun readId3v1(raf: RandomAccessFile): TagInfo? {
        val len = raf.length()
        if (len < 128) return null
        raf.seek(len - 128)
        val b = ByteArray(128)
        raf.readFully(b)
        if (!startsWith(b, 0, "TAG")) return null
        return TagInfo(
            title = id3v1Field(b, 3),
            artist = id3v1Field(b, 33),
            album = id3v1Field(b, 63),
        )
    }

    private fun id3v1Field(b: ByteArray, offset: Int): String {
        var end = offset + 30
        while (end > offset && (b[end - 1].toInt() == 0 || b[end - 1].toInt() == 0x20)) end--
        return decodeLegacy(b.copyOfRange(offset, end)).trim()
    }

    private fun decodeTextFrame(data: ByteArray, start: Int, size: Int): String {
        if (size < 1) return ""
        val enc = data[start].toInt() and 0xFF
        val bytes = data.copyOfRange(start + 1, start + size)
        return decodeTagBytes(enc, bytes)
    }

    private fun decodeTagBytes(enc: Int, bytes: ByteArray): String {
        val charset: Charset? = when (enc) {
            1 -> Charsets.UTF_16
            2 -> Charsets.UTF_16BE
            3 -> Charsets.UTF_8
            else -> null
        }
        val text = if (charset != null) String(bytes, charset) else decodeLegacy(bytes)
        return text.split('\u0000').firstOrNull { it.isNotBlank() }?.trim().orEmpty()
    }

    /** Encoding byte 0 is nominally ISO-8859-1, but CJK taggers often write UTF-8 or GBK bytes there. */
    private fun decodeLegacy(bytes: ByteArray): String {
        var end = bytes.size
        while (end > 0 && bytes[end - 1].toInt() == 0) end--
        if (end <= 0) return ""
        val slice = bytes.copyOf(end)
        if (slice.all { it >= 0 }) return String(slice, Charsets.UTF_8)
        try {
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
            return decoder.decode(ByteBuffer.wrap(slice)).toString()
        } catch (_: Exception) {
            // fall through to GBK / Latin-1
        }
        val gbk = runCatching { Charset.forName("GBK") }.getOrNull()
        if (gbk != null) {
            val text = String(slice, gbk)
            if ('\uFFFD' !in text) return text
        }
        return String(slice, Charsets.ISO_8859_1)
    }

    // ---------------------------------------------------------------- FLAC

    private fun readFlac(raf: RandomAccessFile): TagInfo? {
        if (raf.length() < 8) return null
        raf.seek(0)
        val magic = ByteArray(4)
        raf.readFully(magic)
        if (!startsWith(magic, 0, "fLaC")) return null
        val header = ByteArray(4)
        while (raf.read(header) == 4) {
            val last = (header[0].toInt() and 0x80) != 0
            val type = header[0].toInt() and 0x7F
            val len = ((header[1].toInt() and 0xFF) shl 16) or
                ((header[2].toInt() and 0xFF) shl 8) or
                (header[3].toInt() and 0xFF)
            val bodyStart = raf.filePointer
            if (type == 4) {
                if (len > MAX_TAG_BYTES) return null
                val body = ByteArray(len)
                if (raf.read(body) != len) return null
                return parseVorbisComment(body, 0, len)
            }
            if (last) return null
            raf.seek(bodyStart + len)
        }
        return null
    }

    // ---------------------------------------------------------------- Ogg Vorbis / Opus

    private fun readOgg(raf: RandomAccessFile): TagInfo? {
        val len = minOf(raf.length(), MAX_OGG_SCAN.toLong()).toInt()
        if (len < 16) return null
        raf.seek(0)
        val buf = ByteArray(len)
        raf.readFully(buf)
        val opus = indexOf(buf, "OpusTags".toByteArray(Charsets.US_ASCII), 0, len)
        if (opus >= 0) return parseVorbisComment(buf, opus + 8, len)
        val vorbis = indexOf(buf, byteArrayOf(3) + "vorbis".toByteArray(Charsets.US_ASCII), 0, len)
        if (vorbis >= 0) return parseVorbisComment(buf, vorbis + 7, len)
        return null
    }

    // ------------------------------------------------- stream variants (content:// tracks)

    private fun readExact(input: InputStream, n: Int): ByteArray? {
        if (n < 0) return null
        val buf = ByteArray(n)
        var off = 0
        while (off < n) {
            val r = input.read(buf, off, n - off)
            if (r < 0) return null
            off += r
        }
        return buf
    }

    private fun skipFully(input: InputStream, n: Long): Boolean {
        var left = n
        val scratch = ByteArray(8 * 1024)
        while (left > 0) {
            val skipped = input.skip(left)
            if (skipped > 0) {
                left -= skipped
                continue
            }
            val r = input.read(scratch, 0, minOf(left, scratch.size.toLong()).toInt())
            if (r < 0) return false
            left -= r
        }
        return true
    }

    private fun readId3v2Stream(input: InputStream): TagInfo? {
        val head = readExact(input, 10) ?: return null
        if (!startsWith(head, 0, "ID3")) return null
        val major = head[3].toInt() and 0xFF
        val flags = head[5].toInt() and 0xFF
        val size = synchsafe(head, 6)
        if (size <= 0) return null
        val body = readExact(input, minOf(size, MAX_TAG_BYTES)) ?: return null
        return parseId3v2(body, major, flags)
    }

    private fun readFlacStream(input: InputStream): TagInfo? {
        val magic = readExact(input, 4) ?: return null
        if (!startsWith(magic, 0, "fLaC")) return null
        while (true) {
            val header = readExact(input, 4) ?: return null
            val last = (header[0].toInt() and 0x80) != 0
            val type = header[0].toInt() and 0x7F
            val len = ((header[1].toInt() and 0xFF) shl 16) or
                ((header[2].toInt() and 0xFF) shl 8) or
                (header[3].toInt() and 0xFF)
            if (type == 4) {
                if (len > MAX_TAG_BYTES) return null
                val body = readExact(input, len) ?: return null
                return parseVorbisComment(body, 0, len)
            }
            if (last) return null
            if (!skipFully(input, len.toLong())) return null
        }
    }

    private fun readOggStream(input: InputStream): TagInfo? {
        val buf = ByteArray(MAX_OGG_SCAN)
        var total = 0
        while (total < buf.size) {
            val r = input.read(buf, total, buf.size - total)
            if (r < 0) break
            total += r
        }
        if (total < 16) return null
        val opus = indexOf(buf, "OpusTags".toByteArray(Charsets.US_ASCII), 0, total)
        if (opus >= 0) return parseVorbisComment(buf, opus + 8, total)
        val vorbis = indexOf(buf, byteArrayOf(3) + "vorbis".toByteArray(Charsets.US_ASCII), 0, total)
        if (vorbis >= 0) return parseVorbisComment(buf, vorbis + 7, total)
        return null
    }

    private fun readWavStream(input: InputStream): TagInfo? {
        val head = readExact(input, 12) ?: return null
        if (!startsWith(head, 0, "RIFF") || !startsWith(head, 8, "WAVE")) return null
        var title = ""
        var artist = ""
        var album = ""
        while (true) {
            val h = readExact(input, 8) ?: break
            val id = String(h, 0, 4, Charsets.ISO_8859_1)
            val size = le32(h, 4).toLong() and 0xFFFFFFFFL
            if (id == "LIST" && size >= 4 && size <= MAX_TAG_BYTES) {
                val buf = readExact(input, size.toInt()) ?: break
                if (startsWith(buf, 0, "INFO")) {
                    var p = 4
                    while (p + 8 <= buf.size) {
                        val subId = String(buf, p, 4, Charsets.ISO_8859_1)
                        val subSize = le32(buf, p + 4)
                        if (subSize < 0 || p + 8 + subSize > buf.size) break
                        val value = decodeLegacy(buf.copyOfRange(p + 8, p + 8 + subSize)).trim()
                        when (subId) {
                            "IART" -> if (artist.isBlank()) artist = value
                            "INAM" -> if (title.isBlank()) title = value
                            "IPRD" -> if (album.isBlank()) album = value
                        }
                        p += 8 + subSize + (subSize and 1)
                    }
                }
                if (title.isNotBlank() || artist.isNotBlank() || album.isNotBlank()) break
                if ((size and 1L) == 1L && !skipFully(input, 1)) break
            } else if (!skipFully(input, size + (size and 1L))) {
                break
            }
        }
        return TagInfo(title, artist, album)
    }

    private fun parseVorbisComment(data: ByteArray, start: Int, limit: Int): TagInfo? {
        var p = start
        fun u32(): Int? {
            if (p + 4 > limit) return null
            val v = (data[p].toInt() and 0xFF) or
                ((data[p + 1].toInt() and 0xFF) shl 8) or
                ((data[p + 2].toInt() and 0xFF) shl 16) or
                ((data[p + 3].toInt() and 0xFF) shl 24)
            p += 4
            return v
        }
        val vendorLen = u32() ?: return null
        if (vendorLen < 0 || p + vendorLen > limit) return null
        p += vendorLen
        val count = u32() ?: return null
        var title = ""
        var artist = ""
        var album = ""
        var i = 0
        while (i < count && i < MAX_VORBIS_ENTRIES) {
            val entryLen = u32() ?: break
            if (entryLen < 0 || p + entryLen > limit) break
            val entry = String(data, p, entryLen, Charsets.UTF_8)
            p += entryLen
            val eq = entry.indexOf('=')
            if (eq > 0) {
                val key = entry.substring(0, eq).trim().uppercase()
                val value = entry.substring(eq + 1).trim()
                when (key) {
                    "TITLE" -> if (title.isBlank()) title = value
                    "ARTIST" -> if (artist.isBlank()) artist = value
                    "ALBUM" -> if (album.isBlank()) album = value
                }
            }
            i++
        }
        return TagInfo(title, artist, album)
    }

    // ---------------------------------------------------------------- embedded cover art

    /**
     * Returns the embedded cover image bytes of [file] if it has one (ID3v2 APIC / PIC, FLAC
     * PICTURE, MP4 `covr`). Pure tag-header parsing like [read], so loading album covers on a
     * TV / head unit never opens the audio through a platform decoder.
     */
    fun readCover(file: File): ByteArray? {
        val ext = file.extension.lowercase()
        val cover = runCatching {
            RandomAccessFile(file, "r").use { raf ->
                if (raf.length() <= 0L) return@use null
                val head = ByteArray(12)
                val n = raf.read(head)
                if (n <= 0) return@use null
                val h = if (n >= 12) head else head.copyOf(n)
                raf.seek(0)
                when {
                    startsWith(h, 0, "ID3") -> readId3v2Cover(raf)
                    startsWith(h, 0, "fLaC") -> readFlacCover(raf)
                    startsWith(h, 4, "ftyp") || ext == "m4a" || ext == "mp4" -> readMp4Cover(raf)
                    ext == "mp3" -> readId3v2Cover(raf)
                    else -> null
                }
            }
        }.getOrNull() ?: return null
        return cover.takeIf { looksLikeImage(it) }
    }

    private fun readId3v2Cover(raf: RandomAccessFile): ByteArray? {
        raf.seek(0)
        if (raf.length() < 10) return null
        val head = ByteArray(10)
        raf.readFully(head)
        if (!startsWith(head, 0, "ID3")) return null
        val major = head[3].toInt() and 0xFF
        val flags = head[5].toInt() and 0xFF
        val size = synchsafe(head, 6)
        if (size <= 0) return null
        val body = ByteArray(minOf(size, MAX_TAG_BYTES))
        raf.readFully(body)
        return parseId3v2Cover(body, major, flags)
    }

    private fun parseId3v2Cover(raw: ByteArray, major: Int, flags: Int): ByteArray? {
        if (major !in 2..4) return null
        val data = if (major <= 3 && (flags and 0x80) != 0) removeUnsync(raw) else raw
        var pos = 0
        if ((flags and 0x40) != 0 && data.size >= 4) {
            pos = if (major == 4) synchsafe(data, 0) else be32(data, 0) + 4
        }
        val idLen = if (major == 2) 3 else 4
        val headerLen = if (major == 2) 6 else 10
        val limit = data.size
        var fallback: ByteArray? = null
        while (pos >= 0 && pos + headerLen <= limit) {
            val id = String(data, pos, idLen, Charsets.ISO_8859_1)
            if (id.isBlank() || !id.all { it.isLetterOrDigit() }) break
            val frameSize = when {
                major == 2 -> ((data[pos + 3].toInt() and 0xFF) shl 16) or
                    ((data[pos + 4].toInt() and 0xFF) shl 8) or
                    (data[pos + 5].toInt() and 0xFF)
                major == 4 -> synchsafe(data, pos + 4)
                else -> be32(data, pos + 4)
            }
            val bodyStart = pos + headerLen
            if (frameSize <= 0 || bodyStart + frameSize > limit) break
            if (id == "APIC" || id == "PIC") {
                val pic = parsePictureFrame(data, bodyStart, frameSize, id == "PIC")
                if (pic != null) {
                    if (pic.first == 3) return pic.second
                    if (fallback == null) fallback = pic.second
                }
            }
            pos = bodyStart + frameSize
        }
        return fallback
    }

    /** Parses an ID3v2 APIC / PIC frame into (picture type, image bytes); front cover is type 3. */
    private fun parsePictureFrame(data: ByteArray, start: Int, size: Int, v22: Boolean): Pair<Int, ByteArray>? {
        val end = start + size
        if (size < 6) return null
        val enc = data[start].toInt() and 0xFF
        var p = start + 1
        if (v22) {
            p += 3 // image format ("JPG" / "PNG" / "-->")
            if (p >= end) return null
        } else {
            // NUL-terminated MIME type in ISO-8859-1.
            while (p < end && data[p].toInt() != 0) p++
            if (p >= end) return null
            p += 1
        }
        if (p >= end) return null
        val type = data[p].toInt() and 0xFF
        p += 1
        // Description: single NUL for ISO-8859-1 / UTF-8, double NUL (2-byte aligned) for UTF-16.
        p = skipEncodedString(data, p, end, enc)
        if (p < 0 || p >= end) return null
        val bytes = data.copyOfRange(p, end)
        return if (looksLikeImage(bytes)) type to bytes else null
    }

    private fun skipEncodedString(data: ByteArray, start: Int, end: Int, enc: Int): Int {
        var p = start
        if (enc == 1 || enc == 2) {
            while (p + 1 < end) {
                if (data[p].toInt() == 0 && data[p + 1].toInt() == 0) return p + 2
                p += 2
            }
            return -1
        }
        while (p < end) {
            if (data[p].toInt() == 0) return p + 1
            p++
        }
        return -1
    }

    private fun readFlacCover(raf: RandomAccessFile): ByteArray? {
        if (raf.length() < 8) return null
        raf.seek(0)
        val magic = ByteArray(4)
        raf.readFully(magic)
        if (!startsWith(magic, 0, "fLaC")) return null
        val header = ByteArray(4)
        var fallback: ByteArray? = null
        while (raf.read(header) == 4) {
            val last = (header[0].toInt() and 0x80) != 0
            val type = header[0].toInt() and 0x7F
            val len = ((header[1].toInt() and 0xFF) shl 16) or
                ((header[2].toInt() and 0xFF) shl 8) or
                (header[3].toInt() and 0xFF)
            val bodyStart = raf.filePointer
            if (type == 6 && len >= 32 && len <= MAX_TAG_BYTES) {
                val body = ByteArray(len)
                if (raf.read(body) == len) {
                    val pic = parseFlacPicture(body)
                    if (pic != null) {
                        if (pic.first == 3) return pic.second
                        if (fallback == null) fallback = pic.second
                    }
                }
            }
            if (last) break
            raf.seek(bodyStart + len)
        }
        return fallback
    }

    private fun parseFlacPicture(data: ByteArray): Pair<Int, ByteArray>? {
        if (data.size < 32) return null
        val type = be32(data, 0)
        var p = 4
        val mimeLen = be32(data, p); p += 4
        if (mimeLen < 0 || mimeLen > 1024 || p + mimeLen > data.size) return null
        p += mimeLen
        val descLen = be32(data, p); p += 4
        if (descLen < 0 || p + descLen > data.size) return null
        p += descLen
        if (p + 20 > data.size) return null
        p += 16 // width, height, colour depth, colours
        val dataLen = be32(data, p); p += 4
        if (dataLen <= 0 || p + dataLen > data.size) return null
        val bytes = data.copyOfRange(p, p + dataLen)
        return if (looksLikeImage(bytes)) type to bytes else null
    }

    private fun looksLikeImage(bytes: ByteArray): Boolean {
        if (bytes.size < 4) return false
        if (bytes[0] == 0xFF.toByte() && bytes[1] == 0xD8.toByte()) return true
        if (bytes[0] == 0x89.toByte() && bytes[1] == 'P'.code.toByte() &&
            bytes[2] == 'N'.code.toByte() && bytes[3] == 'G'.code.toByte()
        ) return true
        if (bytes.size >= 12 && startsWith(bytes, 0, "RIFF") && startsWith(bytes, 8, "WEBP")) return true
        if (startsWith(bytes, 0, "GIF8")) return true
        if (bytes[0] == 'B'.code.toByte() && bytes[1] == 'M'.code.toByte()) return true
        return false
    }

    // ---------------------------------------------------------------- MP4 / M4A

    private fun readMp4(raf: RandomAccessFile): TagInfo? {
        val moov = readMp4Moov(raf) ?: return null
        return findIlst(moov, 0, moov.size, 0)
    }

    private fun readMp4Moov(raf: RandomAccessFile): ByteArray? {
        val fileLen = raf.length()
        var pos = 0L
        while (pos + 8 <= fileLen) {
            raf.seek(pos)
            val hdr = ByteArray(8)
            if (raf.read(hdr) != 8) break
            var size = be32(hdr, 0).toLong() and 0xFFFFFFFFL
            val type = String(hdr, 4, 4, Charsets.ISO_8859_1)
            var headerLen = 8
            if (size == 1L) {
                val big = ByteArray(8)
                if (raf.read(big) != 8) break
                size = be64(big, 0)
                headerLen = 16
            } else if (size == 0L) {
                size = fileLen - pos
            }
            if (size < headerLen) break
            if (type == "moov") {
                val payload = size - headerLen
                if (payload <= 0 || payload > MAX_MOOV_BYTES) return null
                val buf = ByteArray(payload.toInt())
                if (raf.read(buf) != buf.size) return null
                return buf
            }
            pos += size
        }
        return null
    }

    private fun readMp4Cover(raf: RandomAccessFile): ByteArray? {
        val moov = readMp4Moov(raf) ?: return null
        return findCovr(moov, 0, moov.size, 0)
    }

    private fun findCovr(data: ByteArray, start: Int, end: Int, depth: Int): ByteArray? {
        if (depth > 6) return null
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) return null
            val bodyStart = p + 8
            val bodyEnd = p + size
            when (type) {
                "covr" -> readCovrItem(data, bodyStart, bodyEnd)?.let { return it }
                "ilst" -> return parseCovrItems(data, bodyStart, bodyEnd)
                "udta", "meta" -> {
                    val innerStart = if (type == "meta") bodyStart + 4 else bodyStart
                    if (innerStart < bodyEnd) {
                        findCovr(data, innerStart, bodyEnd, depth + 1)?.let { return it }
                    }
                }
            }
            p = bodyEnd
        }
        return null
    }

    private fun parseCovrItems(data: ByteArray, start: Int, end: Int): ByteArray? {
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) break
            if (type == "covr") {
                readCovrItem(data, p + 8, p + size)?.let { return it }
            }
            p += size
        }
        return null
    }

    private fun readCovrItem(data: ByteArray, start: Int, end: Int): ByteArray? {
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) break
            if (type == "data" && size > 16) {
                val bytes = data.copyOfRange(p + 16, p + size)
                if (looksLikeImage(bytes)) return bytes
            }
            p += size
        }
        return null
    }

    private fun findIlst(data: ByteArray, start: Int, end: Int, depth: Int): TagInfo? {
        if (depth > 6) return null
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) return null
            val bodyStart = p + 8
            val bodyEnd = p + size
            when (type) {
                "ilst" -> return parseIlstItems(data, bodyStart, bodyEnd)
                "udta", "meta" -> {
                    val innerStart = if (type == "meta") bodyStart + 4 else bodyStart
                    if (innerStart < bodyEnd) {
                        findIlst(data, innerStart, bodyEnd, depth + 1)?.let { if (!it.isEmpty()) return it }
                    }
                }
            }
            p = bodyEnd
        }
        return null
    }

    private fun parseIlstItems(data: ByteArray, start: Int, end: Int): TagInfo? {
        var title = ""
        var artist = ""
        var album = ""
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) break
            val bodyStart = p + 8
            val bodyEnd = p + size
            when (type) {
                "\u00A9ART" -> if (artist.isBlank()) artist = readIlstData(data, bodyStart, bodyEnd)
                "\u00A9nam" -> if (title.isBlank()) title = readIlstData(data, bodyStart, bodyEnd)
                "\u00A9alb" -> if (album.isBlank()) album = readIlstData(data, bodyStart, bodyEnd)
            }
            p = bodyEnd
        }
        return TagInfo(title, artist, album)
    }

    private fun readIlstData(data: ByteArray, start: Int, end: Int): String {
        var p = start
        while (p >= 0 && p + 8 <= end) {
            val size = be32(data, p)
            val type = String(data, p + 4, 4, Charsets.ISO_8859_1)
            if (size < 8 || p + size > end) break
            if (type == "data" && size > 16) {
                val text = String(data, p + 16, size - 16, Charsets.UTF_8)
                    .trim('\u0000', ' ', '\r', '\n')
                if (text.isNotBlank()) return text
            }
            p += size
        }
        return ""
    }

    // ---------------------------------------------------------------- WAV / RIFF INFO

    private fun readWav(raf: RandomAccessFile): TagInfo? {
        val len = raf.length()
        if (len < 12) return null
        raf.seek(0)
        val head = ByteArray(12)
        raf.readFully(head)
        if (!startsWith(head, 0, "RIFF") || !startsWith(head, 8, "WAVE")) return null
        var title = ""
        var artist = ""
        var album = ""
        var pos = 12L
        while (pos + 8 <= len) {
            raf.seek(pos)
            val h = ByteArray(8)
            if (raf.read(h) != 8) break
            val id = String(h, 0, 4, Charsets.ISO_8859_1)
            val size = le32(h, 4).toLong() and 0xFFFFFFFFL
            if (pos + 8 + size > len) break
            if (id == "LIST" && size >= 4 && size <= MAX_TAG_BYTES) {
                val buf = ByteArray(size.toInt())
                if (raf.read(buf) == buf.size && startsWith(buf, 0, "INFO")) {
                    var p = 4
                    while (p + 8 <= buf.size) {
                        val subId = String(buf, p, 4, Charsets.ISO_8859_1)
                        val subSize = le32(buf, p + 4)
                        if (subSize < 0 || p + 8 + subSize > buf.size) break
                        val value = decodeLegacy(buf.copyOfRange(p + 8, p + 8 + subSize)).trim()
                        when (subId) {
                            "IART" -> if (artist.isBlank()) artist = value
                            "INAM" -> if (title.isBlank()) title = value
                            "IPRD" -> if (album.isBlank()) album = value
                        }
                        p += 8 + subSize + (subSize and 1)
                    }
                }
            }
            pos += 8 + size + (size and 1L)
        }
        return TagInfo(title, artist, album)
    }

    // ---------------------------------------------------------------- byte helpers

    private fun startsWith(data: ByteArray, offset: Int, ascii: String): Boolean {
        if (offset < 0 || offset + ascii.length > data.size) return false
        for (i in ascii.indices) {
            if ((data[offset + i].toInt() and 0xFF) != ascii[i].code) return false
        }
        return true
    }

    private fun be32(data: ByteArray, offset: Int): Int {
        if (offset + 4 > data.size) return 0
        return ((data[offset].toInt() and 0xFF) shl 24) or
            ((data[offset + 1].toInt() and 0xFF) shl 16) or
            ((data[offset + 2].toInt() and 0xFF) shl 8) or
            (data[offset + 3].toInt() and 0xFF)
    }

    private fun le32(data: ByteArray, offset: Int): Int {
        if (offset + 4 > data.size) return 0
        return (data[offset].toInt() and 0xFF) or
            ((data[offset + 1].toInt() and 0xFF) shl 8) or
            ((data[offset + 2].toInt() and 0xFF) shl 16) or
            ((data[offset + 3].toInt() and 0xFF) shl 24)
    }

    private fun be64(data: ByteArray, offset: Int): Long {
        if (offset + 8 > data.size) return 0L
        var v = 0L
        for (i in 0 until 8) {
            v = (v shl 8) or (data[offset + i].toLong() and 0xFF)
        }
        return v
    }

    /** ID3 syncsafe integer: 7 bits per byte, high bit always clear. */
    private fun synchsafe(data: ByteArray, offset: Int): Int {
        if (offset + 4 > data.size) return 0
        return ((data[offset].toInt() and 0x7F) shl 21) or
            ((data[offset + 1].toInt() and 0x7F) shl 14) or
            ((data[offset + 2].toInt() and 0x7F) shl 7) or
            (data[offset + 3].toInt() and 0x7F)
    }

    private fun removeUnsync(data: ByteArray): ByteArray {
        val out = ByteArray(data.size)
        var n = 0
        var i = 0
        while (i < data.size) {
            out[n++] = data[i]
            if ((data[i].toInt() and 0xFF) == 0xFF && i + 1 < data.size && data[i + 1].toInt() == 0) {
                i++
            }
            i++
        }
        return out.copyOf(n)
    }

    private fun indexOf(data: ByteArray, pattern: ByteArray, from: Int, limit: Int): Int {
        if (pattern.isEmpty()) return from
        val last = minOf(limit, data.size) - pattern.size
        var i = from.coerceAtLeast(0)
        while (i <= last) {
            var ok = true
            for (j in pattern.indices) {
                if (data[i + j] != pattern[j]) {
                    ok = false
                    break
                }
            }
            if (ok) return i
            i++
        }
        return -1
    }
}
