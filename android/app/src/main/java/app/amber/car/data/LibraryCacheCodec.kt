package app.amber.car.data

import java.io.BufferedReader
import java.io.Writer

/**
 * Snapshot of the last storage scan, persisted by [LibraryCache] so that reopening the app on a
 * TV / car head unit shows the library immediately instead of walking storage again.
 */
internal data class LibraryCacheSnapshot(
    val tracks: List<Track>,
    val m3uImports: List<M3uImport>,
    val scannedRoots: List<String>,
    val diagnostics: String,
    val safTrees: List<String>,
    val walkFound: Int,
    val mediaStoreFound: Int,
    val safFound: Int,
    val manualFolders: Boolean,
    val manualDirs: List<String>,
)

/**
 * Streaming, line-based codec for [LibraryCacheSnapshot].
 *
 * The library can hold thousands of tracks on a TV box with a slow CPU and a small heap. A JSON
 * DOM (the old cache format) had to be built and parsed in memory, which could take seconds or
 * even run out of memory there — when parsing failed the app silently fell back to a full scan.
 * This format is written / read line by line with plain tab separated fields, so a cache restore
 * stays a few milliseconds and allocates almost nothing.
 *
 * Layout (UTF-8, `\n` line endings, `\t` separated, strings escaped by [escape]):
 * ```
 * AMBERLIB2
 * V    version walkFound mediaStoreFound safFound manualFolders
 * D    diagnostics
 * R    scannedRoot
 * S    safTree
 * M    manualDir
 * T    path title artist album durationMs fileName directory
 * I    path name missingCount imported
 * IT   path title artist album durationMs fileName directory   (tracks of the preceding I)
 * ```
 */
internal object LibraryCacheCodec {

    const val HEADER = "AMBERLIB2"

    private const val LINE_VERSION = "V"
    private const val LINE_DIAGNOSTICS = "D"
    private const val LINE_ROOT = "R"
    private const val LINE_SAF = "S"
    private const val LINE_MANUAL_DIR = "M"
    private const val LINE_TRACK = "T"
    private const val LINE_IMPORT = "I"
    private const val LINE_IMPORT_TRACK = "IT"

    private const val VERSION_FIELDS = 6
    private const val TRACK_FIELDS = 8
    private const val IMPORT_FIELDS = 5

    fun write(out: Writer, snapshot: LibraryCacheSnapshot, version: String) {
        out.append(HEADER).append('\n')
        out.append(LINE_VERSION)
        out.field(version)
        out.append('\t').append(snapshot.walkFound.toString())
        out.append('\t').append(snapshot.mediaStoreFound.toString())
        out.append('\t').append(snapshot.safFound.toString())
        out.append('\t').append(if (snapshot.manualFolders) "1" else "0")
        out.append('\n')

        out.append(LINE_DIAGNOSTICS)
        out.field(snapshot.diagnostics)
        out.append('\n')

        for (root in snapshot.scannedRoots) {
            out.append(LINE_ROOT)
            out.field(root)
            out.append('\n')
        }
        for (tree in snapshot.safTrees) {
            out.append(LINE_SAF)
            out.field(tree)
            out.append('\n')
        }
        for (dir in snapshot.manualDirs) {
            out.append(LINE_MANUAL_DIR)
            out.field(dir)
            out.append('\n')
        }
        for (track in snapshot.tracks) {
            out.append(LINE_TRACK)
            out.trackFields(track)
            out.append('\n')
        }
        for (imp in snapshot.m3uImports) {
            out.append(LINE_IMPORT)
            out.field(imp.path)
            out.field(imp.name)
            out.append('\t').append(imp.missingCount.toString())
            out.append('\t').append(if (imp.imported) "1" else "0")
            out.append('\n')
            for (track in imp.tracks) {
                out.append(LINE_IMPORT_TRACK)
                out.trackFields(track)
                out.append('\n')
            }
        }
    }

    /**
     * Parses [reader]. Returns null when the file is not a cache, is corrupt, or was written by a
     * different app version ([expectedVersion], so a new APK scans once with its new logic).
     */
    fun read(reader: BufferedReader, expectedVersion: String): LibraryCacheSnapshot? {
        if (reader.readLine() != HEADER) return null
        val versionLine = reader.readLine() ?: return null
        val versionParts = versionLine.split('\t')
        if (versionParts.size < VERSION_FIELDS || versionParts[0] != LINE_VERSION) return null
        val cachedVersion = unescape(versionParts[1])
        if (expectedVersion.isNotBlank() && cachedVersion != expectedVersion) return null
        val walkFound = versionParts[2].toIntOrNull() ?: return null
        val mediaStoreFound = versionParts[3].toIntOrNull() ?: return null
        val safFound = versionParts[4].toIntOrNull() ?: return null
        val manualFolders = parseBool(versionParts[5])

        var diagnostics = ""
        val scannedRoots = ArrayList<String>()
        val safTrees = ArrayList<String>()
        val manualDirs = ArrayList<String>()
        val tracks = ArrayList<Track>()
        val imports = ArrayList<M3uImport>()
        var importPath: String? = null
        var importName = ""
        var importMissing = 0
        var importImported = false
        var importTracks = ArrayList<Track>()

        fun flushImport() {
            if (importPath != null) {
                imports.add(
                    M3uImport(
                        path = importPath!!,
                        name = importName,
                        tracks = importTracks,
                        missingCount = importMissing,
                        imported = importImported,
                    ),
                )
            }
            importPath = null
            importTracks = ArrayList()
        }

        while (true) {
            val line = reader.readLine() ?: break
            if (line.isEmpty()) continue
            val parts = line.split('\t')
            when (parts[0]) {
                LINE_DIAGNOSTICS -> diagnostics = unescape(parts.getOrElse(1) { "" })
                LINE_ROOT -> scannedRoots.add(unescape(parts.getOrElse(1) { "" }))
                LINE_SAF -> safTrees.add(unescape(parts.getOrElse(1) { "" }))
                LINE_MANUAL_DIR -> manualDirs.add(unescape(parts.getOrElse(1) { "" }))
                LINE_TRACK -> tracks.add(trackFrom(parts) ?: return null)
                LINE_IMPORT -> {
                    flushImport()
                    if (parts.size < IMPORT_FIELDS) return null
                    importPath = unescape(parts[1])
                    importName = unescape(parts[2])
                    importMissing = parts[3].toIntOrNull() ?: return null
                    importImported = parseBool(parts[4])
                }
                LINE_IMPORT_TRACK -> {
                    if (importPath == null) return null
                    importTracks.add(trackFrom(parts) ?: return null)
                }
                // Unknown section: ignore so a future minor format addition stays readable.
                else -> Unit
            }
        }
        flushImport()
        return LibraryCacheSnapshot(
            tracks = tracks,
            m3uImports = imports,
            scannedRoots = scannedRoots,
            diagnostics = diagnostics,
            safTrees = safTrees,
            walkFound = walkFound,
            mediaStoreFound = mediaStoreFound,
            safFound = safFound,
            manualFolders = manualFolders,
            manualDirs = manualDirs,
        )
    }

    private fun trackFrom(parts: List<String>): Track? {
        if (parts.size < TRACK_FIELDS) return null
        return Track(
            path = unescape(parts[1]),
            title = unescape(parts[2]),
            artist = unescape(parts[3]),
            album = unescape(parts[4]),
            durationMs = parts[5].toLongOrNull() ?: 0L,
            fileName = unescape(parts[6]),
            directory = unescape(parts[7]),
        )
    }

    private fun Writer.field(value: String) {
        append('\t')
        append(escape(value))
    }

    private fun Writer.trackFields(track: Track) {
        field(track.path)
        field(track.title)
        field(track.artist)
        field(track.album)
        append('\t').append(track.durationMs.toString())
        field(track.fileName)
        field(track.directory)
    }

    private fun parseBool(raw: String): Boolean = raw == "1" || raw.equals("true", ignoreCase = true)

    /** Escapes backslashes, tabs and line breaks so one field always stays on one line. */
    internal fun escape(value: String): String {
        if (value.indexOf('\\') < 0 && value.indexOf('\t') < 0 &&
            value.indexOf('\n') < 0 && value.indexOf('\r') < 0
        ) {
            return value
        }
        val sb = StringBuilder(value.length + 8)
        for (ch in value) {
            when (ch) {
                '\\' -> sb.append("\\\\")
                '\t' -> sb.append("\\t")
                '\n' -> sb.append("\\n")
                '\r' -> sb.append("\\r")
                else -> sb.append(ch)
            }
        }
        return sb.toString()
    }

    internal fun unescape(value: String): String {
        val first = value.indexOf('\\')
        if (first < 0) return value
        val sb = StringBuilder(value.length)
        sb.append(value, 0, first)
        var i = first
        while (i < value.length) {
            val ch = value[i]
            if (ch == '\\' && i + 1 < value.length) {
                when (val next = value[i + 1]) {
                    '\\' -> sb.append('\\')
                    't' -> sb.append('\t')
                    'n' -> sb.append('\n')
                    'r' -> sb.append('\r')
                    else -> sb.append(next)
                }
                i += 2
            } else {
                sb.append(ch)
                i++
            }
        }
        return sb.toString()
    }
}
