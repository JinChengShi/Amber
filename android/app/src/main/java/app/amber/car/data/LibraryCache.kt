package app.amber.car.data

import android.content.Context
import android.util.Log
import java.io.BufferedWriter
import java.io.File
import java.io.OutputStreamWriter

/**
 * Persists the result of the last storage scan so that re-opening the app — especially on TVs /
 * car units where a full scan takes a while — shows the library immediately instead of walking
 * every storage root again. A scan is only redone when the user taps 重新扫描, changes folders, or
 * after the app is updated to a new version.
 *
 * The file is a compact line-based text format (see [LibraryCacheCodec]) so restoring a big
 * library stays fast and allocation-light even on low-end TV boxes.
 */
internal class LibraryCache(context: Context) {

    private val appContext = context.applicationContext
    private val file = File(appContext.filesDir, CACHE_FILE)
    private val legacyFile = File(appContext.filesDir, LEGACY_CACHE_FILE)

    private fun appVersion(): String = runCatching {
        val pm = appContext.packageManager
        @Suppress("DEPRECATION")
        pm.getPackageInfo(appContext.packageName, 0).versionName.orEmpty()
    }.getOrDefault("")

    fun load(): LibraryCacheSnapshot? {
        if (!file.isFile) return null
        val started = System.currentTimeMillis()
        return runCatching {
            file.bufferedReader(Charsets.UTF_8).use { reader ->
                LibraryCacheCodec.read(reader, appVersion())
            }
        }.onFailure {
            Log.w(TAG, "cache load failed: ${it.javaClass.simpleName}: ${it.message}")
        }.getOrNull()?.also {
            Log.i(TAG, "cache restored: ${it.tracks.size} tracks in ${System.currentTimeMillis() - started}ms")
        }
    }

    fun save(snapshot: LibraryCacheSnapshot) {
        val started = System.currentTimeMillis()
        val written = runCatching {
            val tmp = File(file.parentFile, "$CACHE_FILE.tmp")
            BufferedWriter(OutputStreamWriter(tmp.outputStream(), Charsets.UTF_8), 64 * 1024).use { out ->
                LibraryCacheCodec.write(out, snapshot, appVersion())
                out.flush()
            }
            // rename(2) replaces an existing file atomically, so a process kill during save never
            // leaves the app without a cache (the old file stays valid until the new one is whole).
            if (!tmp.renameTo(file)) {
                runCatching { if (file.exists()) file.delete() }
                if (!tmp.renameTo(file)) {
                    tmp.copyTo(file, overwrite = true)
                    tmp.delete()
                }
            }
            // The old JSON cache is no longer read by this version; reclaim its space.
            runCatching { if (legacyFile.exists()) legacyFile.delete() }
            true
        }.onFailure {
            Log.w(TAG, "cache save failed: ${it.javaClass.simpleName}: ${it.message}")
        }.getOrDefault(false)
        if (written) {
            Log.i(TAG, "cache saved: ${snapshot.tracks.size} tracks in ${System.currentTimeMillis() - started}ms")
        }
    }

    private companion object {
        const val CACHE_FILE = "library_cache_v2.tsv"
        const val LEGACY_CACHE_FILE = "library_cache.json"
        const val TAG = "AmberCache"
    }
}
