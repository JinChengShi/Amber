//! Shared primitives for the local encrypted-audio decoders: AES-128-ECB, PKCS#7 and the
//! Kugou-flavoured MD5 digest. All decode work happens locally on the user's own files.

use aes::cipher::{BlockDecrypt, KeyInit};
use aes::Aes128;
use md5::{Digest, Md5};

/// Decrypts an AES-128-ECB buffer (multiple of 16 bytes). Padding is left in place.
pub fn aes128_ecb_decrypt(data: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String> {
    if data.is_empty() || data.len() % 16 != 0 {
        return Err("AES 数据长度不是 16 字节的整数倍".into());
    }
    let cipher = Aes128::new_from_slice(key).map_err(|e| format!("AES 密钥无效：{e}"))?;
    let mut out = data.to_vec();
    for chunk in out.chunks_exact_mut(16) {
        let block = aes::cipher::generic_array::GenericArray::from_mut_slice(chunk);
        cipher.decrypt_block(block);
    }
    Ok(out)
}

/// Strips PKCS#7 padding (block size 16). Returns an error on malformed padding.
pub fn pkcs7_unpad(data: &[u8]) -> Result<Vec<u8>, String> {
    let Some(&pad) = data.last() else {
        return Err("AES 明文为空".into());
    };
    let pad = pad as usize;
    if pad == 0 || pad > 16 || pad > data.len() {
        return Err("AES 填充无效".into());
    }
    if !data[data.len() - pad..].iter().all(|&b| b as usize == pad) {
        return Err("AES 填充校验失败".into());
    }
    Ok(data[..data.len() - pad].to_vec())
}

/// Kugou's MD5 wrapper used by KGM v3 key derivation: instead of digest order, the last pair
/// comes first (each 2-byte pair reversed).
pub fn kugou_md5(input: &[u8]) -> [u8; 16] {
    let digest = Md5::digest(input);
    let mut out = [0u8; 16];
    let mut i = 0;
    while i < 16 {
        out[i] = digest[14 - i];
        out[i + 1] = digest[15 - i];
        i += 2;
    }
    out
}

/// AES-128-CBC decryption without padding, in place. `iv` is the IV for the first block.
pub fn aes128_cbc_decrypt_in_place(data: &mut [u8], key: &[u8; 16], iv: &[u8; 16]) -> Result<(), String> {
    if data.len() % 16 != 0 {
        return Err("AES-CBC 数据长度不是 16 字节的整数倍".into());
    }
    let cipher = Aes128::new_from_slice(key).map_err(|e| format!("AES 密钥无效：{e}"))?;
    let mut prev = *iv;
    for chunk in data.chunks_exact_mut(16) {
        let mut cipher_block = [0u8; 16];
        cipher_block.copy_from_slice(chunk);
        let block = aes::cipher::generic_array::GenericArray::from_mut_slice(chunk);
        cipher.decrypt_block(block);
        for i in 0..16 {
            chunk[i] ^= prev[i];
        }
        prev = cipher_block;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpad_round_trip_basic() {
        let mut data = vec![7u8; 9];
        data.extend_from_slice(&[7u8; 7]);
        assert_eq!(pkcs7_unpad(&data).unwrap(), vec![7u8; 9]);
        assert!(pkcs7_unpad(&[1, 2, 3]).is_err());
    }

    #[test]
    fn kugou_md5_pair_order() {
        let d = kugou_md5(b"");
        // RFC 1321 MD5("") = d41d8cd98f00b204e9800998ecf8427e
        let raw = Md5::digest(b"");
        assert_eq!(d[0], raw[14]);
        assert_eq!(d[1], raw[15]);
        assert_eq!(d[14], raw[0]);
        assert_eq!(d[15], raw[1]);
    }
}
