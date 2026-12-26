//! The file selected in a File Explorer window or on the desktop, asked of Explorer itself.

use super::*;
use std::path::PathBuf;

static CLSID_SHELL_WINDOWS: Guid = Guid(
    0x9ba0_5972,
    0xf6a8,
    0x11cf,
    [0xa4, 0x42, 0x00, 0xa0, 0xc9, 0x0a, 0x8f, 0x39],
);
static IID_SHELL_WINDOWS: Guid = Guid(
    0x85cb_6900,
    0x4d95,
    0x11cf,
    [0x96, 0x0c, 0x00, 0x80, 0xc7, 0xf4, 0xee, 0x85],
);
static IID_SERVICE_PROVIDER: Guid = Guid(
    0x6d51_40c1,
    0x7436,
    0x11ce,
    [0x80, 0x34, 0x00, 0xaa, 0x00, 0x60, 0x09, 0xfa],
);
static SID_TOP_LEVEL_BROWSER: Guid = Guid(
    0x4c96_be40,
    0x915c,
    0x11cf,
    [0x99, 0xd3, 0x00, 0xaa, 0x00, 0x4a, 0xe8, 0x37],
);
static IID_SHELL_BROWSER: Guid = Guid(0x0002_14e2, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
static IID_FOLDER_VIEW2: Guid = Guid(
    0x1af3_a467,
    0x214f,
    0x4298,
    [0x90, 0x8e, 0x06, 0xb0, 0x3e, 0x0b, 0x39, 0xf9],
);

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, how: u32) -> Hr;
    fn CoTaskMemFree(memory: *mut c_void);
}

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowExW(
        parent: *mut c_void,
        after: *mut c_void,
        class: *const u16,
        title: *const u16,
    ) -> *mut c_void;
    fn GetAncestor(window: *mut c_void, which: u32) -> *mut c_void;
}

/// Readies this thread for [`selected`]. Explorer answers some of its questions only when they
/// come from a single-threaded apartment.
pub(crate) fn start() {
    const SINGLE_THREADED: u32 = 2;
    // SAFETY: called once, first thing on a thread of voidframe's own that keeps it to its end.
    unsafe { CoInitializeEx(null_mut(), SINGLE_THREADED) };
}

/// The first selected file in the Explorer window `window`, or on the desktop. `None` when
/// nothing is selected, or what is selected isn't a file on a disk. Call [`start`] first.
pub(crate) fn selected(window: isize, desktop: bool) -> Option<PathBuf> {
    let mut out = null_mut();
    // SAFETY: both ids live for the call and `out` is writable. 4 is `CLSCTX_LOCAL_SERVER`.
    ok(unsafe {
        CoCreateInstance(
            &raw const CLSID_SHELL_WINDOWS,
            null_mut(),
            4,
            &raw const IID_SHELL_WINDOWS,
            &raw mut out,
        )
    })
    .ok()?;
    let windows = NonNull::new(out).map(Com)?;
    let browser = if desktop {
        desktop_browser(&windows)
    } else {
        window_browser(&windows, window as *mut c_void)
    }?;
    selection(&browser).ok()
}

fn browser_of(dispatch: &Com) -> Res<Com> {
    let provider = query(dispatch, &IID_SERVICE_PROVIDER)?;
    // SAFETY: slot 3 is `IServiceProvider::QueryService`.
    unsafe {
        make!(
            provider,
            3(*const Guid, *const Guid)(&raw const SID_TOP_LEVEL_BROWSER, &raw const IID_SHELL_BROWSER)
        )
    }
}

fn desktop_browser(windows: &Com) -> Option<Com> {
    const DESKTOP: i32 = 8;
    const NEED_DISPATCH: i32 = 1;
    const I4: u16 = 3;
    // The desktop folder's id is 0.
    let (mut place, mut empty, mut window) = (Variant::new(I4, 0), Variant::new(0, 0), 0i32);
    // SAFETY: slot 15 is `IShellWindows::FindWindowSW`; every pointer is to a live local.
    let found = unsafe {
        make!(
            windows,
            15(*mut Variant, *mut Variant, i32, *mut i32, i32)(
                &raw mut place,
                &raw mut empty,
                DESKTOP,
                &raw mut window,
                NEED_DISPATCH
            )
        )
    };
    browser_of(&found.ok()?).ok()
}

fn window_browser(windows: &Com, window: *mut c_void) -> Option<Com> {
    const ROOT: u32 = 2;
    const I4: u16 = 3;
    let tab_class = wide("ShellTabWindowClass");
    // The open tab is the topmost one. Windows 10 has no tabs.
    // SAFETY: the class name ends in a zero and outlives the call.
    let tab = unsafe { FindWindowExW(window, null_mut(), tab_class.as_ptr(), null()) };
    let mut count = 0i32;
    // SAFETY: slot 7 is `IShellWindows::get_Count`.
    unsafe { call!(windows, 7(*mut i32)(&raw mut count)) }.ok()?;
    (0..count).find_map(|at| {
        // SAFETY: slot 8 is `IShellWindows::Item`, which takes its `VARIANT` by value; slot 3 of
        // the browser is `IOleWindow::GetWindow`.
        unsafe {
            let item = make!(windows, 8(Variant)(Variant::new(I4, at as u64))).ok()?;
            let browser = browser_of(&item).ok()?;
            let mut own = null_mut();
            call!(browser, 3(*mut *mut c_void)(&raw mut own)).ok()?;
            let ours = if tab.is_null() {
                GetAncestor(own, ROOT) == window
            } else {
                own == tab
            };
            ours.then_some(browser)
        }
    })
}

fn selection(browser: &Com) -> Res<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    const FILE_PATH: u32 = 0x8005_8000;
    // SAFETY: slot 15 is `IShellBrowser::QueryActiveShellView`, 32 `IFolderView2::GetSelection`,
    // 8 `IShellItemArray::GetItemAt` and 5 `IShellItem::GetDisplayName`, whose text ends in a
    // zero and is ours to free.
    unsafe {
        let view = query(&make!(browser, 15()())?, &IID_FOLDER_VIEW2)?;
        let items = make!(view, 32(i32)(0))?;
        let item = make!(items, 8(u32)(0))?;
        let mut name: *mut u16 = null_mut();
        call!(item, 5(u32, *mut *mut u16)(FILE_PATH, &raw mut name))?;
        if name.is_null() {
            return Err(Error(0));
        }
        let len = (0..).take_while(|&i| *name.add(i) != 0).count();
        let path = std::ffi::OsString::from_wide(std::slice::from_raw_parts(name, len));
        CoTaskMemFree(name.cast());
        Ok(path.into())
    }
}
