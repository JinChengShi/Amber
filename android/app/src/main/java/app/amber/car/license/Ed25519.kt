package app.amber.car.license

import java.math.BigInteger
import java.security.MessageDigest

/**
 * Pure-Kotlin Ed25519 signature verification (RFC 8032), used to check offline license keys.
 *
 * Android only exposes Ed25519 through JCA on API 33+, while Amber supports API 26+, so the
 * curve arithmetic lives here instead of pulling in BouncyCastle. Only verification is needed
 * on the device: the signing key never leaves LicenseStudio.
 */
internal object Ed25519 {
    private val P: BigInteger = BigInteger.ONE.shiftLeft(255).subtract(BigInteger.valueOf(19))
    private val L: BigInteger = BigInteger.ONE.shiftLeft(252)
        .add(BigInteger("27742317777372353535851937790883648493"))
    private val D: BigInteger =
        BigInteger.valueOf(-121665).multiply(BigInteger.valueOf(121666).modInverse(P)).mod(P)
    private val D2: BigInteger = D.shiftLeft(1).mod(P)
    private val SQRT_M1: BigInteger = BigInteger.valueOf(2).modPow(P.subtract(BigInteger.ONE).shiftRight(2), P)
    private val TWO: BigInteger = BigInteger.valueOf(2)

    /** Extended twisted-Edwards coordinates: x = X/Z, y = Y/Z, x*y = T/Z. */
    private class Point(val x: BigInteger, val y: BigInteger, val z: BigInteger, val t: BigInteger)

    private val IDENTITY = Point(BigInteger.ZERO, BigInteger.ONE, BigInteger.ONE, BigInteger.ZERO)
    private val BASE: Point = decodePoint(hex("58" + "66".repeat(31))) ?: error("invalid Ed25519 base point")

    fun verify(pubkey: ByteArray, message: ByteArray, signature: ByteArray): Boolean {
        if (pubkey.size != 32 || signature.size != 64) return false
        val a = decodePoint(pubkey) ?: return false
        val r = decodePoint(signature.copyOfRange(0, 32)) ?: return false
        val s = littleEndian(signature.copyOfRange(32, 64))
        if (s >= L) return false
        val h = MessageDigest.getInstance("SHA-512").apply {
            update(signature, 0, 32)
            update(pubkey)
            update(message)
        }.digest()
        val k = littleEndian(h).mod(L)
        val lhs = multiply(BASE, s)
        val rhs = add(r, multiply(a, k))
        return samePoint(lhs, rhs)
    }

    private fun hex(text: String): ByteArray =
        ByteArray(text.length / 2) { i -> text.substring(i * 2, i * 2 + 2).toInt(16).toByte() }

    private fun littleEndian(bytes: ByteArray): BigInteger {
        val reversed = bytes.reversedArray()
        return BigInteger(1, reversed)
    }

    private fun decodePoint(bytes: ByteArray): Point? {
        if (bytes.size != 32) return null
        val copy = bytes.copyOf()
        val sign = (copy[31].toInt() ushr 7) and 1
        copy[31] = (copy[31].toInt() and 0x7f).toByte()
        val y = littleEndian(copy)
        if (y >= P) return null
        val y2 = y.multiply(y).mod(P)
        val u = y2.subtract(BigInteger.ONE).mod(P)
        val v = D.multiply(y2).add(BigInteger.ONE).mod(P)
        val x2 = u.multiply(v.modInverse(P)).mod(P)
        var x = x2.modPow(P.add(BigInteger.valueOf(3)).shiftRight(3), P)
        if (x.multiply(x).mod(P) != x2) x = x.multiply(SQRT_M1).mod(P)
        if (x.multiply(x).mod(P) != x2) return null
        if (x.signum() == 0 && sign == 1) return null
        if (x.testBit(0) != (sign == 1)) x = P.subtract(x).mod(P)
        return Point(x, y, BigInteger.ONE, x.multiply(y).mod(P))
    }

    private fun add(p: Point, q: Point): Point {
        val a = p.y.subtract(p.x).multiply(q.y.subtract(q.x)).mod(P)
        val b = p.y.add(p.x).multiply(q.y.add(q.x)).mod(P)
        val c = p.t.multiply(D2).multiply(q.t).mod(P)
        val d = p.z.multiply(TWO).multiply(q.z).mod(P)
        val e = b.subtract(a).mod(P)
        val f = d.subtract(c).mod(P)
        val g = d.add(c).mod(P)
        val h = b.add(a).mod(P)
        return Point(e.multiply(f).mod(P), g.multiply(h).mod(P), f.multiply(g).mod(P), e.multiply(h).mod(P))
    }

    private fun double(p: Point): Point {
        val a = p.x.multiply(p.x).mod(P)
        val b = p.y.multiply(p.y).mod(P)
        val c = p.z.multiply(p.z).shiftLeft(1).mod(P)
        val h = a.add(b).mod(P)
        val xy = p.x.add(p.y)
        val e = h.subtract(xy.multiply(xy)).mod(P)
        val g = a.subtract(b).mod(P)
        val f = c.add(g).mod(P)
        return Point(e.multiply(f).mod(P), g.multiply(h).mod(P), f.multiply(g).mod(P), e.multiply(h).mod(P))
    }

    private fun multiply(p: Point, scalar: BigInteger): Point {
        var result = IDENTITY
        var base = p
        for (i in 0 until scalar.bitLength()) {
            if (scalar.testBit(i)) result = add(result, base)
            base = double(base)
        }
        return result
    }

    private fun samePoint(p: Point, q: Point): Boolean =
        p.x.multiply(q.z).mod(P) == q.x.multiply(p.z).mod(P) &&
            p.y.multiply(q.z).mod(P) == q.y.multiply(p.z).mod(P)
}
