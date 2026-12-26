//! Small pictures for the library and the filmstrip, taken from Windows' own thumbnail cache as
//! they scroll into view. Only the last few screens of them are kept in memory.

use crate::loader::spawn;
use crate::wic;
use rune::{Pixels, Waker};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};

/// Thumbnails kept in memory at once.
const KEEP: usize = 240;
/// Requests waiting at once; older ones have long scrolled away.
const WAITING: usize = 120;
const THREADS: usize = 3;

enum Thumb {
    Waiting,
    Ready(Pixels),
    Failed,
}

struct Slot {
    thumb: Thumb,
    side: i32,
    used: u64,
}

type Request = (PathBuf, i32);
type Work = Arc<(Mutex<Option<Vec<Request>>>, Condvar)>;

#[derive(Default)]
struct Store {
    slots: HashMap<PathBuf, Slot>,
    clock: u64,
    work: Option<Work>,
    rx: Option<mpsc::Receiver<(Request, Option<Pixels>)>>,
}

/// The thumbnails. Asked from the view, which only has a shared reference, hence the `RefCell`.
#[derive(Default)]
pub(crate) struct Thumbs {
    store: RefCell<Store>,
    pub waker: Option<Waker>,
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        if let Some(work) = &self.store.get_mut().work {
            *work.0.lock().unwrap_or_else(|e| e.into_inner()) = None;
            work.1.notify_all();
        }
    }
}

/// How a thumbnail stands: still coming, here, or not to be had.
pub(crate) enum Look {
    Waiting,
    Ready(Pixels),
    Failed,
}

impl Thumbs {
    /// The thumbnail of `path`, asking for it when it isn't here yet. `px` is the size it's
    /// drawn at in pixels.
    pub(crate) fn get(&self, path: &Path, px: f32) -> Look {
        // The sizes Windows keeps thumbnails in.
        let side = if px <= 300.0 { 256 } else { 768 };
        let store = &mut *self.store.borrow_mut();
        store.clock += 1;
        if let Some(slot) = store.slots.get_mut(path)
            && (slot.side >= side || matches!(slot.thumb, Thumb::Failed))
        {
            slot.used = store.clock;
            let lost = matches!(&slot.thumb, Thumb::Ready(p) if p.needs_reload());
            if !lost {
                return match &slot.thumb {
                    Thumb::Waiting => Look::Waiting,
                    Thumb::Ready(p) => Look::Ready(p.clone()),
                    Thumb::Failed => Look::Failed,
                };
            }
        }
        let used = store.clock;
        store.slots.insert(
            path.to_owned(),
            Slot {
                thumb: Thumb::Waiting,
                side,
                used,
            },
        );
        let work = store.start(self.waker.as_ref());
        if let Some(todo) = &mut *work.0.lock().unwrap_or_else(|e| e.into_inner()) {
            if todo.len() >= WAITING {
                let (old, _) = todo.remove(0);
                store.slots.remove(&old);
            }
            todo.push((path.to_owned(), side));
        }
        work.1.notify_one();
        Look::Waiting
    }

    /// Takes in finished thumbnails. Returns whether there were any.
    pub(crate) fn receive(&mut self) -> bool {
        let store = self.store.get_mut();
        let Some(rx) = &store.rx else { return false };
        let mut changed = false;
        while let Ok(((path, side), pixels)) = rx.try_recv() {
            changed = true;
            // Forgotten or asked for in another size meanwhile: not this one.
            if let Some(slot) = store.slots.get_mut(&path).filter(|s| s.side == side) {
                slot.thumb = pixels.map_or(Thumb::Failed, Thumb::Ready);
            }
        }
        if store.slots.len() > KEEP + WAITING {
            let mut ages: Vec<u64> = store.slots.values().map(|s| s.used).collect();
            ages.sort_unstable();
            let oldest = ages[ages.len() - KEEP];
            store
                .slots
                .retain(|_, s| s.used >= oldest || matches!(s.thumb, Thumb::Waiting));
        }
        changed
    }

    /// Forgets a file's thumbnail, because the file changed.
    pub(crate) fn forget(&mut self, path: &Path) {
        self.store.get_mut().slots.remove(path);
    }
}

impl Store {
    fn start(&mut self, waker: Option<&Waker>) -> Work {
        if let Some(work) = &self.work {
            return work.clone();
        }
        let work: Work = Arc::new((Mutex::new(Some(Vec::new())), Condvar::new()));
        let (tx, rx) = mpsc::channel();
        for _ in 0..THREADS {
            let (work, tx, waker) = (work.clone(), tx.clone(), waker.cloned());
            spawn("voidframe-thumbs", move || run(&work, &tx, waker));
        }
        self.rx = Some(rx);
        self.work = Some(work.clone());
        work
    }
}

fn run(work: &Work, tx: &mpsc::Sender<(Request, Option<Pixels>)>, waker: Option<Waker>) {
    loop {
        let (path, side) = {
            let mut todo = work.0.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                // The newest request first: it's the one on screen.
                match &mut *todo {
                    None => return,
                    Some(list) => {
                        if let Some(next) = list.pop() {
                            break next;
                        }
                    }
                }
                todo = work.1.wait(todo).unwrap_or_else(|e| e.into_inner());
            }
        };
        let picture = wic::thumbnail(&path, side)
            .or_else(|_| wic::decode(&path, side as u32).map(|(p, _)| p))
            .ok();
        let pixels = picture.map(|p| {
            let pixels = Pixels::from_rgba_gpu_only(p.w, p.h, p.data);
            if let Some(waker) = waker.clone() {
                pixels.on_reload(move |_| waker());
            }
            pixels
        });
        if tx.send(((path, side), pixels)).is_err() {
            return;
        }
        if let Some(wake) = &waker {
            wake();
        }
    }
}
