//! Offline license keys for the paid ("专业版") feature set.
//!
//! A license key is a compact binary payload followed by a 64-byte Ed25519 signature, both
//! Crockford-base32 encoded and grouped with dashes for easy copy/paste:
//!
//! ```text
//! AMBER-XXXX-XXXX-...   (about 130–160 characters, paste-only)
//! ```
//!
//! The app embeds only the public key (`LICENSE_PUBKEY`); the matching seed lives outside the
//! repository and is used by `tools/amber-keygen` to issue keys for buyers. Verification is
//! fully offline — a key cannot be forged without the seed. Like any client-side check a
//! determined user could patch the binary, so this is an honest-customer gate, not DRM.
//!
//! Every installation gets a full-featured trial (`TRIAL_DAYS`); afterwards the Pro features
//! listed in [`Feature`] require an activated key. Free features keep working forever.

use chrono::{FixedOffset, TimeZone};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

use crate::db::{now_ms, Db};

/// Ed25519 public key that verifies license keys (32 bytes, printed by `amber-keygen init`).
pub const LICENSE_PUBKEY: [u8; 32] = [
    0x19, 0x69, 0xbc, 0xfb, 0xd2, 0x4c, 0xed, 0x65,
    0xae, 0xfa, 0xb1, 0x4a, 0xcc, 0xe7, 0x1d, 0x7d,
    0x1d, 0xe6, 0x8a, 0x1d, 0x1e, 0x3c, 0xa0, 0xd9,
    0xd1, 0x0c, 0x3e, 0x97, 0xc8, 0x56, 0x83, 0xc9,
];

pub const PLAN_STD: &str = "std";
/// Human-readable name of the paid edition.
pub const PLAN_LABEL: &str = "专业版";
/// Days of full Pro access granted per installation before a key is required.
pub const TRIAL_DAYS: i64 = 7;
/// Upper bound (in UTF-8 bytes) of the free-form reference stored in a key.
pub const MAX_REF_BYTES: usize = 16;

const PAYLOAD_VERSION: u8 = 1;
/// version + plan + issued_at + expires_at + machine (5 bytes).
const PAYLOAD_HEADER: usize = 15;
/// Length in bytes of the Ed25519 signature appended to every key.
pub const SIG_LEN: usize = 64;
const SIGN_CONTEXT: &[u8] = b"amber-license-v1\n";

const KEY_SETTING: &str = "license_key";
const TRIAL_SETTING: &str = "license_trial_start";
const SEEN_SETTING: &str = "license_last_seen";

const DAY_MS: i64 = 86_400_000;

// ---------------------------------------------------------------------------- trial anchor
//
// The trial used to be tracked only in the app database (`license_trial_start`), so deleting
// `amber.db` restarted the 7-day trial. The same clock is now mirrored to a few places outside
// the data directory (files under APPDATA / LOCALAPPDATA / the home directory and, on Windows,
// `HKCU\Software\Amber`), signed with an HMAC so casual text edits are rejected. The earliest
// valid start wins and every copy is healed on each status check; deleting the database alone
// no longer resets anything. This is still an honest-customer gate: the source is public, so a
// determined user who clears every location (or patches the binary) can still bypass it.

const ANCHOR_MAGIC: &str = "AMBER-TRIAL-1";
/// Not a cryptographic secret (the app is open source); it only stops casual edits of the text.
const ANCHOR_KEY: &[u8] = b"amber-trial-anchor-v1:5a1f0c93d7b24e68b0c4";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Anchor {
    trial_start: i64,
    last_seen: i64,
}

fn anchor_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn anchor_mac(trial_start: i64, last_seen: i64) -> String {
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, ANCHOR_KEY);
    let tag = ring::hmac::sign(&key, format!("amber-trial-v1|{trial_start}|{last_seen}").as_bytes());
    anchor_hex(&tag.as_ref()[..16])
}

fn encode_anchor(a: Anchor) -> String {
    format!("{ANCHOR_MAGIC}|{}|{}|{}", a.trial_start, a.last_seen, anchor_mac(a.trial_start, a.last_seen))
}

fn decode_anchor(text: &str) -> Option<Anchor> {
    let mut parts = text.trim().split('|');
    if parts.next()? != ANCHOR_MAGIC {
        return None;
    }
    let trial_start: i64 = parts.next()?.parse().ok()?;
    let last_seen: i64 = parts.next()?.parse().ok()?;
    let mac = parts.next()?;
    if parts.next().is_some() || trial_start <= 0 || last_seen <= 0 {
        return None;
    }
    let expect = anchor_mac(trial_start, last_seen);
    if mac.len() != expect.len() {
        return None;
    }
    let mut diff = 0u8;
    for (a, b) in mac.bytes().zip(expect.bytes()) {
        diff |= a ^ b;
    }
    if diff != 0 {
        return None;
    }
    Some(Anchor { trial_start, last_seen })
}

#[cfg(windows)]
mod reg_anchor {
    const SUBKEY: &str = r"Software\Amber";
    const VALUE: &str = "TrialAnchor";

    pub fn read() -> Option<String> {
        use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
        use winreg::RegKey;
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(SUBKEY, KEY_READ).ok()?.get_value(VALUE).ok()
    }

    pub fn write(text: &str) {
        use winreg::enums::HKEY_CURRENT_USER;
        use winreg::RegKey;
        if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(SUBKEY) {
            let _ = key.set_value(VALUE, &text);
        }
    }
}

/// Where the trial anchor is mirrored. Empty (`disabled`) in unit tests that only exercise
/// the database logic.
struct AnchorStore {
    files: Vec<PathBuf>,
    registry: bool,
}

impl AnchorStore {
    #[cfg(test)]
    fn disabled() -> Self {
        Self { files: Vec::new(), registry: false }
    }

    /// Real locations, deliberately outside the app data directory so that deleting
    /// `amber.db` (or the whole `app.amber.player` folder) does not reset the trial.
    fn system(db: &Db) -> Self {
        let mut files: Vec<PathBuf> = Vec::new();
        #[cfg(target_os = "windows")]
        {
            if let Some(dir) = std::env::var_os("APPDATA") {
                files.push(PathBuf::from(dir).join("Amber").join(".trial-anchor"));
            }
            if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
                files.push(PathBuf::from(dir).join("Amber").join(".trial-anchor"));
            }
            if let Some(dir) = std::env::var_os("USERPROFILE") {
                files.push(PathBuf::from(dir).join(".amber-trial-anchor"));
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let home = PathBuf::from(home);
                files.push(home.join("Library/Application Support/Amber/.trial-anchor"));
                files.push(home.join("Library/Caches/Amber/.trial-anchor"));
                files.push(home.join(".amber-trial-anchor"));
            }
        }
        if files.is_empty() {
            if let Some(parent) = db.data_dir.parent() {
                files.push(parent.join("Amber").join(".trial-anchor"));
            }
            if let Some(home) = std::env::var_os("HOME") {
                files.push(PathBuf::from(home).join(".amber-trial-anchor"));
            }
        }
        Self { files, registry: cfg!(windows) }
    }

    fn read_all(&self) -> Vec<Anchor> {
        let mut out = Vec::new();
        for path in &self.files {
            if let Some(a) = std::fs::read_to_string(path).ok().as_deref().and_then(decode_anchor) {
                out.push(a);
            }
        }
        if self.registry {
            #[cfg(windows)]
            if let Some(a) = reg_anchor::read().as_deref().and_then(decode_anchor) {
                out.push(a);
            }
        }
        out
    }

    /// Writes every copy that is missing, unreadable or different from `target`.
    fn ensure(&self, target: Anchor) {
        let text = encode_anchor(target);
        for path in &self.files {
            let current = std::fs::read_to_string(path).ok().as_deref().and_then(decode_anchor);
            if current == Some(target) {
                continue;
            }
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(path, &text);
        }
        if self.registry {
            #[cfg(windows)]
            {
                let current = reg_anchor::read().as_deref().and_then(decode_anchor);
                if current != Some(target) {
                    reg_anchor::write(&text);
                }
            }
        }
    }
}

/// Writes the trial anchor immediately (used by tests and by tooling that wants to seed state
/// before the first status call).
#[allow(dead_code)]
fn seed_anchor_file(path: &Path, a: Anchor) {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, encode_anchor(a));
}

/// Decoded contents of a signed license key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LicensePayload {
    pub version: u8,
    /// Currently only [`PLAN_STD`].
    pub plan: String,
    /// Issue time (unix seconds).
    pub issued_at: i64,
    /// Expiry (unix seconds); 0 means perpetual.
    pub expires_at: i64,
    /// Bound machine code (`XXXXX-XXXXX`) or empty when the key is not device-bound.
    pub machine: String,
    /// Free-form note for the seller (order id / buyer handle), truncated to 16 bytes.
    pub reference: String,
}

/// Effective license state of this installation, as shown in 设置 → 授权激活.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseStatus {
    /// `activated` | `trial` | `expired`
    pub state: String,
    /// True while Pro features are usable (activated or still in trial).
    pub pro: bool,
    pub activated: bool,
    /// Plan id (`std`); empty when not activated.
    pub plan: String,
    /// Expiry in unix milliseconds; 0 means perpetual (or not activated).
    pub expires_at: i64,
    pub reference: String,
    /// Machine code the active key is bound to, or empty.
    pub bound_machine: String,
    /// This computer's machine code.
    pub machine_code: String,
    /// Whole days left in the trial (0 once it has ended or when activated).
    pub trial_days_left: i64,
    pub trial_ends_at: i64,
    /// Why a stored key was rejected (expired, bound to another machine, …), if any.
    pub key_error: String,
}

/// Capabilities that require an activated license (or an active trial).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    AudioExport,
    TagWrite,
    OnlineLyrics,
    OnlineImages,
    PlaylistIo,
    UnlockExport,
}

impl Feature {
    pub fn label(self) -> &'static str {
        match self {
            Feature::AudioExport => "音频转码与批量导出",
            Feature::TagWrite => "批量标签编辑",
            Feature::OnlineLyrics => "在线歌词",
            Feature::OnlineImages => "在线搜索专辑 / 艺人图片",
            Feature::PlaylistIo => "歌单导入与导出",
            Feature::UnlockExport => "加密音乐解锁与导出",
        }
    }
}

// ---------------------------------------------------------------------------- dates

/// Formats unix seconds as `YYYY-MM-DD` in China Standard Time (UTC+8).
pub fn format_date_cn(unix_secs: i64) -> String {
    let tz = FixedOffset::east_opt(8 * 3600).expect("valid offset");
    match tz.timestamp_opt(unix_secs, 0).single() {
        Some(dt) => dt.format("%Y-%m-%d").to_string(),
        None => String::new(),
    }
}

// ---------------------------------------------------------------------------- machine code

fn machine_code_from_bytes(bytes: &[u8; 5]) -> String {
    let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
    format!("{}-{}", &hex[..5], &hex[5..])
}

/// Normalises user input (`abcde12345`, `ABCDE-12345`, with spaces…) into `XXXXX-XXXXX`,
/// or `None` when it is not ten hex digits. Machine codes are hex, so only `0-9A-F` are kept.
pub fn normalize_machine_code(input: &str) -> Option<String> {
    let hex: String = input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    if hex.len() != 10 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!("{}-{}", &hex[..5], &hex[5..]))
}

fn machine_code_bytes(code: &str) -> Option<[u8; 5]> {
    let norm = normalize_machine_code(code)?;
    let hex: String = norm.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    let mut out = [0u8; 5];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Derives the short, stable machine code shown to the user from a raw hardware fingerprint
/// (Windows `MachineGuid`, macOS `IOPlatformUUID`, …). Only a salted hash prefix is exposed,
/// so the code cannot be reversed into the raw identifier.
pub fn machine_code(fingerprint: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"amber-machine-v1:");
    h.update(fingerprint.trim().as_bytes());
    let digest = h.finalize();
    let mut five = [0u8; 5];
    five.copy_from_slice(&digest[..5]);
    machine_code_from_bytes(&five)
}

// ---------------------------------------------------------------------------- base32 (Crockford)

const B32_ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

/// Crockford base32: no padding, no `I L O U`, so keys survive being read aloud or retyped.
pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8 + 4) / 5);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for &b in data {
        acc = (acc << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32_ALPHABET[((acc >> bits) & 31) as usize] as char);
        }
        acc &= (1u32 << bits) - 1;
    }
    if bits > 0 {
        out.push(B32_ALPHABET[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// Decodes Crockford base32, tolerating dashes, whitespace, lowercase and `I/L`→1, `O`→0.
pub fn base32_decode(text: &str) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 5 / 8);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for ch in text.chars() {
        if ch == '-' || ch.is_whitespace() {
            continue;
        }
        let c = ch.to_ascii_uppercase();
        let v: u32 = match c {
            '0' | 'O' => 0,
            '1' | 'I' | 'L' => 1,
            '2'..='9' => c as u32 - '0' as u32,
            'A'..='Z' => match B32_ALPHABET.iter().position(|&b| b as char == c) {
                Some(i) => i as u32,
                None => return Err("激活码包含无效字符".into()),
            },
            _ => return Err("激活码包含无效字符".into()),
        };
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xFF) as u8);
            acc &= (1u32 << bits) - 1;
        }
    }
    if bits > 0 && acc != 0 {
        return Err("激活码格式不正确".into());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------- payload

/// Serialises a payload into its compact binary form (15-byte header + UTF-8 reference).
pub fn encode_payload(p: &LicensePayload) -> Result<Vec<u8>, String> {
    if p.version != PAYLOAD_VERSION {
        return Err("不支持的授权版本".into());
    }
    let plan_code: u8 = match p.plan.as_str() {
        PLAN_STD => 0,
        other => return Err(format!("未知的授权类型：{other}")),
    };
    let iat = u32::try_from(p.issued_at).map_err(|_| "签发时间超出范围".to_string())?;
    let exp = u32::try_from(p.expires_at).map_err(|_| "到期时间超出范围".to_string())?;
    let mid = if p.machine.trim().is_empty() {
        [0u8; 5]
    } else {
        machine_code_bytes(&p.machine).ok_or_else(|| "绑定机器码格式不正确（应为 XXXXX-XXXXX）".to_string())?
    };
    let mut r = p.reference.trim().as_bytes().to_vec();
    if r.len() > MAX_REF_BYTES {
        let mut cut = MAX_REF_BYTES;
        while cut > 0 && !p.reference.trim().is_char_boundary(cut) {
            cut -= 1;
        }
        r.truncate(cut);
    }
    let mut out = Vec::with_capacity(PAYLOAD_HEADER + r.len());
    out.push(PAYLOAD_VERSION);
    out.push(plan_code);
    out.extend_from_slice(&iat.to_le_bytes());
    out.extend_from_slice(&exp.to_le_bytes());
    out.extend_from_slice(&mid);
    out.extend_from_slice(&r);
    Ok(out)
}

/// Inverse of [`encode_payload`]; does not verify the signature (see [`verify_key`]).
pub fn decode_payload(bytes: &[u8]) -> Result<LicensePayload, String> {
    if bytes.len() < PAYLOAD_HEADER {
        return Err("激活码格式不正确（长度不足）".into());
    }
    if bytes[0] != PAYLOAD_VERSION {
        return Err(format!("不支持的激活码版本（{}）", bytes[0]));
    }
    let plan = match bytes[1] {
        0 => PLAN_STD.to_string(),
        other => return Err(format!("未知的授权类型（{other}）")),
    };
    let iat = u32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]) as i64;
    let exp = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as i64;
    let mut mid = [0u8; 5];
    mid.copy_from_slice(&bytes[10..15]);
    let machine = if mid == [0u8; 5] { String::new() } else { machine_code_from_bytes(&mid) };
    let reference = std::str::from_utf8(&bytes[PAYLOAD_HEADER..])
        .map_err(|_| "激活码备注编码无效".to_string())?
        .to_string();
    Ok(LicensePayload { version: PAYLOAD_VERSION, plan, issued_at: iat, expires_at: exp, machine, reference })
}

/// Bytes that are actually signed: a version tag plus the encoded payload.
pub fn signing_message(payload_bytes: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(SIGN_CONTEXT.len() + payload_bytes.len());
    msg.extend_from_slice(SIGN_CONTEXT);
    msg.extend_from_slice(payload_bytes);
    msg
}

// ---------------------------------------------------------------------------- key text

/// Builds the pasteable key text from payload bytes and the 64-byte Ed25519 signature.
pub fn encode_key(payload_bytes: &[u8], sig: &[u8; SIG_LEN]) -> String {
    let mut all = Vec::with_capacity(payload_bytes.len() + SIG_LEN);
    all.extend_from_slice(payload_bytes);
    all.extend_from_slice(sig);
    let text = base32_encode(&all);
    let mut out = String::with_capacity(text.len() + text.len() / 4 + 8);
    out.push_str("AMBER-");
    for (i, chunk) in text.as_bytes().chunks(4).enumerate() {
        if i > 0 {
            out.push('-');
        }
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
    }
    out
}

/// Extracts the activation key from user input: a bare key or the text of a `.lic` license file
/// (lines starting with `#` are comments, blank lines are ignored, wrapped lines are joined).
pub fn extract_key(text: &str) -> String {
    text.lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("")
}

/// Strips the `AMBER` prefix, separators and whitespace, returning the base32 body.
fn compact_key_body(key: &str) -> String {
    let clean: String = extract_key(key)
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    match clean.strip_prefix("AMBER") {
        Some(rest) => rest.to_string(),
        None => clean,
    }
}

/// Splits key text into payload bytes and the trailing 64-byte signature.
pub fn decode_key(key: &str) -> Result<(Vec<u8>, [u8; SIG_LEN]), String> {
    let body = compact_key_body(key);
    if body.is_empty() {
        return Err("请输入激活码".into());
    }
    let raw = base32_decode(&body)?;
    if raw.len() < PAYLOAD_HEADER + SIG_LEN {
        return Err("激活码格式不正确（长度不足）".into());
    }
    let split = raw.len() - SIG_LEN;
    let (payload, sig_slice) = raw.split_at(split);
    let mut sig = [0u8; SIG_LEN];
    sig.copy_from_slice(sig_slice);
    Ok((payload.to_vec(), sig))
}

// ---------------------------------------------------------------------------- verification

fn verify_payload(
    pubkey: &[u8; 32],
    payload_bytes: &[u8],
    sig: &[u8; SIG_LEN],
    local_machine_code: &str,
    now_secs: i64,
) -> Result<LicensePayload, String> {
    let msg = signing_message(payload_bytes);
    UnparsedPublicKey::new(&ED25519, pubkey)
        .verify(&msg, sig)
        .map_err(|_| "激活码无效：签名校验失败，请确认复制了完整的激活码".to_string())?;
    let payload = decode_payload(payload_bytes)?;
    if !payload.machine.is_empty() {
        let local = normalize_machine_code(local_machine_code).unwrap_or_default();
        if local.is_empty() || local != payload.machine {
            return Err(format!(
                "激活码绑定的是另一台设备（{}），本机机器码为 {}。请把本机机器码发给客服重新签发。",
                payload.machine,
                if local.is_empty() { "未知".into() } else { local }
            ));
        }
    }
    if payload.expires_at != 0 && now_secs >= payload.expires_at {
        return Err(format!("激活码已过期（{}）", format_date_cn(payload.expires_at)));
    }
    Ok(payload)
}

/// Verifies a key against the bundled public key.
pub fn verify_key(key: &str, local_machine_code: &str, now_secs: i64) -> Result<LicensePayload, String> {
    verify_key_with(&LICENSE_PUBKEY, key, local_machine_code, now_secs)
}

/// Same as [`verify_key`] but with an explicit public key (used by tests and `amber-keygen inspect`).
pub fn verify_key_with(
    pubkey: &[u8; 32],
    key: &str,
    local_machine_code: &str,
    now_secs: i64,
) -> Result<LicensePayload, String> {
    let (payload_bytes, sig) = decode_key(key)?;
    verify_payload(pubkey, &payload_bytes, &sig, local_machine_code, now_secs)
}

// ---------------------------------------------------------------------------- persisted state

fn read_setting(db: &Db, key: &str) -> Option<String> {
    db.get_setting(key).ok().flatten().filter(|v| !v.trim().is_empty())
}

/// Computes the license state for this installation and persists the trial start / monotonic
/// "last seen" clock (so winding the system clock back neither extends the trial nor revives an
/// expired key, and deleting the database does not restart the trial). `now_ms` is unix
/// milliseconds.
pub fn status(db: &Db, machine_code: &str, now_ms: i64) -> LicenseStatus {
    status_full(&LICENSE_PUBKEY, db, machine_code, now_ms, &AnchorStore::system(db))
}

#[cfg(test)]
fn status_with(pubkey: &[u8; 32], db: &Db, machine_code: &str, now_ms: i64) -> LicenseStatus {
    status_full(pubkey, db, machine_code, now_ms, &AnchorStore::disabled())
}

fn status_full(
    pubkey: &[u8; 32],
    db: &Db,
    machine_code: &str,
    now_ms: i64,
    anchors: &AnchorStore,
) -> LicenseStatus {
    let mc = normalize_machine_code(machine_code).unwrap_or_else(|| machine_code.trim().to_ascii_uppercase());

    // Monotonic high-water mark of the wall clock, taken from the database *and* every anchor
    // copy: deleting the database must not let the clock (and with it the trial) go back.
    let db_seen = read_setting(db, SEEN_SETTING).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let db_trial = read_setting(db, TRIAL_SETTING).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let stored = anchors.read_all();
    let mut last_seen = db_seen;
    for a in &stored {
        last_seen = last_seen.max(a.last_seen);
    }
    let effective_now = now_ms.max(last_seen);
    if effective_now != db_seen {
        let _ = db.set_setting(SEEN_SETTING, &effective_now.to_string());
    }

    // Trial starts on the first launch of a licensed build; the earliest recorded start wins
    // (database + anchors). A future-dated value — clock tampering or a crafted copy — is
    // clamped to now instead of extending the trial.
    let mut trial_start = db_trial;
    for a in &stored {
        trial_start = if trial_start <= 0 { a.trial_start } else { trial_start.min(a.trial_start) };
    }
    if trial_start <= 0 || trial_start > effective_now {
        trial_start = effective_now;
    }
    if trial_start != db_trial {
        let _ = db.set_setting(TRIAL_SETTING, &trial_start.to_string());
    }
    anchors.ensure(Anchor { trial_start, last_seen: effective_now });
    let trial_ends_at = trial_start + TRIAL_DAYS * DAY_MS;
    let trial_active = effective_now < trial_ends_at;
    let trial_days_left = if trial_active {
        ((trial_ends_at - effective_now) as f64 / DAY_MS as f64).ceil() as i64
    } else {
        0
    };

    let (activated, plan, expires_at, reference, bound_machine, key_error) = match read_setting(db, KEY_SETTING) {
        Some(key) => match verify_key_with(pubkey, &key, &mc, effective_now / 1000) {
            Ok(p) => (
                true,
                p.plan,
                if p.expires_at > 0 { p.expires_at * 1000 } else { 0 },
                p.reference,
                p.machine,
                String::new(),
            ),
            Err(e) => (false, String::new(), 0, String::new(), String::new(), e),
        },
        None => (false, String::new(), 0, String::new(), String::new(), String::new()),
    };

    let state = if activated {
        "activated"
    } else if trial_active {
        "trial"
    } else {
        "expired"
    };
    LicenseStatus {
        state: state.to_string(),
        pro: activated || trial_active,
        activated,
        plan,
        expires_at,
        reference,
        bound_machine,
        machine_code: mc,
        trial_days_left: if activated { 0 } else { trial_days_left.max(0) },
        trial_ends_at,
        key_error,
    }
}

/// Verifies and stores a key. Returns the refreshed status or a user-facing error message.
pub fn activate(db: &Db, key: &str, machine_code: &str, now_ms: i64) -> Result<LicenseStatus, String> {
    activate_full(&LICENSE_PUBKEY, db, key, machine_code, now_ms, &AnchorStore::system(db))
}

#[cfg(test)]
fn activate_with(pubkey: &[u8; 32], db: &Db, key: &str, machine_code: &str, now_ms: i64) -> Result<LicenseStatus, String> {
    activate_full(pubkey, db, key, machine_code, now_ms, &AnchorStore::disabled())
}

fn activate_full(
    pubkey: &[u8; 32],
    db: &Db,
    key: &str,
    machine_code: &str,
    now_ms: i64,
    anchors: &AnchorStore,
) -> Result<LicenseStatus, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("请输入激活码".into());
    }
    // Ensure the monotonic clock mark is up to date before validating the expiry.
    let _ = status_full(pubkey, db, machine_code, now_ms, anchors);
    let effective_now = read_setting(db, SEEN_SETTING).and_then(|v| v.parse::<i64>().ok()).unwrap_or(now_ms);
    let mc = normalize_machine_code(machine_code).unwrap_or_default();
    verify_key_with(pubkey, key, &mc, effective_now / 1000)?;
    db.set_setting(KEY_SETTING, key).map_err(|e| format!("无法保存激活码：{e}"))?;
    Ok(status_full(pubkey, db, machine_code, now_ms, anchors))
}

/// Removes the stored key from this computer (used before moving to a new PC).
pub fn remove(db: &Db, machine_code: &str, now_ms: i64) -> LicenseStatus {
    remove_full(&LICENSE_PUBKEY, db, machine_code, now_ms, &AnchorStore::system(db))
}

#[cfg(test)]
fn remove_with(pubkey: &[u8; 32], db: &Db, machine_code: &str, now_ms: i64) -> LicenseStatus {
    remove_full(pubkey, db, machine_code, now_ms, &AnchorStore::disabled())
}

fn remove_full(
    pubkey: &[u8; 32],
    db: &Db,
    machine_code: &str,
    now_ms: i64,
    anchors: &AnchorStore,
) -> LicenseStatus {
    let _ = db.set_setting(KEY_SETTING, "");
    status_full(pubkey, db, machine_code, now_ms, anchors)
}

/// Whether a Pro feature may be used right now.
pub fn feature_unlocked(st: &LicenseStatus, _feature: Feature) -> bool {
    st.pro
}

/// Gate for Tauri commands: `Ok(())` while Pro is active (activated or in trial).
pub fn require(db: &Db, machine_code: &str, feature: Feature) -> Result<(), String> {
    require_inner(&LICENSE_PUBKEY, db, machine_code, feature, &AnchorStore::system(db))
}

/// Whether `feature` is usable on this machine right now (activated or inside the trial).
/// For callers that degrade gracefully instead of returning an error (online lookups).
pub fn feature_allowed(db: &Db, machine_code: &str, feature: Feature) -> bool {
    let st = status(db, machine_code, now_ms());
    feature_unlocked(&st, feature)
}

#[cfg(test)]
fn require_with(pubkey: &[u8; 32], db: &Db, machine_code: &str, feature: Feature) -> Result<(), String> {
    require_inner(pubkey, db, machine_code, feature, &AnchorStore::disabled())
}

fn require_inner(
    pubkey: &[u8; 32],
    db: &Db,
    machine_code: &str,
    feature: Feature,
    anchors: &AnchorStore,
) -> Result<(), String> {
    let st = status_full(pubkey, db, machine_code, now_ms(), anchors);
    if feature_unlocked(&st, feature) {
        return Ok(());
    }
    let mut msg = format!(
        "「{}」是{}功能，{}",
        feature.label(),
        PLAN_LABEL,
        if st.state == "expired" { "专业功能试用已结束，当前未激活。" } else { "当前未激活。" }
    );
    if !st.key_error.is_empty() {
        msg.push_str(&format!("（{}）", st.key_error));
    }
    msg.push_str("请到「设置 → 授权激活」输入激活码，未激活不影响播放、歌词与曲库管理。");
    Err(msg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("amber-license-test-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn seed() -> [u8; 32] {
        [7u8; 32]
    }

    fn test_pubkey() -> [u8; 32] {
        let kp = Ed25519KeyPair::from_seed_unchecked(&seed()).unwrap();
        let mut out = [0u8; 32];
        out.copy_from_slice(kp.public_key().as_ref());
        out
    }

    fn sign_key(payload: &LicensePayload) -> String {
        let kp = Ed25519KeyPair::from_seed_unchecked(&seed()).unwrap();
        let bytes = encode_payload(payload).unwrap();
        let msg = signing_message(&bytes);
        let sig_vec = kp.sign(&msg);
        let mut sig = [0u8; SIG_LEN];
        sig.copy_from_slice(sig_vec.as_ref());
        encode_key(&bytes, &sig)
    }

    fn base_payload() -> LicensePayload {
        LicensePayload {
            version: 1,
            plan: PLAN_STD.into(),
            issued_at: 1_790_000_000,
            expires_at: 0,
            machine: String::new(),
            reference: "tb-123456".into(),
        }
    }

    #[test]
    fn base32_roundtrips_and_rejects_garbage() {
        assert_eq!(base32_encode(b"foo"), "CSQPY");
        for len in 0..48usize {
            let data: Vec<u8> = (0..len).map(|i| (i as u8).wrapping_mul(37).wrapping_add(11)).collect();
            let enc = base32_encode(&data);
            assert_eq!(base32_decode(&enc).unwrap(), data, "len={len}");
        }
        // Tolerates dashes, whitespace, lowercase and the classic I/L/O substitutions.
        assert_eq!(base32_decode("cs-qpy").unwrap(), b"foo");
        assert_eq!(base32_decode("I0").unwrap(), base32_decode("10").unwrap());
        assert!(base32_decode("CSQPY!").is_err());
        assert!(base32_decode("C").is_err());
    }

    #[test]
    fn payload_roundtrip_and_limits() {
        let mut p = base_payload();
        p.machine = "AB12C-DE34F".into();
        p.expires_at = 1_800_000_000;
        p.reference = "订单-9988".into();
        let bytes = encode_payload(&p).unwrap();
        assert_eq!(decode_payload(&bytes).unwrap(), p);

        // Reference is truncated to 16 bytes on a char boundary.
        let mut long = base_payload();
        long.reference = "淘宝订单号202612300001".into();
        let decoded = decode_payload(&encode_payload(&long).unwrap()).unwrap();
        assert!(decoded.reference.len() <= MAX_REF_BYTES);
        assert!("淘宝订单号202612300001".starts_with(&decoded.reference));

        let mut bad = base_payload();
        bad.machine = "not-a-code".into();
        assert!(encode_payload(&bad).is_err());
    }

    #[test]
    fn signed_key_verifies_and_detects_tampering() {
        let pk = test_pubkey();
        let payload = base_payload();
        let key = sign_key(&payload);
        assert!(key.starts_with("AMBER-"));
        assert!(key.len() > 100);

        // Arbitrary separators/lowercase still verify.
        let messy = format!("  {}\n", key.to_lowercase().replace('-', " "));
        let got = verify_key_with(&pk, &messy, "", payload.issued_at + 10).unwrap();
        assert_eq!(got, payload);

        // Same key without the AMBER prefix.
        let bare = key.trim_start_matches("AMBER-");
        assert_eq!(verify_key_with(&pk, bare, "", payload.issued_at).unwrap(), payload);

        // A different public key must reject it.
        let other = [9u8; 32];
        assert!(verify_key_with(&other, &key, "", payload.issued_at).unwrap_err().contains("签名校验失败"));

        // Flipping one payload bit breaks the signature.
        let (mut bytes, sig) = decode_key(&key).unwrap();
        bytes[3] ^= 0x40;
        assert!(verify_key_with(&pk, &encode_key(&bytes, &sig), "", payload.issued_at).is_err());

        // Garbage never panics.
        for junk in ["", "hello", "AMBER-", "AMBER-0000-0000", "激活码：不是码"] {
            assert!(verify_key_with(&pk, junk, "", payload.issued_at).is_err(), "junk={junk}");
        }
    }

    #[test]
    fn license_file_text_is_accepted_as_a_key() {
        let pk = test_pubkey();
        let payload = base_payload();
        let key = sign_key(&payload);
        let file = format!("# Amber 专业版授权文件（离线校验，不联网）\n# 备注：tb-123456\n{key}\n");
        assert_eq!(extract_key(&file), key);
        assert_eq!(verify_key_with(&pk, &file, "", payload.issued_at).unwrap(), payload);
        // Windows CRLF line endings and pasted comment lines do not disturb parsing.
        let crlf = file.replace('\n', "\r\n");
        assert_eq!(verify_key_with(&pk, &crlf, "", payload.issued_at).unwrap(), payload);
        assert_eq!(extract_key("# only comments\n\n"), "");
        assert!(verify_key_with(&pk, "# only comments", "", payload.issued_at).is_err());
    }

    #[test]
    fn expiry_and_machine_binding_are_enforced() {
        let pk = test_pubkey();

        let mut expiring = base_payload();
        expiring.expires_at = 1_790_086_400; // 2026-09-era + 1 day
        let key = sign_key(&expiring);
        assert!(verify_key_with(&pk, &key, "", expiring.expires_at - 1).is_ok());
        let err = verify_key_with(&pk, &key, "", expiring.expires_at).unwrap_err();
        assert!(err.contains("已过期"), "{err}");
        assert!(err.contains(&format_date_cn(expiring.expires_at)), "{err}");

        let mut bound = base_payload();
        bound.machine = "AB12C-DE34F".into();
        let key = sign_key(&bound);
        assert!(verify_key_with(&pk, &key, "ab12cde34f", 1_790_000_000).is_ok());
        assert!(verify_key_with(&pk, &key, "AB12C-DE34F", 1_790_000_000).is_ok());
        let err = verify_key_with(&pk, &key, "00000-00000", 1_790_000_000).unwrap_err();
        assert!(err.contains("另一台设备"), "{err}");
        assert!(verify_key_with(&pk, &key, "", 1_790_000_000).is_err());
    }

    #[test]
    fn machine_code_is_stable_and_normalized() {
        let a = machine_code("win:abc-123");
        let b = machine_code("  win:abc-123  ");
        assert_eq!(a, b);
        assert_ne!(a, machine_code("win:abc-124"));
        assert_eq!(a.len(), 11);
        assert_eq!(&a[5..6], "-");
        assert!(a.chars().filter(|c| *c != '-').all(|c| c.is_ascii_hexdigit()));
        assert_eq!(normalize_machine_code(&a.to_lowercase().replace('-', "")).as_deref(), Some(a.as_str()));
        assert_eq!(normalize_machine_code("12345"), None);
        assert_eq!(normalize_machine_code("Z12345-67890"), None);
    }

    #[test]
    fn trial_then_activation_flow() {
        let dir = temp_dir("flow");
        let db = Db::open(&dir).unwrap();
        let mc = machine_code("test-fingerprint");
        let t0: i64 = 1_790_000_000_000; // ms
        let day = 86_400_000i64;

        // First run starts the trial; every Pro feature works inside the trial.
        let pk = test_pubkey();
        let st = status_with(&pk, &db, &mc, t0);
        assert_eq!(st.state, "trial");
        assert!(st.pro && !st.activated);
        assert_eq!(st.trial_days_left, TRIAL_DAYS);
        assert!(st.key_error.is_empty());
        assert_eq!(st.machine_code, mc);
        for feature in [
            Feature::AudioExport,
            Feature::TagWrite,
            Feature::OnlineLyrics,
            Feature::OnlineImages,
            Feature::PlaylistIo,
            Feature::UnlockExport,
        ] {
            let st = status_with(&pk, &db, &mc, t0 + 1000);
            assert!(feature_unlocked(&st, feature), "{feature:?} must work during the trial");
        }

        // Winding the clock back does not extend the trial.
        let back = status_with(&pk, &db, &mc, t0 - 3 * day);
        assert_eq!(back.state, "trial");
        assert_eq!(back.trial_days_left, TRIAL_DAYS);
        let _ = back;

        // Mid-trial the remaining days count down.
        let mid = status_with(&pk, &db, &mc, t0 + 3 * day + 1000);
        assert_eq!(mid.trial_days_left, 4);

        // Trial over -> Pro features are refused with an actionable message.
        let ended = t0 + TRIAL_DAYS * day;
        let st = status_with(&pk, &db, &mc, ended);
        assert_eq!(st.state, "expired");
        assert!(!st.pro && !st.activated);
        assert_eq!(st.trial_days_left, 0);
        let err = require_with(&pk, &db, &mc, Feature::AudioExport).unwrap_err();
        assert!(err.contains("音频转码与批量导出"), "{err}");
        assert!(err.contains("授权激活"), "{err}");
        for (feature, label) in [
            (Feature::TagWrite, "批量标签编辑"),
            (Feature::OnlineLyrics, "在线歌词"),
            (Feature::OnlineImages, "在线搜索专辑 / 艺人图片"),
            (Feature::PlaylistIo, "歌单导入与导出"),
            (Feature::UnlockExport, "加密音乐解锁与导出"),
        ] {
            let err = require_with(&pk, &db, &mc, feature).unwrap_err();
            assert!(err.contains(label), "{feature:?}: {err}");
            let st = status_with(&pk, &db, &mc, ended);
            assert!(!feature_unlocked(&st, feature), "{feature:?} must be locked after the trial");
        }

        // A key bound to another machine is rejected and never stored.
        let mut other = base_payload();
        other.machine = "11111-22222".into();
        let foreign = sign_key(&other);
        let err = activate_with(&pk, &db, &foreign, &mc, ended).unwrap_err();
        assert!(err.contains("另一台设备"), "{err}");
        let st = status_with(&pk, &db, &mc, ended);
        assert!(!st.pro && !st.activated);
        assert!(st.key_error.is_empty(), "{}", st.key_error);

        // If such a key is already on disk (e.g. the disk was cloned to another PC), the status
        // reports why it was rejected instead of silently ignoring it.
        let _ = db.set_setting(KEY_SETTING, &foreign);
        let st = status_with(&pk, &db, &mc, ended);
        assert!(!st.pro);
        assert!(st.key_error.contains("另一台设备"), "{}", st.key_error);

        // Garbage key: rejected and an existing (valid) key is left untouched.
        let good = sign_key(&base_payload());
        assert!(activate_with(&pk, &db, "AMBER-NOT-A-KEY", &mc, ended).is_err());
        let _ = db.set_setting(KEY_SETTING, &good);

        // Valid unbound key activates and unlocks every Pro feature.
        let st = activate_with(&pk, &db, &good, &mc, ended + 1000).unwrap();
        assert_eq!(st.state, "activated");
        assert!(st.activated && st.pro);
        assert_eq!(st.plan, PLAN_STD);
        assert_eq!(st.reference, "tb-123456");
        assert_eq!(st.expires_at, 0);
        assert!(st.key_error.is_empty());
        assert!(require_with(&pk, &db, &mc, Feature::AudioExport).is_ok());
        assert!(require_with(&pk, &db, &mc, Feature::TagWrite).is_ok());
        assert!(require_with(&pk, &db, &mc, Feature::OnlineLyrics).is_ok());
        assert!(require_with(&pk, &db, &mc, Feature::OnlineImages).is_ok());
        assert!(require_with(&pk, &db, &mc, Feature::PlaylistIo).is_ok());
        assert!(require_with(&pk, &db, &mc, Feature::UnlockExport).is_ok());

        // Removing the key returns to the expired state (trial does not restart).
        let st = remove_with(&pk, &db, &mc, ended + 2000);
        assert_eq!(st.state, "expired");
        assert!(!st.pro);
        assert!(st.key_error.is_empty());
        assert!(require_with(&pk, &db, &mc, Feature::PlaylistIo).is_err());

        // Clock rollback after expiry cannot revive the trial.
        let st = status_with(&pk, &db, &mc, t0 + 1000);
        assert_eq!(st.state, "expired");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expired_key_is_reported_without_blocking_trial() {
        let dir = temp_dir("expired-key");
        let db = Db::open(&dir).unwrap();
        let mc = machine_code("test-fingerprint-2");
        let pk = test_pubkey();
        let t0: i64 = 1_790_000_000_000;
        let mut p = base_payload();
        p.expires_at = 1_790_000_000 + 60; // one minute later

        // Activate while valid.
        let key = sign_key(&p);
        let st = activate_with(&pk, &db, &key, &mc, t0).unwrap();
        assert!(st.activated);
        assert_eq!(st.expires_at, (p.expires_at) * 1000);

        // Two minutes later the stored key is expired; trial (started now) still covers the user.
        let later = t0 + 120_000;
        let st = status_with(&pk, &db, &mc, later);
        assert!(!st.activated);
        assert!(st.pro, "trial should still be active");
        assert_eq!(st.state, "trial");
        assert!(st.key_error.contains("已过期"), "{}", st.key_error);
        // Re-activating the same expired key fails with the expiry message.
        let err = activate_with(&pk, &db, &key, &mc, later).unwrap_err();
        assert!(err.contains("已过期"), "{err}");

        // Trial ends and the expired key obviously does not help.
        let st = status_with(&pk, &db, &mc, t0 + TRIAL_DAYS * 86_400_000 + 1000);
        assert_eq!(st.state, "expired");
        assert!(!st.pro);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn signing_key_pair_is_valid_ring_signature() {
        // Guards against a broken test fixture: a fresh random key round-trips too.
        let rng = SystemRandom::new();
        let mut seed = [0u8; 32];
        use ring::rand::SecureRandom;
        rng.fill(&mut seed).unwrap();
        let kp = Ed25519KeyPair::from_seed_unchecked(&seed).unwrap();
        let mut pk = [0u8; 32];
        pk.copy_from_slice(kp.public_key().as_ref());
        let payload = base_payload();
        let bytes = encode_payload(&payload).unwrap();
        let sig_vec = kp.sign(&signing_message(&bytes));
        let mut sig = [0u8; SIG_LEN];
        sig.copy_from_slice(sig_vec.as_ref());
        let key = encode_key(&bytes, &sig);
        assert!(verify_key_with(&pk, &key, "", payload.issued_at).is_ok());
    }

    fn test_anchors(dir: &std::path::Path) -> AnchorStore {
        AnchorStore {
            files: vec![
                dir.join("loc-a/.trial-anchor"),
                dir.join("loc-b/.trial-anchor"),
                dir.join("loc-c/.trial-anchor"),
            ],
            registry: false,
        }
    }

    #[test]
    fn trial_anchor_survives_database_deletion() {
        let dir = temp_dir("anchor");
        let db_dir = dir.join("data");
        std::fs::create_dir_all(&db_dir).unwrap();
        let anchors = test_anchors(&dir);
        let pk = test_pubkey();
        let mc = machine_code("anchor-fingerprint");
        let t0: i64 = 1_790_000_000_000;
        let day = 86_400_000i64;

        // First launch starts the trial and mirrors it to every anchor copy.
        let db = Db::open(&db_dir).unwrap();
        let st = status_full(&pk, &db, &mc, t0, &anchors);
        assert_eq!(st.state, "trial");
        assert_eq!(st.trial_days_left, TRIAL_DAYS);
        for path in &anchors.files {
            assert!(path.exists(), "missing anchor {}", path.display());
        }

        // Deleting the whole database folder no longer restarts the trial.
        drop(db);
        std::fs::remove_dir_all(&db_dir).unwrap();
        let db = Db::open(&db_dir).unwrap();
        let st = status_full(&pk, &db, &mc, t0 + 3 * day, &anchors);
        assert_eq!(st.state, "trial");
        assert_eq!(st.trial_days_left, 4);
        assert_eq!(read_setting(&db, TRIAL_SETTING), Some(t0.to_string()));

        // After 7 days a freshly created database is still expired.
        drop(db);
        std::fs::remove_dir_all(&db_dir).unwrap();
        let db = Db::open(&db_dir).unwrap();
        let st = status_full(&pk, &db, &mc, t0 + TRIAL_DAYS * day, &anchors);
        assert_eq!(st.state, "expired");
        assert!(!st.pro);

        // Winding the clock back with a fresh database does not revive it either.
        drop(db);
        std::fs::remove_dir_all(&db_dir).unwrap();
        let db = Db::open(&db_dir).unwrap();
        let st = status_full(&pk, &db, &mc, t0 + day, &anchors);
        assert_eq!(st.state, "expired");
        let err = require_inner(&pk, &db, &mc, Feature::UnlockExport, &anchors).unwrap_err();
        assert!(err.contains("加密音乐解锁与导出"), "{err}");
        assert!(err.contains("试用已结束"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn trial_anchor_heals_missing_or_tampered_copies() {
        let dir = temp_dir("anchor-heal");
        let db_dir = dir.join("data");
        std::fs::create_dir_all(&db_dir).unwrap();
        let anchors = test_anchors(&dir);
        let pk = test_pubkey();
        let mc = machine_code("anchor-fingerprint-2");
        let t0: i64 = 1_790_000_000_000;
        let day = 86_400_000i64;

        let db = Db::open(&db_dir).unwrap();
        let _ = status_full(&pk, &db, &mc, t0, &anchors);

        // One copy deleted, another edited by hand: only the signed copy remains trustworthy.
        std::fs::remove_file(&anchors.files[0]).unwrap();
        std::fs::write(&anchors.files[1], format!("{ANCHOR_MAGIC}|{}|{}|deadbeef", t0 + 9 * day, t0)).unwrap();
        let before = std::fs::read_to_string(&anchors.files[2]).unwrap();
        assert_eq!(decode_anchor(&before), Some(Anchor { trial_start: t0, last_seen: t0 }));

        // Fresh database + the surviving copy -> trial continues, and all copies are rewritten.
        drop(db);
        std::fs::remove_dir_all(&db_dir).unwrap();
        let db = Db::open(&db_dir).unwrap();
        let now = t0 + 2 * day;
        let st = status_full(&pk, &db, &mc, now, &anchors);
        assert_eq!(st.state, "trial");
        assert_eq!(st.trial_days_left, 5);
        let expected = Anchor { trial_start: t0, last_seen: now };
        for path in &anchors.files {
            let text = std::fs::read_to_string(path).unwrap();
            assert_eq!(decode_anchor(&text), Some(expected), "not healed: {}", path.display());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn system_trial_anchor_lives_outside_the_data_dir() {
        let dir = temp_dir("anchor-system");
        let db = Db::open(&dir).unwrap();
        let store = AnchorStore::system(&db);
        assert!(!store.files.is_empty(), "system store must have file locations");
        for path in &store.files {
            assert!(!path.starts_with(&db.data_dir), "anchor inside data dir: {}", path.display());
            assert!(path.parent().is_some());
        }
        assert_eq!(store.registry, cfg!(windows));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Manual check against the real machine (`cargo test -p amber-core -- --ignored`): writes the
    /// anchor to the actual %APPDATA% / %LOCALAPPDATA% / registry locations, verifies the
    /// registry copy can be read back, then removes everything it created.
    #[test]
    #[ignore]
    fn system_anchor_writes_real_locations() {
        let dir = temp_dir("anchor-real");
        let db = Db::open(&dir).unwrap();
        let store = AnchorStore::system(&db);
        let pk = test_pubkey();
        let mc = machine_code("real-anchor-check");
        let now = now_ms();
        let st = status_full(&pk, &db, &mc, now, &store);
        assert_eq!(st.state, "trial");
        for path in &store.files {
            let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(decode_anchor(&text), Some(Anchor { trial_start: now, last_seen: now }));
        }
        #[cfg(windows)]
        {
            let reg = reg_anchor::read().expect("registry anchor missing");
            assert_eq!(decode_anchor(&reg), Some(Anchor { trial_start: now, last_seen: now }));
            use winreg::enums::{HKEY_CURRENT_USER, KEY_SET_VALUE};
            use winreg::RegKey;
            if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(r"Software\Amber", KEY_SET_VALUE) {
                let _ = key.delete_value("TrialAnchor");
            }
        }
        for path in &store.files {
            let _ = std::fs::remove_file(path);
            if let Some(parent) = path.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn future_dated_trial_anchor_is_clamped() {
        let dir = temp_dir("anchor-future");
        let db_dir = dir.join("data");
        std::fs::create_dir_all(&db_dir).unwrap();
        let anchors = test_anchors(&dir);
        let pk = test_pubkey();
        let mc = machine_code("anchor-fingerprint-3");
        let t0: i64 = 1_790_000_000_000;
        let day = 86_400_000i64;

        // Even a correctly signed copy claiming the trial starts years from now cannot
        // stretch the trial: it is clamped to the current clock.
        seed_anchor_file(&anchors.files[0], Anchor { trial_start: t0 + 3650 * day, last_seen: t0 });
        let db = Db::open(&db_dir).unwrap();
        let st = status_full(&pk, &db, &mc, t0, &anchors);
        assert_eq!(st.state, "trial");
        assert_eq!(st.trial_days_left, TRIAL_DAYS);
        assert_eq!(st.trial_ends_at, t0 + TRIAL_DAYS * day);
        assert_eq!(read_setting(&db, TRIAL_SETTING), Some(t0.to_string()));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
