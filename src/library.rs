//! The library: every picture under the watched folders, found on a background thread, then
//! searched and sorted for the grid.

use crate::i18n::t;
use crate::loader::spawn;
use crate::photos::{Natural, is_photo};
use rune::Waker;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::UNIX_EPOCH,
};

/// How deep a scan goes below a watched folder, and how many pictures it takes at most.
const MAX_DEPTH: usize = 12;
const MAX_FILES: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Sort {
    #[default]
    Newest,
    Oldest,
    Name,
    Largest,
}

impl Sort {
    pub(crate) const ALL: [Sort; 4] = [Sort::Newest, Sort::Oldest, Sort::Name, Sort::Largest];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Sort::Newest => t("Newest"),
            Sort::Oldest => t("Oldest"),
            Sort::Name => t("Name"),
            Sort::Largest => t("Largest"),
        }
    }

    pub(crate) fn code(self) -> u64 {
        self as u64
    }

    pub(crate) fn from_code(code: u64) -> Self {
        Self::ALL.get(code as usize).copied().unwrap_or_default()
    }
}

pub(crate) struct Entry {
    pub path: PathBuf,
    pub name: String,
    /// The folder it is in, relative to its watched folder ("" at the top).
    pub folder: String,
    pub size: u64,
    /// Seconds since 1970 of the last change.
    pub modified: u64,
}

#[derive(Default)]
pub(crate) struct Library {
    pub folders: Vec<PathBuf>,
    pub entries: Vec<Entry>,
    /// Indices into `entries` that match the search, in the chosen order.
    pub shown: Vec<usize>,
    pub sort: Sort,
    pub query: String,
    pub favorites: HashSet<PathBuf>,
    pub only_favorites: bool,
    pub scanning: bool,
    /// Bumped whenever `shown` changes, so the grid knows to re-key its tiles.
    pub version: u64,
    rx: Option<mpsc::Receiver<Vec<Entry>>>,
    /// A rescan's findings, kept aside until it's done so the grid doesn't empty meanwhile.
    fresh: Vec<Entry>,
    cancel: Option<Arc<AtomicBool>>,
}

impl Library {
    /// Finds every picture under the folders again. A scan already running is stopped.
    pub(crate) fn rescan(&mut self, waker: Option<Waker>) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.fresh.clear();
        self.scanning = !self.folders.is_empty();
        if self.folders.is_empty() {
            self.rx = None;
            self.entries.clear();
            self.refresh();
            return;
        }
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let (folders, stop) = (self.folders.clone(), cancel.clone());
        spawn("voidframe-library", move || {
            scan(&folders, &tx, &stop);
            drop(tx);
            if let Some(wake) = waker {
                wake();
            }
        });
        self.rx = Some(rx);
        self.cancel = Some(cancel);
    }

    /// Takes in what the scan has found since the last call. Returns whether anything changed.
    pub(crate) fn receive(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        loop {
            match rx.try_recv() {
                Ok(found) => self.fresh.extend(found),
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => break,
            }
        }
        self.entries = std::mem::take(&mut self.fresh);
        self.scanning = false;
        self.rx = None;
        self.cancel = None;
        self.refresh();
        true
    }

    pub(crate) fn set_query(&mut self, query: &str) {
        if query != self.query {
            self.query = query.to_owned();
            self.refresh();
        }
    }

    pub(crate) fn set_sort(&mut self, sort: Sort) {
        self.sort = sort;
        self.refresh();
    }

    /// Drops a deleted file.
    pub(crate) fn remove(&mut self, path: &Path) {
        self.entries.retain(|e| e.path != path);
        self.refresh();
    }

    /// Recomputes `shown` from the search, the filter and the sort.
    pub(crate) fn refresh(&mut self) {
        let words: Vec<String> = self
            .query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        let entries = &self.entries;
        let mut shown: Vec<usize> = (0..entries.len())
            .filter(|&i| !self.only_favorites || self.favorites.contains(&entries[i].path))
            .filter(|&i| {
                words.is_empty() || {
                    let hay = format!("{} {}", entries[i].name, entries[i].folder).to_lowercase();
                    words.iter().all(|w| hay.contains(w.as_str()))
                }
            })
            .collect();
        match self.sort {
            Sort::Newest => shown.sort_by_key(|&i| std::cmp::Reverse(entries[i].modified)),
            Sort::Oldest => shown.sort_by_key(|&i| entries[i].modified),
            Sort::Name => shown.sort_by_cached_key(|&i| Natural(entries[i].name.clone())),
            Sort::Largest => shown.sort_by_key(|&i| std::cmp::Reverse(entries[i].size)),
        }
        self.shown = shown;
        self.version = self.version.wrapping_add(1);
    }
}

fn scan(folders: &[PathBuf], tx: &mpsc::Sender<Vec<Entry>>, stop: &AtomicBool) {
    let mut seen = HashSet::new();
    let mut count = 0;
    for root in folders {
        let mut dirs = vec![(root.clone(), 0)];
        while let Some((dir, depth)) = dirs.pop() {
            if stop.load(Ordering::Relaxed) || count >= MAX_FILES {
                return;
            }
            // Watched folders can overlap; each folder counts once.
            if !seen.insert(dir.clone()) {
                continue;
            }
            let folder = dir
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut found = Vec::new();
            for item in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
                let Ok(meta) = item.metadata() else { continue };
                let path = item.path();
                if meta.is_dir() {
                    let hidden = item.file_name().to_string_lossy().starts_with(['.', '$']);
                    // Links could lead in circles.
                    if !hidden && !meta.is_symlink() && depth < MAX_DEPTH {
                        dirs.push((path, depth + 1));
                    }
                } else if is_photo(&path) {
                    found.push(Entry {
                        name: path
                            .file_stem()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default(),
                        folder: folder.clone(),
                        size: meta.len(),
                        modified: meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map_or(0, |d| d.as_secs()),
                        path,
                    });
                }
            }
            count += found.len();
            if tx.send(found).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, folder: &str, size: u64, modified: u64) -> Entry {
        Entry {
            path: PathBuf::from(format!("{folder}/{name}.jpg")),
            name: name.into(),
            folder: folder.into(),
            size,
            modified,
        }
    }

    fn sample() -> Library {
        let mut lib = Library {
            entries: vec![
                entry("Beach 10", "Summer", 30, 2),
                entry("beach 9", "Summer/Old", 10, 3),
                entry("Alps", "Winter", 20, 1),
            ],
            ..Library::default()
        };
        lib.refresh();
        lib
    }

    #[test]
    fn sorts_every_way() {
        let mut lib = sample();
        assert_eq!(lib.shown, [1, 0, 2]);
        for (sort, order) in [
            (Sort::Oldest, [2, 0, 1]),
            (Sort::Name, [2, 1, 0]),
            (Sort::Largest, [0, 2, 1]),
        ] {
            lib.set_sort(sort);
            assert_eq!(lib.shown, order);
            assert_eq!(Sort::from_code(sort.code()), sort);
        }
    }

    #[test]
    fn search_and_favorites_narrow_the_grid() {
        let mut lib = sample();
        lib.set_query("SUMMER 9");
        assert_eq!(lib.shown, [1]);
        lib.set_query("nothing");
        assert!(lib.shown.is_empty());
        lib.set_query("");
        lib.favorites.insert(lib.entries[2].path.clone());
        lib.only_favorites = true;
        lib.refresh();
        assert_eq!(lib.shown, [2]);
        let gone = lib.entries[2].path.clone();
        lib.remove(&gone);
        assert!(lib.shown.is_empty() && lib.entries.len() == 2);
    }

    #[test]
    fn scans_folders_once_each() {
        let dir = std::env::temp_dir().join(format!("voidframe-scan-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("trip/day 1")).unwrap();
        std::fs::create_dir_all(dir.join(".hidden")).unwrap();
        for name in [
            "a.jpg",
            "trip/b.png",
            "trip/day 1/c.heic",
            ".hidden/d.jpg",
            "e.txt",
        ] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let mut lib = Library {
            folders: vec![dir.clone(), dir.join("trip")],
            sort: Sort::Name,
            ..Library::default()
        };
        lib.rescan(None);
        for _ in 0..200 {
            if lib.receive() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::fs::remove_dir_all(dir).unwrap();
        assert!(!lib.scanning);
        let names: Vec<&str> = lib.shown.iter().map(|&i| &*lib.entries[i].name).collect();
        assert_eq!(names, ["a", "b", "c"]);
        assert_eq!(
            Path::new(&lib.entries[lib.shown[2]].folder),
            Path::new("trip/day 1")
        );
    }
}
