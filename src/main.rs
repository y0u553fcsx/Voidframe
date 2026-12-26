#![deny(unsafe_code)] // allowed only where a module calls Windows for what Rune lacks
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod crash;
mod defaults;
mod edit;
mod i18n;
mod library;
mod loader;
mod photos;
mod preview;
mod setup;
mod theme;
mod themes;
mod thumbs;
mod ui;
mod update;
mod viewer;
mod wic;
mod win;

use crate::i18n::{t, tf};
use edit::{Edits, Orient};
use photos::file_name;
use rune::{
    App, AppSpec, CloseResponse, ColorScheme, FileDialogOptions, Key, KeyEvent, TextEdit, Tx,
    Waker, prefs::Prefs,
};
use std::{
    cell::Cell,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use viewer::{Area, Viewer};

pub(crate) const APP_ID: &str = "voidframe";
const RECENT_MAX: usize = 8;
pub(crate) const SLIDE_CHOICES: &[f64] = &[3.0, 5.0, 10.0, 30.0];

/// The sections of the settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    #[default]
    Appearance,
    Viewing,
    Library,
    Shortcuts,
    About,
}

impl SettingsTab {
    pub(crate) const ALL: [SettingsTab; 5] = [
        SettingsTab::Appearance,
        SettingsTab::Viewing,
        SettingsTab::Library,
        SettingsTab::Shortcuts,
        SettingsTab::About,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            SettingsTab::Appearance => t("Appearance"),
            SettingsTab::Viewing => t("Viewing"),
            SettingsTab::Library => t("Library"),
            SettingsTab::Shortcuts => t("Shortcuts"),
            SettingsTab::About => t("About"),
        }
    }
}

/// The shape a crop keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Aspect {
    #[default]
    Free,
    Original,
    /// Long side to short side; it lies the way the picture does.
    Ratio(u8, u8),
}

impl Aspect {
    pub(crate) const ALL: [Aspect; 7] = [
        Aspect::Free,
        Aspect::Original,
        Aspect::Ratio(1, 1),
        Aspect::Ratio(5, 4),
        Aspect::Ratio(4, 3),
        Aspect::Ratio(3, 2),
        Aspect::Ratio(16, 9),
    ];

    pub(crate) fn label(self) -> String {
        match self {
            Aspect::Free => t("Free").into(),
            Aspect::Original => t("Original").into(),
            Aspect::Ratio(a, b) => format!("{a}:{b}"),
        }
    }

    /// The crop's width to height, as fractions of a picture of this size.
    pub(crate) fn ratio(self, (w, h): (u32, u32)) -> Option<f32> {
        let picture = w as f32 / h.max(1) as f32;
        match self {
            Aspect::Free => None,
            Aspect::Original => Some(1.0),
            Aspect::Ratio(a, b) => {
                let wanted = f32::from(a) / f32::from(b);
                Some(if picture < 1.0 { 1.0 / wanted } else { wanted } / picture)
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum EditTab {
    #[default]
    Crop,
    Adjust,
}

/// The open editor.
#[derive(Default)]
pub(crate) struct Editing {
    pub tab: EditTab,
    pub aspect: Aspect,
    /// What Cancel goes back to.
    before: Edits,
    /// A crop drag under way: the edges it moves and the crop it started from.
    pub grab: Option<(edit::Grip, edit::Rect)>,
}

/// A question that covers the window until it's answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    Delete,
    Close,
}

/// A file written in the background.
struct Saved {
    source: PathBuf,
    target: PathBuf,
    result: Result<(), String>,
}

struct State {
    waker: Option<Waker>,
    prefs: Prefs,
    /// The interface language, or `None` to follow Windows.
    lang: Option<i18n::Lang>,
    theme_id: String,
    mode: theme::Mode,
    now: f64,
    message: Option<&'static str>,
    toast: Option<(String, f64)>,
    new_title: Option<String>,
    dropping: bool,

    /// The pictures being paged through, and which one is open.
    files: Vec<PathBuf>,
    index: usize,
    /// When it was opened, to show that a slow one is on its way.
    opened: f64,
    viewer: Viewer,
    /// Where the last frame drew the picture.
    area: Cell<Area>,
    full: Cell<bool>,
    loader: loader::Loader,
    thumbs: thumbs::Thumbs,
    /// Edits not saved yet, by file.
    edits: HashMap<PathBuf, Edits>,
    editing: Option<Editing>,
    saving: Option<mpsc::Receiver<Saved>>,
    copying: Option<mpsc::Receiver<bool>>,
    updates: update::Updates,
    ask: Option<Ask>,
    /// While a slideshow runs: when the next picture is due.
    slideshow: Option<f64>,
    slide_paused: bool,
    menu: bool,
    show_info: bool,
    /// How far a wheel or touchpad swipe has gone towards the next picture.
    swipe: f32,
    /// Where the pointer is over the stage, and where a drag last was.
    pointer: Cell<Option<(f32, f32)>>,
    held: Cell<(f32, f32)>,

    /// In fullscreen the controls hide until the pointer moves.
    show_until: f64,
    over_controls: bool,

    library: library::Library,
    search: TextEdit,
    show_library: bool,
    show_folders: bool,
    recent: Vec<String>,

    settings_open: bool,
    settings_tab: SettingsTab,
    settings_search: TextEdit,
    filmstrip: bool,
    wheel_zooms: bool,
    confirm_delete: bool,
    slide_secs: f64,
    on_top: bool,
    /// Whether a saved "on top" has reached the window yet (it doesn't exist at start).
    top_applied: bool,
    keep_awake: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            waker: None,
            prefs: Prefs::memory(),
            lang: None,
            theme_id: theme::DEFAULT_THEME.to_owned(),
            mode: theme::Mode::System,
            now: 0.0,
            message: None,
            toast: None,
            new_title: None,
            dropping: false,
            files: Vec::new(),
            index: 0,
            opened: 0.0,
            viewer: Viewer::default(),
            area: Cell::new(Area {
                w: 960.0,
                h: 500.0,
                scale: 1.0,
                ..Area::default()
            }),
            full: Cell::new(false),
            loader: loader::Loader::default(),
            thumbs: thumbs::Thumbs::default(),
            edits: HashMap::new(),
            editing: None,
            saving: None,
            copying: None,
            updates: update::Updates::default(),
            ask: None,
            slideshow: None,
            slide_paused: false,
            menu: false,
            show_info: false,
            swipe: 0.0,
            pointer: Cell::new(None),
            held: Cell::new((0.0, 0.0)),
            show_until: 0.0,
            over_controls: false,
            library: library::Library::default(),
            search: TextEdit::default(),
            show_library: false,
            show_folders: false,
            recent: Vec::new(),
            settings_open: false,
            settings_tab: SettingsTab::Appearance,
            settings_search: TextEdit::default(),
            filmstrip: true,
            wheel_zooms: true,
            confirm_delete: true,
            slide_secs: 5.0,
            on_top: false,
            top_applied: false,
            keep_awake: false,
        }
    }
}

impl State {
    /// Settings saved by an earlier run.
    fn load_prefs(&mut self, prefs: Prefs) {
        let flag = |key, default| prefs.get(key).unwrap_or(default);
        self.filmstrip = flag("filmstrip", true);
        self.wheel_zooms = flag("wheel_zooms", true);
        self.confirm_delete = flag("confirm_delete", true);
        self.on_top = flag("on_top", false);
        self.recent = prefs.get("recent").unwrap_or_default();
        self.theme_id = prefs
            .get::<String>("theme")
            .filter(|id| theme::THEMES.iter().any(|t| t.id == id))
            .unwrap_or_else(|| theme::DEFAULT_THEME.to_owned());
        self.mode = theme::Mode::from_code(prefs.get("mode").unwrap_or(0));
        self.lang = prefs
            .get::<String>("lang")
            .and_then(|c| i18n::Lang::from_tag(&c));
        self.slide_secs = prefs
            .get::<f64>("slide_secs")
            .filter(|s| SLIDE_CHOICES.contains(s))
            .unwrap_or(5.0);
        let paths = |key| {
            let list: Vec<String> = prefs.get(key).unwrap_or_default();
            list.into_iter().map(PathBuf::from)
        };
        self.library.folders = paths("library_folders").collect();
        self.library.favorites = paths("favorites").collect();
        self.library.sort = library::Sort::from_code(prefs.get("library_sort").unwrap_or(0));
        self.prefs = prefs;
    }

    fn save<T: rune::prefs::ToPrefsValue + ?Sized>(&mut self, key: &str, value: &T) {
        // A settings file that can't be written only costs the next launch its settings.
        let _ = self.prefs.set(key, value);
    }

    fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), self.now + 2.5));
    }

    fn show_controls(&mut self) {
        self.show_until = self.now + 2.5;
    }

    // ---- Opening and paging ----

    pub(crate) fn current(&self) -> Option<&PathBuf> {
        self.files.get(self.index)
    }

    /// Opens files or folders: a single file brings the rest of its folder along.
    fn open_all(&mut self, paths: Vec<PathBuf>) {
        let paths: Vec<PathBuf> = paths
            .into_iter()
            .map(|p| std::path::absolute(&p).unwrap_or(p))
            .collect();
        let (files, at) = photos::expand(&paths);
        if files.is_empty() {
            self.close_pictures();
            self.message = Some(t("There are no pictures voidframe can open there."));
            return;
        }
        self.files = files;
        self.open_at(at);
    }

    /// Opens one of `files` and remembers it as recently opened.
    fn open_at(&mut self, at: usize) {
        self.settings_open = false;
        self.show_library = false;
        self.show_folders = false;
        self.message = None;
        self.show(at);
        if let Some(path) = self.current() {
            let key = path.to_string_lossy().into_owned();
            self.recent.retain(|p| *p != key);
            self.recent.insert(0, key);
            self.recent.truncate(RECENT_MAX);
            let recent = self.recent.clone();
            self.save("recent", &recent);
        }
    }

    /// Shows one of `files`.
    pub(crate) fn show(&mut self, at: usize) {
        let Some(path) = self.files.get(at).cloned() else {
            return;
        };
        self.index = at;
        self.viewer = Viewer::default();
        self.editing = None;
        self.menu = false;
        self.swipe = 0.0;
        self.opened = self.now;
        self.loader.check(&path);
        self.new_title = Some(format!("{} — voidframe", file_name(&path)));
        if self.slideshow.is_some() {
            self.slideshow = Some(self.now + self.slide_secs);
        }
    }

    pub(crate) fn step(&mut self, by: isize) {
        // An open editor has changes to keep or drop first.
        if self.editing.is_none()
            && let Some(at) = photos::skip(self.files.len(), self.index, by)
        {
            self.show(at);
        }
    }

    fn close_pictures(&mut self) {
        self.files.clear();
        self.index = 0;
        self.editing = None;
        self.slideshow = None;
        self.menu = false;
        self.show_info = false;
        self.new_title = Some("voidframe".into());
    }

    fn go_home(&mut self, tx: &mut Tx) {
        tx.set_full_screen(false);
        self.close_pictures();
        self.message = None;
        self.settings_open = false;
        self.show_library = false;
    }

    // ---- The picture on screen ----

    pub(crate) fn edits_of(&self, path: &Path) -> Edits {
        self.edits.get(path).copied().unwrap_or_default()
    }

    /// The open picture's unsaved edits.
    pub(crate) fn edits_shown(&self) -> Edits {
        self.current().map(|p| self.edits_of(p)).unwrap_or_default()
    }

    /// The edits as drawn: the editor shows the whole picture around the crop.
    pub(crate) fn drawn_edits(&self, path: &Path) -> Edits {
        let mut edits = self.edits_of(path);
        if self.editing.is_some() {
            edits.crop = edit::WHOLE;
        }
        edits
    }

    /// The size of the picture on screen, in its own pixels.
    pub(crate) fn drawn_size(&self) -> Option<(u32, u32)> {
        let path = self.current()?;
        let info = self.loader.get(path)?.info;
        Some(self.drawn_edits(path).size(info.width, info.height))
    }

    /// The size the picture will have when saved, for the editor.
    pub(crate) fn saved_size(&self) -> Option<(u32, u32)> {
        let path = self.current()?;
        let info = self.loader.get(path)?.info;
        Some(self.edits_of(path).size(info.width, info.height))
    }

    fn zoom_by(&mut self, factor: f32, at: Option<(f32, f32)>) {
        let (area, Some(size)) = (self.area.get(), self.drawn_size()) else {
            return;
        };
        if self.editing.is_none() {
            let at = at.unwrap_or((area.x + area.w / 2.0, area.y + area.h / 2.0));
            self.viewer.zoom_by(size, area, factor, at);
        }
    }

    pub(crate) fn zoom_to(&mut self, zoom: Option<f32>, at: Option<(f32, f32)>) {
        let (area, Some(size)) = (self.area.get(), self.drawn_size()) else {
            return;
        };
        if self.editing.is_some() {
            return;
        }
        match zoom {
            None => self.viewer = Viewer::default(),
            Some(zoom) => {
                let at = at.unwrap_or((area.x + area.w / 2.0, area.y + area.h / 2.0));
                self.viewer.zoom_to(size, area, zoom, at);
            }
        }
    }

    pub(crate) fn zoom_step(&mut self, up: bool) {
        if let Some(size) = self.drawn_size() {
            let now = self.viewer.zoom(size, self.area.get());
            self.zoom_to(Some(viewer::step(now, up)), None);
        }
    }

    /// Between fitting the window and actual size (or twice that for small pictures).
    pub(crate) fn toggle_zoom(&mut self, at: Option<(f32, f32)>) {
        let Some(size) = self.drawn_size() else {
            return;
        };
        if self.viewer.zoom.is_some() {
            self.viewer = Viewer::default();
        } else if viewer::fit(size, self.area.get()) < 0.99 {
            self.zoom_to(Some(1.0), at);
        } else {
            self.zoom_to(Some(2.0), at);
        }
    }

    pub(crate) fn pan(&mut self, dx: f32, dy: f32) {
        if let Some(size) = self.drawn_size() {
            self.viewer.pan_by(size, self.area.get(), dx, dy);
        }
    }

    /// Whether the preview is too coarse for the current zoom.
    pub(crate) fn needs_full(&self, path: &Path) -> bool {
        let zoom = self.zoom_now();
        self.editing.is_none() && self.loader.get(path).is_some_and(|p| p.too_coarse(zoom))
    }

    /// Screen pixels per pixel of the open picture.
    pub(crate) fn zoom_now(&self) -> f32 {
        self.drawn_size()
            .map_or(1.0, |size| self.viewer.zoom(size, self.area.get()))
    }

    /// Asks the loader for the open picture and its neighbours, and draws new edits.
    fn load(&mut self) -> bool {
        let Some(path) = self.current().cloned() else {
            return false;
        };
        let near: Vec<PathBuf> = [1, -1]
            .into_iter()
            .filter_map(|by| photos::skip(self.files.len(), self.index, by))
            .map(|at| self.files[at].clone())
            .filter(|p| *p != path)
            .collect();
        let (drawn, zoom) = (self.drawn_edits(&path), self.zoom_now());
        let changed = self
            .loader
            .get_mut(&path)
            .is_some_and(|p| p.show_as(drawn, zoom));
        let full = self.needs_full(&path).then_some((drawn, zoom));
        self.loader.want(&path, &near, full, self.show_info);
        changed
    }

    // ---- Editing ----

    /// Whether the open picture can be edited, saying so when it can't.
    fn may_edit(&mut self) -> bool {
        let Some(picture) = self.current().and_then(|p| self.loader.get(p)) else {
            return false;
        };
        if picture.info.frames > 1 {
            self.toast(t("Animated and multi-page pictures can't be edited."));
            return false;
        }
        self.saving.is_none()
    }

    pub(crate) fn set_edits(&mut self, edits: Edits) {
        if let Some(path) = self.current().cloned() {
            if edits.is_none() {
                self.edits.remove(&path);
            } else {
                self.edits.insert(path, edits);
            }
        }
    }

    pub(crate) fn turn(&mut self, by: Orient) {
        if self.may_edit()
            && let Some(path) = self.current()
        {
            let mut edits = self.edits_of(path);
            edits.turn(by);
            self.set_edits(edits);
            self.viewer = Viewer::default();
        }
    }

    pub(crate) fn toggle_editing(&mut self) {
        if self.editing.is_some() {
            self.finish_editing();
        } else if self.may_edit()
            && let Some(path) = self.current()
        {
            self.editing = Some(Editing {
                before: self.edits_of(path),
                ..Editing::default()
            });
            self.viewer = Viewer::default();
            self.menu = false;
            self.show_info = false;
            self.slideshow = None;
        }
    }

    /// Closes the editor, keeping the changes for saving or discarding.
    pub(crate) fn finish_editing(&mut self) {
        self.editing = None;
        self.viewer = Viewer::default();
    }

    pub(crate) fn cancel_editing(&mut self) {
        if let Some(editing) = self.editing.take() {
            self.set_edits(editing.before);
            self.viewer = Viewer::default();
        }
    }

    pub(crate) fn set_aspect(&mut self, aspect: Aspect) {
        let Some(size) = self.drawn_size() else {
            return;
        };
        let Some(path) = self.current().cloned() else {
            return;
        };
        if let Some(editing) = &mut self.editing {
            editing.aspect = aspect;
            if let Some(ratio) = aspect.ratio(size) {
                let mut edits = self.edits_of(&path);
                edits.crop = edit::centered_crop(ratio);
                self.set_edits(edits);
            }
        }
    }

    /// Whether Save can replace the open file, or only a copy can be made.
    pub(crate) fn can_overwrite(&self) -> bool {
        self.current().is_some_and(|path| {
            let info = self.loader.get(path).map(|p| p.info).unwrap_or_default();
            info.can_overwrite() && wic::Format::for_path(path) == Some(info.format)
        })
    }

    pub(crate) fn save_edits(&mut self) {
        let Some(path) = self.current().cloned() else {
            return;
        };
        if self.edits_of(&path).is_none() {
            self.finish_editing();
        } else if self.can_overwrite() {
            self.write(path);
        } else {
            self.toast(t("This picture can only be saved as a copy."));
        }
    }

    /// Writes the open picture with its edits to `target`, in the background.
    fn write(&mut self, target: PathBuf) {
        let Some(source) = self.current().cloned() else {
            return;
        };
        if self.saving.is_some() {
            return;
        }
        let edits = self.edits_of(&source);
        let (tx, rx) = mpsc::channel();
        let waker = self.waker.clone();
        self.editing = None;
        self.saving = Some(rx);
        loader::spawn("voidframe-save", move || {
            let result = write_edited(&source, edits, &target);
            let _ = tx.send(Saved {
                source,
                target,
                result,
            });
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    fn receive_saved(&mut self) -> bool {
        let Some(saved) = self.saving.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return false;
        };
        self.saving = None;
        let Saved {
            source,
            target,
            result,
        } = saved;
        if let Err(why) = result {
            self.toast(tf("Couldn't save the picture: {why}", &[("why", &why)]));
            return true;
        }
        self.edits.remove(&source);
        self.loader.forget(&target);
        self.thumbs.forget(&target);
        if self.current() == Some(&source) {
            self.viewer = Viewer::default();
        }
        // A copy in the same folder joins the pictures being viewed, and opens.
        if target != source
            && target.parent() == source.parent()
            && let Some(at) = self.files.iter().position(|p| *p == source)
        {
            let at = match self.files.iter().position(|p| *p == target) {
                Some(already) => already,
                None => {
                    self.files.insert(at + 1, target.clone());
                    at + 1
                }
            };
            self.show(at);
        }
        if self.library.folders.iter().any(|f| target.starts_with(f)) {
            self.library.rescan(self.waker.clone());
        }
        self.toast(tf("Saved {name}", &[("name", &file_name(&target))]));
        true
    }

    // ---- Files ----

    pub(crate) fn toggle_favorite(&mut self) {
        let Some(path) = self.current().cloned() else {
            return;
        };
        if !self.library.favorites.remove(&path) {
            self.library.favorites.insert(path);
        }
        self.save_favorites();
        self.library.refresh();
    }

    fn save_favorites(&mut self) {
        let mut list: Vec<String> = self
            .library
            .favorites
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        list.sort_unstable();
        self.save("favorites", &list);
    }

    pub(crate) fn copy(&mut self) {
        let Some(path) = self.current().cloned() else {
            return;
        };
        if self.copying.is_some() || self.loader.get(&path).is_none() {
            return;
        }
        let edits = self.edits_of(&path);
        let (tx, rx) = mpsc::channel();
        let waker = self.waker.clone();
        self.copying = Some(rx);
        loader::spawn("voidframe-copy", move || {
            let done = wic::decode(&path, u32::MAX).is_ok_and(|(picture, _)| {
                // The file itself doesn't have the edits.
                let file = edits.is_none().then_some(&*path);
                win::copy(&edits.apply(picture), file)
            });
            let _ = tx.send(done);
            if let Some(wake) = waker {
                wake();
            }
        });
    }

    /// The update button: checks, then downloads what was found, or opens its page for a
    /// portable copy.
    pub(crate) fn next_update_step(&mut self, tx: &mut Tx) {
        use update::Stage;
        match &self.updates.stage {
            Stage::Found(_) if !update::can_install() => {
                let _ = tx.open_url(concat!(env!("CARGO_PKG_REPOSITORY"), "/releases/latest"));
            }
            Stage::Found(_) | Stage::DownloadFailed(_) => {
                if self.edits.is_empty() && self.saving.is_none() {
                    self.updates.download(self.waker.clone());
                } else {
                    self.toast(t("Save or discard your changes first."));
                }
            }
            _ => self.updates.check(self.waker.clone()),
        }
    }

    /// Runs a downloaded installer and makes way for it.
    fn install_update(&mut self, tx: &mut Tx) {
        let update::Stage::Ready(setup) = &self.updates.stage else {
            return;
        };
        if !self.edits.is_empty() || self.saving.is_some() {
            // A picture changed while it downloaded: keep that, and offer the update again.
            self.updates.stage = update::Stage::Idle;
            self.toast(t("Save or discard your changes first."));
        } else if update::install(setup) {
            tx.quit();
        } else {
            self.updates.stage = update::Stage::Idle;
            self.toast(t("Couldn't start the installer."));
        }
    }

    fn receive_copied(&mut self) -> bool {
        let Some(done) = self.copying.as_ref().and_then(|rx| rx.try_recv().ok()) else {
            return false;
        };
        self.copying = None;
        self.toast(if done {
            t("Copied")
        } else {
            t("Couldn't copy the picture")
        });
        true
    }

    pub(crate) fn delete(&mut self, tx: &mut Tx) {
        if self.current().is_none() || self.saving.is_some() {
            return;
        }
        self.menu = false;
        self.slideshow = None;
        if self.confirm_delete {
            self.ask = Some(Ask::Delete);
        } else {
            self.trash(tx);
        }
    }

    /// Moves the open picture to the Recycle Bin.
    pub(crate) fn trash(&mut self, tx: &mut Tx) {
        self.ask = None;
        let Some(path) = self.current().cloned() else {
            return;
        };
        let gone = path.clone();
        let asked = tx.trash_paths([path], move |s: &mut State, result, _| match result {
            Ok(()) => s.deleted(&gone),
            Err(_) => s.toast(t("Windows couldn't delete the picture.")),
        });
        if asked.is_err() {
            self.toast(t("Windows couldn't delete the picture."));
        }
    }

    fn deleted(&mut self, path: &Path) {
        self.edits.remove(path);
        self.loader.forget(path);
        self.thumbs.forget(path);
        self.library.remove(path);
        if self.library.favorites.remove(path) {
            self.save_favorites();
        }
        let key = path.to_string_lossy();
        self.recent.retain(|p| **p != *key);
        let recent = self.recent.clone();
        self.save("recent", &recent);
        if let Some(at) = self.files.iter().position(|p| p == path) {
            self.files.remove(at);
            if self.files.is_empty() {
                self.close_pictures();
            } else if at < self.index {
                self.index -= 1;
            } else if at == self.index {
                self.show(at.min(self.files.len() - 1));
            }
        }
        self.toast(t("Moved to the Recycle Bin"));
    }

    pub(crate) fn set_wallpaper(&mut self) {
        self.menu = false;
        if let Some(path) = self.current() {
            let done = win::set_wallpaper(path);
            self.toast(if done {
                t("Set as the desktop background")
            } else {
                t("Windows couldn't use this picture as the background.")
            });
        }
    }

    pub(crate) fn toggle_slideshow(&mut self, tx: &mut Tx) {
        if self.slideshow.take().is_some() {
            tx.set_full_screen(false);
        } else if self.files.len() > 1 && self.editing.is_none() {
            self.menu = false;
            self.show_info = false;
            self.slide_paused = false;
            self.slideshow = Some(self.now + self.slide_secs);
            self.viewer = Viewer::default();
            tx.set_full_screen(true);
        }
    }

    // ---- Settings and the library ----

    /// Flips one of the on/off settings, by its key in the settings file.
    pub(crate) fn flip_setting(&mut self, key: &'static str) {
        if key == "space_preview" {
            if !preview::set_on(!preview::is_on()) {
                self.toast(t("Couldn't change the preview setting."));
            }
            return;
        }
        let flag = match key {
            "filmstrip" => &mut self.filmstrip,
            "wheel_zooms" => &mut self.wheel_zooms,
            "confirm_delete" => &mut self.confirm_delete,
            "on_top" => &mut self.on_top,
            _ => return,
        };
        *flag = !*flag;
        let value = *flag;
        self.save(key, &value);
        if key == "on_top" {
            win::set_on_top(value);
        }
    }

    pub(crate) fn toggle_on_top(&mut self) {
        self.flip_setting("on_top");
        self.toast(if self.on_top {
            t("Always on top")
        } else {
            t("No longer on top")
        });
    }

    /// Shows the interface in `lang`, or follows Windows with `None`.
    pub(crate) fn set_lang(&mut self, lang: Option<i18n::Lang>) {
        self.lang = lang;
        let code = lang.map_or("", i18n::Lang::code);
        self.save("lang", &code.to_owned());
        if let Some(l) = lang {
            i18n::set(l);
        }
    }

    pub(crate) fn set_theme(&mut self, id: &'static str) {
        self.theme_id = id.to_owned();
        self.save("theme", id);
    }

    pub(crate) fn set_mode(&mut self, mode: theme::Mode) {
        self.mode = mode;
        self.save("mode", &mode.code());
    }

    pub(crate) fn set_slide_secs(&mut self, secs: f64) {
        self.slide_secs = secs;
        self.save("slide_secs", &secs);
    }

    pub(crate) fn open_settings(&mut self, tab: SettingsTab) {
        self.settings_open = true;
        self.settings_tab = tab;
        self.menu = false;
        self.show_folders = false;
    }

    /// Whether the library page covers the window: asked for, or the start screen once the
    /// library has folders.
    fn library_visible(&self) -> bool {
        self.show_library
            || (self.files.is_empty() && self.message.is_none() && !self.library.folders.is_empty())
    }

    fn toggle_library(&mut self) {
        self.show_library = !self.library_visible();
        self.show_folders = false;
        self.menu = false;
    }

    fn save_folders(&mut self) {
        let folders: Vec<String> = self
            .library
            .folders
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        self.save("library_folders", &folders);
        self.library.rescan(self.waker.clone());
    }

    fn add_folder(&mut self, folder: PathBuf) {
        if !folder.is_dir() {
            self.toast(t("That folder isn't available"));
            return;
        }
        self.toast(tf("Watching {name}", &[("name", &file_name(&folder))]));
        self.message = None;
        self.show_library = true;
        if !self.library.folders.contains(&folder) {
            self.library.folders.push(folder);
            self.save_folders();
        }
    }

    fn remove_folder(&mut self, at: usize) {
        if at < self.library.folders.len() {
            self.library.folders.remove(at);
            self.save_folders();
        }
    }

    fn set_sort(&mut self, sort: library::Sort) {
        self.library.set_sort(sort);
        self.save("library_sort", &sort.code());
    }

    /// Opens a tile, with the rest of the grid, in its order, to page through.
    fn open_from_library(&mut self, at: usize) {
        self.files = self
            .library
            .shown
            .iter()
            .map(|&i| self.library.entries[i].path.clone())
            .collect();
        self.open_at(at);
    }
}

/// Writes `source` with `edits` to `target`. Turning a JPEG only changes its orientation tag, so
/// nothing is compressed again.
fn write_edited(source: &Path, edits: Edits, target: &Path) -> Result<(), String> {
    use wic::Format;
    let format = Format::for_path(target)
        .ok_or_else(|| t("voidframe saves JPEG, PNG, BMP and TIFF pictures.").to_owned())?;
    if edits.only_turns() && format == Format::Jpeg {
        let info = wic::info(source).map_err(|e| e.to_string())?;
        if info.format == Format::Jpeg {
            let bytes = std::fs::read(source).map_err(|e| e.to_string())?;
            let tag = info.orient.then(edits.orient).exif();
            if let Some(turned) = edit::jpeg_with_orientation(&bytes, tag) {
                let part = wic::part_file(target);
                let done =
                    std::fs::write(&part, turned).and_then(|()| std::fs::rename(&part, target));
                if done.is_err() {
                    let _ = std::fs::remove_file(&part);
                }
                return done.map_err(|e| e.to_string());
            }
        }
    }
    let (picture, _) = wic::decode(source, u32::MAX).map_err(|e| e.to_string())?;
    wic::save(&edits.apply(picture), target, format, Some(source))
}

pub(crate) fn photo_options() -> FileDialogOptions {
    let mut options = FileDialogOptions::new()
        .filter(t("Pictures"), &photos::extensions())
        .filter(t("All files"), &["*"]);
    options.title = t("Open picture").into();
    options
}

fn choose(_: &mut State, tx: &mut Tx) {
    tx.open_files(photo_options(), |s: &mut State, answer, _| match answer {
        Ok(Some(paths)) if !paths.is_empty() => s.open_all(paths),
        Ok(_) => (),
        Err(_) => s.toast(t(
            "The file picker couldn't open. Drop a picture here instead.",
        )),
    });
}

/// Opens a folder's pictures without adding it to the library.
fn choose_folder_once(_: &mut State, tx: &mut Tx) {
    let mut options = FileDialogOptions::new();
    options.title = t("Open a folder").into();
    tx.open_folder(options, |s: &mut State, answer, _| {
        if let Ok(Some(path)) = answer {
            s.open_all(vec![path]);
        }
    });
}

fn choose_folder(_: &mut State, tx: &mut Tx) {
    let mut options = FileDialogOptions::new();
    options.title = t("Add a folder to the library").into();
    tx.open_folder(options, |s: &mut State, answer, _| {
        if let Ok(Some(path)) = answer {
            s.add_folder(path);
        }
    });
}

/// Asks where to save the picture with its edits.
pub(crate) fn save_copy(s: &mut State, tx: &mut Tx) {
    s.menu = false;
    let Some(path) = s.current().filter(|p| s.loader.get(p).is_some()) else {
        return;
    };
    let suggested = photos::copy_name(path);
    let own = suggested
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("jpg")
        .to_ascii_lowercase();
    // The suggested type leads, so the dialog keeps the suggested name's ending.
    let mut types = [
        ("JPEG", &["jpg", "jpeg", "jpe", "jfif"][..]),
        ("PNG", &["png"][..]),
        ("TIFF", &["tif", "tiff"][..]),
        ("BMP", &["bmp", "dib"][..]),
    ];
    types.sort_by_key(|(_, list)| !list.contains(&own.as_str()));
    let mut options = FileDialogOptions::new();
    for (name, list) in types {
        options = options.filter(name, list);
    }
    options.title = t("Save a copy").into();
    options.directory = suggested.parent().map(Path::to_path_buf);
    options.file_name = Some(file_name(&suggested));
    let asked_for = path.clone();
    tx.save_file(options, move |s: &mut State, answer, _| {
        // The picture may have changed while the dialog was open.
        if let Ok(Some(mut target)) = answer
            && s.current() == Some(&asked_for)
        {
            if wic::Format::for_path(&target).is_none() {
                let mut name = target.file_name().unwrap_or_default().to_owned();
                name.push(format!(".{own}"));
                target.set_file_name(name);
            }
            s.write(target);
        }
    });
}

fn on_key(s: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    s.show_controls();
    if let Some(ask) = s.ask {
        match event.key {
            Key::Escape => s.ask = None,
            Key::Enter if ask == Ask::Delete => s.trash(tx),
            _ => return false,
        }
        return true;
    }
    if event.is_command('o') {
        choose(s, tx);
        return true;
    }
    if event.is_command(',') {
        if s.settings_open {
            s.settings_open = false;
        } else {
            s.open_settings(s.settings_tab);
        }
        return true;
    }
    if s.settings_open {
        if event.key == Key::Escape {
            s.settings_open = false;
            return true;
        }
        return false;
    }
    if event.is_command('t') {
        s.toggle_on_top();
        return true;
    }
    if event.is_command('l') {
        s.toggle_library();
        return true;
    }
    if event.is_command('h') {
        s.go_home(tx);
        return true;
    }
    if event.key == Key::Function(11) {
        tx.toggle_full_screen();
        return true;
    }
    if s.library_visible() {
        if event.key == Key::Escape {
            if std::mem::take(&mut s.show_folders) {
            } else if !s.search.text.is_empty() {
                s.search = TextEdit::default();
            } else if !s.files.is_empty() {
                s.show_library = false;
            }
            return true;
        }
        return false;
    }
    if s.files.is_empty() {
        return false;
    }
    if s.editing.is_some() {
        match &event.key {
            Key::Escape => s.cancel_editing(),
            Key::Enter => s.finish_editing(),
            Key::Command('s') if event.mods.shift => save_copy(s, tx),
            Key::Command('s') => s.save_edits(),
            _ => return false,
        }
        return true;
    }
    if event.key == Key::Escape {
        if std::mem::take(&mut s.menu) || std::mem::take(&mut s.show_info) {
        } else if s.slideshow.is_some() {
            s.toggle_slideshow(tx);
        } else if s.full.get() {
            tx.set_full_screen(false);
        } else {
            s.viewer = Viewer::default();
        }
        return true;
    }
    match &event.key {
        Key::Command('s') if event.mods.shift => save_copy(s, tx),
        Key::Command('s') => s.save_edits(),
        Key::Command('c') => s.copy(),
        Key::Command('+' | '=') => s.zoom_step(true),
        Key::Command('-') => s.zoom_step(false),
        Key::Command('0') => s.zoom_to(None, None),
        _ if event.mods.cmd || event.mods.alt => return false,
        Key::Left | Key::PageUp => s.step(-1),
        Key::Right | Key::PageDown => s.step(1),
        Key::Home => s.show(0),
        Key::End => s.show(s.files.len() - 1),
        Key::Up => s.zoom_step(true),
        Key::Down => s.zoom_step(false),
        Key::Delete => s.delete(tx),
        Key::Function(5) => s.toggle_slideshow(tx),
        Key::Text(text) => match text.to_lowercase().as_str() {
            " " if s.slideshow.is_some() => {
                s.slide_paused = !s.slide_paused;
                s.slideshow = Some(s.now + s.slide_secs);
            }
            " " => s.step(1),
            "+" | "=" => s.zoom_step(true),
            "-" | "_" => s.zoom_step(false),
            "0" => s.zoom_to(None, None),
            "1" => s.zoom_to(Some(1.0), None),
            "z" => s.toggle_zoom(None),
            "r" if event.mods.shift => s.turn(Orient::LEFT),
            "r" => s.turn(Orient::RIGHT),
            "h" => s.turn(Orient::MIRROR),
            "v" => s.turn(Orient {
                flip: true,
                turn: 2,
            }),
            "e" => s.toggle_editing(),
            "f" => tx.toggle_full_screen(),
            "s" => s.toggle_slideshow(tx),
            "l" => s.toggle_favorite(),
            "i" => s.show_info = !s.show_info,
            "t" => s.flip_setting("filmstrip"),
            _ => return false,
        },
        _ => return false,
    }
    true
}

fn init() -> State {
    let mut s = State::default();
    // `VOIDFRAME_CLEAN=1` starts from default settings and an empty history without touching the
    // real ones, for README screenshots; `VOIDFRAME_LIBRARY=<folder>` then fills the library.
    if std::env::var_os("VOIDFRAME_CLEAN").is_some() {
        s.load_prefs(Prefs::memory());
        s.library.folders = std::env::var_os("VOIDFRAME_LIBRARY")
            .map(|dir| vec![PathBuf::from(dir)])
            .unwrap_or_default();
    } else {
        s.load_prefs(Prefs::open(APP_ID));
        if crash::take_last().is_some() {
            s.toast(t(
                "voidframe closed unexpectedly last time. Settings › About has the crash log.",
            ));
        }
    }
    let args: Vec<PathBuf> = rune::extra_args().iter().map(PathBuf::from).collect();
    if !args.is_empty() {
        s.open_all(args);
    }
    s
}

fn setup(s: &mut State, waker: Waker) {
    s.loader.set_waker(waker.clone());
    s.thumbs.waker = Some(waker.clone());
    s.waker = Some(waker.clone());
    s.library.rescan(Some(waker));
}

fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let mut changed = s.now < s.show_until && now >= s.show_until;
    if s.toast.take_if(|(_, until)| now >= *until).is_some() {
        changed = true;
    }
    // A slow picture is announced after a moment.
    changed |= s.now < s.opened + SLOW && now >= s.opened + SLOW;
    s.now = now;
    changed |= s.library.receive();
    changed |= s.thumbs.receive();
    changed |= s.loader.receive() | s.loader.drop_lost();
    changed |= s.receive_saved();
    changed |= s.receive_copied();
    if s.updates.receive() {
        changed = true;
        s.install_update(tx);
    }
    if s.search.text != s.library.query {
        let query = s.search.text.clone();
        s.library.set_query(&query);
        changed = true;
    }
    if !s.top_applied {
        s.top_applied = !s.on_top || win::set_on_top(true);
        if !s.top_applied {
            // The window isn't shown yet: try again shortly.
            tx.wake_after(Duration::from_millis(200));
        }
    }
    let running = s.slideshow.is_some() && !s.slide_paused && s.ask.is_none();
    if running
        && let Some(due) = s.slideshow
        && let Some(path) = s.current()
    {
        // A picture that is still being decoded gets its full time.
        let here = s.loader.get(path).is_some() || s.loader.error(path).is_some();
        if now >= due {
            if here {
                s.step(1);
            } else {
                s.slideshow = Some(now + 0.5);
            }
            changed = true;
        }
        tx.wake_at(s.slideshow.unwrap_or(due));
    }
    if running != s.keep_awake {
        s.keep_awake = running;
        tx.set_keep_awake(running);
    }
    changed |= s.load();
    // A snapshot's clock doesn't wait for the background threads; this does.
    if cfg!(feature = "tooling") && std::env::var_os("VOIDFRAME_CLEAN").is_some() {
        std::thread::sleep(Duration::from_millis(15));
        changed = true;
    }
    if let Some(title) = s.new_title.take() {
        tx.set_title(title);
    }
    if let Some((_, until)) = &s.toast {
        tx.wake_at(*until);
    }
    for at in [s.show_until, s.opened + SLOW] {
        if at > now {
            tx.wake_at(at);
        }
    }
    changed
}

/// How long a picture may take before the window says it's opening.
pub(crate) const SLOW: f64 = 0.35;

fn main() {
    crash::install();
    // The same file is the viewer, its setup and its uninstaller.
    match setup::mode() {
        setup::Mode::App => {}
        setup::Mode::Quiet => setup::run_quiet(),
        setup::Mode::Preview => return preview::run(),
        mode => {
            rune::set_app_icon_resource(1);
            ui::setup_view::run(mode);
            return;
        }
    }
    update::clean();
    rune::set_app_icon_resource(1);
    let spec = AppSpec {
        min_size: Some((380.0, 300.0)),
        fonts: &[include_bytes!("../assets/fonts/InterVariable.ttf")],
        families: FAMILIES,
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        // Headless snapshot states: `voidframe --snap out.png --scene edit <picture>`.
        scenes: &[
            ("info", |s| s.show_info = true),
            ("menu", |s| s.menu = true),
            ("edit", |s| {
                s.editing = Some(Editing::default());
            }),
            ("adjust", |s| {
                s.editing = Some(Editing {
                    tab: EditTab::Adjust,
                    ..Editing::default()
                });
            }),
            ("turned", |s| {
                s.set_edits(Edits {
                    orient: Orient::RIGHT,
                    ..Edits::default()
                });
            }),
            ("delete", |s| s.ask = Some(Ask::Delete)),
            ("library", |s| s.show_library = true),
            ("folders", |s| {
                s.show_library = true;
                s.show_folders = true;
            }),
            ("settings", |s| s.open_settings(SettingsTab::Appearance)),
            ("settings-viewing", |s| {
                s.open_settings(SettingsTab::Viewing)
            }),
            ("settings-shortcuts", |s| {
                s.open_settings(SettingsTab::Shortcuts)
            }),
            ("settings-about", |s| s.open_settings(SettingsTab::About)),
            ("light", |s| s.mode = theme::Mode::Light),
            ("arabic", |s| {
                s.lang = Some(i18n::Lang::Ar);
                s.open_settings(SettingsTab::Appearance)
            }),
            ("arabic-home", |s| s.lang = Some(i18n::Lang::Ar)),
        ],
        ..AppSpec::new("voidframe", (960.0, 620.0), init, ui::view)
    };
    App::new(spec)
        .color_scheme(ColorScheme::System)
        .titlebar(rune::Titlebar::new(ui::TITLE_H))
        // Inter has Latin, Greek and Cyrillic; other scripts use the fonts Windows ships.
        .script_fallback(*b"Arab", "Segoe UI")
        .script_fallback(*b"Hani", "Microsoft YaHei UI, Yu Gothic UI")
        .script_fallback(*b"Hira", "Yu Gothic UI, Meiryo UI")
        .script_fallback(*b"Kana", "Yu Gothic UI, Meiryo UI")
        .on_close_request(|s: &mut State, _: &mut Tx| {
            if s.saving.is_some() {
                s.toast(t("Still saving…"));
            } else if !s.edits.is_empty() {
                s.ask = Some(Ask::Close);
            } else {
                return CloseResponse::Close;
            }
            CloseResponse::Defer
        })
        .run();
}

/// The interface font, and the monospaced one Windows comes with for numbers.
pub(crate) const FAMILIES: (&str, &str) = ("Inter", "Cascadia Mono, Consolas");

#[cfg(test)]
mod tests;
