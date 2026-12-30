package app.amber.car.license

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/**
 * Vectors were produced by LicenseStudio's `license-core` with the embedded seller seed, so they
 * prove the Android verifier accepts exactly the keys the desktop app and LicenseStudio accept.
 * Issue time 1_798_000_000, 365-day expiry 1_829_536_000, 7-day expiry 1_798_604_800.
 */
class LicenseTest {

    private val unboundPerpetual =
        "AMBER-0408-0K9B-DC00-0000-0000-0000-EHH2-TCHG-68V3-2CHK-60PK-0C1G-66BG-CKEE-0HWB-907D-564Q-" +
            "6MCV-ACMA-2DQK-0HFZ-KXBV-155J-X4ER-2GA9-B6QZ-70X6-KW3J-M7KW-9E07-GDQ0-N8YY-VJ7K-JM9M-S59P-" +
            "7BSV-A2G4-VBGC"
    private val boundToC712D =
        "AMBER-0408-0K9B-DC08-233D-RW9D-NPBM-EHH2-TRKF-ENQ6-8Z4D-28YE-9EJT-YB09-WP0Q-CGZK-HGTR-95WM-" +
            "EN4N-AVF3-H4N7-HZZ4-7GRJ-4SVX-PHXP-XAQZ-QAVR-HFZW-PDP7-PJ2E-XH62-D77C-STV4-G3FF-MEF3-QM00"
    private val boundToAB12C =
        "AMBER-0408-0K9B-DC08-233D-NC9C-VRTF-EHH2-TVVM-D1JQ-5184-4QT1-CT9W-4HZ1-B98Y-N2KS-XDYV-X78K-" +
            "JH6V-F175-R4JJ-TN9D-DH4Y-15C2-C7W3-GD7B-YWAD-E87Q-42DC-PAZB-XJM2-9TYG-SXQD-7NKW-ZCWM-FR5G"
    private val sevenDayKey =
        "AMBER-0408-0K9B-DC08-GD3B-0000-0000-EHH2-TWV8-DXS7-8AQD-KFJE-X7JV-8H68-3VRP-2W71-8CGJ-X1D9-" +
            "X4T6-ZDKA-ZJY5-BGN7-28N5-TB2J-N8TB-K1ZX-3Q59-RVSJ-XN7C-887M-4KAP-KJ0T-QJRB-7WC8-Q0JC-W80G"
    private val pairScopeKey =
        "PAIRSCOPE-0408-0K9B-DC00-0000-0000-0000-E1SJ-TC1G-60RW-GRW1-73WM-3GBS-F8B8-19H0-W1ZJ-AS5Z-" +
            "ZS7B-3R5W-A9PE-C07H-7R7M-ANGN-MTJM-A30W-FMPA-GYWY-46DV-0X36-GWFR-QBTB-TEE9-4QCQ-8DX3-Z6QC-0W"

    private val issuedAt = 1_798_000_000L
    private val yearExpiry = 1_829_536_000L
    private val shortExpiry = 1_798_604_800L
    private val mc = "C712D-AD974"

    @Test
    fun ed25519MatchesRfc8032TestVector1() {
        // RFC 8032 section 7.1, TEST 1 (empty message).
        val pub = hex("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a")
        val sig = hex(
            "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155" +
                "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
        )
        assertTrue(Ed25519.verify(pub, ByteArray(0), sig))
        assertFalse(Ed25519.verify(pub, "x".toByteArray(), sig))
        sig[0] = (sig[0].toInt() xor 1).toByte()
        assertFalse(Ed25519.verify(pub, ByteArray(0), sig))
    }

    @Test
    fun machineCodeMatchesDesktopDerivation() {
        assertEquals("C712D-AD974", License.machineCode("test-fp"))
        assertEquals("C712D-AD974", License.machineCode("  test-fp  "))
        assertEquals("AB12C-DE34F", License.normalizeMachineCode(" ab12c de34f "))
        assertNull(License.normalizeMachineCode("AB12C-DE34"))
        assertNull(License.normalizeMachineCode("AB12C-DE34G"))
    }

    @Test
    fun verifiesUnboundPerpetualKey() {
        val payload = License.verifySignature(unboundPerpetual)
        assertEquals("std", payload?.plan)
        assertEquals(issuedAt, payload?.issuedAt)
        assertEquals(0L, payload?.expiresAt)
        assertEquals("", payload?.machine)
        assertEquals("tb-20261230-0001", payload?.reference)

        val check = License.checkKey(unboundPerpetual, "anything", issuedAt)
        assertTrue(check is License.KeyCheck.Valid)
    }

    @Test
    fun keyWithoutPrefixAndWithWhitespaceStillVerifies() {
        val noPrefix = unboundPerpetual.removePrefix("AMBER-").replace("-", " ")
        val payload = License.verifySignature(noPrefix)
        assertEquals("tb-20261230-0001", payload?.reference)
    }

    @Test
    fun licenseFileTextImportsLikeABareKey() {
        val file =
            "# Amber 专业版授权文件（离线校验，不联网）\r\n" +
                "# 导入方法：打开 Amber → 设置 → 授权激活 → 点「从文件导入」选择本文件\r\n" +
                "# 备注：tb-20261230-0001\r\n" +
                "$unboundPerpetual\r\n"
        assertEquals(unboundPerpetual, License.extractKey(file))
        val check = License.checkKey(file, mc, issuedAt + 100)
        assertTrue(check is License.KeyCheck.Valid)
        assertEquals("tb-20261230-0001", (check as License.KeyCheck.Valid).payload.reference)
        // A key wrapped across lines still joins back into the same key.
        assertEquals(unboundPerpetual, License.extractKey(unboundPerpetual.chunked(40).joinToString("\n")))
        // A file with only comments carries no key and is rejected.
        assertEquals("", License.extractKey("# only comments\n\n"))
        assertTrue(License.checkKey("# only comments", mc, issuedAt) is License.KeyCheck.Invalid)
    }

    @Test
    fun deviceBoundKeyOnlyWorksOnThatMachine() {
        val payload = License.verifySignature(boundToC712D)
        assertEquals(mc, payload?.machine)
        assertEquals(yearExpiry, payload?.expiresAt)

        assertTrue(License.checkKey(boundToC712D, mc, issuedAt + 1000) is License.KeyCheck.Valid)
        val wrong = License.checkKey(boundToC712D, "AB12C-DE34F", issuedAt + 1000)
        assertTrue(wrong is License.KeyCheck.Invalid)
        assertTrue((wrong as License.KeyCheck.Invalid).message.contains("另一台设备"))
        assertTrue(License.checkKey(boundToAB12C, "AB12C-DE34F", issuedAt + 1000) is License.KeyCheck.Valid)
        assertTrue(License.checkKey(boundToAB12C, mc, issuedAt + 1000) is License.KeyCheck.Invalid)
    }

    @Test
    fun expiryIsEnforced() {
        // 7-day key, unbound.
        assertTrue(License.checkKey(sevenDayKey, mc, shortExpiry - 1) is License.KeyCheck.Valid)
        val expired = License.checkKey(sevenDayKey, mc, shortExpiry)
        assertTrue(expired is License.KeyCheck.Invalid)
        assertTrue((expired as License.KeyCheck.Invalid).message.contains("已过期"))
        assertTrue(expired.message.contains("2026-12-30"))
    }

    @Test
    fun tamperedAndForeignKeysAreRejected() {
        val tampered = unboundPerpetual.dropLast(1) + "D"
        assertNull(License.verifySignature(tampered))
        assertNull(License.verifySignature(pairScopeKey))
        assertNull(License.verifySignature(""))
        assertNull(License.verifySignature("hello world"))
    }

    @Test
    fun trialRunsSevenDaysThenFallsBackToFree() {
        val t0 = 1_800_000_000_000L
        val start = License.evaluate(null, mc, t0, 0, 0)
        assertEquals("trial", start.state)
        assertTrue(start.pro)
        assertEquals(7, start.trialDaysLeft)
        assertEquals(t0, start.trialStartMs)

        val day3 = t0 + 3 * License.DAY_MS + 1000
        val mid = License.evaluate(null, mc, day3, start.trialStartMs, day3)
        assertEquals("trial", mid.state)
        assertEquals(4, mid.trialDaysLeft)
        assertTrue(mid.pro)

        val expired = License.evaluate(null, mc, t0 + 7 * License.DAY_MS, start.trialStartMs, t0 + 7 * License.DAY_MS)
        assertEquals("expired", expired.state)
        assertFalse(expired.pro)
        assertEquals(0, expired.trialDaysLeft)
        assertNull(expired.keyError)
    }

    @Test
    fun windingClockBackDoesNotExtendOrReviveTrial() {
        val t0 = 1_800_000_000_000L
        // Clock set back before the last seen time: the later anchor wins.
        val rolledBack = License.evaluate(null, mc, t0, t0, t0 + 2 * License.DAY_MS)
        assertEquals(5, rolledBack.trialDaysLeft)
        assertEquals("trial", rolledBack.state)

        // Trial already over, clock set back to the start: stays expired.
        val revived = License.evaluate(null, mc, t0, t0, t0 + 8 * License.DAY_MS)
        assertEquals("expired", revived.state)
        assertFalse(revived.pro)
    }

    @Test
    fun activationUnlocksProAfterTrialEnded() {
        val t0 = 1_800_000_000_000L
        val later = t0 + 30 * License.DAY_MS
        val ev = License.evaluate(unboundPerpetual, mc, later, t0, later)
        assertTrue(ev.activated)
        assertTrue(ev.pro)
        assertEquals("activated", ev.state)
        assertEquals("std", ev.plan)
        assertEquals("tb-20261230-0001", ev.reference)
        assertEquals(0L, ev.expiresAt)
        assertEquals("", ev.boundMachine)
    }

    @Test
    fun expiredStoredKeyReportsErrorButTrialStillWorks() {
        val trialStart = shortExpiry * 1000L // trial ends 7 days later
        val now = trialStart + License.DAY_MS
        val ev = License.evaluate(sevenDayKey, mc, now, trialStart, now)
        assertFalse(ev.activated)
        assertTrue(ev.pro)
        assertEquals("trial", ev.state)
        assertEquals(6, ev.trialDaysLeft)
        assertTrue(ev.keyError?.contains("已过期") == true)
    }

    @Test
    fun boundKeyErrorExplainsWrongMachine() {
        val ev = License.evaluate(boundToC712D, "AB12C-DE34F", issuedAt, 0L, 0L)
        assertFalse(ev.activated)
        assertTrue(ev.keyError?.contains("C712D-AD974") == true)
    }

    private fun hex(text: String): ByteArray =
        ByteArray(text.length / 2) { i -> text.substring(i * 2, i * 2 + 2).toInt(16).toByte() }
}
