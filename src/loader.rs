//! Decodes pictures on background threads: a screen-sized preview first, more pixels once the
//! zoom asks for them, and the neighbours ahead of time so paging is instant.

use crate::edit::{Edits, Rgba};
use crate::wic::{self, Details, Info};
use rune::{Pixels, Waker};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, mpsc};
use std::time::{Duration, SystemTime};

/// The longest side of a preview, in pixels.
const PREVIEW: u32 = 2048;
/// How many decoded previews are kept: the open picture and its neighbours.
const KEEP: usize = 3;
/// Limits of a full-size picture on the graphics card: its longest side, and all its pixels.
const FULL_SIDE: u32 = 16_384;
const FULL_PIXELS: f64 = 64e6;

/// What a file was like when it was read, to notice changes.
type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: &Path) -> Stamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

#[derive(Clone, Debug, PartialEq)]
enum Job {
    Preview(PathBuf),
    Full(PathBuf, Edits, u32),
    Details(PathBuf),
}

enum Answer {
    Preview(PathBuf, Stamp, Result<(Rgba, Info), wic::Error>),
    Full(PathBuf, Edits, u32, Option<Rgba>),
    Details(PathBuf, Details),
}

#[derive(Default)]
struct Queue {
    todo: Vec<Job>,
    busy: Vec<Job>,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    ready: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// How often to halve a picture shown at `zoom` screen pixels per pixel of its own. The graphics
/// card only blends neighbouring pixels: shrinking further than by half would skip some.
fn halvings(zoom: f32) -> u32 {
    (1.0 / zoom.max(1e-3)).log2().floor().max(0.0) as u32
}

/// A decoded preview, and what is on screen for it: the same picture with its edits.
pub(crate) struct Picture {
    pub path: PathBuf,
    stamp: Stamp,
    pub info: Info,
    base: Arc<[u8]>,
    base_size: (u32, u32),
    /// The preview halved for a small window: how many times, and the pixels.
    small: Option<(u32, Rgba)>,
    pub shown: Pixels,
    shown_as: (Edits, u32),
}

impl Picture {
    fn new(path: PathBuf, stamp: Stamp, p: Rgba, info: Info) -> Self {
        let base: Arc<[u8]> = p.data.into();
        Picture {
            path,
            stamp,
            info,
            shown: Pixels::from_shared(p.w, p.h, base.clone()),
            base,
            base_size: (p.w, p.h),
            small: None,
            shown_as: (Edits::default(), 0),
        }
    }

    /// Screen pixels per preview pixel, at `zoom` screen pixels per pixel of the file.
    fn scale(&self, zoom: f32) -> f32 {
        let longest = |(w, h): (u32, u32)| w.max(h).max(1) as f32;
        zoom * longest((self.info.width, self.info.height)) / longest(self.base_size)
    }

    /// Whether the file has more to show at this zoom than the preview does.
    pub(crate) fn too_coarse(&self, zoom: f32) -> bool {
        self.base_size != (self.info.width, self.info.height) && self.scale(zoom) > 1.05
    }

    /// Redraws the preview when the edits or the size it's shown at have changed.
    pub(crate) fn show_as(&mut self, edits: Edits, zoom: f32) -> bool {
        let halved = halvings(self.scale(zoom));
        if self.shown_as == (edits, halved) {
            return false;
        }
        self.shown_as = (edits, halved);
        let (w, h) = self.base_size;
        if halved == 0 {
            self.small = None;
        } else if self.small.as_ref().is_none_or(|(by, _)| *by != halved) {
            let (w2, h2) = ((w >> halved).max(1), (h >> halved).max(1));
            self.small = Some((halved, crate::edit::shrink((w, h), &self.base, w2, h2)));
        }
        self.shown = match &self.small {
            None if edits.is_none() => Pixels::from_shared(w, h, self.base.clone()),
            small => {
                let picture = small.as_ref().map_or_else(
                    || Rgba {
                        w,
                        h,
                        data: self.base.to_vec(),
                    },
                    |(_, p)| p.clone(),
                );
                let out = edits.apply(picture);
                Pixels::from_rgba(out.w, out.h, out.data)
            }
        };
        true
    }
}

/// A GIF playing on its own thread, drawn into one surface.
struct Animation {
    path: PathBuf,
    pixels: Pixels,
    stop: Arc<AtomicBool>,
}

impl Drop for Animation {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Animation {
    fn start(path: PathBuf) -> Self {
        let (pixels, stop) = (Pixels::new(), Arc::new(AtomicBool::new(false)));
        let (file, canvas, stopped) = (path.clone(), pixels.clone(), stop.clone());
        spawn("voidframe-gif", move || {
            let Ok(mut gif) = wic::Gif::open(&file) else {
                return;
            };
            let mut next = std::time::Instant::now();
            while !stopped.load(Ordering::Relaxed) {
                let Ok(ms) = gif.step() else { return };
                canvas.set(gif.w, gif.h, gif.canvas.clone());
                next = (next + Duration::from_millis(ms)).max(std::time::Instant::now());
                std::thread::sleep(next.saturating_duration_since(std::time::Instant::now()));
            }
        });
        Animation { path, pixels, stop }
    }
}

pub(crate) fn spawn(name: &str, work: impl FnOnce() + Send + 'static) {
    // Without a thread the picture never arrives, which the window can live with.
    let _ = std::thread::Builder::new().name(name.into()).spawn(work);
}

/// The picture on screen, sharper than its preview.
struct Full {
    path: PathBuf,
    edits: Edits,
    /// The longest side it was decoded at, for the zoom it was asked for.
    side: u32,
    /// `None` when it couldn't be decoded: the preview has to do.
    pixels: Option<Pixels>,
}

#[derive(Default)]
pub(crate) struct Loader {
    shared: Option<Arc<Shared>>,
    rx: Option<mpsc::Receiver<Answer>>,
    waker: Option<Waker>,
    pictures: Vec<Picture>,
    failed: Vec<(PathBuf, Stamp, wic::Error)>,
    details: Option<(PathBuf, Details)>,
    full: Option<Full>,
    animation: Option<Animation>,
}

impl Drop for Loader {
    fn drop(&mut self) {
        if let Some(shared) = &self.shared {
            shared.lock().closed = true;
            shared.ready.notify_all();
        }
    }
}

impl Loader {
    pub(crate) fn set_waker(&mut self, waker: Waker) {
        self.waker = Some(waker);
        // Work asked for before the window existed was started without a way to wake it.
        if self.shared.is_some() {
            let waker = self.waker.take();
            *self = Loader::default();
            self.waker = waker;
        }
    }

    fn start(&mut self) -> Arc<Shared> {
        if let Some(shared) = &self.shared {
            return shared.clone();
        }
        let shared = Arc::new(Shared::default());
        let (tx, rx) = mpsc::channel();
        for _ in 0..2 {
            let (shared, tx, waker) = (shared.clone(), tx.clone(), self.waker.clone());
            spawn("voidframe-decode", move || work(&shared, &tx, waker));
        }
        self.rx = Some(rx);
        self.shared = Some(shared.clone());
        shared
    }

    /// Asks for what the window shows now: the picture at `path`, its neighbours, and with
    /// `full` its pixels at that zoom, edited. Replaces what was asked for before and hasn't started.
    pub(crate) fn want(
        &mut self,
        path: &Path,
        near: &[PathBuf],
        full: Option<(Edits, f32)>,
        details: bool,
    ) {
        let mut jobs = Vec::new();
        let ready = self.get(path).map(|p| (p.info, p.info.frames));
        if ready.is_none() && self.error(path).is_none() {
            jobs.push(Job::Preview(path.to_owned()));
        }
        if let (Some((edits, zoom)), Some((info, _))) = (full, ready) {
            let side = full_side(&info, zoom);
            let have = self.full.as_ref();
            if have.is_none_or(|f| f.path != path || (f.edits, f.side) != (edits, side)) {
                jobs.push(Job::Full(path.to_owned(), edits, side));
            }
        }
        if details && self.details.as_ref().is_none_or(|(p, _)| p != path) {
            jobs.push(Job::Details(path.to_owned()));
        }
        for path in near {
            if self.get(path).is_none() && self.error(path).is_none() {
                jobs.push(Job::Preview(path.clone()));
            }
        }
        match ready {
            Some((info, 2..)) if info.format == wic::Format::Gif => {
                if self.animation.as_ref().is_none_or(|a| a.path != path) {
                    self.animation = Some(Animation::start(path.to_owned()));
                }
            }
            _ => self.animation = None,
        }
        self.pictures
            .retain(|p| p.path == path || near.contains(&p.path));
        self.full.take_if(|f| f.path != path);
        if jobs.is_empty() && self.shared.is_none() {
            return;
        }
        let shared = self.start();
        let mut queue = shared.lock();
        jobs.retain(|j| !queue.busy.contains(j));
        // Workers take from the end.
        jobs.reverse();
        queue.todo = jobs;
        drop(queue);
        shared.ready.notify_all();
    }

    /// Takes in finished work. Returns whether anything changed.
    pub(crate) fn receive(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut answers: Vec<Answer> = rx.try_iter().collect();
        // Read before the file was last changed: `want` asks for it again.
        answers.retain(|a| !matches!(a, Answer::Preview(path, read, _) if *read != stamp(path)));
        for answer in &answers {
            // Newer news about the same file replaces the old.
            if let Answer::Preview(path, ..) = answer {
                self.pictures.retain(|p| p.path != *path);
                self.failed.retain(|(p, ..)| p != path);
            }
        }
        let changed = !answers.is_empty();
        for answer in answers {
            match answer {
                Answer::Preview(path, stamp, Ok((p, info))) => {
                    self.pictures.push(Picture::new(path, stamp, p, info));
                    if self.pictures.len() > KEEP {
                        self.pictures.remove(0);
                    }
                }
                Answer::Preview(path, stamp, Err(e)) => self.failed.push((path, stamp, e)),
                Answer::Details(path, details) => self.details = Some((path, details)),
                Answer::Full(path, edits, side, picture) => {
                    let pixels = picture.map(|p| {
                        let pixels = Pixels::from_rgba_gpu_only(p.w, p.h, p.data);
                        if let Some(waker) = self.waker.clone() {
                            // The graphics card lost it: `lost` sees that and asks again.
                            pixels.on_reload(move |_| waker());
                        }
                        pixels
                    });
                    self.full = Some(Full {
                        path,
                        edits,
                        side,
                        pixels,
                    });
                }
            }
        }
        changed
    }

    /// Drops the full-size picture if the graphics card no longer has it.
    pub(crate) fn drop_lost(&mut self) -> bool {
        self.full
            .take_if(|f| f.pixels.as_ref().is_some_and(Pixels::needs_reload))
            .is_some()
    }

    pub(crate) fn get(&self, path: &Path) -> Option<&Picture> {
        self.pictures.iter().find(|p| p.path == path)
    }

    pub(crate) fn get_mut(&mut self, path: &Path) -> Option<&mut Picture> {
        self.pictures.iter_mut().find(|p| p.path == path)
    }

    pub(crate) fn error(&self, path: &Path) -> Option<wic::Error> {
        let (_, _, error) = self.failed.iter().find(|(p, ..)| p == path)?;
        Some(*error)
    }

    pub(crate) fn details(&self, path: &Path) -> Option<&Details> {
        self.details
            .as_ref()
            .filter(|(p, _)| p == path)
            .map(|(_, d)| d)
    }

    /// The full-size picture, when it's ready and has these edits.
    pub(crate) fn full(&self, path: &Path, edits: Edits) -> Option<&Pixels> {
        let full = self.full.as_ref()?;
        (full.path == path && full.edits == edits)
            .then_some(full.pixels.as_ref())
            .flatten()
    }

    /// The playing GIF, once its first frame is drawn.
    pub(crate) fn animation(&self, path: &Path) -> Option<&Pixels> {
        let a = self.animation.as_ref().filter(|a| a.path == path)?;
        (a.pixels.size().0 > 0).then_some(&a.pixels)
    }

    /// Forgets what is known about a file, because it changed.
    pub(crate) fn forget(&mut self, path: &Path) {
        self.pictures.retain(|p| p.path != path);
        self.failed.retain(|(p, ..)| p != path);
        self.details.take_if(|(p, _)| p == path);
        self.full.take_if(|f| f.path == path);
        self.animation.take_if(|a| a.path == path);
    }

    /// Forgets a file if it's no longer the one that was decoded.
    pub(crate) fn check(&mut self, path: &Path) {
        let known = self
            .get(path)
            .map(|p| p.stamp)
            .or_else(|| self.failed.iter().find(|f| f.0 == path).map(|f| f.1));
        if known.is_some_and(|k| k != stamp(path)) {
            self.forget(path);
        }
    }
}

/// The longest side to decode a picture at for `zoom` screen pixels per pixel of its own.
fn full_side(info: &Info, zoom: f32) -> u32 {
    let (w, h) = (f64::from(info.width), f64::from(info.height));
    let shrink = (FULL_PIXELS / (w * h).max(1.0)).sqrt().min(1.0);
    let needed = info.width.max(info.height).div_ceil(1 << halvings(zoom));
    ((w.max(h) * shrink) as u32).min(needed).clamp(1, FULL_SIDE)
}

fn work(shared: &Shared, tx: &mpsc::Sender<Answer>, waker: Option<Waker>) {
    loop {
        let job = {
            let mut queue = shared.lock();
            loop {
                if queue.closed {
                    return;
                }
                if let Some(job) = queue.todo.pop() {
                    queue.busy.push(job.clone());
                    break job;
                }
                queue = shared.ready.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let answer = match job.clone() {
            Job::Preview(path) => {
                let read = stamp(&path);
                let picture = wic::decode(&path, PREVIEW);
                Answer::Preview(path, read, picture)
            }
            Job::Full(path, edits, side) => {
                let picture = wic::decode(&path, side).ok();
                Answer::Full(path, edits, side, picture.map(|(p, _)| edits.apply(p)))
            }
            Job::Details(path) => {
                let details = wic::details(&path);
                Answer::Details(path, details)
            }
        };
        // Off the list first: once the window has the answer it may ask again.
        shared.lock().busy.retain(|j| *j != job);
        if tx.send(answer).is_err() {
            return;
        }
        if let Some(wake) = &waker {
            wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_pictures_are_shown_within_the_graphics_cards_limits() {
        let at = |width, height, zoom| {
            let info = Info {
                width,
                height,
                ..Info::default()
            };
            full_side(&info, zoom)
        };
        let side = |width, height| at(width, height, 1.0);
        assert_eq!(side(6000, 4000), 6000);
        assert_eq!(side(40_000, 100), FULL_SIDE);
        assert_eq!(side(16_000, 16_000), 8000);
        // Halfway zoomed in, half the pixels each way are enough.
        assert_eq!(at(8000, 6000, 0.6), 8000);
        assert_eq!(at(8000, 6000, 0.5), 4000);
        assert_eq!(at(8000, 6000, 0.3), 4000);
    }
}
