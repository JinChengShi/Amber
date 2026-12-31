package app.amber.car.license

import java.security.MessageDigest
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/** Decoded contents of a signed license key (identical layout to Amber desktop / LicenseStudio). */
data class LicensePayload(
    val version: Int,
    val plan: String,
    val issuedAt: Long,
    val expiresAt: Long,
    val machine: String,
    val reference: String,
)

/**
 * Offline license-key verification. Keys are shared with the Windows app: same Ed25519 public
 * key, same signing context and the same `AMBER-XXXX-…` text format (Crockford base32 of
 * `payload || 64-byte signature`). Only the prefix, signing context and key are in the APK —
 * the private key stays in LicenseStudio. Mirrors `crates/amber-core/src/license.rs`.
 */
object License {
    const val PREFIX = "AMBER"
    /** Shared signing context (identical to the desktop app); the trailing newline is signed. */
    const val CONTEXT = "amber-license-v1\n"
    /** Shared Ed25519 public key compiled into every app of the family. */
    const val PUBKEY_HEX = "1969bcfbd24ced65aefab14acce71d7d1de68a1d1e3ca0d9d10c3e97c85683c9"
    const val TRIAL_DAYS = 7
    const val DAY_MS = 86_400_000L

    private const val MACHINE_SALT = "amber-machine-v1:"
    private const val PAYLOAD_HEADER = 15
    private const val SIG_LEN = 64
    private const val ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

    private val PUBKEY: ByteArray = hexToBytes(PUBKEY_HEX)
    private val ALPHABET_INDEX = IntArray(128) { -1 }.also { idx ->
        for ((i, c) in ALPHABET.withIndex()) idx[c.code] = i
    }

    /** Formatting of the error a caller shows when a pasted key is rejected. */
    sealed class KeyCheck {
        data class Valid(val payload: LicensePayload) : KeyCheck()
        data class Invalid(val message: String) : KeyCheck()
    }

    /** Snapshot used by the UI; computed from persisted key + trial anchors. */
    data class Evaluation(
        val activated: Boolean,
        val plan: String,
        val expiresAt: Long,
        val reference: String,
        val boundMachine: String,
        val keyError: String?,
        val trialStartMs: Long,
        val lastSeenMs: Long,
        val trialEndsAtMs: Long,
        val trialDaysLeft: Int,
        /** `activated` | `trial` | `expired` */
        val state: String,
        val pro: Boolean,
    )

    /**
     * Machine code shown to the user and bound into device-specific keys. Salted SHA-256 of the
     * device fingerprint, first 5 bytes printed as uppercase hex `XXXXX-XXXXX` (same derivation
     * as Amber desktop, with the Android ID as fingerprint).
     */
    fun machineCode(fingerprint: String): String {
        val digest = MessageDigest.getInstance("SHA-256")
            .digest((MACHINE_SALT + fingerprint.trim()).toByteArray(Charsets.UTF_8))
        val hex = StringBuilder()
        for (i in 0 until 5) hex.append(String.format(Locale.US, "%02X", digest[i]))
        return hex.substring(0, 5) + "-" + hex.substring(5, 10)
    }

    fun normalizeMachineCode(input: String): String? {
        val clean = input.uppercase().filter { it in '0'..'9' || it in 'A'..'F' }
        if (clean.length != 10) return null
        return clean.substring(0, 5) + "-" + clean.substring(5)
    }

    /** Checks only the signature and returns the payload; ignores binding and expiry. */
    fun verifySignature(key: String): LicensePayload? {
        val body = compactBody(key)
        if (body.isEmpty()) return null
        val raw = base32Decode(body) ?: return null
        if (raw.size < PAYLOAD_HEADER + SIG_LEN) return null
        val payloadBytes = raw.copyOfRange(0, raw.size - SIG_LEN)
        val sig = raw.copyOfRange(raw.size - SIG_LEN, raw.size)
        val msg = CONTEXT.toByteArray(Charsets.UTF_8) + payloadBytes
        if (!Ed25519.verify(PUBKEY, msg, sig)) return null
        return decodePayload(payloadBytes)
    }

    /** Full check: signature, device binding and expiry, with desktop-compatible messages. */
    fun checkKey(key: String, localMachineCode: String, nowSecs: Long): KeyCheck {
        val payload = verifySignature(key)
            ?: return KeyCheck.Invalid("激活码无效：签名校验失败，请确认复制了完整的激活码")
        if (payload.machine.isNotEmpty()) {
            val local = normalizeMachineCode(localMachineCode).orEmpty()
            if (local.isEmpty() || local != payload.machine) {
                return KeyCheck.Invalid(
                    "激活码绑定的是另一台设备（${payload.machine}），本机机器码为 " +
                        "${if (local.isEmpty()) "未知" else local}。请把本机机器码发给授权方重新签发。",
                )
            }
        }
        if (payload.expiresAt != 0L && nowSecs >= payload.expiresAt) {
            return KeyCheck.Invalid("激活码已过期（${formatDateCn(payload.expiresAt)}）")
        }
        return KeyCheck.Valid(payload)
    }

    /**
     * Pure license/trial decision. Trial start is permanent once seeded (never reset by removing
     * a key); the clock is clamped to `max(now, lastSeen)` so winding the system clock back
     * neither extends the trial nor revives an expired key.
     */
    fun evaluate(
        key: String?,
        machineCode: String,
        nowMs: Long,
        storedTrialStartMs: Long,
        storedLastSeenMs: Long,
    ): Evaluation {
        val effectiveNow = maxOf(nowMs, storedLastSeenMs)
        var activated = false
        var plan = ""
        var expiresAt = 0L
        var reference = ""
        var boundMachine = ""
        var keyError: String? = null
        if (!key.isNullOrBlank()) {
            when (val r = checkKey(key, machineCode, effectiveNow / 1000)) {
                is KeyCheck.Valid -> {
                    activated = true
                    plan = r.payload.plan
                    expiresAt = r.payload.expiresAt
                    reference = r.payload.reference
                    boundMachine = r.payload.machine
                }
                is KeyCheck.Invalid -> keyError = r.message
            }
        }
        var trialStart = storedTrialStartMs
        if (trialStart <= 0L || trialStart > effectiveNow) trialStart = effectiveNow
        val trialEndsAt = trialStart + TRIAL_DAYS * DAY_MS
        val trialActive = effectiveNow < trialEndsAt
        val daysLeft = if (trialActive) ((trialEndsAt - effectiveNow + DAY_MS - 1) / DAY_MS).toInt() else 0
        val state = when {
            activated -> "activated"
            trialActive -> "trial"
            else -> "expired"
        }
        return Evaluation(
            activated = activated,
            plan = plan,
            expiresAt = expiresAt,
            reference = reference,
            boundMachine = boundMachine,
            keyError = keyError,
            trialStartMs = trialStart,
            lastSeenMs = effectiveNow,
            trialEndsAtMs = trialEndsAt,
            trialDaysLeft = if (activated) 0 else daysLeft,
            state = state,
            pro = activated || trialActive,
        )
    }

    fun formatDateCn(unixSecs: Long): String {
        val format = SimpleDateFormat("yyyy-MM-dd", Locale.US)
        format.timeZone = TimeZone.getTimeZone("GMT+8")
        return format.format(Date(unixSecs * 1000))
    }

    /**
     * Extracts the activation key from user input: a bare key or the text of a `.lic` license
     * file produced by LicenseStudio. Lines starting with `#` are comments, blank lines are
     * ignored and remaining lines are joined (so a key wrapped across lines still works).
     */
    fun extractKey(text: String): String =
        text.lineSequence()
            .map { it.trim() }
            .filter { it.isNotEmpty() && !it.startsWith("#") }
            .joinToString("")

    private fun compactBody(key: String): String {
        val clean = extractKey(key).uppercase().filter { it in '0'..'9' || it in 'A'..'Z' }
        return if (clean.startsWith(PREFIX)) clean.substring(PREFIX.length) else clean
    }

    private fun base32Decode(text: String): ByteArray? {
        val out = java.io.ByteArrayOutputStream()
        var acc = 0
        var bits = 0
        for (ch in text) {
            var c = ch
            if (c == 'O') c = '0'
            if (c == 'I' || c == 'L') c = '1'
            val value = if (c.code < 128) ALPHABET_INDEX[c.code] else -1
            if (value < 0) return null
            acc = (acc shl 5) or value
            bits += 5
            if (bits >= 8) {
                bits -= 8
                out.write((acc ushr bits) and 0xFF)
                acc = acc and ((1 shl bits) - 1)
            }
        }
        if (bits > 0 && acc != 0) return null
        return out.toByteArray()
    }

    private fun decodePayload(bytes: ByteArray): LicensePayload? {
        if (bytes.size < PAYLOAD_HEADER || bytes[0].toInt() != 1) return null
        val plan = when (bytes[1].toInt()) {
            0 -> "std"
            else -> return null
        }
        val issuedAt = u32le(bytes, 2)
        val expiresAt = u32le(bytes, 6)
        val machine = if ((10..14).all { bytes[it].toInt() == 0 }) {
            ""
        } else {
            val hex = StringBuilder()
            for (i in 10..14) hex.append(String.format(Locale.US, "%02X", bytes[i]))
            hex.substring(0, 5) + "-" + hex.substring(5, 10)
        }
        val reference = String(bytes, PAYLOAD_HEADER, bytes.size - PAYLOAD_HEADER, Charsets.UTF_8)
        return LicensePayload(1, plan, issuedAt, expiresAt, machine, reference)
    }

    private fun u32le(bytes: ByteArray, offset: Int): Long {
        var value = 0L
        for (i in 0 until 4) value = value or ((bytes[offset + i].toLong() and 0xFF) shl (8 * i))
        return value
    }

    private fun hexToBytes(text: String): ByteArray =
        ByteArray(text.length / 2) { i -> text.substring(i * 2, i * 2 + 2).toInt(16).toByte() }
}
