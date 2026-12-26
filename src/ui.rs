use crate::i18n::{t, tf};
mod edit_view;
mod icons;
mod library_view;
mod settings_view;
pub(crate) mod setup_view;

use crate::edit::Orient;
use crate::photos::{self, file_name};
use crate::viewer::Area;
use crate::{Ask, SLOW, State, choose, choose_folder, choose_folder_once, save_copy, theme};
use icons::*;
use rune::{
    Align, Color, Cursor, Cx, Drag, El, GesturePhase, Icon, Phase, ScrollSpec, Shadow, Spring,
    SpringPair, SurfaceFit, TextStyle, Tx, col, el, icon, row, text, text_input,
};
use std::path::PathBuf;

/// A color role, resolved against the current theme when drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tok {
    Page,
    Stage,
    Glass,
    Overlay,
    Text,
    TextSoft,
    TextMuted,
    TextBody,
    TextFaint,
    Primary,
    PrimaryHover,
    PrimaryPress,
    PrimaryInk,
    Accent,
}

// Surfaces: the page, the stage behind the picture, and raised glass.
const PAGE: Tok = Tok::Page;
const STAGE: Tok = Tok::Stage;
const GLASS: Tok = Tok::Glass;
const OVERLAY: Tok = Tok::Overlay;

// Ink.
const TEXT: Tok = Tok::Text;
const TEXT_SOFT: Tok = Tok::TextSoft;
const TEXT_MUTED: Tok = Tok::TextMuted;
const TEXT_BODY: Tok = Tok::TextBody;
const TEXT_FAINT: Tok = Tok::TextFaint;

// Primary action: the theme's strongest ink as a solid button, one per view.
const PRIMARY: Tok = Tok::Primary;
const PRIMARY_HOVER: Tok = Tok::PrimaryHover;
const PRIMARY_PRESS: Tok = Tok::PrimaryPress;
const PRIMARY_INK: Tok = Tok::PrimaryInk;
/// The theme's one accent: what is switched on, the filled part of a slider, and
/// keyboard focus. Nothing else is colored.
const AMBER: Tok = Tok::Accent;
// Keycaps, type and motion tokens shared with the Anomaly kit.
const RIM: f32 = 0.5;
const CAP_H: f32 = 18.0;
const PRESS_SCALE: f32 = 0.97;
const POP_PRESS: SpringPair = SpringPair::new(Spring::new(0.14, 0.0), Spring::new(0.22, 0.0));

const STRONG: TextStyle = TextStyle::new(13.0, 530.0).lh(20.0).tracking(-0.04);
const HEADLINE: TextStyle = TextStyle::new(22.0, 600.0).lh(28.0).tracking(-0.35);
const DISPLAY: TextStyle = TextStyle::new(18.0, 600.0).lh(24.0).tracking(-0.22);
const BODY: TextStyle = TextStyle::new(13.0, 440.0).lh(18.0);
const DESCRIPTION: TextStyle = TextStyle::new(12.0, 440.0).lh(16.0);
const LABEL: TextStyle = TextStyle::new(11.0, 530.0).lh(14.0).tracking(0.02);
const CAP: TextStyle = TextStyle::new(10.5, 530.0).lh(12.0).tracking(0.04);
const MONO: TextStyle = TextStyle::new(11.5, 400.0).mono().lh(12.0).tracking(0.01);
const FINE_MONO: TextStyle = TextStyle::new(10.5, 400.0).mono().lh(12.0).tracking(0.01);

fn rgb(tok: Tok) -> Color {
    let p = theme::get();
    let hex = match tok {
        Tok::Page => p.bg,
        Tok::Stage => theme::mix(p.bg, 0x000000, if theme::is_dark() { 0.35 } else { 0.05 }),
        Tok::Glass | Tok::Overlay => p.panel,
        Tok::Text => p.text,
        Tok::TextSoft => theme::mix(p.text, p.body, 0.35),
        Tok::TextMuted | Tok::TextBody => p.body,
        Tok::TextFaint => p.faint,
        Tok::Primary => p.text,
        Tok::PrimaryHover => theme::mix(p.text, p.bg, 0.12),
        Tok::PrimaryPress => theme::mix(p.text, p.bg, 0.22),
        Tok::PrimaryInk => p.bg,
        Tok::Accent => p.accent,
    };
    Color::srgb(hex)
}

/// The theme's ink at lpha: washes, hairlines and tracks that read on light and dark pages.
fn ink(alpha: f32) -> Color {
    Color::srgb(theme::get().text).alpha(alpha)
}

fn black(alpha: f32) -> Color {
    Color::BLACK.alpha(alpha)
}

/// A drop shadow that falls straight down from the overhead light, softer on light themes.
fn drop(y: f32, blur: f32, alpha: f32) -> Shadow {
    let alpha = if theme::is_dark() { alpha } else { alpha * 0.4 };
    Shadow {
        y,
        blur,
        color: black(alpha),
        ..Shadow::default()
    }
}

/// A floating glass card: popovers, dialogs, the details panel.
fn card(el: El) -> El {
    el.radius(12.0)
        .continuous_corners()
        .fill(rgb(OVERLAY).alpha(0.97))
        .backdrop_blur(18.0)
        .border_gradient(RIM, ink(0.15), ink(0.09))
        .box_shadow(drop(16.0, 40.0, 0.5))
        .box_shadow(drop(4.0, 10.0, 0.36))
        .box_shadow(drop(1.0, 2.0, 0.42))
}

/// Keyboard-only amber ring, pointer cursor and the kit's tactile press.
fn pressable(el: El) -> El {
    el.focusable(true)
        .keyboard_focus_only()
        .focus_ring(2.0, 0.0, rgb(AMBER))
        .cursor(Cursor::Pointer)
        .press_scale(PRESS_SCALE)
        .press_motion(POP_PRESS.enter, POP_PRESS.exit)
}

/// A ghost toolbar button: no surface until the pointer arrives, when a quiet wash and
/// brighter glyph answer in the same frame. `on` lights the glyph amber.
fn toggle_button(key: &'static str, name: &'static str, image: &'static Icon, on: bool) -> El {
    let fg = if on { rgb(AMBER) } else { rgb(TEXT) };
    let rest = if on { rgb(AMBER) } else { rgb(TEXT_MUTED) };
    pressable(
        el().key(key)
            .size(32.0, 32.0)
            .center()
            .radius(6.0)
            .continuous_corners()
            .role("button")
            .label(name)
            .help(name)
            .fill(Color::TRANSPARENT)
            .hover_fill(ink(0.06))
            .press_fill(ink(0.10))
            .hover_group()
            .press_color(fg),
    )
    .child(icon(image, 16.0).color(rest).group_color(fg).a11y_hidden())
}

fn icon_button(key: &'static str, name: &'static str, image: &'static Icon) -> El {
    toggle_button(key, name, image, false)
}

/// Miniature keycaps for a shortcut hint: translucent caps with a half-point inner rim.
fn mini_caps(key: &'static str, keys: &[&str]) -> El {
    let rim = Shadow {
        spread: 0.5,
        color: ink(0.05),
        inset: true,
        ..Shadow::default()
    };
    row()
        .key(key)
        .gap(2.0)
        .center_y()
        .a11y_hidden()
        .children(keys.iter().enumerate().map(move |(at, legend)| {
            let shown = if legend.chars().count() == 1 {
                legend.to_uppercase()
            } else {
                (*legend).to_owned()
            };
            row()
                .key(format!("{key}-{at}"))
                .min_w(CAP_H)
                .h(CAP_H)
                .px(4.0)
                .center()
                .radius(4.0)
                .continuous_corners()
                .fill(ink(0.07))
                .box_shadow(rim)
                .child(text(shown).font(CAP).color(rgb(TEXT_MUTED)))
        }))
}

/// One choice in a popover: a check for the current value, then its label.
fn menu_item(key: String, label: String, checked: bool) -> El {
    pressable(
        row()
            .key(key)
            .role("menuitem")
            .label(label.clone())
            .checked(checked)
            .w_full()
            .h(30.0)
            .px(8.0)
            .gap(8.0)
            .center_y()
            .radius(6.0)
            .continuous_corners()
            .hover_fill(ink(0.06))
            .press_fill(ink(0.1)),
    )
    .child(
        el().size(16.0, 16.0)
            .center()
            .a11y_hidden()
            .children(checked.then(|| icon(&CHECK, 14.0).color(rgb(AMBER)))),
    )
    .child(
        text(label)
            .font(BODY)
            .color(if checked { rgb(TEXT) } else { rgb(TEXT_SOFT) })
            .truncate()
            .min_w(0.0)
            .a11y_hidden(),
    )
}

fn menu_heading(label: &'static str) -> El {
    text(label)
        .font(LABEL)
        .color(rgb(TEXT_FAINT))
        .px(8.0)
        .pt(6.0)
        .pb(4.0)
}

fn small_button(key: &'static str, name: &'static str, legend: &'static str) -> El {
    pressable(
        row()
            .key(key)
            .role("button")
            .label(name)
            .help(name)
            .h(24.0)
            .min_w(28.0)
            .px(9.0)
            .center()
            .radius(5.0)
            .continuous_corners()
            .fill(ink(0.06))
            .hover_fill(ink(0.1))
            .press_fill(ink(0.14)),
    )
    .child(text(legend).font(LABEL).color(rgb(TEXT_SOFT)).a11y_hidden())
}

/// A text button in a dialog; the primary one is filled.
fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
    let button = row()
        .key(key)
        .role("button")
        .label(label)
        .h(30.0)
        .px(12.0)
        .center()
        .radius(7.0)
        .continuous_corners();
    let (button, fg) = if primary {
        let filled = button
            .fill(rgb(PRIMARY))
            .hover_fill(rgb(PRIMARY_HOVER))
            .press_fill(rgb(PRIMARY_PRESS));
        (filled, PRIMARY_INK)
    } else {
        (button.fill(ink(0.06)).hover_fill(ink(0.11)), TEXT_SOFT)
    };
    pressable(button).child(text(label).font(STRONG).color(rgb(fg)).a11y_hidden())
}

/// A quiet link under the welcome screen's main button.
fn welcome_link(
    key: &'static str,
    label: &'static str,
    glyph: &'static Icon,
    press: fn(&mut State, &mut Tx),
) -> El {
    pressable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .h(28.0)
            .px(8.0)
            .gap(6.0)
            .center()
            .radius(6.0)
            .continuous_corners()
            .hover_fill(ink(0.05))
            .hover_group()
            .on_press(press),
    )
    .child(
        icon(glyph, 14.0)
            .color(rgb(TEXT_FAINT))
            .group_color(rgb(TEXT))
            .a11y_hidden(),
    )
    .child(
        text(label)
            .font(DESCRIPTION)
            .color(rgb(TEXT_BODY))
            .a11y_hidden(),
    )
}

fn toast(message: &str, w: f32) -> El {
    card(
        row()
            .key("toast")
            .role("status")
            .label(message.to_owned())
            .h(34.0)
            .px(14.0)
            .center()
            .max_w((w - 32.0).max(120.0)),
    )
    .child(
        text(message.to_owned())
            .font(DESCRIPTION)
            .color(rgb(TEXT))
            .truncate()
            .a11y_hidden(),
    )
}

/// Files dropped anywhere on `el` open; folders dropped on the library page are watched.
fn droppable(el: El) -> El {
    el.on_drop_files(|s: &mut State, paths, _| {
        s.dropping = false;
        if s.library_visible() && !paths.is_empty() && paths.iter().all(|p| p.is_dir()) {
            for folder in paths {
                s.add_folder(folder.clone());
            }
        } else {
            s.open_all(paths.to_vec());
        }
    })
    .on_drop_hover(|s: &mut State, over, _| s.dropping = over)
}

/// Recently opened files, newest first, as quiet rows under the open button.
fn recent_list(s: &State, room: usize) -> Option<El> {
    if room == 0 || s.recent.is_empty() {
        return None;
    }
    let rows = s.recent.iter().take(room).enumerate().map(|(at, path)| {
        let full = PathBuf::from(path);
        let name = full
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let folder = full
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        pressable(
            row()
                .key(format!("recent-{at}"))
                .role("button")
                .label(tf("Open {name}", &[("name", &name)]))
                .w_full()
                .h(30.0)
                .px(10.0)
                .gap(10.0)
                .center_y()
                .radius(6.0)
                .continuous_corners()
                .hover_fill(ink(0.05))
                .press_fill(ink(0.08))
                .on_press(move |s: &mut State| s.open_all(vec![full.clone()])),
        )
        .child(
            text(name)
                .font(DESCRIPTION)
                .color(rgb(TEXT_SOFT))
                .truncate()
                .shrink()
                .min_w(0.0)
                .a11y_hidden(),
        )
        .child(el().grow(1.0))
        .child(
            text(folder)
                .font(FINE_MONO)
                .color(rgb(TEXT_FAINT))
                .truncate_fade()
                .max_w(150.0)
                .a11y_hidden(),
        )
    });
    Some(
        col()
            .key("recent")
            .w(360.0)
            .max_w_full()
            .mt(28.0)
            .gap(2.0)
            .child(
                text(t("Recent"))
                    .font(LABEL)
                    .color(rgb(TEXT_FAINT))
                    .px(10.0)
                    .mb(4.0),
            )
            .children(rows),
    )
}

fn fraction(x: f32, width: f32, knob: f32) -> f32 {
    ((x - knob / 2.0) / (width - knob)).clamp(0.0, 1.0)
}

/// The voidframe mark at `size` points. Its sun is the theme's accent when `lit`.
fn logo(key: &'static str, size: f32, ink: Color, lit: bool) -> El {
    let sun = if lit { rgb(AMBER) } else { ink };
    el().key(key)
        .size(size, size)
        .a11y_hidden()
        .child(icon(&LOGO, size).color(ink).absolute(0.0, 0.0))
        .child(icon(&LOGO_SUN, size).color(sun).absolute(0.0, 0.0))
}

/// The one way to start, in the kit's primary tone, with its shortcut beside it.
fn open_button() -> El {
    wide_button("open", t("Open picture"), &IMAGE)
        .help_keys([t("Ctrl"), "O"])
        .on_press(choose)
}

/// A filled button with a glyph and a label.
fn wide_button(key: &'static str, label: &'static str, glyph: &'static Icon) -> El {
    let fg = rgb(PRIMARY_INK);
    pressable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .h(32.0)
            .px(12.0)
            .gap(6.0)
            .center()
            .radius(6.0)
            .continuous_corners()
            .fill(rgb(PRIMARY))
            .hover_fill(rgb(PRIMARY_HOVER))
            .press_fill(rgb(PRIMARY_PRESS))
            .border_gradient(RIM, ink(0.25), black(0.08))
            .box_shadow(drop(1.0, 2.0, 0.36)),
    )
    .child(icon(glyph, 16.0).color(fg).a11y_hidden())
    .child(text(label).font(STRONG).color(fg).a11y_hidden())
}

fn welcome(s: &State, h: f32) -> El {
    let title = if s.message.is_some() {
        t("Nothing to show")
    } else {
        t("Open a picture to start")
    };
    let description = s.message.unwrap_or(t(
        "Drop files or a folder anywhere in the window, or choose them from your computer.",
    ));
    let mut empty = col()
        .key("empty")
        .role("status")
        .label(title)
        .w_full()
        .px(24.0)
        .items_center()
        .child(logo("logo", 88.0, ink(0.9), true).mb(18.0))
        .child(
            text(title)
                .key("title")
                .font(HEADLINE)
                .color(rgb(TEXT))
                .align(Align::Center),
        )
        .child(
            text(description)
                .key("description")
                .font(DESCRIPTION)
                .color(rgb(TEXT_BODY))
                .align(Align::Center)
                .wrap()
                .max_w(320.0)
                .mt(4.0),
        )
        .child(
            row()
                .key("footer")
                .gap(10.0)
                .center_y()
                .mt(16.0)
                .child(open_button())
                .child(mini_caps("hint", &[t("Ctrl"), "O"])),
        )
        .child(
            row()
                .gap(4.0)
                .mt(10.0)
                .child(welcome_link(
                    "welcome-library",
                    t("Add a folder to your library"),
                    &LIBRARY,
                    choose_folder,
                ))
                .child(welcome_link(
                    "welcome-folder",
                    t("Open a folder"),
                    &FOLDER,
                    choose_folder_once,
                )),
        );
    let room = (((h - 420.0) / 32.0).floor().max(0.0) as usize).min(5);
    if let Some(list) = recent_list(s, room) {
        empty = empty.child(list);
    }
    col()
        .key("welcome")
        .w_full()
        .h_full()
        .fill(rgb(PAGE))
        .center()
        .child(empty)
}

/// What floats highest in the window while files are dragged over it.
fn drop_overlay(s: &State, w: f32, h: f32) -> El {
    let (title, about) = if s.library_visible() {
        (
            t("Drop to add"),
            t("Folders join the library. Pictures open."),
        )
    } else {
        (
            t("Drop to open"),
            t("Drop pictures, or a folder to look through."),
        )
    };
    let card = col()
        .key("drop")
        .role("status")
        .label(title)
        .items_center()
        .px(28.0)
        .py(24.0)
        .radius(12.0)
        .continuous_corners()
        .fill(rgb(OVERLAY).alpha(0.98))
        .border_gradient(RIM, rgb(AMBER).alpha(0.35), ink(0.10))
        .box_shadow(drop(24.0, 60.0, 0.56))
        .box_shadow(drop(8.0, 20.0, 0.38))
        .child(logo("drop-logo", 72.0, rgb(TEXT), true).mb(14.0))
        .child(text(title).font(DISPLAY).color(rgb(TEXT)))
        .child(
            text(about)
                .font(DESCRIPTION)
                .color(rgb(TEXT_BODY))
                .align(Align::Center)
                .wrap()
                .max_w(260.0)
                .mt(4.0),
        );
    el().key("drop-overlay")
        .absolute(0.0, 0.0)
        .size(w, h)
        .center()
        .fill(rgb(PAGE).alpha(0.72))
        .backdrop_blur(6.0)
        .child(card)
}

/// A question over a dimmed window.
fn ask_dialog(s: &State, ask: Ask, w: f32, h: f32) -> El {
    let (title, body, yes) = match ask {
        Ask::Delete => (
            t("Delete this picture?"),
            tf(
                "{name} moves to the Recycle Bin.",
                &[(
                    "name",
                    &s.current().map(|p| file_name(p)).unwrap_or_default(),
                )],
            ),
            t("Delete"),
        ),
        Ask::Close => (
            t("Close without saving?"),
            match s.edits.len() {
                1 => t("One picture has changes that aren't saved.").to_owned(),
                n => tf("{n} pictures have changes that aren't saved.", &[("n", &n)]),
            },
            t("Close"),
        ),
    };
    el().key("ask-scrim")
        .absolute(0.0, 0.0)
        .size(w, h)
        .center()
        .fill(black(if theme::is_dark() { 0.5 } else { 0.25 }))
        .on_press(|s: &mut State| s.ask = None)
        .child(
            card(
                col()
                    .key("ask")
                    .role("dialog")
                    .label(title)
                    .w((w - 48.0).min(380.0))
                    .px(20.0)
                    .pt(18.0)
                    .pb(16.0)
                    .gap(8.0)
                    .on_press(|_: &mut State| {}),
            )
            .fill(rgb(GLASS))
            .child(text(title).font(STRONG).color(rgb(TEXT)))
            .child(
                text(body)
                    .font(DESCRIPTION)
                    .color(rgb(TEXT_BODY))
                    .wrap()
                    .w_full(),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .mt(8.0)
                    .child(el().grow(1.0))
                    .child(
                        dialog_button("ask-no", t("Cancel"), false)
                            .on_press(|s: &mut State| s.ask = None),
                    )
                    .child(dialog_button("ask-yes", yes, true).on_press(
                        move |s: &mut State, tx: &mut Tx| match ask {
                            Ask::Delete => s.trash(tx),
                            Ask::Close => {
                                s.edits.clear();
                                tx.close_window();
                            }
                        },
                    )),
            ),
        )
}

/// Height of the app-drawn title bar; Windows' caption buttons sit at its right end.
pub(crate) const TITLE_H: f32 = 40.0;
/// The margin around the content panel below the title bar.
const GUTTER: f32 = 6.0;

/// The title bar, in the style of voidreel's: navigation on the left, where you are as a
/// breadcrumb, actions on the right before the window's own buttons. It drags the window.
fn titlebar(s: &State, w: f32, trailing: f32) -> El {
    let here = if s.settings_open {
        t("Settings").to_owned()
    } else if s.library_visible() {
        t("Library").to_owned()
    } else if let Some(path) = s.current() {
        file_name(path)
    } else {
        t("Start page").to_owned()
    };
    let at_home = s.files.is_empty() && !s.settings_open && !s.library_visible();
    // Narrow windows keep the room for the picture's name.
    let roomy = w >= 600.0;
    let mut bar = row()
        .key("titlebar")
        .w(w)
        .h(TITLE_H)
        .pl(8.0)
        .pr(trailing + 6.0)
        .gap(2.0)
        .center_y()
        .window_drag()
        .child(
            toggle_button("titlebar-home", t("Start page"), &HOME, at_home)
                .help_keys([t("Ctrl"), "H"])
                .on_press(|s: &mut State, tx: &mut Tx| s.go_home(tx)),
        )
        .child(
            toggle_button(
                "titlebar-library",
                t("Library"),
                &LIBRARY,
                s.library_visible() && !s.settings_open,
            )
            .help_keys([t("Ctrl"), "L"])
            .on_press(|s: &mut State| {
                if s.settings_open {
                    s.settings_open = false;
                    s.show_library = true;
                } else {
                    s.toggle_library();
                }
            }),
        );
    if roomy {
        bar = bar
            .child(el().w(1.0).h(16.0).mx(8.0).fill(ink(0.10)).a11y_hidden())
            .child(pressable(
                row()
                    .key("titlebar-brand")
                    .role("button")
                    .label(t("Start page"))
                    .h(28.0)
                    .px(6.0)
                    .center_y()
                    .radius(6.0)
                    .hover_fill(ink(0.06))
                    .child(logo("titlebar-mark", 16.0, rgb(TEXT_MUTED), false))
                    .child(
                        text("voidframe")
                            .font(BODY)
                            .color(rgb(TEXT_FAINT))
                            .ml(7.0)
                            .a11y_hidden(),
                    )
                    .on_press(|s: &mut State, tx: &mut Tx| s.go_home(tx)),
            ))
            .child(
                text("/")
                    .font(BODY)
                    .color(rgb(TEXT_FAINT))
                    .mr(7.0)
                    .a11y_hidden(),
            );
    }
    bar = bar
        .child(
            text(here)
                .key("titlebar-here")
                .font(STRONG)
                .color(rgb(TEXT))
                .truncate()
                .shrink()
                .min_w(0.0)
                .ml(if roomy { 0.0 } else { 6.0 }),
        )
        .child(el().grow(1.0));
    if roomy {
        bar = bar.child(
            toggle_button("titlebar-on-top", t("Always on top"), &PIN, s.on_top)
                .help_keys([t("Ctrl"), "T"])
                .on_press(State::toggle_on_top),
        );
    }
    bar.child(
        icon_button("titlebar-open", t("Open picture"), &PLUS)
            .help_keys([t("Ctrl"), "O"])
            .on_press(choose),
    )
    .child(
        toggle_button("titlebar-settings", t("Settings"), &GEAR, s.settings_open)
            .help_keys([t("Ctrl"), ","])
            .on_press(|s: &mut State| {
                if s.settings_open {
                    s.settings_open = false;
                } else {
                    s.open_settings(s.settings_tab);
                }
            }),
    )
}

pub(super) fn view(s: &State, cx: &mut Cx<State>) -> El {
    cx.keyboard_focus_only();
    let dark = s.mode.is_dark(cx.system_dark());
    theme::set(theme::find(&s.theme_id).palette(dark), dark);
    cx.caption_color(rgb(TEXT_MUTED));
    let (w, h) = cx.window_size();
    let scale = cx.env().scale;
    let full = cx.is_full_screen();
    s.full.set(full);
    let lang = s
        .lang
        .or_else(|| cx.locale().and_then(crate::i18n::Lang::from_tag))
        .unwrap_or_default();
    crate::i18n::set(lang);
    let dir = if lang.rtl() {
        rune::Direction::Rtl
    } else {
        rune::Direction::Ltr
    };
    let panel = |pw: f32, ph: f32| {
        if s.settings_open {
            settings_view::page(s, pw, ph, dark)
        } else {
            content(s, pw, ph, full, scale)
        }
        .dir(dir)
    };
    let root = if full {
        panel(w, h)
    } else {
        let trailing = cx.chrome_insets().trailing;
        droppable(col().key("app"))
            .w_full()
            .h_full()
            .fill(rgb(PAGE))
            .child(titlebar(s, w, trailing))
            .child(
                panel(w - 2.0 * GUTTER, h - TITLE_H - GUTTER)
                    .absolute(GUTTER, TITLE_H)
                    .radius(10.0)
                    .continuous_corners()
                    .clip_rounded(10.0)
                    .border_gradient(RIM, ink(0.10), ink(0.05)),
            )
    };
    match s.ask {
        Some(ask) => root.child(ask_dialog(s, ask, w, h).dir(dir)),
        None => root,
    }
}

/// Everything below the title bar (the whole window in fullscreen), w by h points.
fn content(s: &State, w: f32, h: f32, full: bool, scale: f32) -> El {
    let mut root = col().key("window").size(w, h).fill(rgb(STAGE));
    if full {
        root = droppable(root);
    }
    if s.library_visible() {
        root = root.child(library_view::page(s, w, h, scale));
    } else if s.files.is_empty() {
        root = root.child(welcome(s, h));
    } else {
        root = viewer_page(s, root, w, h, full, scale);
    }
    if let Some((message, _)) = &s.toast {
        root = root.child(
            row()
                .key("toast-row")
                .absolute(0.0, 16.0)
                .w(w)
                .justify_center()
                .child(toast(message, w)),
        );
    }
    if s.dropping {
        root = root.child(drop_overlay(s, w, h));
    }
    root
}

/// Height of the button bar under the picture, and of the strip of thumbnails above it.
const BAR_H: f32 = 48.0;
const STRIP_H: f32 = 64.0;
/// How much one notch of the wheel zooms.
const WHEEL_ZOOM: f32 = 1.2;

/// The open picture with its controls.
fn viewer_page(s: &State, mut root: El, w: f32, h: f32, full: bool, scale: f32) -> El {
    let editing = s.editing.as_ref();
    let bar_h = if editing.is_some() {
        edit_view::height(s, w)
    } else {
        BAR_H
    };
    let strip = s.filmstrip && s.files.len() > 1 && editing.is_none() && !full && h >= 360.0;
    let strip_h = if strip { STRIP_H } else { 0.0 };
    // In fullscreen the picture has the whole screen, and the controls come and go over it.
    let over = full && editing.is_none();
    let shown = !over
        || s.now < s.show_until && s.slideshow.is_none()
        || s.over_controls
        || s.menu
        || s.show_info;
    let mut area = Area {
        x: 0.0,
        y: 0.0,
        w,
        h: if over { h } else { h - bar_h - strip_h },
        scale,
    };
    if editing.is_some() {
        // Room for the crop's handles.
        (area.x, area.y, area.w, area.h) = (24.0, 24.0, w - 48.0, area.h - 48.0);
    }
    if s.area.replace(area) != area
        && let Some(wake) = &s.waker
    {
        // Another size may want other pixels: `State::load` looks at that.
        wake();
    }
    root = root.child(stage(s, w, h, area, over && !shown));
    if !s.edits_shown().is_none() && editing.is_none() && s.slideshow.is_none() {
        root = root.child(unsaved(s, w));
    }
    if strip {
        root = root.child(filmstrip(s, w, h - bar_h - strip_h, scale));
    }
    if let Some(editing) = editing {
        return root.child(edit_view::bar(s, editing, w, h, bar_h));
    }
    if shown {
        root = root.child(bar(s, w, h, full));
    }
    if s.show_info {
        root = root.child(info_panel(s, w, h - bar_h));
    }
    if s.menu {
        root = root.child(more_menu(s, w, h - bar_h));
    }
    root
}

/// The picture itself, with the wheel, dragging and double-click on it.
fn stage(s: &State, w: f32, h: f32, area: Area, idle: bool) -> El {
    let size = s.drawn_size();
    let pan = size.is_some_and(|size| s.viewer.can_pan(size, area));
    let mut stage = el()
        .key("stage")
        .role("img")
        .label(s.current().map(|p| file_name(p)).unwrap_or_default())
        .absolute(0.0, 0.0)
        .size(w, h)
        .clip_rounded(0.0)
        .hover_group()
        .cursor(match () {
            () if idle => Cursor::Hidden,
            () if pan => Cursor::Grab,
            () => Cursor::Default,
        })
        .on_pointer_move(|s: &mut State, _| s.show_controls())
        .on_secondary_press(|s: &mut State, _, _| s.menu = s.editing.is_none())
        .on_double_press(|s: &mut State| s.toggle_zoom(s.pointer.get()))
        .on_pointer_move_local(|s: &mut State, e, _| s.pointer.set(Some((e.x, e.y))))
        .on_drag(|s: &mut State, d: &mut Drag, tx| {
            if d.phase == Phase::Down {
                s.menu = false;
                s.held.set((d.x, d.y));
            } else if s.editing.is_none() {
                let (x, y) = s.held.replace((d.x, d.y));
                s.pan(d.x - x, d.y - y);
                tx.instant();
            }
        })
        .on_magnify(|s: &mut State, e, tx| {
            // A pinch, or Ctrl and the wheel.
            s.zoom_by(1.0 + e.delta, Some((e.x, e.y)));
            tx.instant();
            true
        })
        .on_wheel(wheel);
    let Some(path) = s.current() else {
        return stage;
    };
    let picture = s.loader.get(path);
    if let (Some(size), Some(picture)) = (size, picture) {
        let [x, y, pw, ph] = s.viewer.rect(size, area);
        let pixels = s
            .loader
            .animation(path)
            .or_else(|| {
                let full = s.loader.full(path, s.drawn_edits(path));
                full.filter(|_| s.needs_full(path))
            })
            .unwrap_or(&picture.shown);
        stage = stage.child(
            el().key("picture")
                .absolute(x, y)
                .size(pw, ph)
                .pixels(pixels)
                .a11y_hidden(),
        );
        if s.editing.is_some() {
            return stage.child(edit_view::overlay(s, path, [x, y, pw, ph]));
        }
    } else if let Some(error) = s.loader.error(path) {
        stage = stage.child(broken(s, path, error, w, area.h));
    } else if s.now >= s.opened + SLOW {
        stage = stage.child(
            col()
                .key("opening")
                .role("status")
                .label(t("Opening picture"))
                .absolute(0.0, 0.0)
                .size(w, area.h)
                .center()
                .gap(10.0)
                .child(logo("opening-logo", 48.0, ink(0.25), false))
                .child(text(t("Opening…")).font(DESCRIPTION).color(rgb(TEXT_FAINT))),
        );
    }
    if s.files.len() > 1 && s.slideshow.is_none() && w >= 420.0 {
        for (key, name, glyph, by) in [
            ("side-previous", t("Previous picture"), &CHEVRON_LEFT, -1),
            ("side-next", t("Next picture"), &CHEVRON_RIGHT, 1),
        ] {
            let x = if by < 0 { 12.0 } else { w - 52.0 };
            stage = stage.child(
                pressable(
                    el().key(key)
                        .role("button")
                        .label(name)
                        .absolute(x, (area.h - 56.0) / 2.0)
                        .size(40.0, 56.0)
                        .center()
                        .radius(8.0)
                        .continuous_corners()
                        .fill(rgb(OVERLAY).alpha(0.82))
                        .hover_fill(rgb(OVERLAY))
                        .border_gradient(RIM, ink(0.15), ink(0.09))
                        .group_opacity(0.0, if idle { 0.0 } else { 1.0 })
                        .on_press(move |s: &mut State| s.step(by)),
                )
                .child(icon(glyph, 20.0).color(rgb(TEXT)).a11y_hidden()),
            );
        }
    }
    stage
}

/// The mouse wheel zooms (or turns pages, by the setting); two fingers on a touchpad move a
/// zoomed picture, or swipe sideways to the next one.
fn wheel(s: &mut State, e: rune::WheelEvent, tx: &mut Tx) -> bool {
    if s.editing.is_some() || s.ask.is_some() {
        return true;
    }
    s.show_controls();
    if let Some(ticks) = e.ticks.filter(|t| *t != 0.0) {
        if s.wheel_zooms {
            s.zoom_by(WHEEL_ZOOM.powf(ticks), Some((e.x, e.y)));
        } else {
            s.swipe += ticks;
            if s.swipe.abs() >= 1.0 {
                let by = if s.swipe > 0.0 { -1 } else { 1 };
                s.swipe = 0.0;
                s.step(by);
            }
        }
        return true;
    }
    let zoomed = s
        .drawn_size()
        .is_some_and(|size| s.viewer.can_pan(size, s.area.get()));
    if zoomed {
        s.pan(e.dx, e.dy);
        tx.instant();
        return true;
    }
    // One swipe turns one page, however far it goes.
    if e.phase == GesturePhase::Began {
        s.swipe = 0.0;
    }
    if s.swipe.is_finite() && !e.momentum {
        s.swipe += e.dx;
        if s.swipe.abs() > 60.0 {
            let by = if s.swipe > 0.0 { -1 } else { 1 };
            s.step(by);
            s.swipe = f32::INFINITY;
        }
    }
    true
}

/// Why a picture can't be shown, and what to do about it.
fn broken(_: &State, path: &std::path::Path, error: crate::wic::Error, w: f32, h: f32) -> El {
    let extension = photos::store_extension(path).filter(|_| error.no_decoder());
    let about = if !path.exists() {
        t("It was moved, renamed or deleted.").to_owned()
    } else if let Some(name) = extension {
        tf(
            "Windows opens this type with “{name}” from the Microsoft Store.",
            &[("name", &name)],
        )
    } else {
        tf(
            "The file is damaged, or not a type Windows can open ({code}).",
            &[("code", &error)],
        )
    };
    let title = t("Can't open this picture");
    let mut body = col()
        .key("broken")
        .role("status")
        .label(title)
        .absolute(0.0, 0.0)
        .size(w, h)
        .center()
        .px(24.0)
        .gap(4.0)
        .child(
            icon(&IMAGE_OFF, 40.0)
                .color(rgb(TEXT_FAINT))
                .mb(10.0)
                .a11y_hidden(),
        )
        .child(text(title).font(DISPLAY).color(rgb(TEXT)))
        .child(
            text(about)
                .font(DESCRIPTION)
                .color(rgb(TEXT_BODY))
                .align(Align::Center)
                .wrap()
                .max_w(360.0),
        );
    if let Some(name) = extension {
        body = body.child(
            wide_button("store", t("Open the Microsoft Store"), &DOWNLOAD)
                .mt(14.0)
                .on_press(move |_: &mut State, tx: &mut Tx| {
                    let query = name.replace(' ', "%20");
                    let _ = tx.open_url(&format!("ms-windows-store://search/?query={query}"));
                }),
        );
    }
    body
}

/// Shown while the open picture has changes that aren't saved.
fn unsaved(s: &State, w: f32) -> El {
    let saving = s.saving.is_some();
    let mut pill = card(
        row()
            .key("unsaved")
            .role("status")
            .label(t("Unsaved changes"))
            .h(42.0)
            .pl(14.0)
            .pr(6.0)
            .gap(6.0)
            .center_y(),
    )
    .child(
        text(if saving {
            t("Saving…")
        } else {
            t("Unsaved changes")
        })
        .font(DESCRIPTION)
        .color(rgb(TEXT_SOFT))
        .mr(8.0)
        .a11y_hidden(),
    );
    if !saving {
        pill = pill
            .child(
                dialog_button("unsaved-discard", t("Discard"), false)
                    .on_press(|s: &mut State| s.set_edits(crate::Edits::default())),
            )
            .child(
                dialog_button("unsaved-copy", t("Save a copy"), !s.can_overwrite())
                    .on_press(save_copy),
            );
        if s.can_overwrite() {
            pill = pill
                .child(dialog_button("unsaved-save", t("Save"), true).on_press(State::save_edits));
        }
    }
    row()
        .key("unsaved-row")
        .absolute(0.0, if s.toast.is_some() { 60.0 } else { 12.0 })
        .w(w)
        .justify_center()
        .child(pill)
}

/// A border to lay over a picture of `w` by `h` points.
fn ring(w: f32, h: f32, radius: f32, width: f32, color: Color) -> El {
    el().absolute(0.0, 0.0)
        .size(w, h)
        .radius(radius)
        .continuous_corners()
        .border_gradient(width, color, color)
        .a11y_hidden()
}

/// The pictures around the open one, centered on it.
fn filmstrip(s: &State, w: f32, y: f32, scale: f32) -> El {
    const TILE: f32 = 52.0;
    const GAP: f32 = 4.0;
    let fits = (((w - 24.0 + GAP) / (TILE + GAP)) as usize).clamp(1, s.files.len());
    let first = s.index.saturating_sub(fits / 2).min(s.files.len() - fits);
    row()
        .key("filmstrip")
        .role("listbox")
        .label(t("Filmstrip"))
        .dir(rune::Direction::Ltr)
        .absolute(0.0, y)
        .size(w, STRIP_H)
        .gap(GAP)
        .center()
        .fill(rgb(PAGE))
        .on_wheel(|s: &mut State, e: rune::WheelEvent, _: &mut Tx| {
            s.swipe += e.ticks.unwrap_or((e.dx + e.dy) / 60.0);
            if s.swipe.abs() >= 1.0 || !s.swipe.is_finite() {
                let by = if s.swipe > 0.0 { -1 } else { 1 };
                s.swipe = 0.0;
                s.step(by);
            }
            true
        })
        .children((first..first + fits).map(|at| {
            let path = &s.files[at];
            let on = at == s.index;
            let side = if on { TILE } else { TILE - 8.0 };
            pressable(
                el().key(format!("strip-{at}"))
                    .role("option")
                    .label(file_name(path))
                    .checked(on)
                    .size(TILE, TILE)
                    .center()
                    .on_press(move |s: &mut State| s.show(at)),
            )
            .child(
                // The ring lies over the picture, which would hide a border of its own.
                library_view::thumb(s, path, side, side, scale, 5.0).child(ring(
                    side,
                    side,
                    5.0,
                    if on { 2.0 } else { RIM },
                    if on { rgb(AMBER) } else { ink(0.10) },
                )),
            )
        }))
}

/// The buttons under the picture: about it on the left, paging and zooming in the middle, and
/// what can be done with it on the right.
fn bar(s: &State, w: f32, h: f32, full: bool) -> El {
    let many = s.files.len() > 1;
    let roomy = w >= 640.0;
    let ready = s.drawn_size().is_some();
    let favorite = s.current().is_some_and(|p| s.library.favorites.contains(p));
    let mut left = row().center_y().gap(2.0).child(
        toggle_button(
            "favorite",
            if favorite {
                t("Remove from favorites")
            } else {
                t("Add to favorites")
            },
            if favorite { &HEART_FULL } else { &HEART },
            favorite,
        )
        .help_keys(["L"])
        .on_press(State::toggle_favorite),
    );
    if roomy {
        left = left.child(
            toggle_button("info-toggle", t("Details"), &INFO, s.show_info)
                .help_keys(["I"])
                .on_press(|s: &mut State| s.show_info = !s.show_info),
        );
    }
    if many && w >= 460.0 {
        left = left.child(
            text(format!("{} / {}", s.index + 1, s.files.len()))
                .key("counter")
                .font(MONO)
                .color(rgb(TEXT_FAINT))
                .ml(8.0),
        );
    }

    let mut middle = row().center_y().gap(2.0);
    if many {
        middle = middle.child(
            icon_button("previous", t("Previous picture"), &CHEVRON_LEFT)
                .help_keys(["←"])
                .on_press(|s: &mut State| s.step(-1)),
        );
    }
    let percent = s
        .drawn_size()
        .map_or(100.0, |size| s.viewer.zoom(size, s.area.get()) * 100.0);
    let percent = if percent < 10.0 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    };
    middle = middle
        .child(
            icon_button("zoom-out", t("Zoom out"), &MINUS)
                .help_keys(["-"])
                .on_press(|s: &mut State| s.zoom_step(false)),
        )
        .child(
            pressable(
                row()
                    .key("zoom")
                    .role("button")
                    .label(t("Actual size or fit to window"))
                    .help(t("Actual size or fit to window"))
                    .help_keys(["Z"])
                    .size(54.0, 32.0)
                    .center()
                    .radius(6.0)
                    .continuous_corners()
                    .hover_fill(ink(0.06))
                    .press_fill(ink(0.10))
                    .on_press(|s: &mut State| s.toggle_zoom(None)),
            )
            .child(
                text(if ready { percent } else { "–".into() })
                    .font(MONO)
                    .color(rgb(if s.viewer.zoom.is_some() {
                        AMBER
                    } else {
                        TEXT_MUTED
                    }))
                    .a11y_hidden(),
            ),
        )
        .child(
            icon_button("zoom-in", t("Zoom in"), &PLUS)
                .help_keys(["+"])
                .on_press(|s: &mut State| s.zoom_step(true)),
        );
    if many {
        middle = middle.child(
            icon_button("next", t("Next picture"), &CHEVRON_RIGHT)
                .help_keys(["→"])
                .on_press(|s: &mut State| s.step(1)),
        );
    }

    let mut right = row().center_y().gap(2.0);
    if roomy {
        right = right
            .child(
                icon_button("rotate", t("Rotate right"), &ROTATE_RIGHT)
                    .help_keys(["R"])
                    .on_press(|s: &mut State| s.turn(Orient::RIGHT)),
            )
            .child(
                icon_button("edit", t("Edit"), &CROP)
                    .help_keys(["E"])
                    .on_press(State::toggle_editing),
            )
            .child(
                icon_button("delete", t("Delete"), &TRASH)
                    .help_keys([t("Del")])
                    .on_press(|s: &mut State, tx: &mut Tx| s.delete(tx)),
            );
    }
    right = right
        .child(
            toggle_button("more", t("More"), &MORE, s.menu)
                .on_press(|s: &mut State| s.menu = !s.menu),
        )
        .child(
            if full {
                icon_button("fullscreen", t("Exit fullscreen"), &COLLAPSE)
            } else {
                icon_button("fullscreen", t("Fullscreen"), &EXPAND)
            }
            .help_keys(["F"])
            .on_press(|_: &mut State, tx: &mut Tx| tx.toggle_full_screen()),
        );

    // Equal sides keep the middle in the middle.
    let side = ((w - 24.0 - 200.0) / 2.0).max(0.0);
    row()
        .key("bar")
        .role("toolbar")
        // Paging and zooming stay left to right in every language.
        .dir(rune::Direction::Ltr)
        .on_hover_change(|s: &mut State, over, _| {
            s.over_controls = over;
            s.show_controls();
        })
        .absolute(0.0, h - BAR_H)
        .size(w, BAR_H)
        .px(12.0)
        .center_y()
        .fill(rgb(PAGE).alpha(if full { 0.9 } else { 1.0 }))
        .child(row().w(side).center_y().child(left))
        .child(row().w(200.0).center().child(middle))
        .child(row().w(side).center_y().child(el().grow(1.0)).child(right))
}

/// A line of the menu: its key, name, shortcut, and what it does.
type Entry = (
    &'static str,
    &'static str,
    &'static [&'static str],
    fn(&mut State, &mut Tx),
);

/// Everything else that can be done with the picture, from the More button or a right click.
fn more_menu(s: &State, w: f32, bottom: f32) -> El {
    let many = s.files.len() > 1;
    let groups: [Vec<Entry>; 3] = [
        vec![
            ("menu-edit", t("Edit"), &["E"], |s, _| s.toggle_editing()),
            ("menu-right", t("Rotate right"), &["R"], |s, _| {
                s.turn(Orient::RIGHT);
            }),
            ("menu-left", t("Rotate left"), &["Shift", "R"], |s, _| {
                s.turn(Orient::LEFT);
            }),
            ("menu-flip-h", t("Flip horizontally"), &["H"], |s, _| {
                s.turn(Orient::MIRROR);
            }),
            ("menu-flip-v", t("Flip vertically"), &["V"], |s, _| {
                s.turn(Orient {
                    flip: true,
                    turn: 2,
                });
            }),
        ],
        vec![
            ("menu-copy", t("Copy"), &["Ctrl", "C"], |s, _| s.copy()),
            (
                "menu-save",
                t("Save a copy…"),
                &["Ctrl", "Shift", "S"],
                save_copy,
            ),
            ("menu-show", t("Show in folder"), &[], |s, tx| {
                if let Some(path) = s.current() {
                    let _ = tx.reveal_path(path);
                }
            }),
            ("menu-wallpaper", t("Set as background"), &[], |s, _| {
                s.set_wallpaper();
            }),
            ("menu-delete", t("Delete"), &["Del"], |s, tx| s.delete(tx)),
        ],
        vec![
            ("menu-info", t("Details"), &["I"], |s, _| {
                s.show_info = !s.show_info;
            }),
            ("menu-slideshow", t("Slideshow"), &["F5"], |s, tx| {
                s.toggle_slideshow(tx);
            }),
            ("menu-strip", t("Filmstrip"), &["T"], |s, _| {
                s.flip_setting("filmstrip");
            }),
        ],
    ];
    let mut list = col().key("menu-list").w_full().gap(1.0);
    let mut height = 12.0;
    for (at, group) in groups.into_iter().enumerate() {
        if at > 0 {
            list = list.child(el().h(1.0).w_full().my(4.0).fill(ink(0.08)));
            height += 11.0;
        }
        for (key, label, keys, act) in group {
            if !many && matches!(key, "menu-slideshow" | "menu-strip") {
                continue;
            }
            let checked = match key {
                "menu-info" => s.show_info,
                "menu-strip" => s.filmstrip,
                _ => false,
            };
            let mut item = menu_item(key.into(), label.into(), checked).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.menu = false;
                    act(s, tx);
                },
            );
            if !keys.is_empty() {
                item = item
                    .child(el().grow(1.0))
                    .child(mini_caps("menu-keys", keys));
            }
            list = list.child(item);
            height += 31.0;
        }
    }
    let panel_h = f32::min(height, bottom - 16.0);
    card(
        col()
            .key("menu")
            .role("menu")
            .label(t("More"))
            .absolute((w - 268.0).max(8.0), bottom - 8.0 - panel_h)
            .size(260.0, panel_h)
            .px(6.0)
            .py(6.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
    )
    .child(list)
}

fn bytes_label(bytes: u64) -> String {
    match bytes {
        b if b >= 1 << 30 => format!("{:.2} GB", b as f64 / (1u64 << 30) as f64),
        b if b >= 1 << 20 => format!("{:.1} MB", b as f64 / (1u64 << 20) as f64),
        b => format!("{} KB", b.div_ceil(1024)),
    }
}

/// An exposure time the way cameras write it: 1/250 s, 2.5 s.
fn exposure_label(secs: f64) -> String {
    if secs < 0.35 {
        format!("1/{:.0} s", 1.0 / secs)
    } else {
        format!("{} s", trimmed(secs))
    }
}

/// A number with at most one decimal.
fn trimmed(v: f64) -> String {
    let text = format!("{v:.1}");
    text.strip_suffix(".0").unwrap_or(&text).to_owned()
}

/// Details of the open picture, top right.
fn info_panel(s: &State, w: f32, h: f32) -> El {
    let mut rows: Vec<(&str, String)> = Vec::new();
    let lang = s.lang.map(crate::i18n::Lang::code);
    if let Some(path) = s.current() {
        rows.push((t("File"), file_name(path)));
        if let Some(dir) = path.parent() {
            rows.push((t("Folder"), dir.to_string_lossy().into_owned()));
        }
        rows.push((t("Type"), photos::kind(path)));
        if let Some(info) = s.loader.get(path).map(|p| p.info) {
            let mp = f64::from(info.width) * f64::from(info.height) / 1e6;
            let mut size = format!("{} × {}", info.width, info.height);
            if mp >= 1.0 {
                size += &format!(" · {} MP", trimmed(mp));
            }
            rows.push((t("Dimensions"), size));
            if info.frames > 1 {
                rows.push((t("Frames"), info.frames.to_string()));
            }
        }
        if let Ok(meta) = std::fs::metadata(path) {
            rows.push((t("Size"), bytes_label(meta.len())));
            let changed = meta.modified().ok().and_then(|m| {
                let since = m.duration_since(std::time::UNIX_EPOCH).ok()?;
                i64::try_from(since.as_secs()).ok()
            });
            if let Some(secs) = changed {
                rows.push((t("Modified"), crate::win::date(secs, lang)));
            }
        }
        if let Some(d) = s.loader.details(path) {
            if let Some(secs) = d.taken {
                rows.push((t("Taken"), crate::win::date(secs, lang)));
            }
            rows.extend(d.camera.clone().map(|c| (t("Camera"), c)));
            rows.extend(d.lens.clone().map(|l| (t("Lens"), l)));
            let settings: Vec<String> = [
                d.exposure.map(exposure_label),
                d.aperture.map(|f| format!("f/{}", trimmed(f))),
                d.iso.map(|i| format!("ISO {i:.0}")),
                d.focal.map(|f| format!("{} mm", trimmed(f))),
            ]
            .into_iter()
            .flatten()
            .collect();
            if !settings.is_empty() {
                rows.push((t("Exposure"), settings.join(" · ")));
            }
        }
    }
    let pw = 320.0_f32.min(w - 24.0);
    card(
        col()
            .key("info")
            .role("dialog")
            .label(t("Details"))
            .absolute(w - pw - 12.0, 12.0)
            .w(pw)
            .max_h(h - 24.0)
            .px(14.0)
            .py(12.0)
            .gap(6.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            }),
    )
    .child(
        row()
            .w_full()
            .center_y()
            .child(text(t("Details")).font(STRONG).color(rgb(TEXT)).grow(1.0))
            .child(
                icon_button("info-close", t("Close"), &CLOSE)
                    .help_keys(["I"])
                    .on_press(|s: &mut State| s.show_info = false),
            ),
    )
    .children(rows.into_iter().map(|(label, value)| {
        row()
            .w_full()
            .gap(12.0)
            .child(text(label).font(DESCRIPTION).color(rgb(TEXT_FAINT)).w(80.0))
            .child(
                text(value)
                    .font(DESCRIPTION)
                    .color(rgb(TEXT_SOFT))
                    .wrap()
                    .wrap_anywhere()
                    .grow(1.0)
                    .min_w(0.0),
            )
    }))
}
