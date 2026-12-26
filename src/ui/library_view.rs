//! The library page: the watched folders as a searchable, sortable grid of pictures.

use super::*;
use crate::{library::Sort, thumbs::Look};
use std::path::Path;

const GAP: f32 = 12.0;
const MIN_TILE: f32 = 164.0;
const SIDE: f32 = 24.0;

/// Tile width and column count for a page `w` points wide.
fn columns(w: f32) -> (f32, usize) {
    let room = (w - 2.0 * SIDE).max(MIN_TILE);
    let cols = (((room + GAP) / (MIN_TILE + GAP)).floor() as usize).max(1);
    ((room - GAP * (cols as f32 - 1.0)) / cols as f32, cols)
}

fn search_field(s: &State, w: f32) -> El {
    row()
        .key("library-search-box")
        .w(if w < 640.0 { 150.0 } else { 220.0 })
        .h(32.0)
        .pl(10.0)
        .gap(6.0)
        .center_y()
        .radius(8.0)
        .continuous_corners()
        .fill(ink(0.06))
        .border_gradient(RIM, ink(0.10), ink(0.06))
        .child(icon(&SEARCH, 14.0).color(rgb(TEXT_FAINT)).a11y_hidden())
        .child(
            text_input(&s.search, BODY)
                .key("library-search")
                .label(t("Search the library"))
                .placeholder(t("Search"), rgb(TEXT_FAINT))
                .color(rgb(TEXT))
                .grow(1.0)
                .min_w(0.0)
                .on_edit(|s: &mut State| &mut s.search),
        )
}

fn sort_chips(s: &State) -> El {
    row()
        .key("library-sort")
        .role("radiogroup")
        .label(t("Sort by"))
        .h(32.0)
        .px(2.0)
        .gap(2.0)
        .center_y()
        .radius(8.0)
        .continuous_corners()
        .fill(ink(0.04))
        .children(Sort::ALL.into_iter().map(|sort| {
            let on = s.library.sort == sort;
            pressable(
                row()
                    .key(format!("sort-{}", sort.label().to_lowercase()))
                    .role("radio")
                    .label(format!("Sort by {}", sort.label().to_lowercase()))
                    .checked(on)
                    .h(28.0)
                    .px(10.0)
                    .center()
                    .radius(6.0)
                    .continuous_corners()
                    .fill(if on { ink(0.10) } else { Color::TRANSPARENT })
                    .hover_fill(ink(0.07))
                    .on_press(move |s: &mut State| s.set_sort(sort)),
            )
            .child(
                text(sort.label())
                    .font(LABEL)
                    .color(if on { rgb(TEXT) } else { rgb(TEXT_MUTED) })
                    .a11y_hidden(),
            )
        }))
}

fn header(s: &State, w: f32) -> El {
    let narrow = w < 860.0;
    let count = match s.library.shown.len() {
        0 => String::new(),
        1 => t("1 picture").into(),
        n => tf("{n} pictures", &[("n", &n)]),
    };
    let mut bar = row()
        .key("library-header")
        .w_full()
        .h(64.0)
        .px(SIDE)
        .gap(10.0)
        .center_y()
        .child(logo("library-mark", 20.0, rgb(TEXT), true))
        .child(text(t("Library")).font(DISPLAY).color(rgb(TEXT)).ml(2.0))
        .child(
            text(count)
                .key("library-count")
                .font(DESCRIPTION)
                .color(rgb(TEXT_FAINT))
                .ml(4.0),
        )
        .child(el().grow(1.0));
    if !s.library.folders.is_empty() {
        bar = bar.child(search_field(s, w));
        if !narrow {
            bar = bar.child(sort_chips(s));
        }
    }
    if !s.library.folders.is_empty() {
        let on = s.library.only_favorites;
        bar = bar.child(
            toggle_button(
                "library-favorites",
                t("Only favorites"),
                if on { &HEART_FULL } else { &HEART },
                on,
            )
            .on_press(|s: &mut State| {
                s.library.only_favorites = !s.library.only_favorites;
                s.library.refresh();
            }),
        );
    }
    bar = bar.child(
        toggle_button(
            "library-folders",
            t("Watched folders"),
            &FOLDER,
            s.show_folders,
        )
        .on_press(|s: &mut State| s.show_folders = !s.show_folders),
    );
    if !s.files.is_empty() {
        bar = bar.child(
            icon_button("library-close", t("Back to the picture"), &CLOSE)
                .help_keys([t("Esc")])
                .on_press(|s: &mut State| s.show_library = false),
        );
    }
    bar
}

/// The watched folders, with remove buttons, under the folder button.
fn folders_popover(s: &State, w: f32) -> El {
    let rows = s.library.folders.iter().enumerate().map(|(at, folder)| {
        row()
            .key(format!("folder-{at}"))
            .w_full()
            .h(34.0)
            .pl(10.0)
            .gap(8.0)
            .center_y()
            .radius(6.0)
            .hover_fill(ink(0.04))
            .hover_group()
            .child(icon(&FOLDER, 14.0).color(rgb(TEXT_FAINT)).a11y_hidden())
            .child(
                text(folder.to_string_lossy().into_owned())
                    .font(DESCRIPTION)
                    .color(rgb(TEXT_SOFT))
                    .truncate_fade()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                pressable(
                    el().key(format!("folder-remove-{at}"))
                        .role("button")
                        .label(t("Stop watching this folder"))
                        .help(t("Stop watching"))
                        .size(28.0, 28.0)
                        .center()
                        .radius(5.0)
                        .hover_fill(ink(0.08))
                        .on_press(move |s: &mut State| s.remove_folder(at)),
                )
                .child(icon(&CLOSE, 14.0).color(rgb(TEXT_MUTED)).a11y_hidden()),
            )
    });
    let pw = 360.0_f32.min(w - 24.0);
    card(
        col()
            .key("folders")
            .role("dialog")
            .label(t("Watched folders"))
            .absolute(w - pw - 12.0, 58.0)
            .w(pw)
            .px(6.0)
            .py(6.0)
            .gap(1.0),
    )
    .child(menu_heading(t("Watched folders")))
    .children(rows)
    .child(el().h(1.0).w_full().my(4.0).fill(ink(0.08)))
    .child(menu_item("folder-add".into(), t("Add folder…").into(), false).on_press(choose_folder))
    .child(
        menu_item("folder-rescan".into(), t("Scan again").into(), false)
            .on_press(|s: &mut State| s.library.rescan(s.waker.clone())),
    )
}

/// A thumbnail filling `w` by `h` points, or a quiet glyph while there is none.
pub(super) fn thumb(s: &State, path: &Path, w: f32, h: f32, scale: f32, radius: f32) -> El {
    let frame = el()
        .size(w, h)
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(ink(0.05))
        .a11y_hidden();
    match s.thumbs.get(path, w.max(h) * scale) {
        Look::Ready(pixels) => frame.pixels_fit(&pixels, SurfaceFit::Fill),
        Look::Waiting => frame,
        Look::Failed => frame
            .center()
            .child(icon(&IMAGE_OFF, (w * 0.3).min(24.0)).color(rgb(TEXT_FAINT))),
    }
}

/// One picture in the grid.
fn tile(s: &State, at: usize, tw: f32, scale: f32) -> El {
    let Some(entry) = s.library.shown.get(at).map(|&i| &s.library.entries[i]) else {
        return el().size(tw, 10.0);
    };
    let mut picture = thumb(s, &entry.path, tw, picture_h(tw), scale, 8.0).child(ring(
        tw,
        picture_h(tw),
        8.0,
        RIM,
        ink(0.10),
    ));
    if s.library.favorites.contains(&entry.path) {
        picture = picture.child(
            el().absolute(tw - 30.0, 8.0)
                .size(22.0, 22.0)
                .center()
                .radius(11.0)
                .fill(black(0.55))
                .child(icon(&HEART_FULL, 13.0).color(Color::WHITE)),
        );
    }
    pressable(
        col()
            .key(format!("lib-{at}"))
            .role("button")
            .label(tf("Open {name}", &[("name", &entry.name)]))
            .w(tw)
            .gap(6.0)
            .hover_group()
            .on_press(move |s: &mut State| s.open_from_library(at)),
    )
    .child(
        // A light wash answers the pointer.
        picture.child(
            el().absolute(0.0, 0.0)
                .size(tw, picture_h(tw))
                .fill(Color::WHITE.alpha(0.08))
                .group_opacity(0.0, 1.0),
        ),
    )
    .child(
        text(entry.name.clone())
            .font(DESCRIPTION)
            .color(rgb(TEXT_SOFT))
            .truncate()
            .w(tw)
            .a11y_hidden(),
    )
}

fn picture_h(tw: f32) -> f32 {
    (tw * 0.75).round()
}

fn empty(title: &'static str, body: String, action: Option<El>) -> El {
    let mut box_ = col()
        .key("library-empty")
        .role("status")
        .label(title)
        .w_full()
        .grow(1.0)
        .center()
        .px(SIDE)
        .child(
            text(title)
                .font(DISPLAY)
                .color(rgb(TEXT))
                .align(Align::Center),
        )
        .child(
            text(body)
                .font(DESCRIPTION)
                .color(rgb(TEXT_BODY))
                .align(Align::Center)
                .wrap()
                .max_w(340.0)
                .mt(4.0),
        );
    if let Some(action) = action {
        box_ = box_.child(action.mt(16.0));
    }
    box_
}

fn add_folder_button() -> El {
    wide_button("library-add", t("Add folder"), &PLUS).on_press(choose_folder)
}

pub(super) fn page(s: &State, w: f32, h: f32, scale: f32) -> El {
    let lib = &s.library;
    let mut page = col()
        .key("library")
        .role("main")
        .label(t("Library"))
        .absolute(0.0, 0.0)
        .size(w, h)
        .fill(rgb(PAGE))
        .child(header(s, w));
    page = if lib.folders.is_empty() {
        page.child(empty(
            t("Build your library"),
            t("Add the folders where you keep pictures. voidframe finds every picture inside them each time it starts.").into(),
            Some(add_folder_button()),
        ))
    } else if lib.entries.is_empty() && lib.scanning {
        page.child(empty(t("Looking for pictures…"), String::new(), None))
    } else if lib.entries.is_empty() {
        page.child(empty(
            t("No pictures found"),
            t("These folders have no pictures voidframe can open. Add another folder or scan again.")
                .into(),
            Some(add_folder_button()),
        ))
    } else if lib.shown.is_empty() && !lib.query.is_empty() {
        page.child(empty(
            t("No matches"),
            tf(
                "Nothing in the library matches “{query}”.",
                &[("query", &lib.query.trim())],
            ),
            None,
        ))
    } else if lib.shown.is_empty() {
        page.child(empty(
            t("No favorites yet"),
            t("Press L while looking at a picture to add it.").into(),
            None,
        ))
    } else {
        let (tw, cols) = columns(w);
        let th = picture_h(tw) + 6.0 + 16.0;
        page.child(
            col()
                .key("library-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .scroll_edge_fade(16.0)
                .child(
                    col()
                        .key("library-grid")
                        .w_full()
                        .px(SIDE)
                        .pt(4.0)
                        .pb(SIDE)
                        .gap(GAP)
                        .virtual_grid(
                            lib.shown.len(),
                            (tw, th),
                            // Tiles are keyed by position; `version` re-keys them whenever the
                            // search or order changes.
                            |_: &State, at| format!("lib-{at}").into(),
                            move |s: &State, at| tile(s, at, tw, scale),
                        )
                        .virtual_grid_cols(cols)
                        .virtual_rows_version((lib.version, cols)),
                ),
        )
    };
    if s.show_folders {
        page = page.child(folders_popover(s, w));
    }
    page
}
