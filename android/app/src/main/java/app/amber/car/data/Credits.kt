package app.amber.car.data

/**
 * Splitting multi-artist credits into individual artists — a Kotlin port of the desktop
 * `amber-core` `credits` module so both apps group the library the same way.
 *
 * Music tags frequently store collaboration credits as one string ("A-Lin、叶蒨文",
 * "周杰伦/费玉清", "陈奕迅 feat. 王菲", "张远; 韦礼安"). Connectors / band names that merely
 * contain a separator are kept intact: "Simon & Garfunkel", "伍佰 & China Blue" (never split on
 * `&`), "AC/DC" and "Earth, Wind & Fire". A plain comma only splits when the credit contains CJK
 * characters, so "Tyler, The Creator" stays one artist while "周杰伦, 费玉清" splits.
 */
object Credits {
    private val KEEP_TOGETHER = listOf(
        "AC/DC",
        "Earth, Wind & Fire",
        "Crosby, Stills, Nash & Young",
        "Tyler, The Creator",
        "Simon & Garfunkel",
        "Hall & Oates",
        "Guns N' Roses",
        "Florence + the Machine",
        "Above & Beyond",
    )

    private fun isCjk(c: Char): Boolean {
        val code = c.code
        return code in 0x3400..0x4DBF || code in 0x4E00..0x9FFF || code in 0xF900..0xFAFF ||
            code in 0x3040..0x30FF || code in 0xAC00..0xD7AF
    }

    /** Collapses whitespace runs, trims, and drops stray separator punctuation at both ends. */
    fun cleanName(s: String): String {
        val out = StringBuilder()
        var prevSpace = false
        for (c in s) {
            if (c.isWhitespace()) {
                if (!prevSpace && out.isNotEmpty()) out.append(' ')
                prevSpace = true
            } else {
                out.append(c)
                prevSpace = false
            }
        }
        return out.toString().trim { ch ->
            ch.isWhitespace() || ch in ".,，、;；/／|｜。" 
        }
    }

    /** Key used to merge spellings that only differ in case: "A-Lin" and "a-lin" are one artist. */
    fun artistKey(name: String): String = cleanName(name).lowercase()

    private fun afterWs(chars: CharArray, from: Int): Int? {
        var q = from
        while (q < chars.size && chars[q].isWhitespace()) q++
        return if (q > from && q < chars.size) q else null
    }

    /** If the whitespace at [ws] starts a collaboration connector, returns the index after it. */
    private fun connectorEnd(chars: CharArray, ws: Int): Int? {
        var j = ws
        while (j < chars.size && chars[j].isWhitespace()) j++
        var k = j
        while (k < chars.size && chars[k].isAsciiLetter()) k++
        if (k == j) return null
        val word = String(chars, j, k - j).lowercase()
        val known = word == "feat" || word == "ft" || word == "featuring" ||
            word == "with" || word == "vs" || word == "versus"
        val lowerX = word == "x" && (j until k).all { chars[it] == 'x' }
        if (!known && !lowerX) return null
        var p = k
        if (p < chars.size && chars[p] == '.') {
            p++
            // A dot terminates the connector directly ("feat.王菲" or "ft. 王菲").
            return if (p < chars.size && !chars[p].isWhitespace()) p else afterWs(chars, p)
        }
        return afterWs(chars, p)
    }

    private fun Char.isAsciiLetter(): Boolean = this in 'a'..'z' || this in 'A'..'Z'
    private fun Char.isAsciiAlphanumeric(): Boolean = isAsciiLetter() || this in '0'..'9'

    /** Handles "feat." / "ft." glued straight onto the previous artist ("陈奕迅feat.王菲"). */
    private fun inlineFeatEnd(chars: CharArray, start: Int): Int? {
        if (start == 0 || chars[start - 1].isAsciiAlphanumeric()) return null
        var k = start
        while (k < chars.size && chars[k].isAsciiLetter()) k++
        val word = String(chars, start, k - start).lowercase()
        if (word != "feat" && word != "ft" && word != "featuring") return null
        if (k < chars.size && chars[k] == '.') {
            val p = k + 1
            if (p < chars.size && !chars[p].isWhitespace()) return p
            return afterWs(chars, p) ?: if (p < chars.size) p else null
        }
        return null
    }

    private fun pushClean(cur: StringBuilder, out: MutableList<String>) {
        val part = cleanName(cur.toString())
        cur.setLength(0)
        if (part.isNotEmpty()) out.add(part)
    }

    /** Splits a raw artist credit into individual names, in order, without duplicates. */
    fun splitArtists(raw: String): List<String> {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return emptyList()
        if (KEEP_TOGETHER.any { it.equals(trimmed, ignoreCase = true) }) {
            val one = cleanName(trimmed)
            return if (one.isEmpty()) emptyList() else listOf(one)
        }
        val hasCjk = trimmed.any(::isCjk)
        val chars = trimmed.toCharArray()
        val parts = ArrayList<String>()
        val cur = StringBuilder()
        var i = 0
        while (i < chars.size) {
            val c = chars[i]
            val hard = c == '、' || c == '，' || c == ';' || c == '；' || c == '/' || c == '／' ||
                c == '×' || c == '|' || c == '｜' || (c == ',' && hasCjk)
            if (hard) {
                pushClean(cur, parts)
                i++
                continue
            }
            if (c.isWhitespace()) {
                val next = connectorEnd(chars, i)
                if (next != null) {
                    pushClean(cur, parts)
                    i = next
                    continue
                }
            } else if (cur.isNotEmpty() && c.isAsciiLetter()) {
                val next = inlineFeatEnd(chars, i)
                if (next != null) {
                    pushClean(cur, parts)
                    i = next
                    continue
                }
            }
            cur.append(c)
            i++
        }
        pushClean(cur, parts)
        // Deduplicate (case-insensitive) while preserving order.
        val out = ArrayList<String>()
        for (p in parts) {
            val key = p.lowercase()
            if (key.isNotEmpty() && out.none { it.lowercase() == key }) out.add(p)
        }
        if (out.isEmpty()) {
            val one = cleanName(trimmed)
            if (one.isNotEmpty()) out.add(one)
        }
        return out
    }

    /** True when the raw credit contains [artist] as one of its split artists (case-insensitive). */
    fun creditHasArtist(raw: String, artist: String): Boolean {
        val needle = artist.trim()
        if (needle.isEmpty()) return false
        return splitArtists(raw).any { it.equals(needle, ignoreCase = true) }
    }
}
