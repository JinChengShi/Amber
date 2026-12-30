package app.amber.car.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.util.LruCache
import java.util.Collections

/**
 * Reads embedded album art (ID3 / FLAC picture / MP4 cover) for local files and `content://` URIs.
 * Covers are cached in memory; misses are remembered so scrolling never re-opens the same file.
 */
object CoverArt {
    private val cache = LruCache<String, Bitmap>(12)
    private val misses: MutableSet<String> = Collections.synchronizedSet(HashSet())

    fun load(context: Context, path: String?): Bitmap? {
        if (path.isNullOrBlank()) return null
        cache.get(path)?.let { return it }
        if (path in misses) return null
        val bitmap = runCatching { decode(context.applicationContext, path) }.getOrNull()
        if (bitmap != null) {
            cache.put(path, bitmap)
        } else {
            misses.add(path)
        }
        return bitmap
    }

    private fun decode(context: Context, path: String): Bitmap? {
        val retriever = MediaMetadataRetriever()
        try {
            if (path.startsWith("content://")) {
                retriever.setDataSource(context, Uri.parse(path))
            } else {
                retriever.setDataSource(path)
            }
            val bytes = retriever.embeddedPicture ?: return null
            if (bytes.isEmpty()) return null
            val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
            var sample = 1
            val longest = maxOf(bounds.outWidth, bounds.outHeight)
            while (longest / sample > 900) sample *= 2
            val opts = BitmapFactory.Options().apply { inSampleSize = sample }
            return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts)
        } finally {
            runCatching { retriever.release() }
        }
    }

    fun clear() {
        cache.evictAll()
        misses.clear()
    }
}
