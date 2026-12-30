package app.amber.car.data

import android.content.Context
import android.media.MediaScannerConnection
import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

/**
 * Asks the system media scanner to index storage roots (USB drives included). On TVs / projectors
 * where raw filesystem access to the USB drive is blocked in restricted mode, MediaStore is often
 * the only source of playable `content://` audio tracks. Returns the number of scan callbacks.
 */
object MediaIndex {
    private val AUDIO_EXTENSIONS = setOf("mp3", "flac", "wav", "m4a", "aac", "ogg", "opus")

    fun scanRoots(context: Context, timeoutMs: Long = 15_000): Int {
        val roots = runCatching { StorageScanner(context).storageRoots() }
            .getOrDefault(emptyList())
        if (roots.isEmpty()) return 0
        val paths = LinkedHashSet<String>()
        for (root in roots) {
            paths.add(root.absolutePath)
            collectAudioFiles(root, paths)
        }
        return scanPaths(context, paths.toList(), timeoutMs)
    }

    fun scanPaths(context: Context, paths: List<String>, timeoutMs: Long = 15_000): Int {
        if (paths.isEmpty()) return 0
        val latch = CountDownLatch(1)
        val remaining = AtomicInteger(paths.size)
        val done = AtomicInteger(0)
        val started = runCatching {
            MediaScannerConnection.scanFile(
                context.applicationContext,
                paths.toTypedArray(),
                null,
            ) { _, _ ->
                done.incrementAndGet()
                if (remaining.decrementAndGet() <= 0) latch.countDown()
            }
        }.isSuccess
        if (!started) return 0
        runCatching { latch.await(timeoutMs, TimeUnit.MILLISECONDS) }
        return done.get()
    }

    /**
     * Bounded walk collecting audio file paths, because scanning a directory path is not supported
     * on every MediaProvider build while scanning individual files is.
     */
    private fun collectAudioFiles(root: File, out: MutableSet<String>) {
        var visited = 0
        val stack = ArrayDeque<Pair<File, Int>>()
        stack.add(root to 0)
        while (stack.isNotEmpty() && visited < 4000) {
            val (dir, depth) = stack.removeLast()
            val children = runCatching { dir.listFiles() }.getOrNull() ?: continue
            for (f in children) {
                if (++visited >= 4000) break
                val name = f.name
                if (name.startsWith(".")) continue
                if (runCatching { f.isDirectory }.getOrDefault(false)) {
                    if (depth < 6 && !name.equals("Android", ignoreCase = true) &&
                        !name.equals("lost.dir", ignoreCase = true) &&
                        !name.equals("System Volume Information", ignoreCase = true)
                    ) {
                        stack.add(f to (depth + 1))
                    }
                    continue
                }
                val ext = name.substringAfterLast('.', "").lowercase()
                if (ext in AUDIO_EXTENSIONS) out.add(f.absolutePath)
            }
        }
    }
}
