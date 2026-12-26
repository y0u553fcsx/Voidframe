//! Which files are pictures, and the list of them the viewer pages through.

use crate::i18n::t;
use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// Types Windows opens by itself (WebP since Windows 10 1809).
const BUILT_IN: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "ico", "webp", "wdp",
    "jxr", "hdp", "dds",
];
/// Camera raw files, which need Microsoft's Raw Image Extension.
const RAW: &[&str] = &[
    "dng", "cr2", "cr3", "nef", "nrw", "arw", "srf", "sr2", "raf", "orf", "rw2", "pef", "srw",
    "erf", "kdc", "mrw", "raw",
];
/// Newer types, which need an extension from the Microsoft Store unless the PC came with it.
const NEWER: &[&str] = &["heic", "heif", "hif", "avif", "jxl"];

/// Names in the order people expect: "photo 2" before "photo 10", whatever the case.
pub(crate) fn natural(a: &str, b: &str) -> Ordering {
    /// The number at the start of `s` (without leading zeros) and what follows it.
    fn number(s: &str) -> Option<(&str, &str)> {
        let end = s.bytes().take_while(u8::is_ascii_digit).count();
        (end > 0).then(|| (s[..end].trim_start_matches('0'), &s[end..]))
    }
    let (mut x, mut y) = (a, b);
    loop {
        let order = match (number(x), number(y)) {
            (Some((n, rest_x)), Some((m, rest_y))) => {
                (x, y) = (rest_x, rest_y);
                n.len().cmp(&m.len()).then_with(|| n.cmp(m))
            }
            (Some(_), None) if !y.is_empty() => Ordering::Less,
            (None, Some(_)) if !x.is_empty() => Ordering::Greater,
            _ => {
                let (mut i, mut j) = (x.chars(), y.chars());
                let order = match (i.next(), j.next()) {
                    (Some(c), Some(d)) => c.to_lowercase().cmp(d.to_lowercase()),
                    (None, None) => return a.cmp(b),
                    (c, d) => c.is_some().cmp(&d.is_some()),
                };
                (x, y) = (i.as_str(), j.as_str());
                order
            }
        };
        if order.is_ne() {
            return order;
        }
    }
}

/// A name that sorts by [`natural`].
#[derive(PartialEq, Eq)]
pub(crate) struct Natural(pub String);

impl Ord for Natural {
    fn cmp(&self, other: &Self) -> Ordering {
        natural(&self.0, &other.0)
    }
}

impl PartialOrd for Natural {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Every extension voidframe opens.
pub(crate) fn extensions() -> Vec<&'static str> {
    [BUILT_IN, NEWER, RAW].concat()
}

fn extension(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

pub(crate) fn is_photo(path: &Path) -> bool {
    let ext = extension(path);
    [BUILT_IN, NEWER, RAW]
        .iter()
        .any(|list| list.contains(&ext.as_str()))
}

/// What to search the Microsoft Store for when Windows can't open this type.
pub(crate) fn store_extension(path: &Path) -> Option<&'static str> {
    let ext = extension(path);
    Some(match ext.as_str() {
        "webp" => "Webp Image Extension",
        "heic" | "heif" | "hif" => "HEIF Image Extension",
        "avif" => "AV1 Video Extension",
        "jxl" => "JPEG XL Image Extension",
        e if RAW.contains(&e) => "Raw Image Extension",
        _ => return None,
    })
}

/// The name of a file's type, for the details panel.
pub(crate) fn kind(path: &Path) -> String {
    let ext = extension(path);
    match ext.as_str() {
        "jpg" | "jpeg" | "jpe" | "jfif" => "JPEG".into(),
        "tif" | "tiff" => "TIFF".into(),
        "bmp" | "dib" => "BMP".into(),
        "webp" => "WebP".into(),
        "heic" | "heif" | "hif" => "HEIF".into(),
        "wdp" | "jxr" | "hdp" => "JPEG XR".into(),
        "jxl" => "JPEG XL".into(),
        e if RAW.contains(&e) => format!("{} {}", t("Raw"), e.to_uppercase()),
        e => e.to_uppercase(),
    }
}

fn inside(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        // The type comes with the listing, so this doesn't touch every file.
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .map(|e| e.path())
        .filter(|p| is_photo(p))
        .collect();
    found.sort_by_cached_key(|p| Natural(file_name(p)));
    found
}

/// What to page through for opened or dropped paths, and which to show first. One file brings the
/// rest of its folder along; folders stand for the pictures directly inside them.
pub(crate) fn expand(paths: &[PathBuf]) -> (Vec<PathBuf>, usize) {
    if let [one] = paths
        && !one.is_dir()
    {
        let mut all = one.parent().map(inside).unwrap_or_default();
        let at = all.iter().position(|p| p.file_name() == one.file_name());
        return match at {
            Some(at) => (all, at),
            None => {
                all.insert(0, one.clone());
                // An unknown type or a missing file: show it (or why not) on its own.
                all.truncate(1);
                (all, 0)
            }
        };
    }
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            out.extend(inside(path));
        } else if is_photo(path) {
            out.push(path.clone());
        }
    }
    (out, 0)
}

pub(crate) fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// A name for a copy next to `path` that no file has yet: "photo (edited).jpg". Types voidframe
/// can't write become JPEG, or PNG when the picture may be see-through.
pub(crate) fn copy_name(path: &Path) -> PathBuf {
    let ext = extension(path);
    let ext = match ext.as_str() {
        "gif" | "ico" | "webp" | "dds" => "png",
        e if crate::wic::Format::for_path(path).is_some() => e,
        _ => "jpg",
    };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (1..1000)
        .map(|n| match n {
            1 => path.with_file_name(format!("{stem} (edited).{ext}")),
            n => path.with_file_name(format!("{stem} (edited {n}).{ext}")),
        })
        .find(|p| !p.exists())
        .unwrap_or_else(|| path.with_file_name(format!("{stem} (edited).{ext}")))
}

/// The index `step` away from `at`, wrapping around at the ends.
pub(crate) fn skip(len: usize, at: usize, step: isize) -> Option<usize> {
    (len > 1).then(|| (at as isize + step).rem_euclid(len as isize) as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_file_brings_its_folder_in_explorer_order() {
        let dir = std::env::temp_dir().join(format!("voidframe-expand-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub.png")).unwrap();
        for name in ["p10.JPG", "p2.png", "p1.jpg", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let names = |list: &[PathBuf]| list.iter().map(|p| file_name(p)).collect::<Vec<_>>();
        let (files, at) = expand(&[dir.join("p2.png")]);
        assert_eq!(names(&files), ["p1.jpg", "p2.png", "p10.JPG"]);
        assert_eq!(at, 1);
        assert_eq!(expand(std::slice::from_ref(&dir)).0.len(), 3);
        let (files, at) = expand(&[dir.join("notes.txt")]);
        assert_eq!((names(&files), at), (vec!["notes.txt".to_owned()], 0));
        let picked = expand(&[
            dir.join("p10.JPG"),
            dir.join("p1.jpg"),
            dir.join("notes.txt"),
        ]);
        assert_eq!(names(&picked.0), ["p10.JPG", "p1.jpg"]);
        std::fs::write(dir.join("p1 (edited).jpg"), b"x").unwrap();
        assert_eq!(
            file_name(&copy_name(&dir.join("p1.jpg"))),
            "p1 (edited 2).jpg"
        );
        assert_eq!(file_name(&copy_name(&dir.join("a.heic"))), "a (edited).jpg");
        assert_eq!(file_name(&copy_name(&dir.join("a.gif"))), "a (edited).png");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn numbers_in_names_sort_by_value() {
        let sorted = [
            "", "7a", "007b", "10", "A", "b9.jpg", "B10.jpg", "b10x", "c",
        ];
        for (i, a) in sorted.iter().enumerate() {
            for (j, b) in sorted.iter().enumerate() {
                assert_eq!(natural(a, b), i.cmp(&j), "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn paging_wraps() {
        assert_eq!(skip(3, 2, 1), Some(0));
        assert_eq!(skip(3, 0, -1), Some(2));
        assert_eq!(skip(1, 0, 1), None);
    }

    #[test]
    fn knows_types() {
        assert!(is_photo(Path::new("a/B.JPEG")) && is_photo(Path::new("x.cr3")));
        assert!(!is_photo(Path::new("a.mp4")) && !is_photo(Path::new("jpg")));
        assert_eq!(kind(Path::new("a.jfif")), "JPEG");
        assert_eq!(store_extension(Path::new("a.jpg")), None);
        assert!(store_extension(Path::new("a.NEF")).is_some());
    }
}
