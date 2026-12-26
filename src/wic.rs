//! Pictures in and out of memory through Windows' own imaging library (WIC) and the shell's
//! thumbnail cache, so voidframe ships no decoders: whatever Windows can open, it can show.
//!
//! COM objects are called through their vtables by slot number; the numbers follow the method
//! order in `wincodec.h` and `shobjidl_core.h`, counting `IUnknown`'s three methods first.
#![allow(unsafe_code)]

use crate::edit::{Orient, Rgba};
use std::ffi::c_void;
use std::path::Path;
use std::ptr::{NonNull, null, null_mut};
use std::sync::OnceLock;

/// The largest picture voidframe decodes, in pixels (a 400-megapixel RGBA buffer is 1.6 GB).
const MAX_PIXELS: u64 = 400_000_000;

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct Guid(u32, u16, u16, [u8; 8]);

static CLSID_FACTORY: Guid = Guid(
    0x317d_06e8,
    0x5f24,
    0x433d,
    [0xbd, 0xf7, 0x79, 0xce, 0x68, 0xd8, 0xab, 0xc2],
);
static IID_FACTORY: Guid = Guid(
    0xec5e_c8a9,
    0xc395,
    0x4314,
    [0x9c, 0x77, 0x54, 0xd7, 0xa9, 0x35, 0xff, 0x70],
);
static IID_BLOCK_READER: Guid = Guid(
    0xfeaa_2a8d,
    0xb3f3,
    0x43e4,
    [0xb2, 0x5c, 0xd1, 0xde, 0x99, 0x0a, 0x1a, 0xe1],
);
static IID_BLOCK_WRITER: Guid = Guid(
    0x08fb_9676,
    0xb444,
    0x41e8,
    [0x8d, 0xbe, 0x6a, 0x53, 0xa5, 0x42, 0xbf, 0xf1],
);
static IID_SHELL_IMAGE_FACTORY: Guid = Guid(
    0xbcc1_8b79,
    0xba16,
    0x442f,
    [0x80, 0xc4, 0x8a, 0x59, 0xc3, 0x0c, 0x46, 0x3b],
);

/// The pixel formats that share WIC's common GUID and differ in the last byte.
const fn wic_format(last: u8) -> Guid {
    Guid(
        0x6fdd_c324,
        0x4e03,
        0x4bfe,
        [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, last],
    )
}
static GRAY8: Guid = wic_format(0x08);
static BGR24: Guid = wic_format(0x0c);
static BGR32: Guid = wic_format(0x0e);
static BGRA32: Guid = wic_format(0x0f);
static PBGRA32: Guid = wic_format(0x10);
static RGBA32: Guid = Guid(
    0xf5c7_ad2d,
    0x6a8d,
    0x43dd,
    [0xa7, 0xa8, 0xa2, 0x99, 0x35, 0x26, 0x1a, 0xe9],
);

const JPEG: Guid = Guid(
    0x19e4_a5aa,
    0x5662,
    0x4fc5,
    [0xa0, 0xc0, 0x17, 0x58, 0x02, 0x8e, 0x10, 0x57],
);
const PNG: Guid = Guid(
    0x1b7c_faf4,
    0x713f,
    0x473c,
    [0xbb, 0xcd, 0x61, 0x37, 0x42, 0x5f, 0xae, 0xaf],
);
const BMP: Guid = Guid(
    0x0af1_d87e,
    0xfcfe,
    0x4188,
    [0xbd, 0xeb, 0xa7, 0x90, 0x64, 0x71, 0xcb, 0xe3],
);
const TIFF: Guid = Guid(
    0x163b_cc30,
    0xe2e9,
    0x4f0b,
    [0x96, 0x1d, 0xa3, 0xe9, 0xfd, 0xb7, 0x88, 0xa3],
);
const GIF: Guid = Guid(
    0x1f8a_5601,
    0x7d4d,
    0x4cbd,
    [0x9c, 0x82, 0x1b, 0xc8, 0xd4, 0xee, 0xb9, 0xa5],
);
static ICO: Guid = Guid(
    0xa3a8_60c4,
    0x338f,
    0x4c17,
    [0x91, 0x9a, 0xfb, 0xa4, 0xb5, 0x62, 0x8f, 0x21],
);
static HEIF: Guid = Guid(
    0xe1e6_2521,
    0x6787,
    0x405b,
    [0xa3, 0x39, 0x50, 0x07, 0x15, 0xb5, 0x76, 0x3f],
);

type Hr = i32;

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hr;
    fn CoIncrementMTAUsage(cookie: *mut *mut c_void) -> Hr;
    fn PropVariantClear(value: *mut Variant) -> Hr;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHCreateItemFromParsingName(
        path: *const u16,
        bind: *mut c_void,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hr;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(window: *mut c_void) -> *mut c_void;
    fn ReleaseDC(window: *mut c_void, dc: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn GetObjectW(object: *mut c_void, size: i32, out: *mut c_void) -> i32;
    fn GetDIBits(
        dc: *mut c_void,
        bitmap: *mut c_void,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        info: *mut BitmapInfo,
        usage: u32,
    ) -> i32;
    fn DeleteObject(object: *mut c_void) -> i32;
}

/// `BITMAP`.
#[repr(C)]
#[derive(Default)]
struct Bitmap {
    kind: i32,
    width: i32,
    height: i32,
    stride: i32,
    planes: u16,
    bits: u16,
    data: usize,
}

/// `BITMAPINFO` with a header and room for one color.
#[repr(C)]
#[derive(Default)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bits: u16,
    compression: u32,
    image_size: u32,
    x_per_meter: i32,
    y_per_meter: i32,
    used: u32,
    important: u32,
    colors: [u32; 1],
}

/// `PROPVARIANT` / `VARIANT`: a type, then 16 bytes of value on 64-bit Windows.
#[repr(C)]
struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: [u64; 2],
}

impl Variant {
    const fn new(kind: u16, value: u64) -> Self {
        Variant {
            kind,
            reserved: [0; 3],
            value: [value, 0],
        }
    }
}

/// `PROPBAG2`, naming one encoder option.
#[repr(C)]
struct PropBag {
    kind: u32,
    variant: u16,
    clip_format: u16,
    hint: u32,
    name: *const u16,
    class: Guid,
}

/// One owned reference to a COM object.
struct Com(NonNull<c_void>);

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: slot 2 is `IUnknown::Release`, and this value owns one reference.
        unsafe {
            let table = *self.0.as_ptr().cast::<*const *const c_void>();
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                std::mem::transmute(*table.add(2));
            release(self.0.as_ptr());
        }
    }
}

impl Com {
    fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }
}

/// Calls the method in `slot` of `obj` with the given argument types; a failed `HRESULT` becomes
/// an error naming the step.
macro_rules! call {
    ($obj:expr, $slot:literal ($($ty:ty),*) ($($arg:expr),*)) => {{
        let this = $obj.raw();
        let table = *this.cast::<*const *const c_void>();
        let method: unsafe extern "system" fn(*mut c_void $(, $ty)*) -> Hr =
            std::mem::transmute(*table.add($slot));
        ok(method(this $(, $arg)*))
    }};
}

/// Like `call!`, for methods whose last argument receives a new object.
macro_rules! make {
    ($obj:expr, $slot:literal ($($ty:ty),*) ($($arg:expr),*)) => {{
        let mut out: *mut c_void = null_mut();
        call!($obj, $slot ($($ty,)* *mut *mut c_void) ($($arg,)* &raw mut out))
            .and_then(|()| NonNull::new(out).map(Com).ok_or(Error(0)))
    }};
}

pub(crate) mod explorer;

/// A failed `HRESULT` (0 when an object was missing without one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Error(i32);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "0x{:08X}", self.0 as u32)
    }
}

impl Error {
    /// Windows has no decoder for this file: it may be a type that needs a Store extension.
    pub(crate) fn no_decoder(self) -> bool {
        // WINCODEC_ERR_COMPONENTNOTFOUND, and "unsupported" as the HEIF decoder says without HEVC.
        [0x8898_2F50, 0xC00D_5212].contains(&(self.0 as u32))
    }
}

fn ok(hr: Hr) -> Result<(), Error> {
    if hr < 0 { Err(Error(hr)) } else { Ok(()) }
}

type Res<T> = Result<T, Error>;

pub(crate) fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    text.as_ref().encode_wide().chain([0]).collect()
}

/// Keeps the process's multithreaded COM apartment alive, so any thread can use WIC.
fn start_com() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        let mut cookie = null_mut();
        // SAFETY: thread-safe, and leaves the calling thread's own apartment alone.
        unsafe { CoIncrementMTAUsage(&raw mut cookie) };
    });
}

fn factory() -> Res<Com> {
    start_com();
    let mut out = null_mut();
    // SAFETY: both ids live for the call and `out` is writable.
    ok(unsafe {
        CoCreateInstance(
            &raw const CLSID_FACTORY,
            null_mut(),
            1,
            &raw const IID_FACTORY,
            &raw mut out,
        )
    })?;
    NonNull::new(out).map(Com).ok_or(Error(0))
}

fn query(obj: &Com, iid: &Guid) -> Res<Com> {
    // SAFETY: slot 0 is `QueryInterface(REFIID, void**)`.
    unsafe { make!(obj, 0(*const Guid)(iid)) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Format {
    Jpeg,
    Png,
    Bmp,
    Tiff,
    Gif,
    #[default]
    Other,
}

impl Format {
    /// The format to write for a file name, if voidframe can write it.
    pub(crate) fn for_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "jpg" | "jpeg" | "jpe" | "jfif" => Format::Jpeg,
            "png" => Format::Png,
            "bmp" | "dib" => Format::Bmp,
            "tif" | "tiff" => Format::Tiff,
            _ => return None,
        })
    }
}

/// What a file holds, besides the pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Info {
    /// The upright size, after the camera's orientation is applied.
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub format: Format,
    /// Stored as ordinary 8-bit RGB or gray, so writing it back loses nothing but compression.
    pub plain: bool,
    pub orient: Orient,
}

impl Info {
    /// Whether an edit can replace the file without dropping frames, depth or a color space.
    pub(crate) fn can_overwrite(&self) -> bool {
        self.frames == 1
            && self.plain
            && matches!(self.format, Format::Jpeg | Format::Png | Format::Bmp)
    }
}

/// An open picture file.
struct Source {
    factory: Com,
    decoder: Com,
    frame: Com,
    container: Guid,
    pixel_format: Guid,
    size: (u32, u32),
    frames: u32,
}

fn frame_size(frame: &Com) -> Res<(u32, u32)> {
    let (mut w, mut h) = (0u32, 0u32);
    // SAFETY: slot 3 is `IWICBitmapSource::GetSize`.
    unsafe { call!(frame, 3(*mut u32, *mut u32)(&raw mut w, &raw mut h))? };
    Ok((w, h))
}

fn open(path: &Path) -> Res<Source> {
    const GENERIC_READ: u32 = 0x8000_0000;
    let factory = factory()?;
    let name = wide(path);
    let mut container = Guid(0, 0, 0, [0; 8]);
    let mut pixel_format = container;
    let mut frames = 0u32;
    // SAFETY: slots 3 `CreateDecoderFromFilename`, 5 `GetContainerFormat`, 12 `GetFrameCount`,
    // 13 `GetFrame` and 4 `GetPixelFormat`; every out-pointer is a live local.
    unsafe {
        let decoder = make!(
            factory,
            3(*const u16, *const Guid, u32, u32)(name.as_ptr(), null(), GENERIC_READ, 0)
        )?;
        call!(decoder, 5(*mut Guid)(&raw mut container))?;
        call!(decoder, 12(*mut u32)(&raw mut frames))?;
        let mut frame = make!(decoder, 13(u32)(0))?;
        let mut size = frame_size(&frame)?;
        if container == ICO {
            // An icon's frames are the same picture at several sizes: show the largest.
            for at in 1..frames {
                let other = make!(decoder, 13(u32)(at))?;
                let s = frame_size(&other)?;
                if s.0 > size.0 {
                    (frame, size) = (other, s);
                }
            }
            frames = 1;
        }
        call!(frame, 4(*mut Guid)(&raw mut pixel_format))?;
        Ok(Source {
            factory,
            decoder,
            frame,
            container,
            pixel_format,
            size,
            frames,
        })
    }
}

/// Reads one metadata value by its WIC query or Windows property name.
fn metadata(owner: &Com, name: &str) -> Option<Value> {
    let name = wide(name);
    let mut v = Variant::new(0, 0);
    // SAFETY: slot 8 is `GetMetadataQueryReader` on both decoders and frames; slot 5 of the
    // reader is `GetMetadataByName`, which fills `v`; `PropVariantClear` frees what it holds.
    unsafe {
        let reader = make!(owner, 8()()).ok()?;
        call!(
            reader,
            5(*const u16, *mut Variant)(name.as_ptr(), &raw mut v)
        )
        .ok()?;
        let raw = v.value[0];
        let value = match v.kind {
            5 => Some(Value::Number(f64::from_bits(raw))),
            4 => Some(Value::Number(f64::from(f32::from_bits(raw as u32)))),
            17 => Some(Value::Number(f64::from(raw as u8))),
            18 => Some(Value::Number(f64::from(raw as u16))),
            19 => Some(Value::Number(f64::from(raw as u32))),
            64 => Some(Value::Time(raw)),
            31 => {
                let p = raw as *const u16;
                (!p.is_null()).then(|| {
                    let len = (0..).take_while(|&i| *p.add(i) != 0).count();
                    Value::Text(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)))
                })
            }
            30 => {
                let p = raw as *const std::ffi::c_char;
                (!p.is_null()).then(|| {
                    Value::Text(std::ffi::CStr::from_ptr(p).to_string_lossy().into_owned())
                })
            }
            _ => None,
        };
        PropVariantClear(&raw mut v);
        value
    }
}

enum Value {
    Number(f64),
    Text(String),
    /// A `FILETIME`: 100 ns steps since 1601, UTC.
    Time(u64),
}

impl Value {
    fn number(self) -> Option<f64> {
        match self {
            Value::Number(n) if n.is_finite() => Some(n),
            _ => None,
        }
    }

    fn text(self) -> Option<String> {
        match self {
            Value::Text(t) => Some(t.trim().to_owned()).filter(|t| !t.is_empty()),
            _ => None,
        }
    }
}

impl Source {
    fn info(&self, path: &Path) -> Info {
        // HEIF says to ignore the Exif tag: its own rotation is part of decoding.
        let orient = if self.container == HEIF {
            Orient::default()
        } else {
            metadata(&self.frame, "System.Photo.Orientation")
                .and_then(Value::number)
                .map_or(Orient::default(), |n| Orient::from_exif(n as u16))
        };
        let format = match self.container {
            JPEG => Format::Jpeg,
            PNG => Format::Png,
            BMP => Format::Bmp,
            TIFF => Format::Tiff,
            GIF => Format::Gif,
            _ => Format::Other,
        };
        let (w, h) = self.canvas();
        let (width, height) = orient.size(w, h);
        Info {
            width,
            height,
            // Windows shows an animated PNG's first frame only; saving would drop the rest.
            frames: if format == Format::Png && is_animated_png(path) {
                2
            } else {
                self.frames
            },
            format,
            plain: self.plain(),
            orient,
        }
    }

    fn plain(&self) -> bool {
        let f = self.pixel_format;
        // 0x01-0x04 are palettes, 0x05-0x08 black and white and gray up to 8 bits.
        (0x01..=0x08).any(|last| f == wic_format(last))
            || [BGR24, BGR32, BGRA32, PBGRA32, RGBA32, wic_format(0x0d)].contains(&f)
    }

    /// The size to show: a GIF's frames can be smaller than the whole picture.
    fn canvas(&self) -> (u32, u32) {
        if self.container == GIF {
            let side = |name| {
                metadata(&self.decoder, name)
                    .and_then(Value::number)
                    .map(|n| n as u32)
                    .filter(|n| *n > 0)
            };
            if let (Some(w), Some(h)) = (side("/logscrdesc/Width"), side("/logscrdesc/Height")) {
                return (w, h);
            }
        }
        self.size
    }

    fn converted(&self, source: &Com, to: &Guid) -> Res<Com> {
        // SAFETY: slot 10 `CreateFormatConverter`, slot 8 `IWICFormatConverter::Initialize`.
        unsafe {
            let c = make!(self.factory, 10()())?;
            call!(
                c,
                8(*mut c_void, *const Guid, u32, *mut c_void, f64, u32)(
                    source.raw(),
                    to,
                    0,
                    null_mut(),
                    0.0,
                    1
                )
            )?;
            Ok(c)
        }
    }

    fn scaled(&self, source: &Com, w: u32, h: u32) -> Res<Com> {
        const FANT: u32 = 3;
        // SAFETY: slot 11 `CreateBitmapScaler`, slot 8 `IWICBitmapScaler::Initialize`.
        unsafe {
            let s = make!(self.factory, 11()())?;
            call!(s, 8(*mut c_void, u32, u32, u32)(source.raw(), w, h, FANT))?;
            Ok(s)
        }
    }

    /// The color space the file asks for, when it isn't sRGB already.
    fn color_context(&self) -> Option<Com> {
        // SAFETY: slot 9 `GetColorContexts`, slot 15 `CreateColorContext`; on the context, slot 6
        // is `GetType`, 7 `GetProfileBytes` and 8 `GetExifColorSpace`.
        unsafe {
            let mut count = 0u32;
            call!(
                self.frame,
                9(u32, *mut *mut c_void, *mut u32)(0, null_mut(), &raw mut count)
            )
            .ok()?;
            let contexts: Vec<Com> = (0..count.min(8))
                .map(|_| make!(self.factory, 15()()))
                .collect::<Res<_>>()
                .ok()?;
            if contexts.is_empty() {
                return None;
            }
            let mut raw: Vec<*mut c_void> = contexts.iter().map(Com::raw).collect();
            call!(
                self.frame,
                9(u32, *mut *mut c_void, *mut u32)(
                    raw.len() as u32,
                    raw.as_mut_ptr(),
                    &raw mut count
                )
            )
            .ok()?;
            contexts.into_iter().find(|c| {
                let mut kind = 0u32;
                if call!(c, 6(*mut u32)(&raw mut kind)).is_err() {
                    return false;
                }
                if kind == 2 {
                    let mut space = 0u32;
                    return call!(c, 8(*mut u32)(&raw mut space)).is_ok() && space == 2;
                }
                let mut len = 0u32;
                if kind != 1
                    || call!(c, 7(u32, *mut u8, *mut u32)(0, null_mut(), &raw mut len)).is_err()
                {
                    return false;
                }
                let mut profile = vec![0u8; len as usize];
                call!(
                    c,
                    7(u32, *mut u8, *mut u32)(len, profile.as_mut_ptr(), &raw mut len)
                )
                .is_ok()
                    && needs_conversion(&profile)
            })
        }
    }

    /// `source` (32-bit BGRA) moved from `from` to sRGB.
    fn to_srgb(&self, source: &Com, from: &Com) -> Res<Com> {
        // SAFETY: slot 15 `CreateColorContext`, its slot 5 `InitializeFromExifColorSpace`;
        // slot 16 `CreateColorTransformer`, its slot 8 `Initialize`.
        unsafe {
            let srgb = make!(self.factory, 15()())?;
            call!(srgb, 5(u32)(1))?;
            let t = make!(self.factory, 16()())?;
            call!(
                t,
                8(*mut c_void, *mut c_void, *mut c_void, *const Guid)(
                    source.raw(),
                    from.raw(),
                    srgb.raw(),
                    &raw const BGRA32
                )
            )?;
            Ok(t)
        }
    }

    /// The frame's pixels, no larger than `max` on its longer side.
    fn pixels(&self, max: u32) -> Res<Rgba> {
        let (w, h) = self.size;
        let (tw, th) = fit_inside(w, h, max);
        if u64::from(tw) * u64::from(th) > MAX_PIXELS {
            return Err(Error(0x8007_000E_u32 as i32));
        }
        let smaller = (tw, th) != (w, h);
        // The JPEG decoder shrinks while decoding when the scaler reads straight from it.
        // Everything else is scaled with premultiplied alpha, so edges don't pick up a fringe.
        let direct = [BGR24, GRAY8, BGR32].contains(&self.pixel_format);
        let sized = match (smaller, direct) {
            (false, _) => None,
            (true, true) => Some(self.scaled(&self.frame, tw, th)?),
            (true, false) => Some(self.scaled(&self.converted(&self.frame, &PBGRA32)?, tw, th)?),
        };
        let sized = sized.as_ref().unwrap_or(&self.frame);
        let source = match self.color_context() {
            Some(from) => self
                .converted(sized, &BGRA32)
                .and_then(|bgra| self.to_srgb(&bgra, &from))
                .and_then(|srgb| self.converted(&srgb, &RGBA32))
                .or_else(|_| self.converted(sized, &RGBA32))?,
            None => self.converted(sized, &RGBA32)?,
        };
        copy_pixels(&source, tw, th)
    }
}

fn copy_pixels(source: &Com, w: u32, h: u32) -> Res<Rgba> {
    let stride = w * 4;
    let mut data = vec![0u8; stride as usize * h as usize];
    // In bands: the buffer size is a 32-bit number and a large picture can pass it.
    let rows = (0x4000_0000 / stride.max(1)).clamp(1, h.max(1));
    let mut y = 0;
    while y < h {
        let n = rows.min(h - y);
        let rect = [0i32, y as i32, w as i32, n as i32];
        let band = &mut data[y as usize * stride as usize..][..n as usize * stride as usize];
        // SAFETY: slot 7 is `IWICBitmapSource::CopyPixels`, writing exactly `band`.
        unsafe {
            call!(
                source,
                7(*const i32, u32, u32, *mut u8)(
                    rect.as_ptr(),
                    stride,
                    band.len() as u32,
                    band.as_mut_ptr()
                )
            )?;
        }
        y += n;
    }
    Ok(Rgba { w, h, data })
}

/// `w` by `h` shrunk (never enlarged) to at most `max` on the longer side.
pub(crate) fn fit_inside(w: u32, h: u32, max: u32) -> (u32, u32) {
    let long = w.max(h);
    if long <= max || long == 0 {
        return (w, h);
    }
    let scale = |v: u32| ((u64::from(v) * u64::from(max) / u64::from(long)) as u32).max(1);
    (scale(w), scale(h))
}

/// Whether an ICC profile describes RGB in some other space than sRGB.
fn needs_conversion(profile: &[u8]) -> bool {
    let has = |needle: &[u8]| profile.windows(needle.len()).any(|w| w == needle);
    let utf16: Vec<u8> = "sRGB".bytes().flat_map(|b| [0, b]).collect();
    profile.get(16..20) == Some(b"RGB ") && !has(b"sRGB") && !has(&utf16)
}

fn is_animated_png(path: &Path) -> bool {
    use std::io::Read;
    let mut head = Vec::new();
    // The animation chunk comes before the picture data.
    let read = std::fs::File::open(path).and_then(|f| f.take(1 << 20).read_to_end(&mut head));
    let end = head
        .windows(4)
        .position(|w| w == b"IDAT")
        .unwrap_or(head.len());
    read.is_ok() && head[..end].windows(4).any(|w| w == b"acTL")
}

/// What a file holds, without decoding the picture.
pub(crate) fn info(path: &Path) -> Res<Info> {
    Ok(open(path)?.info(path))
}

/// Decodes a picture upright and in sRGB, no larger than `max` on its longer side.
pub(crate) fn decode(path: &Path, max: u32) -> Res<(Rgba, Info)> {
    let source = open(path)?;
    let info = source.info(path);
    let picture = if source.container == GIF {
        let mut gif = Gif::new(source)?;
        gif.step()?;
        let (w, h) = fit_inside(gif.w, gif.h, max);
        if (w, h) == (gif.w, gif.h) {
            Rgba {
                w,
                h,
                data: gif.canvas,
            }
        } else {
            crate::edit::shrink((gif.w, gif.h), &gif.canvas, w, h)
        }
    } else {
        source.pixels(max)?
    };
    Ok((info.orient.apply(picture), info))
}

/// An animated GIF played one frame at a time onto a single canvas.
pub(crate) struct Gif {
    source: Source,
    pub w: u32,
    pub h: u32,
    pub canvas: Vec<u8>,
    next: u32,
    /// What to undo before the next frame: the last frame's rectangle, or the canvas under it.
    clear: Option<(u32, u32, u32, u32)>,
    restore: Option<Vec<u8>>,
}

impl Gif {
    pub(crate) fn open(path: &Path) -> Res<Gif> {
        Gif::new(open(path)?)
    }

    fn new(source: Source) -> Res<Gif> {
        let (w, h) = source.canvas();
        if u64::from(w) * u64::from(h) > MAX_PIXELS {
            return Err(Error(0x8007_000E_u32 as i32));
        }
        Ok(Gif {
            source,
            w,
            h,
            canvas: vec![0; w as usize * h as usize * 4],
            next: 0,
            clear: None,
            restore: None,
        })
    }

    /// Draws the next frame (starting over after the last) and gives how long it shows, in ms.
    pub(crate) fn step(&mut self) -> Res<u64> {
        if self.next == 0 {
            self.canvas.fill(0);
            (self.clear, self.restore) = (None, None);
        }
        if let Some(under) = self.restore.take() {
            self.canvas = under;
        }
        if let Some((x, y, w, h)) = self.clear.take() {
            for row in y..y + h {
                let at = (row as usize * self.w as usize + x as usize) * 4;
                self.canvas[at..at + w as usize * 4].fill(0);
            }
        }
        // SAFETY: slot 13 is `IWICBitmapDecoder::GetFrame`.
        let frame = unsafe { make!(self.source.decoder, 13(u32)(self.next))? };
        let number = |name| {
            metadata(&frame, name)
                .and_then(Value::number)
                .unwrap_or(0.0) as u32
        };
        let (fw, fh) = frame_size(&frame)?;
        let (x, y) = (
            number("/imgdesc/Left").min(self.w),
            number("/imgdesc/Top").min(self.h),
        );
        let (delay, disposal) = (number("/grctlext/Delay"), number("/grctlext/Disposal"));
        let picture = copy_pixels(&self.source.converted(&frame, &RGBA32)?, fw, fh)?;
        if disposal == 3 {
            self.restore = Some(self.canvas.clone());
        }
        let (dw, dh) = (fw.min(self.w - x), fh.min(self.h - y));
        for row in 0..dh as usize {
            let from = &picture.data[row * fw as usize * 4..][..dw as usize * 4];
            let at = ((y as usize + row) * self.w as usize + x as usize) * 4;
            for (d, s) in self.canvas[at..at + dw as usize * 4]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(from.as_chunks::<4>().0)
            {
                if s[3] != 0 {
                    d.copy_from_slice(s);
                }
            }
        }
        if disposal == 2 {
            self.clear = Some((x, y, dw, dh));
        }
        self.next = (self.next + 1) % self.source.frames.max(1);
        // Like browsers: "as fast as possible" means ten frames a second.
        Ok(if delay <= 1 {
            100
        } else {
            u64::from(delay) * 10
        })
    }
}

/// What the camera wrote into the file.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Details {
    pub camera: Option<String>,
    pub lens: Option<String>,
    /// Seconds since 1970, UTC.
    pub taken: Option<i64>,
    pub exposure: Option<f64>,
    pub aperture: Option<f64>,
    pub iso: Option<f64>,
    pub focal: Option<f64>,
}

pub(crate) fn details(path: &Path) -> Details {
    let Ok(source) = open(path) else {
        return Details::default();
    };
    let get = |name| metadata(&source.frame, name);
    let number = |name| get(name).and_then(Value::number).filter(|n| *n > 0.0);
    let text = |name| get(name).and_then(Value::text);
    let camera = match (
        text("System.Photo.CameraManufacturer"),
        text("System.Photo.CameraModel"),
    ) {
        // Many models already start with the maker's name.
        (Some(maker), Some(model)) => {
            let first = maker.split(' ').next().unwrap_or_default().to_lowercase();
            Some(if model.to_lowercase().starts_with(&first) {
                model
            } else {
                format!("{maker} {model}")
            })
        }
        (maker, model) => model.or(maker),
    };
    Details {
        camera,
        lens: text("System.Photo.LensModel"),
        taken: match get("System.Photo.DateTaken") {
            Some(Value::Time(t)) if t > 0 => Some((t / 10_000_000) as i64 - 11_644_473_600),
            _ => None,
        },
        exposure: number("System.Photo.ExposureTime"),
        aperture: number("System.Photo.FNumber"),
        iso: number("System.Photo.ISOSpeed"),
        focal: number("System.Photo.FocalLength"),
    }
}

/// A small picture of the file from Windows' thumbnail cache, the one Explorer uses, so
/// voidframe keeps no cache of its own.
pub(crate) fn thumbnail(path: &Path, side: i32) -> Res<Rgba> {
    const THUMBNAIL_ONLY: i32 = 0x08;
    #[repr(C)]
    struct Size(i32, i32);
    start_com();
    // The shell wants backslashes and a full path.
    let full = std::path::absolute(path).map_err(|_| Error(0))?;
    let name = wide(&full);
    let mut out = null_mut();
    let mut bitmap: *mut c_void = null_mut();
    // SAFETY: slot 3 is `IShellItemImageFactory::GetImage(SIZE, SIIGBF, HBITMAP*)`; the bitmap
    // it gives is ours to delete.
    unsafe {
        ok(SHCreateItemFromParsingName(
            name.as_ptr(),
            null_mut(),
            &raw const IID_SHELL_IMAGE_FACTORY,
            &raw mut out,
        ))?;
        let item = NonNull::new(out).map(Com).ok_or(Error(0))?;
        call!(
            item,
            3(Size, i32, *mut *mut c_void)(Size(side, side), THUMBNAIL_ONLY, &raw mut bitmap)
        )?;
        let picture = bitmap_pixels(bitmap);
        DeleteObject(bitmap);
        picture.ok_or(Error(0))
    }
}

/// Turns the shell's BGRA into straight-alpha RGBA. It gives colors either way: multiplied by
/// their alpha, where none can exceed it, or not.
fn straighten(data: &mut [u8]) {
    // Bitmaps without alpha leave it at zero.
    let opaque = data.as_chunks::<4>().0.iter().all(|p| p[3] == 0);
    let multiplied = data
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| p[..3].iter().all(|c| *c <= p[3]));
    for p in data.as_chunks_mut::<4>().0.iter_mut() {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        } else if multiplied && p[3] != 0 {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// Copies a GDI bitmap out as straight-alpha RGBA.
///
/// # Safety
/// `bitmap` must be a live `HBITMAP`.
unsafe fn bitmap_pixels(bitmap: *mut c_void) -> Option<Rgba> {
    let mut b = Bitmap::default();
    // SAFETY: `b` has `BITMAP`'s layout and size.
    let got = unsafe {
        GetObjectW(
            bitmap,
            size_of::<Bitmap>() as i32,
            (&raw mut b).cast::<c_void>(),
        )
    };
    let (w, h) = (b.width, b.height.abs());
    if got == 0 || w <= 0 || h <= 0 || w > 4096 || h > 4096 {
        return None;
    }
    let mut info = BitmapInfo {
        size: 40,
        width: w,
        // Negative: rows from the top down.
        height: -h,
        planes: 1,
        bits: 32,
        ..BitmapInfo::default()
    };
    let mut data = vec![0u8; w as usize * h as usize * 4];
    // SAFETY: `data` holds `h` rows of `w` 32-bit pixels, as `info` describes.
    let lines = unsafe {
        let dc = GetDC(null_mut());
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            data.as_mut_ptr().cast(),
            &raw mut info,
            0,
        );
        ReleaseDC(null_mut(), dc);
        lines
    };
    if lines == 0 {
        return None;
    }
    straighten(&mut data);
    Some(Rgba {
        w: w as u32,
        h: h as u32,
        data,
    })
}

/// Writes `picture` to `path`. The file appears whole or not at all: it's written beside the
/// target first, then moved over it. A JPEG made from the JPEG at `original` keeps its camera
/// details.
pub(crate) fn save(
    picture: &Rgba,
    path: &Path,
    format: Format,
    original: Option<&Path>,
) -> Result<(), String> {
    let part = part_file(path);
    let written = encode(picture, &part, format, original).map_err(|e| e.to_string());
    let done = written.and_then(|()| std::fs::rename(&part, path).map_err(|e| e.to_string()));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// The temporary name a file is written under.
pub(crate) fn part_file(path: &Path) -> std::path::PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(".{}.part", std::process::id()));
    path.with_file_name(name)
}

fn encode(picture: &Rgba, path: &Path, format: Format, original: Option<&Path>) -> Res<()> {
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const NO_CACHE: u32 = 2;
    let container = match format {
        Format::Jpeg => JPEG,
        Format::Bmp => BMP,
        Format::Tiff => TIFF,
        _ => PNG,
    };
    let opaque = picture.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    // JPEG and BMP have no transparency: put it on white, as a print would.
    let flat = opaque || matches!(format, Format::Jpeg | Format::Bmp);
    let (wanted, bytes) = if flat { (BGR24, 3) } else { (BGRA32, 4) };
    let factory = factory()?;
    let name = wide(path);
    // SAFETY: slot numbers are named beside each call; buffers outlive the calls using them.
    unsafe {
        // CreateStream, InitializeFromFilename.
        let stream = make!(factory, 14()())?;
        call!(stream, 15(*const u16, u32)(name.as_ptr(), GENERIC_WRITE))?;
        // CreateEncoder, Initialize, CreateNewFrame.
        let encoder = make!(
            factory,
            8(*const Guid, *const Guid)(&raw const container, null())
        )?;
        call!(encoder, 3(*mut c_void, u32)(stream.raw(), NO_CACHE))?;
        let mut options: *mut c_void = null_mut();
        let mut frame: *mut c_void = null_mut();
        call!(
            encoder,
            10(*mut *mut c_void, *mut *mut c_void)(&raw mut frame, &raw mut options)
        )?;
        let frame = NonNull::new(frame).map(Com).ok_or(Error(0))?;
        let options = NonNull::new(options).map(Com);
        if let (Format::Jpeg, Some(options)) = (format, &options) {
            let quality = wide("ImageQuality");
            let sampling = wide("JpegYCrCbSubsampling");
            let bag = |kind, name: &[u16]| PropBag {
                kind: 0,
                variant: kind,
                clip_format: 0,
                hint: 0,
                name: name.as_ptr(),
                class: Guid(0, 0, 0, [0; 8]),
            };
            // Quality 95 as VT_R4, and full color resolution (4:4:4) as VT_UI1.
            let names = [bag(4, &quality), bag(17, &sampling)];
            let values = [
                Variant::new(4, u64::from(0.95f32.to_bits())),
                Variant::new(17, 3),
            ];
            // IPropertyBag2::Write.
            call!(
                options,
                4(u32, *const PropBag, *const Variant)(2, names.as_ptr(), values.as_ptr())
            )?;
        }
        // Initialize, SetSize, SetPixelFormat.
        call!(
            frame,
            3(*mut c_void)(options.as_ref().map_or(null_mut(), Com::raw))
        )?;
        call!(frame, 4(u32, u32)(picture.w, picture.h))?;
        let mut chosen = wanted;
        call!(frame, 6(*mut Guid)(&raw mut chosen))?;
        if chosen != wanted {
            return Err(Error(0));
        }
        if format == Format::Jpeg
            && let Some(original) = original
            && let Ok(source) = open(original)
            && source.container == JPEG
        {
            copy_metadata(&source.frame, &frame, picture);
        }
        let stride = picture.w * bytes;
        let mut row = vec![0u8; stride as usize];
        for line in picture.data.chunks_exact(picture.w as usize * 4) {
            for (d, s) in row
                .chunks_exact_mut(bytes as usize)
                .zip(line.as_chunks::<4>().0)
            {
                if flat {
                    let a = u32::from(s[3]);
                    let over = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
                    d.copy_from_slice(&[over(s[2]), over(s[1]), over(s[0])]);
                } else {
                    d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
                }
            }
            // WritePixels, one line at a time.
            call!(
                frame,
                10(u32, u32, u32, *const u8)(1, stride, stride, row.as_ptr())
            )?;
        }
        // Commit the frame, then the file.
        call!(frame, 12()())?;
        call!(encoder, 11()())
    }
}

/// Carries a JPEG's camera details over to a new frame. The pixels are upright now, so the
/// orientation is reset, and the old small preview inside the details is dropped.
fn copy_metadata(from: &Com, to: &Com, picture: &Rgba) {
    // SAFETY: slot 7 of `IWICMetadataBlockWriter` is `InitializeFromBlockReader`; slot 13 of the
    // frame is `GetMetadataQueryWriter`, whose slots 7 and 8 set and remove by name.
    unsafe {
        let (Ok(reader), Ok(writer)) =
            (query(from, &IID_BLOCK_READER), query(to, &IID_BLOCK_WRITER))
        else {
            return;
        };
        if call!(writer, 7(*mut c_void)(reader.raw())).is_err() {
            return;
        }
        let Ok(names) = make!(to, 13()()) else { return };
        let set = |name: &str, value: Variant| {
            let name = wide(name);
            let _ = call!(
                names,
                7(*const u16, *const Variant)(name.as_ptr(), &raw const value)
            );
        };
        let has = |name: &str| metadata(from, name).is_some();
        if has("/app1/ifd/{ushort=274}") {
            set("/app1/ifd/{ushort=274}", Variant::new(18, 1));
        }
        if has("/app1/ifd/exif/{ushort=40962}") {
            set(
                "/app1/ifd/exif/{ushort=40962}",
                Variant::new(19, u64::from(picture.w)),
            );
            set(
                "/app1/ifd/exif/{ushort=40963}",
                Variant::new(19, u64::from(picture.h)),
            );
        }
        if has("/app1/ifd/exif/{ushort=40961}") {
            // Color space: sRGB, which the pixels were converted to.
            set("/app1/ifd/exif/{ushort=40961}", Variant::new(18, 1));
        }
        let thumb = wide("/app1/thumb");
        let _ = call!(names, 8(*const u16)(thumb.as_ptr()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumbnails_come_out_straight_whichever_way_windows_gives_them() {
        let after = |mut data: Vec<u8>| {
            straighten(&mut data);
            data
        };
        assert_eq!(after(vec![255, 120, 60, 120]), [60, 120, 255, 120]);
        assert_eq!(after(vec![120, 60, 0, 120]), [0, 128, 255, 120]);
        assert_eq!(after(vec![1, 2, 3, 0]), [3, 2, 1, 255]);
    }
}
