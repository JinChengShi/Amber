package app.amber.car.data

import java.util.Locale

/** `245000` -> `4:05`, `3723000` -> `1:02:03`. */
fun formatTime(ms: Long): String {
    val totalSec = (ms.coerceAtLeast(0L) + 500L) / 1000L
    val h = totalSec / 3600
    val m = (totalSec % 3600) / 60
    val s = totalSec % 60
    return if (h > 0) String.format(Locale.ROOT, "%d:%02d:%02d", h, m, s)
    else String.format(Locale.ROOT, "%d:%02d", m, s)
}

/** Compact total duration used in playlist headers, e.g. "1 小时 12 分" / "42 分钟". */
fun formatTotalDuration(ms: Long): String {
    val minutes = ms.coerceAtLeast(0L) / 60000L
    if (minutes <= 0L) return "不到 1 分钟"
    val h = minutes / 60
    val m = minutes % 60
    return if (h > 0) "$h 小时 $m 分" else "$m 分钟"
}
