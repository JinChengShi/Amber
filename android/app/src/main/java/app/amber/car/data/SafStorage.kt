package app.amber.car.data

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.DocumentsContract
import android.util.Log

data class SafPlaylist(
    val uri: Uri,
    val displayName: String,
    val parsed: ParsedM3u,
)

data class SafScanResult(
    val tracks: List<Track>,
    val playlists: List<SafPlaylist>,
    val treeCount: Int,
    val docsVisited: Int,
)

/**
 * Scans folders the user granted through the system folder picker (SAF, `ACTION_OPEN_DOCUMENT_TREE`).
 * This is the fallback for TVs / projectors whose firmware refuses direct filesystem access to USB
 * drives: the picker hands us a persisted read grant, we walk the document tree and play through
 * `content://` URIs.
 */
object SafStorage {
    private const val TAG = "AmberSaf"
    private const val MAX_DOCS = 40_000
    private const val MAX_DEPTH = 12
    private const val MAX_M3U_BYTES = 4 * 1024 * 1024
    private val AUDIO_EXT = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")
    private val SKIP_DIRS = setOf(
        "android",
        "lost.dir",
        "\$recycle.bin",
        "system volume information",
        "lost+found",
    )

    /** Persisted tree grants owned by this app. */
    fun trees(context: Context): List<Uri> =
        context.contentResolver.persistedUriPermissions
            .filter { it.isReadPermission && it.uri.pathSegments.firstOrNull() == "tree" }
            .map { it.uri }

    /** Takes a persistable read grant for [uri]; returns null on success or an error message. */
    fun addTree(context: Context, uri: Uri): String? =
        runCatching {
            context.contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
            null
        }.getOrElse { "无法保留文件夹访问权限：${it.javaClass.simpleName}" }

    fun removeTree(context: Context, uri: Uri) {
        runCatching {
            context.contentResolver.releasePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        }
    }

    fun displayName(context: Context, uri: Uri): String {
        val fromDoc = runCatching {
            val docId = DocumentsContract.getTreeDocumentId(uri)
            val docUri = DocumentsContract.buildDocumentUriUsingTree(uri, docId)
            context.contentResolver.query(
                docUri,
                arrayOf(DocumentsContract.Document.COLUMN_DISPLAY_NAME),
                null,
                null,
                null,
            )?.use { c -> if (c.moveToFirst()) c.getString(0) else null }
        }.getOrNull()
        if (!fromDoc.isNullOrBlank()) return fromDoc
        val treeId = runCatching { DocumentsContract.getTreeDocumentId(uri) }.getOrNull().orEmpty()
        val volume = treeId.substringBefore(':')
        return when {
            treeId.startsWith("primary") -> "内部存储"
            treeId.substringAfter(':', "").isNotBlank() -> treeId.substringAfter(':')
            volume.isNotBlank() -> "存储设备 $volume"
            else -> "已选文件夹"
        }
    }

    fun scan(context: Context, onProgress: (String) -> Unit, diag: MutableList<String>): SafScanResult {
        val resolver = context.contentResolver
        val treeUris = trees(context)
        val tracks = ArrayList<Track>()
        val playlists = ArrayList<SafPlaylist>()
        var docsVisited = 0
        diag.add("已选文件夹（SAF）：${treeUris.size} 个")
        if (treeUris.isEmpty()) {
            diag.add("  （无；可在「存储与扫描」里点「选择 U 盘文件夹」授权 U 盘目录）")
            return SafScanResult(emptyList(), emptyList(), 0, 0)
        }

        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
        )

        for (uri in treeUris) {
            val label = displayName(context, uri)
            var treeDocs = 0
            var treeAudio = 0
            var error: String? = null
            try {
                val rootId = DocumentsContract.getTreeDocumentId(uri)
                // Relative folder path kept on every track so the 目录 page can list the
                // folders inside the granted tree (e.g. 「音乐/刀郎」) instead of one 媒体库 bucket.
                val rootLabel = label.ifBlank { "已选文件夹" }
                val queue = ArrayDeque<Triple<String, Int, String>>()
                queue.add(Triple(rootId, 0, rootLabel))
                while (queue.isNotEmpty() && docsVisited < MAX_DOCS) {
                    val (docId, depth, dirPath) = queue.removeFirst()
                    val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(uri, docId)
                    val cursor = runCatching {
                        resolver.query(childrenUri, projection, null, null, null)
                    }.getOrNull()
                    if (cursor == null) {
                        if (error == null) error = "提供方未返回目录内容"
                        continue
                    }
                    cursor.use { c ->
                        val idIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                        val nameIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                        val mimeIdx = c.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
                        if (idIdx < 0 || nameIdx < 0) return@use
                        while (c.moveToNext() && docsVisited < MAX_DOCS) {
                            docsVisited++
                            treeDocs++
                            if (docsVisited % 100 == 0) {
                                onProgress("正在读取文件夹…已扫描 $docsVisited 项，音频 $treeAudio 首")
                            }
                            val id = c.getString(idIdx) ?: continue
                            val name = c.getString(nameIdx)?.trim().orEmpty()
                            val mime = if (mimeIdx >= 0) c.getString(mimeIdx).orEmpty() else ""
                            if (mime == DocumentsContract.Document.MIME_TYPE_DIR) {
                                if (depth < MAX_DEPTH && name.isNotEmpty() && !name.startsWith(".") &&
                                    name.lowercase() !in SKIP_DIRS
                                ) {
                                    queue.add(Triple(id, depth + 1, "$dirPath/$name"))
                                }
                                continue
                            }
                            if (name.isEmpty() || name.startsWith(".")) continue
                            val ext = name.substringAfterLast('.', "").lowercase()
                            val isAudio = ext in AUDIO_EXT || mime.startsWith("audio/")
                            val docUri = DocumentsContract.buildDocumentUriUsingTree(uri, id)
                            if (isAudio) {
                                tracks.add(
                                    Track(
                                        path = docUri.toString(),
                                        title = TrackTitles.fallbackTitle(name),
                                        fileName = name,
                                        directory = dirPath,
                                    ),
                                )
                                treeAudio++
                                if (treeAudio % 50 == 0) onProgress("正在读取文件夹…已发现 $treeAudio 首")
                            } else if (ext == "m3u" || ext == "m3u8") {
                                val bytes = readBytes(resolver, docUri, MAX_M3U_BYTES)
                                if (bytes != null && bytes.isNotEmpty()) {
                                    val parsed = M3u.parseBytes(bytes)
                                    if (parsed.entries.isNotEmpty()) {
                                        playlists.add(SafPlaylist(docUri, name, parsed))
                                    }
                                }
                            }
                        }
                    }
                }
                if (docsVisited >= MAX_DOCS) error = "已到条目上限 $MAX_DOCS"
            } catch (e: Exception) {
                error = "${e.javaClass.simpleName}: ${e.message}"
                Log.w(TAG, "SAF scan failed for $uri", e)
            }
            diag.add("· $label：文档 $treeDocs 项，音频 $treeAudio 首" + (error?.let { "（$it）" } ?: ""))
        }
        return SafScanResult(tracks, playlists, treeUris.size, docsVisited)
    }

    private fun readBytes(
        resolver: android.content.ContentResolver,
        uri: Uri,
        maxBytes: Int,
    ): ByteArray? = runCatching {
        resolver.openInputStream(uri)?.use { input ->
            val buf = ByteArray(maxBytes + 1)
            var total = 0
            while (total < buf.size) {
                val n = input.read(buf, total, buf.size - total)
                if (n < 0) break
                total += n
            }
            if (total > maxBytes) null else buf.copyOf(total)
        }
    }.getOrNull()
}
