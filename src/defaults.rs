//! Making voidframe the default photo viewer. Windows lets only the user choose default apps, so
//! voidframe adds itself to the Default apps list and opens its own page there.
#![allow(unsafe_code)]

use crate::setup;
use crate::wic::wide;
use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// What the Default apps list calls voidframe.
const NAME: &str = "voidframe";
const KEY: &str = r"Software\voidframe";
const CAPABILITIES: &str = r"Software\voidframe\Capabilities";
const LIST: &str = r"Software\RegisteredApplications";

const HKCU: *mut c_void = 0x8000_0001_u32 as i32 as isize as *mut c_void;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegSetKeyValueW(
        key: *mut c_void,
        path: *const u16,
        name: *const u16,
        kind: u32,
        data: *const c_void,
        bytes: u32,
    ) -> u32;
    fn RegGetValueW(
        key: *mut c_void,
        path: *const u16,
        name: *const u16,
        kinds: u32,
        kind: *mut u32,
        data: *mut c_void,
        bytes: *mut u32,
    ) -> u32;
    fn RegDeleteKeyValueW(key: *mut c_void, path: *const u16, name: *const u16) -> u32;
    fn RegDeleteTreeW(key: *mut c_void, path: *const u16) -> u32;
}

#[link(name = "shlwapi")]
unsafe extern "system" {
    fn AssocQueryStringW(
        flags: u32,
        what: u32,
        assoc: *const u16,
        extra: *const u16,
        out: *mut u16,
        len: *mut u32,
    ) -> i32;
}

/// Writes one text value for this user, making its key when needed.
pub(crate) fn set(path: &str, name: &str, value: &str) -> bool {
    const TEXT: u32 = 1;
    let (path, name, value) = (wide(path), wide(name), wide(value));
    // SAFETY: the strings end in a zero and outlive the call; `bytes` is the value's whole size.
    unsafe {
        RegSetKeyValueW(
            HKCU,
            path.as_ptr(),
            name.as_ptr(),
            TEXT,
            value.as_ptr().cast(),
            (value.len() * 2) as u32,
        ) == 0
    }
}

/// Whether this user has a value called `name` under `path`.
pub(crate) fn has_value(path: &str, name: &str) -> bool {
    const ANY: u32 = 0xffff;
    let (path, name) = (wide(path), wide(name));
    let none: *mut u32 = std::ptr::null_mut();
    // SAFETY: the strings end in a zero and outlive the call; nothing is read back.
    unsafe {
        RegGetValueW(
            HKCU,
            path.as_ptr(),
            name.as_ptr(),
            ANY,
            none,
            none.cast(),
            none,
        ) == 0
    }
}

pub(crate) fn delete_value(path: &str, name: &str) {
    let (path, name) = (wide(path), wide(name));
    // SAFETY: the strings end in a zero and outlive the call.
    unsafe { RegDeleteKeyValueW(HKCU, path.as_ptr(), name.as_ptr()) };
}

/// Whether Windows shows apps in dark colors.
pub(crate) fn windows_is_dark() -> bool {
    const NUMBER: u32 = 0x10;
    let path = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = wide("AppsUseLightTheme");
    let (mut light, mut bytes) = (1u32, 4u32);
    // SAFETY: the strings end in a zero, and `light` has the four bytes `bytes` says.
    unsafe {
        RegGetValueW(
            HKCU,
            path.as_ptr(),
            name.as_ptr(),
            NUMBER,
            std::ptr::null_mut(),
            (&raw mut light).cast(),
            &raw mut bytes,
        );
    }
    light == 0
}

/// Adds the voidframe at `exe` to "Open with" and to Windows' Default apps list.
pub(crate) fn register(exe: &Path) -> bool {
    use rune_update::win_install as wi;
    let spec = setup::product(true);
    let mut done = wi::assoc::write_all(&spec, exe).is_ok();
    done &= set(CAPABILITIES, "ApplicationName", NAME);
    done &= set(
        CAPABILITIES,
        "ApplicationDescription",
        "A small, fast photo viewer.",
    );
    done &= set(
        CAPABILITIES,
        "ApplicationIcon",
        &format!("\"{}\",0", exe.display()),
    );
    let types = format!(r"{CAPABILITIES}\FileAssociations");
    for (ext, _) in setup::PICTURE_TYPES {
        done &= set(&types, &format!(".{ext}"), &format!("voidframe.{ext}"));
    }
    done &= set(LIST, NAME, CAPABILITIES);
    wi::folders::associations_changed();
    done
}

/// Takes voidframe off the Default apps list.
pub(crate) fn unregister() {
    let (list, name, key) = (wide(LIST), wide(NAME), wide(KEY));
    // SAFETY: the strings end in a zero and outlive the calls. Only voidframe's own value and
    // key are named.
    unsafe {
        RegDeleteKeyValueW(HKCU, list.as_ptr(), name.as_ptr());
        RegDeleteTreeW(HKCU, key.as_ptr());
    }
}

/// Adds voidframe to the list, then opens its page in Windows' Default apps, where the user
/// makes the choice. The installed copy goes first, as a portable one may move.
pub(crate) fn choose() -> bool {
    let exe = setup::installed()
        .map(|root| root.join("voidframe.exe"))
        .filter(|exe| exe.is_file())
        .or_else(|| std::env::current_exe().ok());
    exe.is_some_and(|exe| register(&exe))
        // Windows 10 ignores the part after `?` and shows the whole list.
        && crate::win::quiet("cmd")
            .args(["/c", "start", "", "ms-settings:defaultapps?registeredAppUser=voidframe"])
            .spawn()
            .is_ok()
}

/// What opens files ending in `ext` (with its dot) now, as Windows names it.
fn opener(ext: &str) -> String {
    const PROG_ID: u32 = 20;
    let ext = wide(ext);
    let mut out = [0u16; 260];
    let mut len = out.len() as u32;
    // SAFETY: `out` has room for `len` characters, and `ext` ends in a zero.
    let got = unsafe {
        AssocQueryStringW(
            0,
            PROG_ID,
            ext.as_ptr(),
            std::ptr::null(),
            out.as_mut_ptr(),
            &raw mut len,
        )
    };
    if got != 0 {
        return String::new();
    }
    let end = out.iter().position(|c| *c == 0).unwrap_or(out.len());
    String::from_utf16_lossy(&out[..end])
}

/// Whether the most common pictures open with voidframe. Looked up at most once a second, since
/// the settings page asks each time it's drawn.
pub(crate) fn is_default() -> bool {
    static LAST: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, answer)) = *last
        && at.elapsed() < Duration::from_secs(1)
    {
        return answer;
    }
    let answer = [".jpg", ".png"]
        .iter()
        .all(|ext| opener(ext).starts_with("voidframe."));
    *last = Some((Instant::now(), answer));
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_windows_what_opens_a_file() {
        assert!(!opener(".txt").is_empty());
        assert!(!opener(".txt").starts_with("voidframe."));
    }
}
