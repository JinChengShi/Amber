package app.amber.car.data

import android.content.Context
import java.io.BufferedWriter
import java.io.File
import java.io.OutputStreamWriter

/**
 * Persistent cache of the embedded tags read during a scan.
 *
 * Reading tags means opening every audio file, and on a big USB drive behind Android's FUSE /
 * MediaProvider layer each open costs tens of milliseconds — a serial scan over hundreds of tracks
 * takes minutes. Once a track's tags (or the fact that it carries none) are known, later scans
 * reuse them as long as the file is unchanged (same size and last-modified time), so rescanning a
 * library only pays for the directory walk.
 *
 * Entries are kept in a size-bounded LRU map (memory on TV boxes is tight) and flushed to a
 * compact tab-separated file at the end of a scan, written via tmp + rename like [LibraryCache].
 */
internal class TagCache(file: File) {

    private data class Entry(
        val sig: String,
        val title: String,
        val artist: String,
        val album: String,
    )

    private val file = file

    private val entries = object : LinkedHashMap<String, Entry>(256, 0.75f, true) {
        override fun removeEldestEntry(eldest: MutableMap.MutableEntry<String, Entry>?): Boolean =
            size > MAX_ENTRIES
    }

    private var loaded = false
    private var dirty = false

    /** Returns the cached tags for [path] if they were stored for the same [sig], else null. */
    @Synchronized
    fun get(path: String, sig: String): TagInfo? {
        ensureLoaded()
        val e = entries[path] ?: return null
        if (e.sig != sig) return null
        return TagInfo(e.title, e.artist, e.album)
    }

    /** Stores [info] (empty strings mean "file has no readable tags") for [path] / [sig]. */
    @Synchronized
    fun put(path: String, sig: String, info: TagInfo) {
        ensureLoaded()
        val old = entries[path]
        if (old != null && old.sig == sig && old.title == info.title &&
            old.artist == info.artist && old.album == info.album
        ) {
            return
        }
        entries[path] = Entry(sig, info.title, info.artist, info.album)
        dirty = true
    }

    /** Writes the cache to disk when it changed since the last flush. */
    @Synchronized
    fun flush() {
        if (!dirty) return
        val ok = runCatching {
            file.parentFile?.mkdirs()
            val tmp = File(file.parentFile, file.name + ".tmp")
            BufferedWriter(OutputStreamWriter(tmp.outputStream(), Charsets.UTF_8), 32 * 1024).use { out ->
                out.append(HEADER).append('\n')
                for ((path, e) in entries) {
                    out.append(LINE_TAG)
                        .append('\t').append(LibraryCacheCodec.escape(path))
                        .append('\t').append(LibraryCacheCodec.escape(e.sig))
                        .append('\t').append(LibraryCacheCodec.escape(e.title))
                        .append('\t').append(LibraryCacheCodec.escape(e.artist))
                        .append('\t').append(LibraryCacheCodec.escape(e.album))
                        .append('\n')
                }
                out.flush()
            }
            if (!tmp.renameTo(file)) {
                runCatching { if (file.exists()) file.delete() }
                if (!tmp.renameTo(file)) {
                    tmp.copyTo(file, overwrite = true)
                    tmp.delete()
                }
            }
            true
        }.getOrDefault(false)
        if (ok) dirty = false
    }

    private fun ensureLoaded() {
        if (loaded) return
        loaded = true
        runCatching {
            if (!file.isFile) return
            file.bufferedReader(Charsets.UTF_8).use { reader ->
                if (reader.readLine() != HEADER) return
                while (true) {
                    val line = reader.readLine() ?: break
                    if (line.isEmpty()) continue
                    val parts = line.split('\t')
                    if (parts.size < 6 || parts[0] != LINE_TAG) continue
                    val path = LibraryCacheCodec.unescape(parts[1])
                    if (path.isEmpty()) continue
                    entries[path] = Entry(
                        sig = LibraryCacheCodec.unescape(parts[2]),
                        title = LibraryCacheCodec.unescape(parts[3]),
                        artist = LibraryCacheCodec.unescape(parts[4]),
                        album = LibraryCacheCodec.unescape(parts[5]),
                    )
                }
            }
        }
    }

    companion object {
        const val FILE_NAME = "tag_cache_v1.tsv"
        private const val HEADER = "AMBERTAGS1"
        private const val LINE_TAG = "T"
        private const val MAX_ENTRIES = 20_000

        fun forApp(context: Context): TagCache =
            TagCache(File((context.applicationContext ?: context).filesDir, FILE_NAME))
    }
}
