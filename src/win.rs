//! The few Windows calls Rune doesn't offer: keeping the window on top, the desktop picture,
//! copying a picture, and dates in the user's language.
#![allow(unsafe_code)]

use crate::edit::Rgba;
use crate::wic::wide;
use std::ffi::c_void;
use std::path::Path;

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(each: unsafe extern "system" fn(Handle, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn IsWindowVisible(window: Handle) -> i32;
    fn GetClassNameW(window: Handle, name: *mut u16, len: i32) -> i32;
    fn SetWindowPos(w: Handle, after: Handle, x: i32, y: i32, cx: i32, cy: i32, f: u32) -> i32;
    fn SystemParametersInfoW(action: u32, param: u32, data: *mut c_void, flags: u32) -> i32;
    fn OpenClipboard(owner: Handle) -> i32;
    fn EmptyClipboard() -> i32;
    fn SetClipboardData(format: u32, data: Handle) -> Handle;
    fn CloseClipboard() -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalAlloc(flags: u32, bytes: usize) -> Handle;
    fn GlobalLock(memory: Handle) -> *mut c_void;
    fn GlobalUnlock(memory: Handle) -> i32;
    fn GlobalFree(memory: Handle) -> Handle;
    fn FileTimeToSystemTime(time: *const u64, out: *mut SystemTime) -> i32;
    fn SystemTimeToTzSpecificLocalTime(
        zone: *const c_void,
        utc: *const SystemTime,
        local: *mut SystemTime,
    ) -> i32;
    fn GetDateFormatEx(
        locale: *const u16,
        flags: u32,
        date: *const SystemTime,
        format: *const u16,
        out: *mut u16,
        len: i32,
        calendar: *const u16,
    ) -> i32;
    fn GetTimeFormatEx(
        locale: *const u16,
        flags: u32,
        time: *const SystemTime,
        format: *const u16,
        out: *mut u16,
        len: i32,
    ) -> i32;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemTime([u16; 8]);

/// A command that runs without flashing a console window.
pub(crate) fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = std::process::Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Keeps voidframe's window above every other window, or stops doing so. False while the window
/// isn't on screen yet.
pub(crate) fn set_on_top(on: bool) -> bool {
    /// Collects this process's visible app windows (Rune's `RuneWindow` class; the process also
    /// has hidden helper windows that must be left alone).
    unsafe extern "system" fn each(window: Handle, found: isize) -> i32 {
        // SAFETY: `found` is the `Vec` passed to `EnumWindows` below, alive for the whole call;
        // the rest are plain queries on a window handle Windows just gave us.
        unsafe {
            let found = &mut *(found as *mut Vec<Handle>);
            let mut process = 0;
            GetWindowThreadProcessId(window, &raw mut process);
            if process == std::process::id() && IsWindowVisible(window) != 0 {
                let mut class = [0u16; 32];
                let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
                if n > 0 && String::from_utf16_lossy(&class[..n as usize]) == "RuneWindow" {
                    found.push(window);
                }
            }
        }
        1
    }
    // SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE
    const FLAGS: u32 = 0x1 | 0x2 | 0x10;
    let after = if on { -1isize } else { -2 } as Handle;
    let mut found: Vec<Handle> = Vec::new();
    // SAFETY: `each` only touches `found`, which outlives the call; `SetWindowPos` changes only
    // the z-order of our own windows.
    unsafe {
        EnumWindows(each, &raw mut found as isize);
        let mut done = false;
        for w in found {
            done |= SetWindowPos(w, after, 0, 0, 0, 0, FLAGS) != 0;
        }
        done
    }
}

/// Makes the picture at `path` the desktop background.
pub(crate) fn set_wallpaper(path: &Path) -> bool {
    const SET_DESK_WALLPAPER: u32 = 20;
    const SAVE_AND_TELL: u32 = 1 | 2;
    let mut name = wide(path);
    // SAFETY: `name` is a nul-terminated path that lives for the call.
    unsafe {
        SystemParametersInfoW(
            SET_DESK_WALLPAPER,
            0,
            name.as_mut_ptr().cast(),
            SAVE_AND_TELL,
        ) != 0
    }
}

/// Puts a picture on the clipboard, and with `file` also the file itself, for pasting into a
/// folder.
pub(crate) fn copy(picture: &Rgba, file: Option<&Path>) -> bool {
    const DIB: u32 = 8;
    const FILES: u32 = 15;
    let dib = dib(picture);
    let files = file.map(file_list);
    // SAFETY: the clipboard is ours between open and close, and takes over the memory it's given.
    unsafe {
        // Another app may be holding it for a moment.
        let open = (0..20).any(|_| {
            OpenClipboard(std::ptr::null_mut()) != 0 || {
                std::thread::sleep(std::time::Duration::from_millis(25));
                false
            }
        });
        if !open {
            return false;
        }
        EmptyClipboard();
        let put = |format, bytes: &[u8]| {
            let memory = global(bytes);
            if memory.is_null() {
                return false;
            }
            let taken = !SetClipboardData(format, memory).is_null();
            if !taken {
                GlobalFree(memory);
            }
            taken
        };
        let done = put(DIB, &dib);
        if let Some(files) = files {
            put(FILES, &files);
        }
        CloseClipboard();
        done
    }
}

/// `bytes` in memory another program can take over, or null when there isn't enough.
unsafe fn global(bytes: &[u8]) -> Handle {
    const MOVEABLE: u32 = 2;
    // SAFETY: the block is `bytes.len()` long and locked while it's written.
    unsafe {
        let memory = GlobalAlloc(MOVEABLE, bytes.len());
        if memory.is_null() {
            return memory;
        }
        let to = GlobalLock(memory).cast::<u8>();
        if to.is_null() {
            GlobalFree(memory);
            return std::ptr::null_mut();
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
        GlobalUnlock(memory);
        memory
    }
}

/// A bitmap as the clipboard wants it: a header, then rows from the bottom up. Transparent parts
/// turn white, since programs disagree about alpha here.
fn dib(p: &Rgba) -> Vec<u8> {
    let mut out = Vec::with_capacity(40 + p.data.len());
    for v in [
        40,
        p.w,
        p.h,
        1 | 32 << 16,
        0,
        p.data.len() as u32,
        0,
        0,
        0,
        0,
    ] {
        out.extend(v.to_le_bytes());
    }
    for row in p.data.chunks_exact((p.w as usize * 4).max(1)).rev() {
        for c in row.as_chunks::<4>().0.iter() {
            let a = u32::from(c[3]);
            let over = |v: u8| ((u32::from(v) * a + 255 * (255 - a) + 127) / 255) as u8;
            out.extend([over(c[2]), over(c[1]), over(c[0]), 255]);
        }
    }
    out
}

/// `DROPFILES` with one path.
fn file_list(path: &Path) -> Vec<u8> {
    let mut out = Vec::new();
    for v in [20u32, 0, 0, 0, 1] {
        out.extend(v.to_le_bytes());
    }
    out.extend(wide(path).iter().flat_map(|c| c.to_le_bytes()));
    out.extend([0, 0]);
    out
}

/// A moment (seconds since 1970) as a local date and time, written the way `lang` (or, with
/// `None`, Windows) writes them.
pub(crate) fn date(secs: i64, lang: Option<&str>) -> String {
    let Ok(ticks) = u64::try_from(secs.saturating_add(11_644_473_600)) else {
        return String::new();
    };
    let ticks = ticks.saturating_mul(10_000_000);
    let locale = lang.map(wide);
    let locale = locale.as_ref().map_or(std::ptr::null(), |l| l.as_ptr());
    let (mut utc, mut local) = (SystemTime::default(), SystemTime::default());
    let read = |buf: &[u16], n: i32| String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]);
    // SAFETY: every pointer is to a live local, and the lengths are the buffers' own.
    unsafe {
        if FileTimeToSystemTime(&raw const ticks, &raw mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &raw const utc, &raw mut local)
                == 0
        {
            return String::new();
        }
        let mut buf = [0u16; 128];
        const LONG_DATE: u32 = 2;
        const NO_SECONDS: u32 = 2;
        let len = buf.len() as i32;
        let n = GetDateFormatEx(
            locale,
            LONG_DATE,
            &raw const local,
            std::ptr::null(),
            buf.as_mut_ptr(),
            len,
            std::ptr::null(),
        );
        let day = read(&buf, n);
        let n = GetTimeFormatEx(
            locale,
            NO_SECONDS,
            &raw const local,
            std::ptr::null(),
            buf.as_mut_ptr(),
            len,
        );
        format!("{day} {}", read(&buf, n)).trim().to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_out() {
        let text = date(1_700_000_000, Some("en"));
        assert!(text.contains("2023") && text.contains("November"), "{text}");
        assert_eq!(date(i64::MIN, None), "");
    }

    #[test]
    fn clipboard_rows_go_bottom_up_on_white() {
        let p = Rgba {
            w: 1,
            h: 2,
            data: vec![10, 20, 30, 255, 0, 0, 0, 0],
        };
        let d = dib(&p);
        assert_eq!(d.len(), 48);
        assert_eq!(d[40..], [255, 255, 255, 255, 30, 20, 10, 255]);
        let f = file_list(Path::new("C:\\a"));
        assert_eq!(f.len(), 20 + 12);
    }
}
