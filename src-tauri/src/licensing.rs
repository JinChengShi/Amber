//! Offline license commands and machine fingerprinting.
//!
//! The raw hardware identifier (Windows `MachineGuid`, macOS `IOPlatformUUID`, …) never leaves
//! this module as-is: only the salted hash prefix produced by [`license::machine_code`] is
//! shown to the user, stored in keys or compared against a bound key.

use amber_core::db::now_ms;
use amber_core::license::{self, LicenseStatus};
use tauri::State;

use crate::{AppState, CmdResult};

/// Raw, stable OS-level identifier for this machine. Falls back to the computer name when the
/// OS identifier is unavailable.
pub fn fingerprint() -> String {
    #[cfg(target_os = "windows")]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(r"SOFTWARE\Microsoft\Cryptography") {
            if let Ok(guid) = key.get_value::<String, _>("MachineGuid") {
                let guid = guid.trim();
                if !guid.is_empty() {
                    return format!("win:{guid}");
                }
            }
        }
        if let Ok(name) = std::env::var("COMPUTERNAME") {
            let name = name.trim();
            if !name.is_empty() {
                return format!("win-name:{}", name.to_lowercase());
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("ioreg").args(["-rd1", "-c", "IOPlatformExpertDevice"]).output() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                if line.contains("IOPlatformUUID") {
                    if let Some(uuid) = line.split('"').nth(3) {
                        let uuid = uuid.trim();
                        if !uuid.is_empty() {
                            return format!("mac:{uuid}");
                        }
                    }
                }
            }
        }
        if let Ok(out) = std::process::Command::new("hostname").output() {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                return format!("mac-name:{}", name.to_lowercase());
            }
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        for path in ["/etc/machine-id", "/var/lib/dbus/machine-id"] {
            if let Ok(id) = std::fs::read_to_string(path) {
                let id = id.trim();
                if !id.is_empty() {
                    return format!("linux:{id}");
                }
            }
        }
    }
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "amber".into());
    format!("host:{}", host.trim().to_lowercase())
}

/// Short machine code shown in 设置 → 授权激活 (`XXXXX-XXXXX`).
pub fn machine_code() -> String {
    license::machine_code(&fingerprint())
}

/// Current activation state of this installation (activated / unactivated).
#[tauri::command]
pub async fn license_status(state: State<'_, AppState>) -> CmdResult<LicenseStatus> {
    let db = state.amber.db.lock().unwrap();
    Ok(license::status(&db, &machine_code(), now_ms()))
}

/// Validates a key (signature, device binding, expiry) and stores it when accepted.
#[tauri::command]
pub async fn license_activate(state: State<'_, AppState>, key: String) -> CmdResult<LicenseStatus> {
    let db = state.amber.db.lock().unwrap();
    license::activate(&db, &key, &machine_code(), now_ms())
}

/// Forgets the key stored on this computer; the app locks until a key is entered again.
#[tauri::command]
pub async fn license_remove(state: State<'_, AppState>) -> CmdResult<LicenseStatus> {
    let db = state.amber.db.lock().unwrap();
    Ok(license::remove(&db, &machine_code(), now_ms()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_code_is_stable_and_well_formed() {
        let fp = fingerprint();
        assert!(!fp.is_empty(), "fingerprint must never be empty");
        let a = machine_code();
        let b = license::machine_code(&fingerprint());
        assert_eq!(a, b, "machine code must be deterministic on one machine");
        assert_eq!(a.len(), 11);
        assert_eq!(&a[5..6], "-");
        assert!(a.chars().filter(|c| *c != '-').all(|c| c.is_ascii_hexdigit()));
        assert_eq!(license::normalize_machine_code(&a).as_deref(), Some(a.as_str()));
    }
}
