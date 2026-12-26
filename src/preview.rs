//! A quick look at the picture selected in File Explorer or on the desktop: Space shows it,
//! Space again (or Esc, or a click) closes it.
//!
//! This is a small process of its own, `voidframe.exe --preview`, started when the user signs in.
//! It listens to the keyboard only while Explorer or the desktop is in front. Its window never
//! takes the focus, so the arrow keys still move Explorer's selection, and the preview follows.
//! Asking Explorer and decoding happen on a second thread: Windows drops a keyboard hook whose
//! thread is slow to answer.
#![allow(unsafe_code)]

use crate::edit::Rgba;
use crate::i18n::{self, t, tf};
use crate::wic::{self, wide};
use crate::{defaults, photos, theme};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

pub(crate) const ARG: &str = "--preview";
const CLASS: &str = "VoidframePreview";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "voidframe preview";

/// The strip with the name under the picture, and the smallest window, in points.
const BAR: f32 = 38.0;
const SMALLEST: (f32, f32) = (300.0, 180.0);
/// The window for a picture that can't be shown.
const WORDS: (f32, f32) = (420.0, 150.0);
/// How much of the screen the preview may fill.
const FILL: f32 = 0.8;
/// How long after a letter Space still belongs to a name being typed to find a file.
const TYPING: Duration = Duration::from_millis(1000);
/// How often the preview looks for a new selection.
const FOLLOW_MS: u32 = 120;

type Handle = *mut c_void;
type WindowProc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;
type HookProc = unsafe extern "system" fn(i32, usize, isize) -> isize;
type EventProc = unsafe extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct WindowClass {
    size: u32,
    style: u32,
    proc: WindowProc,
    extra: [i32; 2],
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    brush: Handle,
    menu: *const u16,
    name: *const u16,
    small_icon: Handle,
}

#[repr(C)]
struct Message {
    window: Handle,
    message: u32,
    w: usize,
    l: isize,
    time: u32,
    point: [i32; 2],
}

/// `KBDLLHOOKSTRUCT`.
#[repr(C)]
struct KeyInfo {
    key: u32,
    scan: u32,
    flags: u32,
    time: u32,
    extra: usize,
}

/// `GUITHREADINFO`.
#[repr(C)]
struct ThreadInfo {
    size: u32,
    flags: u32,
    active: Handle,
    focus: Handle,
    others: [Handle; 4],
    caret: Rect,
}

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct PaintInfo {
    dc: Handle,
    erase: i32,
    area: Rect,
    reserved: [i32; 10],
}

/// `BITMAPINFOHEADER`.
#[repr(C)]
#[derive(Default)]
struct BitmapHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    rest: [u32; 6],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WindowClass) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        data: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(window: Handle, message: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(message: *mut Message, window: Handle, first: u32, last: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> isize;
    fn PostMessageW(window: Handle, message: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(window: Handle) -> i32;
    fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
    fn SetWindowPos(w: Handle, after: Handle, x: i32, y: i32, cx: i32, cy: i32, f: u32) -> i32;
    fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    fn ShowWindow(window: Handle, how: i32) -> i32;
    fn InvalidateRect(window: Handle, area: *const Rect, erase: i32) -> i32;
    fn BeginPaint(window: Handle, info: *mut PaintInfo) -> Handle;
    fn EndPaint(window: Handle, info: *const PaintInfo) -> i32;
    fn GetClientRect(window: Handle, area: *mut Rect) -> i32;
    fn FillRect(dc: Handle, area: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, area: *mut Rect, how: u32) -> i32;
    fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    fn SetTimer(window: Handle, id: usize, ms: u32, proc: *const c_void) -> usize;
    fn KillTimer(window: Handle, id: usize) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetClassNameW(window: Handle, name: *mut u16, len: i32) -> i32;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn GetGUIThreadInfo(thread: u32, info: *mut ThreadInfo) -> i32;
    fn GetAsyncKeyState(key: i32) -> i16;
    fn SetWindowsHookExW(kind: i32, proc: HookProc, module: Handle, thread: u32) -> Handle;
    fn UnhookWindowsHookEx(hook: Handle) -> i32;
    fn CallNextHookEx(hook: Handle, code: i32, w: usize, l: isize) -> isize;
    fn SetWinEventHook(
        first: u32,
        last: u32,
        module: Handle,
        proc: EventProc,
        process: u32,
        thread: u32,
        flags: u32,
    ) -> Handle;
    fn MonitorFromWindow(window: Handle, or: u32) -> Handle;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    fn SetProcessDpiAwarenessContext(context: isize) -> i32;
}

#[link(name = "shcore")]
unsafe extern "system" {
    fn GetDpiForMonitor(monitor: Handle, kind: i32, x: *mut u32, y: *mut u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
    fn CreateSolidBrush(color: u32) -> Handle;
    fn BitBlt(
        to: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        from: Handle,
        fx: i32,
        fy: i32,
        how: u32,
    ) -> i32;
    fn SetDIBitsToDevice(
        dc: Handle,
        x: i32,
        y: i32,
        w: u32,
        h: u32,
        from_x: i32,
        from_y: i32,
        start: u32,
        lines: u32,
        bits: *const c_void,
        info: *const BitmapHeader,
        usage: u32,
    ) -> i32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn CreateFontW(
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out: u32,
        clip: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmSetWindowAttribute(window: Handle, what: u32, value: *const u32, size: u32) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
    fn CreateMutexW(security: *const c_void, own: i32, name: *const u16) -> Handle;
    fn WaitForSingleObject(object: Handle, ms: u32) -> u32;
    fn GetUserDefaultLocaleName(name: *mut u16, len: i32) -> i32;
}

const WM_DESTROY: u32 = 0x2;
const WM_PAINT: u32 = 0xF;
const WM_CLOSE: u32 = 0x10;
const WM_ERASEBKGND: u32 = 0x14;
const WM_MOUSEACTIVATE: u32 = 0x21;
const WM_KEYDOWN: usize = 0x100;
const WM_SYSKEYDOWN: usize = 0x104;
const WM_TIMER: u32 = 0x113;
const WM_LBUTTONUP: u32 = 0x202;
/// The second thread has something to show.
const WM_ANSWER: u32 = 0x8001;

// ---- Switching it on and off ----

/// Whether the preview starts with Windows, which is also whether the setting is on.
pub(crate) fn is_on() -> bool {
    defaults::has_value(RUN_KEY, RUN_NAME)
}

/// Switches the preview on, running from `exe` now and at every sign-in.
pub(crate) fn turn_on(exe: &Path) -> bool {
    defaults::set(RUN_KEY, RUN_NAME, &format!("\"{}\" {ARG}", exe.display()))
        && std::process::Command::new(exe).arg(ARG).spawn().is_ok()
}

pub(crate) fn turn_off() {
    defaults::delete_value(RUN_KEY, RUN_NAME);
    stop();
}

/// Switches it on or off from the settings. False when that didn't work.
pub(crate) fn set_on(on: bool) -> bool {
    if on {
        std::env::current_exe().is_ok_and(|exe| turn_on(&exe))
    } else {
        turn_off();
        !is_on()
    }
}

/// Asks a running preview to quit, and gives it a moment to.
pub(crate) fn stop() {
    let class = wide(CLASS);
    for _ in 0..40 {
        // SAFETY: the name ends in a zero; the class is voidframe's own, so this closes no one else.
        unsafe {
            let window = FindWindowW(class.as_ptr(), null());
            if window.is_null() {
                return;
            }
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

// ---- What to show ----

/// Where to look for a selection, and the room there is to show it.
#[derive(Clone, Copy, Debug)]
struct Ask {
    /// Counts the times the preview was opened: answers to an earlier one are dropped.
    session: u64,
    window: isize,
    desktop: bool,
    room: Room,
}

#[derive(Clone, Copy, Debug)]
struct Room {
    work: Rect,
    scale: f32,
}

struct Look {
    colors: Colors,
    name: String,
    /// The picture's size in words, or why there is no picture.
    about: String,
    /// Pixels as Windows draws them, already on the window's background.
    picture: Option<Rgba>,
}

enum Answer {
    Show(u64, Look),
    /// The next frame of a GIF.
    Frame(u64, Rgba),
    /// Nothing there to preview.
    Nothing(u64),
}

#[derive(Clone, Copy, Debug, Default)]
struct Colors {
    stage: u32,
    bar: u32,
    text: u32,
    faint: u32,
    line: u32,
}

impl Colors {
    /// The colors and language set in voidframe, read each time so a change there shows.
    fn load() -> Self {
        let prefs = rune::prefs::Prefs::open(crate::APP_ID);
        let mut name = [0u16; 85];
        // SAFETY: the length is the buffer's own.
        let len = unsafe { GetUserDefaultLocaleName(name.as_mut_ptr(), name.len() as i32) };
        let system = String::from_utf16_lossy(&name[..(len - 1).max(0) as usize]);
        let lang = prefs
            .get::<String>("lang")
            .and_then(|tag| i18n::Lang::from_tag(&tag))
            .or_else(|| i18n::Lang::from_tag(&system));
        i18n::set(lang.unwrap_or_default());
        let id: String = prefs.get("theme").unwrap_or_default();
        let dark = theme::Mode::from_code(prefs.get("mode").unwrap_or(0))
            .is_dark(defaults::windows_is_dark());
        let p = theme::find(&id).palette(dark);
        Colors {
            stage: theme::mix(p.bg, 0x000000, if dark { 0.35 } else { 0.05 }),
            bar: p.panel,
            text: p.text,
            faint: p.body,
            line: p.line,
        }
    }
}

/// `w` by `h` shrunk (never enlarged) to fit the screen with the name under it.
fn fit(w: u32, h: u32, room: Room) -> (u32, u32) {
    let most_w = (room.work.right - room.work.left) as f32 * FILL;
    let most_h = (room.work.bottom - room.work.top) as f32 * FILL - BAR * room.scale;
    let by = (most_w / w.max(1) as f32)
        .min(most_h / h.max(1) as f32)
        .clamp(0.0, 1.0);
    let side = |v: u32| ((v as f32 * by).round() as u32).max(1);
    (side(w), side(h))
}

/// The window for a picture of this size, or for words, in the middle of the screen.
fn place(picture: Option<(u32, u32)>, room: Room) -> Rect {
    let px = |points: f32| (points * room.scale).round() as i32;
    let (w, h) = match picture {
        Some((w, h)) => (
            (w as i32).max(px(SMALLEST.0)),
            (h as i32).max(px(SMALLEST.1)) + px(BAR),
        ),
        None => (px(WORDS.0), px(WORDS.1)),
    };
    let work = room.work;
    let left = work.left + (work.right - work.left - w) / 2;
    let top = work.top + (work.bottom - work.top - h) / 2;
    Rect {
        left,
        top,
        right: left + w,
        bottom: top + h,
    }
}

/// `0xRRGGBB` as GDI's `0x00BBGGRR`.
fn gdi(color: u32) -> u32 {
    (color & 0xff) << 16 | color & 0xff00 | color >> 16 & 0xff
}

/// Puts a picture on `back` and its bytes in the order Windows draws them.
fn flatten(mut p: Rgba, back: u32) -> Rgba {
    let back = [back >> 16 & 0xff, back >> 8 & 0xff, back & 0xff];
    for c in p.data.as_chunks_mut::<4>().0 {
        let a = u32::from(c[3]);
        let over = |at: usize| ((u32::from(c[at]) * a + back[at] * (255 - a) + 127) / 255) as u8;
        *c = [over(2), over(1), over(0), 255];
    }
    p
}

fn look(path: &Path, room: Room, colors: Colors) -> (Look, Option<wic::Gif>) {
    let decoded = wic::info(path).and_then(|info| {
        let (w, h) = fit(info.width, info.height, room);
        wic::decode(path, w.max(h))
    });
    let name = photos::file_name(path);
    match decoded {
        Ok((picture, info)) => {
            let look = Look {
                colors,
                name,
                about: format!("{} × {}", info.width, info.height),
                picture: Some(flatten(picture, colors.stage)),
            };
            let moves = info.format == wic::Format::Gif && info.frames > 1;
            (look, moves.then(|| wic::Gif::open(path).ok()).flatten())
        }
        Err(error) => {
            let extension = photos::store_extension(path).filter(|_| error.no_decoder());
            let about = match extension {
                Some(name) => tf(
                    "Windows opens this type with “{name}” from the Microsoft Store.",
                    &[("name", &name)],
                ),
                None => t("Can't open this picture").to_owned(),
            };
            let look = Look {
                colors,
                name,
                about,
                picture: None,
            };
            (look, None)
        }
    }
}

/// A GIF being played.
struct Playing {
    gif: wic::Gif,
    size: (u32, u32),
    due: Instant,
}

/// The second thread: finds the selection, decodes it, and plays GIFs, until the first is gone.
fn work(asks: &Receiver<Option<Ask>>, answer: &dyn Fn(Answer)) {
    wic::explorer::start();
    let mut now: Option<(u64, PathBuf)> = None;
    let mut playing: Option<Playing> = None;
    let mut colors = Colors::default();
    loop {
        let asked = match &playing {
            Some(p) => asks.recv_timeout(p.due.saturating_duration_since(Instant::now())),
            None => asks.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let ask = match asked {
            // Only the newest matters.
            Ok(ask) => asks.try_iter().last().unwrap_or(ask),
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if let (Some(p), Some((session, _))) = (&mut playing, &now) {
                    match p.gif.step() {
                        Ok(ms) => {
                            let (from, to) = ((p.gif.w, p.gif.h), p.size);
                            let frame = if from == to {
                                Rgba {
                                    w: to.0,
                                    h: to.1,
                                    data: p.gif.canvas.clone(),
                                }
                            } else {
                                crate::edit::shrink(from, &p.gif.canvas, to.0, to.1)
                            };
                            answer(Answer::Frame(*session, flatten(frame, colors.stage)));
                            p.due = (p.due + Duration::from_millis(ms)).max(Instant::now());
                        }
                        Err(_) => playing = None,
                    }
                }
                continue;
            }
        };
        let Some(ask) = ask else {
            (now, playing) = (None, None);
            continue;
        };
        let shown = now.take_if(|(session, _)| *session == ask.session);
        let path = wic::explorer::selected(ask.window, ask.desktop);
        match (path, shown) {
            // Still the same file.
            (Some(path), Some(shown)) if path == shown.1 => now = Some(shown),
            (Some(path), shown) if photos::is_photo(&path) && !path.is_dir() => {
                if shown.is_none() {
                    colors = Colors::load();
                }
                let (look, gif) = look(&path, ask.room, colors);
                playing = gif.zip(look.picture.as_ref()).map(|(gif, p)| Playing {
                    gif,
                    size: (p.w, p.h),
                    due: Instant::now(),
                });
                answer(Answer::Show(ask.session, look));
                now = Some((ask.session, path));
            }
            // Passing a file that isn't a picture keeps the last one up.
            (Some(_), Some(shown)) => now = Some(shown),
            _ => {
                playing = None;
                answer(Answer::Nothing(ask.session));
            }
        }
    }
}

// ---- The window and the keys ----

struct Helper {
    window: Handle,
    hook: Handle,
    asks: Sender<Option<Ask>>,
    answers: Receiver<Answer>,
    session: u64,
    /// What the preview is open for, from the key press on.
    open: Option<Ask>,
    look: Option<Look>,
    space_held: bool,
    typed: Option<Instant>,
}

thread_local! {
    static HELPER: RefCell<Option<Helper>> = const { RefCell::new(None) };
}

/// Runs `f` on the helper; skipped if Windows calls back in while it is busy.
fn with<T>(f: impl FnOnce(&mut Helper) -> T) -> Option<T> {
    HELPER.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}

fn class_of(window: Handle) -> String {
    let mut name = [0u16; 64];
    // SAFETY: the length is the buffer's own; a stale handle gives an empty name.
    let len = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..len.max(0) as usize])
}

/// Whether a window of this class is Explorer's, and then whether it's the desktop.
fn place_of(class: &str) -> Option<bool> {
    match class {
        "CabinetWClass" | "ExploreWClass" => Some(false),
        "Progman" | "WorkerW" => Some(true),
        _ => None,
    }
}

/// Whether the keyboard is in the list of files, not in a name, the search or the address.
fn in_file_list(window: Handle) -> bool {
    // SAFETY: `info` is a live local that says its own size; an all-zero one is valid.
    let focus = unsafe {
        let mut info: ThreadInfo = std::mem::zeroed();
        info.size = size_of::<ThreadInfo>() as u32;
        let thread = GetWindowThreadProcessId(window, null_mut());
        GetGUIThreadInfo(thread, &raw mut info);
        info.focus
    };
    ["DirectUIHWND", "SysListView32", "SHELLDLL_DefView"].contains(&class_of(focus).as_str())
}

fn room_at(window: Handle) -> Room {
    const NEAREST: u32 = 2;
    let mut info = MonitorInfo {
        size: size_of::<MonitorInfo>() as u32,
        ..MonitorInfo::default()
    };
    let (mut x, mut y) = (96u32, 96u32);
    // SAFETY: every pointer is to a live local.
    unsafe {
        let monitor = MonitorFromWindow(window, NEAREST);
        GetMonitorInfoW(monitor, &raw mut info);
        GetDpiForMonitor(monitor, 0, &raw mut x, &raw mut y);
    }
    Room {
        work: info.work,
        scale: x as f32 / 96.0,
    }
}

/// Whether a key writes something, as when typing a name to jump to it.
fn writes(key: u32) -> bool {
    matches!(key, 0x30..=0x5A | 0x60..=0x6F | 0xBA..=0xE2)
}

const SPACE: u32 = 0x20;
const ESCAPE: u32 = 0x1B;

impl Helper {
    /// Listens to the keyboard only while `front` is Explorer or the desktop.
    fn front_changed(&mut self, front: Handle) {
        if self.open.is_some_and(|ask| ask.window != front as isize) {
            self.close();
        }
        let wanted = place_of(&class_of(front)).is_some();
        // SAFETY: `on_key` has the signature Windows expects and lives as long as the process;
        // the hook is removed once.
        unsafe {
            if wanted && self.hook.is_null() {
                const KEYBOARD_LL: i32 = 13;
                self.hook = SetWindowsHookExW(KEYBOARD_LL, on_key, GetModuleHandleW(null()), 0);
            } else if !wanted && !self.hook.is_null() {
                UnhookWindowsHookEx(self.hook);
                self.hook = null_mut();
                self.space_held = false;
                self.typed = None;
            }
        }
    }

    /// A key went down in Explorer. Returns whether to keep it from Explorer.
    fn key_down(&mut self, key: u32, modified: bool) -> bool {
        if modified || !(key == SPACE || key == ESCAPE || writes(key)) {
            return false;
        }
        // SAFETY: takes nothing.
        let front = unsafe { GetForegroundWindow() };
        let Some(desktop) = place_of(&class_of(front)) else {
            return false;
        };
        if !in_file_list(front) {
            return false;
        }
        if key == ESCAPE {
            let was_open = self.open.is_some();
            self.close();
            return was_open;
        }
        if key != SPACE {
            self.typed = Some(Instant::now());
            return false;
        }
        let repeated = std::mem::replace(&mut self.space_held, true);
        if self.open.is_some() {
            if !repeated {
                self.close();
            }
            return true;
        }
        if repeated {
            return false;
        }
        if self.typed.is_some_and(|at| at.elapsed() < TYPING) {
            // "my photo": the name goes on after the space.
            self.typed = Some(Instant::now());
            return false;
        }
        self.session += 1;
        let ask = Ask {
            session: self.session,
            window: front as isize,
            desktop,
            room: room_at(front),
        };
        self.open = Some(ask);
        let _ = self.asks.send(Some(ask));
        false
    }

    fn close(&mut self) {
        if self.open.take().is_some() {
            self.look = None;
            let _ = self.asks.send(None);
            // SAFETY: our own window and timer.
            unsafe {
                KillTimer(self.window, 1);
                ShowWindow(self.window, 0);
            }
        }
    }

    /// Looks for a new selection while the preview is up.
    fn follow(&mut self) {
        // SAFETY: takes nothing.
        let front = unsafe { GetForegroundWindow() };
        match self.open {
            Some(ask) if ask.window == front as isize => {
                let _ = self.asks.send(Some(ask));
            }
            _ => self.close(),
        }
    }

    fn receive(&mut self) {
        while let Ok(answer) = self.answers.try_recv() {
            let Some(ask) = self.open else { continue };
            match answer {
                Answer::Show(session, look) if session == ask.session => self.show(look, ask.room),
                Answer::Frame(session, frame) if session == ask.session => {
                    if let Some(look) = &mut self.look {
                        look.picture = Some(frame);
                        self.redraw();
                    }
                }
                Answer::Nothing(session) if session == ask.session => self.close(),
                _ => {}
            }
        }
    }

    fn redraw(&self) {
        // SAFETY: our own window.
        unsafe { InvalidateRect(self.window, null(), 0) };
    }

    fn show(&mut self, look: Look, room: Room) {
        const TOPMOST: Handle = -1isize as Handle;
        const NO_ACTIVATE_AND_SHOW: u32 = 0x10 | 0x40;
        const BORDER_COLOR: u32 = 34;
        let at = place(look.picture.as_ref().map(|p| (p.w, p.h)), room);
        let (title, line) = (wide(&look.name), gdi(look.colors.line));
        self.look = Some(look);
        // SAFETY: our own window; the title ends in a zero and the color is a live local.
        unsafe {
            SetWindowTextW(self.window, title.as_ptr());
            DwmSetWindowAttribute(self.window, BORDER_COLOR, &raw const line, 4);
            SetWindowPos(
                self.window,
                TOPMOST,
                at.left,
                at.top,
                at.right - at.left,
                at.bottom - at.top,
                NO_ACTIVATE_AND_SHOW,
            );
            SetTimer(self.window, 1, FOLLOW_MS, null());
        }
        self.redraw();
    }

    /// Draws the window's content into `dc`.
    fn draw(&self, dc: Handle, area: Rect) {
        let (Some(look), Some(ask)) = (&self.look, self.open) else {
            return;
        };
        let scale = ask.room.scale;
        let px = |points: f32| (points * scale).round() as i32;
        let c = look.colors;
        // SAFETY: `dc` is valid for the whole call, and every object made here is freed here.
        let fill = |area: Rect, color: u32| unsafe {
            let brush = CreateSolidBrush(gdi(color));
            FillRect(dc, &raw const area, brush);
            DeleteObject(brush);
        };
        const LEFT: u32 = 0;
        const CENTER: u32 = 1;
        const RIGHT: u32 = 2;
        const WRAP: u32 = 0x10;
        /// One line in the middle, ending in "…" when it's too long.
        const LINE: u32 = 0x4 | 0x20 | 0x8000;
        /// Don't read "&" as an underline.
        const PLAIN: u32 = 0x800;
        const MEASURE: u32 = 0x400;
        // Returns how wide the text is.
        let write = |text: &str, mut area: Rect, bold: bool, color: u32, how: u32| unsafe {
            let (text, face) = (wide(text), wide("Segoe UI"));
            let weight = if bold { 600 } else { 400 };
            const CLEARTYPE: u32 = 5;
            let font = CreateFontW(
                -px(13.0),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                1,
                0,
                0,
                CLEARTYPE,
                0,
                face.as_ptr(),
            );
            let before = SelectObject(dc, font);
            SetBkMode(dc, 1);
            SetTextColor(dc, gdi(color));
            DrawTextW(dc, text.as_ptr(), -1, &raw mut area, how | PLAIN);
            SelectObject(dc, before);
            DeleteObject(font);
            area.right - area.left
        };
        let Some(p) = &look.picture else {
            fill(area, c.bar);
            let inner = Rect {
                left: px(24.0),
                right: area.right - px(24.0),
                top: px(40.0),
                bottom: px(62.0),
            };
            write(&look.name, inner, true, c.text, CENTER | LINE);
            let below = Rect {
                top: px(68.0),
                bottom: area.bottom - px(12.0),
                ..inner
            };
            write(&look.about, below, false, c.faint, CENTER | WRAP);
            return;
        };
        let stage = area.bottom - px(BAR);
        fill(
            Rect {
                bottom: stage,
                ..area
            },
            c.stage,
        );
        fill(Rect { top: stage, ..area }, c.bar);
        let header = BitmapHeader {
            size: 40,
            width: p.w as i32,
            // Rows from the top down.
            height: -(p.h as i32),
            planes: 1,
            bits: 32,
            ..BitmapHeader::default()
        };
        // SAFETY: `data` holds `w` by `h` pixels of four bytes, as the header says.
        unsafe {
            SetDIBitsToDevice(
                dc,
                (area.right - p.w as i32) / 2,
                (stage - p.h as i32) / 2,
                p.w,
                p.h,
                0,
                0,
                0,
                p.h,
                p.data.as_ptr().cast(),
                &raw const header,
                0,
            );
        }
        let bar = Rect {
            left: px(14.0),
            right: area.right - px(14.0),
            top: stage,
            bottom: area.bottom,
        };
        let measured = Rect { right: 0, ..bar };
        let size = write(&look.about, measured, false, c.faint, LEFT | 0x20 | MEASURE).max(0);
        write(&look.about, bar, false, c.faint, RIGHT | LINE);
        let left = Rect {
            right: bar.right - size - px(16.0),
            ..bar
        };
        write(&look.name, left, true, c.text, LEFT | LINE);
    }
}

unsafe extern "system" fn on_key(code: i32, w: usize, l: isize) -> isize {
    // SAFETY: with code 0, Windows passes a `KBDLLHOOKSTRUCT` that lives for the call.
    unsafe {
        if code == 0 {
            let info = &*(l as *const KeyInfo);
            let down = w == WM_KEYDOWN || w == WM_SYSKEYDOWN;
            if down {
                const ALT_DOWN: u32 = 0x20;
                // Shift, Ctrl and the two Windows keys.
                let modified = info.flags & ALT_DOWN != 0
                    || [0x10, 0x11, 0x5B, 0x5C]
                        .iter()
                        .any(|k| GetAsyncKeyState(*k) < 0);
                if with(|h| h.key_down(info.key, modified)) == Some(true) {
                    return 1;
                }
            } else if info.key == SPACE {
                with(|h| h.space_held = false);
            }
        }
        CallNextHookEx(null_mut(), code, w, l)
    }
}

unsafe extern "system" fn on_front(
    _: Handle,
    _: u32,
    window: Handle,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    with(|h| h.front_changed(window));
}

unsafe extern "system" fn on_message(window: Handle, message: u32, w: usize, l: isize) -> isize {
    const NO_ACTIVATE: isize = 3;
    match message {
        WM_PAINT => {
            // SAFETY: the paint is begun and ended once, and the buffer freed after its last use.
            unsafe {
                let mut info: PaintInfo = std::mem::zeroed();
                let mut area = Rect::default();
                let dc = BeginPaint(window, &raw mut info);
                GetClientRect(window, &raw mut area);
                // Drawn off screen first, so nothing flickers.
                let buffer = CreateCompatibleDC(dc);
                let bitmap = CreateCompatibleBitmap(dc, area.right, area.bottom);
                let before = SelectObject(buffer, bitmap);
                with(|h| h.draw(buffer, area));
                const COPY: u32 = 0x00CC_0020;
                BitBlt(dc, 0, 0, area.right, area.bottom, buffer, 0, 0, COPY);
                SelectObject(buffer, before);
                DeleteObject(bitmap);
                DeleteDC(buffer);
                EndPaint(window, &raw const info);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => NO_ACTIVATE,
        WM_LBUTTONUP => {
            with(Helper::close);
            0
        }
        WM_TIMER => {
            with(Helper::follow);
            0
        }
        WM_ANSWER => {
            with(Helper::receive);
            0
        }
        WM_CLOSE => {
            // SAFETY: our own window, on its own thread.
            unsafe { DestroyWindow(window) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        // SAFETY: passes on exactly what Windows gave.
        _ => unsafe { DefWindowProcW(window, message, w, l) },
    }
}

/// Runs the preview until it's switched off.
pub(crate) fn run() {
    // One at a time, and the newest wins: after an update the old one makes way.
    let name = wide("voidframe-preview");
    // SAFETY: the name ends in a zero. The mutex is held until the process ends.
    let lock = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
    const TIMED_OUT: u32 = 258;
    // SAFETY: `lock` stays open.
    if unsafe { WaitForSingleObject(lock, 0) } == TIMED_OUT {
        stop();
        // SAFETY: as above.
        if unsafe { WaitForSingleObject(lock, 3000) } == TIMED_OUT {
            return;
        }
    }
    const PER_MONITOR: isize = -4;
    const DROP_SHADOW: u32 = 0x2_0000;
    const POPUP: u32 = 0x8000_0000;
    // Never active, not in the taskbar, above the rest.
    const EXTRA: u32 = 0x0800_0000 | 0x80 | 0x8;
    const ARROW: *const u16 = 32512 as *const u16;
    const CORNERS: u32 = 33;
    let round = 2u32;
    let class_name = wide(CLASS);
    // SAFETY: the class name outlives the calls, and `on_message` the process.
    let window = unsafe {
        SetProcessDpiAwarenessContext(PER_MONITOR);
        let instance = GetModuleHandleW(null());
        let class = WindowClass {
            size: size_of::<WindowClass>() as u32,
            style: DROP_SHADOW,
            proc: on_message,
            extra: [0; 2],
            instance,
            icon: null_mut(),
            cursor: LoadCursorW(null_mut(), ARROW),
            brush: null_mut(),
            menu: null(),
            name: class_name.as_ptr(),
            small_icon: null_mut(),
        };
        RegisterClassExW(&raw const class);
        let window = CreateWindowExW(
            EXTRA,
            class_name.as_ptr(),
            class_name.as_ptr(),
            POPUP,
            0,
            0,
            10,
            10,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        );
        // Windows 10 has square corners, and ignores this.
        DwmSetWindowAttribute(window, CORNERS, &raw const round, 4);
        window
    };
    if window.is_null() {
        return;
    }
    let (asks, asked) = mpsc::channel();
    let (tx, answers) = mpsc::channel();
    let to = window as isize;
    crate::loader::spawn("voidframe-preview", move || {
        work(&asked, &|answer| {
            let _ = tx.send(answer);
            // SAFETY: only posts; a window that's gone makes it fail.
            unsafe { PostMessageW(to as Handle, WM_ANSWER, 0, 0) };
        });
    });
    HELPER.with(|h| {
        *h.borrow_mut() = Some(Helper {
            window,
            hook: null_mut(),
            asks,
            answers,
            session: 0,
            open: None,
            look: None,
            space_held: false,
            typed: None,
        });
    });
    const FOREGROUND: u32 = 3;
    // SAFETY: `on_front` lives as long as the process and is called on this thread, from the
    // message loop below; `message` is a live local.
    unsafe {
        SetWinEventHook(FOREGROUND, FOREGROUND, null_mut(), on_front, 0, 0, 0);
        let front = GetForegroundWindow();
        with(|h| h.front_changed(front));
        let mut message: Message = std::mem::zeroed();
        while GetMessageW(&raw mut message, null_mut(), 0, 0) > 0 {
            DispatchMessageW(&raw const message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROOM: Room = Room {
        work: Rect {
            left: 1920,
            top: 0,
            right: 3920,
            bottom: 1000,
        },
        scale: 1.0,
    };

    #[test]
    fn pictures_fit_the_screen_and_small_ones_keep_their_size() {
        assert_eq!(fit(100, 50, ROOM), (100, 50));
        assert_eq!(fit(16_000, 1000, ROOM), (1600, 100));
        let (w, h) = fit(3000, 4000, ROOM);
        assert!(h as f32 <= 1000.0 * FILL - BAR && w < h);
        // The window is centered on the screen it opens on, with room for the name.
        let at = place(Some((1000, 600)), ROOM);
        assert_eq!((at.left, at.right), (2420, 3420));
        assert_eq!(at.bottom - at.top, 638);
        let tiny = place(Some((16, 16)), ROOM);
        assert_eq!(tiny.right - tiny.left, SMALLEST.0 as i32);
    }

    #[test]
    fn see_through_parts_show_the_background() {
        let p = Rgba {
            w: 2,
            h: 1,
            data: vec![10, 20, 30, 255, 200, 200, 200, 0],
        };
        let flat = flatten(p, 0x112233);
        assert_eq!(flat.data, [30, 20, 10, 255, 0x33, 0x22, 0x11, 255]);
        assert_eq!(gdi(0x112233), 0x332211);
    }

    #[test]
    fn only_explorer_and_the_desktop_count() {
        assert_eq!(place_of("CabinetWClass"), Some(false));
        assert_eq!(place_of("Progman"), Some(true));
        assert_eq!(place_of("Notepad"), None);
        assert!(writes(0x41) && !writes(SPACE) && !writes(0x27));
    }

    #[test]
    fn a_broken_file_says_so() {
        let file = std::env::temp_dir().join(format!("voidframe-bad-{}.jpg", std::process::id()));
        std::fs::write(&file, b"not a picture").unwrap();
        let (look, gif) = look(&file, ROOM, Colors::default());
        std::fs::remove_file(&file).unwrap();
        assert!(look.picture.is_none() && gif.is_none() && !look.about.is_empty());
    }
}
