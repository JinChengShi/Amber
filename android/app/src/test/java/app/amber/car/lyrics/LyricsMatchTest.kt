package app.amber.car.lyrics

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class LyricsMatchTest {

    @Test
    fun splitsLegacyArtistTitleAndIgnoresPlaceholderArtist() {
        val (title, artist) = LyricsRepository.normalize("A-Lin - 失恋无罪 (Live)", "未知艺人")
        assertEquals("失恋无罪 (Live)", title)
        assertEquals("A-Lin", artist)
    }

    @Test
    fun titleScoreIgnoresLiveSuffixAndPunctuation() {
        assertEquals(3, LyricsRepository.titleScore("不如回家喝自来水 (Live)", "不如回家喝自来水"))
        assertEquals(3, LyricsRepository.titleScore("晴天", "晴天 (Live)"))
        assertEquals(0, LyricsRepository.titleScore("晴天", "七里香"))
    }

    @Test
    fun artistScoreMatchesAnyListedArtist() {
        assertEquals(2, LyricsRepository.artistScore("陈楚生、王赫野", "陈楚生 / 王赫野"))
        assertEquals(2, LyricsRepository.artistScore("A-Lin", "A-Lin / 某某"))
        assertEquals(0, LyricsRepository.artistScore("周杰伦", "林俊杰"))
        assertEquals(1, LyricsRepository.artistScore("未知艺人", "任何人"))
    }

    @Test
    fun cyclesOnlineLyricSources() {
        val repo = LyricsRepository
        assertEquals("酷狗", repo.nextSourceName("QQ音乐"))
        assertEquals("网易云音乐", repo.nextSourceName("酷狗"))
        assertEquals("LRCLIB", repo.nextSourceName("网易云音乐"))
        assertEquals("QQ音乐", repo.nextSourceName("LRCLIB"))
        assertEquals("QQ音乐", repo.nextSourceName(null))
    }

    @Test
    fun convertsTraditionalLyricsToSimplified() {
        val out = ChineseText.toSimplified("借過一下 傷痕 愛人 這個世界 還魂門")
        assertEquals("借过一下 伤痕 爱人 这个世界 还魂门", out)
        assertTrue(out.contains("过"))
    }
}
