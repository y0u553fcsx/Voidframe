//! The window driven the way a person would, over real picture files in a temporary folder.

use super::*;
use crate::edit::Rgba;
use rune::{Env, Mods, Runtime};
use std::time::Instant;

const SIZE: (f32, f32) = (900.0, 640.0);

struct Folder(PathBuf);

impl Folder {
    /// `count` JPEGs of 300 by 200, red on the left half and blue on the right.
    fn new(name: &str, count: usize) -> Self {
        let dir = std::env::temp_dir().join(format!("voidframe-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for at in 1..=count {
            let file = dir.join(format!("photo {at}.jpg"));
            wic::save(&halves(300, 200), &file, wic::Format::Jpeg, None).unwrap();
        }
        Folder(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn halves(w: u32, h: u32) -> Rgba {
    let data = (0..w * h)
        .flat_map(|i| {
            if i % w < w / 2 {
                [220, 20, 20, 255]
            } else {
                [20, 20, 220, 255]
            }
        })
        .collect();
    Rgba { w, h, data }
}

fn pixel(picture: &Rgba, x: u32, y: u32) -> [u8; 3] {
    let at = ((y * picture.w + x) * 4) as usize;
    [picture.data[at], picture.data[at + 1], picture.data[at + 2]]
}

fn is_red([r, _, b]: [u8; 3]) -> bool {
    r > 180 && b < 80
}

fn window(s: State) -> Runtime<State> {
    let mut rt = Runtime::new(s, ui::view, SIZE, Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.on_key = Some(on_key);
    rt.frame(0.016);
    rt
}

/// Draws frames until `done`, giving the background threads time to finish.
fn wait(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let start = Instant::now();
    while !done(&rt.state) {
        assert!(start.elapsed().as_secs() < 20, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
        rt.frame(0.005);
    }
    rt.frame(0.016);
}

fn ready(s: &State) -> bool {
    s.current().is_some_and(|p| s.loader.get(p).is_some())
}

fn opened(path: &Path) -> Runtime<State> {
    let mut s = State::default();
    s.open_all(vec![path.to_path_buf()]);
    let mut rt = window(s);
    wait(&mut rt, "opening", ready);
    rt
}

fn tap(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.016);
}

fn key(rt: &mut Runtime<State>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.016);
}

fn press(rt: &mut Runtime<State>, text: &str) {
    key(rt, Key::Text(text.into()), Mods::default());
}

#[test]
fn the_start_page_offers_to_open_something() {
    let rt = window(State::default());
    for key in ["open", "welcome-library", "welcome-folder", "titlebar-home"] {
        assert!(rt.find(key).is_some(), "no {key}");
    }
    assert!(rt.find("bar").is_none());
}

#[test]
fn one_file_brings_its_folder_and_the_arrows_page_through_it() {
    let dir = Folder::new("paging", 11);
    let mut rt = opened(&dir.file("photo 2.jpg"));
    // Numbers sort by value: 1, 2, 3 … 10, 11.
    assert_eq!((rt.state.files.len(), rt.state.index), (11, 1));
    key(&mut rt, Key::Right, Mods::default());
    assert_eq!(rt.state.current(), Some(&dir.file("photo 3.jpg")));
    tap(&mut rt, "previous");
    tap(&mut rt, "previous");
    assert_eq!(rt.state.index, 0);
    key(&mut rt, Key::Left, Mods::default());
    assert_eq!(rt.state.index, 10, "wraps around");
    key(&mut rt, Key::Home, Mods::default());
    tap(&mut rt, "strip-3");
    assert_eq!(rt.state.index, 3);
    assert_eq!(rt.state.recent.len(), 1, "paging doesn't fill the recents");
}

#[test]
fn zooming_fits_and_goes_to_actual_size() {
    let dir = Folder::new("zoom", 1);
    let big = dir.file("big.png");
    wic::save(&halves(3000, 2000), &big, wic::Format::Png, None).unwrap();
    let mut rt = opened(&big);
    let picture = rt.state.loader.get(&big).unwrap();
    assert_eq!((picture.info.width, picture.info.height), (3000, 2000));
    assert!(picture.shown.size().0 < 3000, "only a preview at first");
    assert!(picture.too_coarse(1.0) && !picture.too_coarse(0.5));
    assert!(rt.state.loader.full(&big, Edits::default()).is_none());
    assert_eq!(rt.state.viewer.zoom, None);
    press(&mut rt, "1");
    assert_eq!(rt.state.viewer.zoom, Some(1.0));
    wait(&mut rt, "every pixel", |s| {
        s.loader.full(&big, Edits::default()).is_some()
    });
    tap(&mut rt, "zoom");
    assert_eq!(rt.state.viewer.zoom, None);
    tap(&mut rt, "zoom-in");
    assert!(rt.state.viewer.zoom.is_some());
    press(&mut rt, "0");
    assert_eq!(rt.state.viewer.zoom, None);
}

#[test]
fn turning_a_jpeg_and_saving_only_changes_its_tag() {
    let dir = Folder::new("turn", 2);
    let file = dir.file("photo 1.jpg");
    let before = std::fs::read(&file).unwrap();
    let mut rt = opened(&file);
    press(&mut rt, "r");
    assert!(rt.find("unsaved-save").is_some());
    assert_eq!(rt.state.drawn_size(), Some((200, 300)));
    tap(&mut rt, "unsaved-save");
    wait(&mut rt, "saving", |s| s.saving.is_none());
    assert!(rt.state.edits.is_empty());
    wait(&mut rt, "reading it again", ready);
    assert_eq!(rt.state.drawn_size(), Some((200, 300)));
    // Red was on the left: turned right, it's on top.
    let (now, info) = wic::decode(&file, u32::MAX).unwrap();
    assert_eq!((now.w, now.h), (200, 300));
    assert!(is_red(pixel(&now, 100, 20)) && !is_red(pixel(&now, 100, 280)));
    assert_eq!(info.orient.exif(), 6);
    let after = std::fs::read(&file).unwrap();
    assert!(after.len() - before.len() < 64, "not compressed again");
    assert!(after.ends_with(&before[before.len() - 500..]));
}

#[test]
fn discarding_leaves_the_file_alone() {
    let dir = Folder::new("discard", 1);
    let file = dir.file("photo 1.jpg");
    let before = std::fs::read(&file).unwrap();
    let mut rt = opened(&file);
    press(&mut rt, "h");
    assert!(!rt.state.edits.is_empty());
    tap(&mut rt, "unsaved-discard");
    assert!(rt.state.edits.is_empty());
    assert!(rt.find("unsaved").is_none());
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn cropping_by_dragging_a_corner_saves_the_crop() {
    let dir = Folder::new("crop", 1);
    let file = dir.file("photo 1.jpg");
    let mut rt = opened(&file);
    tap(&mut rt, "edit");
    assert!(rt.state.editing.is_some());
    let [x, y, w, h] = rt.state.viewer.rect((300, 200), rt.state.area.get());
    // The stage starts below the title bar, inside the window's margin.
    let (left, top) = (x + 6.0, y + ui::TITLE_H);
    rt.pointer_down(left + w - 1.0, top + h - 1.0);
    rt.pointer_move(left + w * 0.75, top + h * 0.75);
    rt.pointer_move(left + w * 0.5, top + h * 0.5);
    rt.pointer_up(left + w * 0.5, top + h * 0.5);
    rt.frame(0.016);
    let crop = rt.state.edits_shown().crop;
    assert!(
        (crop[2] - 0.5).abs() < 0.02 && (crop[3] - 0.5).abs() < 0.02 && crop[0] == 0.0,
        "{crop:?}"
    );
    tap(&mut rt, "edit-save");
    wait(&mut rt, "saving", |s| s.saving.is_none());
    let (now, _) = wic::decode(&file, u32::MAX).unwrap();
    assert!((now.w as i32 - 150).abs() < 4 && (now.h as i32 - 100).abs() < 4);
    assert!(is_red(pixel(&now, 10, 10)) && is_red(pixel(&now, now.w - 10, 10)));
}

#[test]
fn the_editor_adjusts_and_cancel_puts_everything_back() {
    let dir = Folder::new("adjust", 2);
    let mut rt = opened(&dir.file("photo 1.jpg"));
    press(&mut rt, "e");
    tap(&mut rt, "aspect-Ratio(1, 1)");
    let size = rt.state.saved_size().unwrap();
    assert_eq!(size, (200, 200));
    tap(&mut rt, "tab-adjust");
    let (x, y) = rt.find("adjust-light").unwrap();
    rt.pointer_down(x + 40.0, y);
    rt.pointer_up(x + 40.0, y);
    rt.frame(0.016);
    assert!(rt.state.edits_shown().adjust.light > 10.0);
    // Paging is off until the edit is kept or dropped.
    key(&mut rt, Key::Right, Mods::default());
    assert_eq!(rt.state.index, 0);
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.editing.is_none() && rt.state.edits.is_empty());
}

#[test]
fn deleting_asks_first() {
    let dir = Folder::new("delete", 2);
    let mut rt = opened(&dir.file("photo 1.jpg"));
    key(&mut rt, Key::Delete, Mods::default());
    assert_eq!(rt.state.ask, Some(Ask::Delete));
    tap(&mut rt, "ask-no");
    assert_eq!(rt.state.ask, None);
    assert!(dir.file("photo 1.jpg").exists());
    // What happens once Windows has moved it.
    let gone = dir.file("photo 1.jpg");
    rt.update(|s, _| s.deleted(&gone));
    rt.frame(0.016);
    assert_eq!(rt.state.current(), Some(&dir.file("photo 2.jpg")));
    let last = dir.file("photo 2.jpg");
    rt.update(|s, _| s.deleted(&last));
    rt.frame(0.016);
    assert!(rt.find("open").is_some(), "back to the start page");
}

#[test]
fn a_file_that_is_no_picture_says_so_and_paging_goes_on() {
    let dir = Folder::new("broken", 1);
    let bad = dir.file("a.jpg");
    std::fs::write(&bad, b"not a picture").unwrap();
    let mut s = State::default();
    s.open_all(vec![bad.clone()]);
    let mut rt = window(s);
    wait(&mut rt, "failing", |s| s.loader.error(&bad).is_some());
    assert!(rt.find("broken").is_some());
    press(&mut rt, "r");
    assert!(rt.state.edits.is_empty());
    key(&mut rt, Key::Right, Mods::default());
    wait(&mut rt, "the next one", ready);
    assert!(rt.find("broken").is_none());
}

#[test]
fn the_library_finds_filters_and_opens_pictures() {
    let dir = Folder::new("library", 4);
    std::fs::create_dir_all(dir.file("trip")).unwrap();
    std::fs::copy(dir.file("photo 1.jpg"), dir.file("trip/beach.jpg")).unwrap();
    std::fs::write(dir.file("notes.txt"), "x").unwrap();
    let mut s = State::default();
    s.library.folders = vec![dir.0.clone()];
    s.library.rescan(None);
    let mut rt = window(s);
    wait(&mut rt, "scanning", |s| {
        !s.library.scanning && s.library.shown.len() == 5
    });
    assert!(rt.find("lib-4").is_some() && rt.find("lib-5").is_none());
    rt.update(|s, _| s.search = TextEdit::new("beach"));
    rt.frame(0.016);
    assert_eq!(rt.state.library.shown.len(), 1);
    tap(&mut rt, "lib-0");
    assert_eq!(
        rt.state.current(),
        Some(&dir.file("trip").join("beach.jpg"))
    );
    wait(&mut rt, "opening", ready);
    press(&mut rt, "l");
    assert_eq!(rt.state.library.favorites.len(), 1);
    key(&mut rt, Key::Command('l'), Mods::default());
    assert!(rt.state.library_visible());
}

#[test]
fn every_settings_page_and_menu_draws_in_every_language() {
    let dir = Folder::new("languages", 2);
    let mut rt = opened(&dir.file("photo 1.jpg"));
    for lang in i18n::Lang::ALL {
        rt.update(|s, _| s.set_lang(Some(lang)));
        for tab in SettingsTab::ALL {
            rt.update(|s, _| s.open_settings(tab));
            rt.frame(0.016);
        }
        rt.update(|s, _| {
            s.settings_open = false;
            s.menu = true;
            s.show_info = true;
        });
        rt.frame(0.016);
        assert!(rt.find("menu").is_some() && rt.find("info").is_some());
        rt.update(|s, _| (s.menu, s.show_info) = (false, false));
    }
    i18n::set(i18n::Lang::En);
}

#[test]
fn the_wheel_setting_switches_between_zooming_and_paging() {
    let mut s = State::default();
    s.flip_setting("wheel_zooms");
    assert!(!s.wheel_zooms);
    assert_eq!(s.prefs.get::<bool>("wheel_zooms"), Some(false));
    let prefs = std::mem::replace(&mut s.prefs, Prefs::memory());
    let mut again = State::default();
    again.load_prefs(prefs);
    assert!(!again.wheel_zooms && again.filmstrip);
}

#[test]
fn a_slideshow_moves_on_by_itself() {
    let dir = Folder::new("slides", 3);
    let mut rt = opened(&dir.file("photo 1.jpg"));
    key(&mut rt, Key::Function(5), Mods::default());
    assert!(rt.state.slideshow.is_some());
    rt.frame(5.1);
    assert_eq!(rt.state.index, 1);
    key(&mut rt, Key::Escape, Mods::default());
    assert!(rt.state.slideshow.is_none());
    rt.frame(20.0);
    assert_eq!(rt.state.index, 1);
}

#[test]
fn crops_keep_the_shape_the_picture_lies_in() {
    let near = |a: Option<f32>, b: f32| (a.unwrap() - b).abs() < 1e-4;
    assert!(near(Aspect::Ratio(4, 3).ratio((400, 300)), 1.0));
    assert!(near(Aspect::Ratio(4, 3).ratio((300, 400)), 1.0));
    assert!(near(Aspect::Ratio(1, 1).ratio((400, 200)), 0.5));
    assert!(near(Aspect::Original.ratio((17, 5)), 1.0));
    assert_eq!(Aspect::Free.ratio((4, 3)), None);
}
