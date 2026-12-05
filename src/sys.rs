// ═══════════════════════════════════════════════════════════════
//  sys.rs: Windows bits (toasts, cookie encryption, autostart,
//  opening links and folders)
// ═══════════════════════════════════════════════════════════════

use crate::model::data_dir;

pub const APP_ID: &str = "watchtower.app";

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

#[cfg(windows)]
fn reg(args: &[&str]) {
    let _ = hidden(std::process::Command::new("reg").args(args)).status();
}

// ── First run: icon file + toast identity ──────────────────────

pub fn first_run_setup(icon_png: &[u8]) {
    let icon = data_dir().join("icon.png");
    // Rewritten when the app's icon changes, so notifications show the new one
    if std::fs::read(&icon).ok().as_deref() != Some(icon_png) {
        let _ = std::fs::write(&icon, icon_png);
    }
    #[cfg(windows)]
    {
        let key = format!("HKCU\\Software\\Classes\\AppUserModelId\\{APP_ID}");
        reg(&["add", &key, "/v", "DisplayName", "/t", "REG_SZ", "/d", "Watchtower", "/f"]);
        reg(&["add", &key, "/v", "IconUri", "/t", "REG_SZ", "/d", &icon.to_string_lossy(), "/f"]);
    }
}

// ── Toasts ─────────────────────────────────────────────────────

pub fn toast(title: &str, body: &str, sound: bool) {
    #[cfg(windows)]
    {
        use tauri_winrt_notification::{Duration, Sound, Toast};
        let _ = Toast::new(APP_ID)
            .title(title)
            .text1(body)
            .sound(if sound { Some(Sound::Default) } else { None })
            .duration(Duration::Short)
            .show();
    }
    #[cfg(not(windows))]
    {
        let _ = (title, body, sound);
    }
}

// ── Opening things ─────────────────────────────────────────────

pub fn open(target: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer").arg(target).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = target;
    }
}

// ── Start with Windows ─────────────────────────────────────────

pub fn set_autostart(on: bool) {
    #[cfg(windows)]
    {
        let key = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
        if on {
            if let Ok(exe) = std::env::current_exe() {
                let val = format!("\"{}\" --minimized", exe.display());
                reg(&["add", key, "/v", "Watchtower", "/t", "REG_SZ", "/d", &val, "/f"]);
            }
        } else {
            reg(&["delete", key, "/v", "Watchtower", "/f"]);
        }
        // Entry from before the rename
        reg(&["delete", key, "/v", concat!("global", "_notifyer"), "/f"]);
    }
    #[cfg(not(windows))]
    {
        let _ = on;
    }
}

// ── Cookie encryption (Windows DPAPI, tied to your Windows account) ──

pub fn protect_hex(text: &str) -> Option<String> {
    let bytes = dpapi(text.as_bytes(), true)?;
    Some(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn unprotect_hex(hex: &str) -> Option<String> {
    let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
    String::from_utf8(dpapi(&bytes?, false)?).ok()
}

#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Option<Vec<u8>> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPT_INTEGER_BLOB};
    unsafe {
        let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
        let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: std::ptr::null_mut() };
        let ok = if encrypt {
            CryptProtectData(&input, std::ptr::null(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
        } else {
            CryptUnprotectData(&input, std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 0, &mut out)
        };
        if ok == 0 || out.pbData.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Some(v)
    }
}

#[cfg(not(windows))]
fn dpapi(data: &[u8], _encrypt: bool) -> Option<Vec<u8>> {
    Some(data.to_vec())
}
