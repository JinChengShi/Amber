package app.amber.car.data

import android.content.Context
import org.json.JSONArray
import org.json.JSONObject
import java.io.File

/**
 * Persists the result of the last storage scan (tracks, M3U playlists and diagnostics) so that
 * re-opening the app — especially on TVs / car units where a full scan takes a while — shows the
 * library immediately instead of walking every storage root again. A scan is only redone when the
 * user taps 重新扫描, changes folders, or after the app is updated to a new version.
 */
internal class LibraryCache(context: Context) {

    data class Snapshot(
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

    private val appContext = context.applicationContext
    private val file = File(appContext.filesDir, CACHE_FILE)

    private fun appVersion(): String = runCatching {
        val pm = appContext.packageManager
        @Suppress("DEPRECATION")
        pm.getPackageInfo(appContext.packageName, 0).versionName.orEmpty()
    }.getOrDefault("")

    fun load(): Snapshot? {
        if (!file.isFile) return null
        return runCatching {
            val root = JSONObject(file.readText(Charsets.UTF_8))
            if (root.optInt("format", 0) != FORMAT) return null
            val version = appVersion()
            val cachedVersion = root.optString("version")
            // A new app version may scan differently (new permissions, new parser): rescan once.
            if (version.isNotBlank() && cachedVersion != version) return null
            Snapshot(
                tracks = root.getJSONArray("tracks").let { arr -> List(arr.length()) { trackFrom(arr.getJSONArray(it)) } },
                m3uImports = root.optJSONArray("m3u")?.let { arr ->
                    List(arr.length()) { importFrom(arr.getJSONObject(it)) }
                }.orEmpty(),
                scannedRoots = root.optJSONArray("scannedRoots")?.toStringList().orEmpty(),
                diagnostics = root.optString("diagnostics"),
                safTrees = root.optJSONArray("safTrees")?.toStringList().orEmpty(),
                walkFound = root.optInt("walkFound"),
                mediaStoreFound = root.optInt("mediaStoreFound"),
                safFound = root.optInt("safFound"),
                manualFolders = root.optBoolean("manualFolders"),
                manualDirs = root.optJSONArray("manualDirs")?.toStringList().orEmpty(),
            )
        }.getOrNull()
    }

    fun save(snapshot: Snapshot) {
        runCatching {
            val root = JSONObject()
            root.put("format", FORMAT)
            root.put("version", appVersion())
            root.put("savedAt", System.currentTimeMillis())
            root.put("tracks", JSONArray().apply { snapshot.tracks.forEach { put(trackTo(it)) } })
            root.put("m3u", JSONArray().apply { snapshot.m3uImports.forEach { put(importTo(it)) } })
            root.put("scannedRoots", JSONArray(snapshot.scannedRoots))
            root.put("diagnostics", snapshot.diagnostics)
            root.put("safTrees", JSONArray(snapshot.safTrees))
            root.put("walkFound", snapshot.walkFound)
            root.put("mediaStoreFound", snapshot.mediaStoreFound)
            root.put("safFound", snapshot.safFound)
            root.put("manualFolders", snapshot.manualFolders)
            root.put("manualDirs", JSONArray(snapshot.manualDirs))
            val tmp = File(file.parentFile, "$CACHE_FILE.tmp")
            tmp.writeText(root.toString(), Charsets.UTF_8)
            if (file.exists()) file.delete()
            if (!tmp.renameTo(file)) {
                tmp.copyTo(file, overwrite = true)
                tmp.delete()
            }
        }
    }

    private fun trackTo(t: Track): JSONArray = JSONArray().apply {
        put(t.path)
        put(t.title)
        put(t.artist)
        put(t.album)
        put(t.durationMs)
        put(t.fileName)
        put(t.directory)
    }

    private fun trackFrom(a: JSONArray): Track = Track(
        path = a.optString(0),
        title = a.optString(1),
        artist = a.optString(2),
        album = a.optString(3),
        durationMs = a.optLong(4),
        fileName = a.optString(5),
        directory = a.optString(6),
    )

    private fun importTo(imp: M3uImport): JSONObject = JSONObject().apply {
        put("path", imp.path)
        put("name", imp.name)
        put("missingCount", imp.missingCount)
        put("imported", imp.imported)
        put("tracks", JSONArray().apply { imp.tracks.forEach { put(trackTo(it)) } })
    }

    private fun importFrom(o: JSONObject): M3uImport = M3uImport(
        path = o.optString("path"),
        name = o.optString("name"),
        tracks = o.optJSONArray("tracks")?.let { arr -> List(arr.length()) { trackFrom(arr.getJSONArray(it)) } }.orEmpty(),
        missingCount = o.optInt("missingCount"),
        imported = o.optBoolean("imported"),
    )

    private fun JSONArray.toStringList(): List<String> = List(length()) { optString(it) }

    private companion object {
        const val CACHE_FILE = "library_cache.json"
        const val FORMAT = 1
    }
}
