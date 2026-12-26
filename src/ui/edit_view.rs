//! The editor: a crop frame on the picture, and under it a bar with crop shapes, turning and
//! mirroring, or sliders for light and color.

use super::*;
use crate::edit::{Edits, Grip, Rect, WHOLE, drag_crop};
use crate::{Aspect, EditTab, Editing};
use std::path::Path;

/// How far around the picture the crop's edges can be grabbed.
const REACH: f32 = 20.0;
const ACTIONS_H: f32 = 48.0;

/// One of the light and color sliders: its key, name, and where its value lives.
type Knob = (
    &'static str,
    &'static str,
    fn(&mut crate::edit::Adjust) -> &mut f32,
);

fn knobs() -> [Knob; 4] {
    [
        ("adjust-light", t("Brightness"), |a| &mut a.light),
        ("adjust-contrast", t("Contrast"), |a| &mut a.contrast),
        ("adjust-color", t("Color"), |a| &mut a.color),
        ("adjust-warmth", t("Warmth"), |a| &mut a.warmth),
    ]
}

/// The bar's height: narrow windows stack its tools in two lines.
pub(super) fn height(_: &State, w: f32) -> f32 {
    ACTIONS_H + if w < 720.0 { 88.0 } else { 52.0 }
}

/// Which edges of the crop a press at `(x, y)` takes hold of, if it's near or inside it.
fn grip_at([l, t, w, h]: Rect, x: f32, y: f32) -> Option<Grip> {
    let edge = |at: f32, from: f32, size: f32| {
        // Small crops keep a middle to move them by.
        let reach = REACH.min(size / 3.0);
        match at - from {
            d if d < -REACH || d > size + REACH => None,
            d if d < reach => Some(-1),
            d if d > size - reach => Some(1),
            _ => Some(0),
        }
    };
    Some((edge(x, l, w)?, edge(y, t, h)?))
}

/// The crop over the picture at `[x, y, w, h]`: what is cut away darkened, the frame, its
/// handles, and one drag surface that works out what was grabbed.
pub(super) fn overlay(s: &State, path: &Path, [x, y, w, h]: Rect) -> El {
    let edits = s.edits_of(path);
    let [cx, cy, cw, ch] = edits.crop;
    let inner = [
        REACH + cx * w,
        REACH + cy * h,
        (cw * w).max(1.0),
        (ch * h).max(1.0),
    ];
    let [l, t, fw, fh] = inner;
    let cropping = s.editing.as_ref().is_some_and(|e| e.tab == EditTab::Crop);
    let shade = |x: f32, y: f32, w: f32, h: f32| {
        el().absolute(x, y)
            .size(w.max(0.0), h.max(0.0))
            .fill(black(if cropping { 0.6 } else { 1.0 }))
            .a11y_hidden()
    };
    let (right, bottom) = (l + fw, t + fh);
    let (full_r, full_b) = (REACH + w, REACH + h);
    let mut area = el()
        .key("crop")
        .role("group")
        .label(crate::i18n::t("Crop"))
        .absolute(x - REACH, y - REACH)
        .size(w + 2.0 * REACH, h + 2.0 * REACH);
    if edits.crop != WHOLE {
        area = area
            .child(shade(REACH, REACH, w, t - REACH))
            .child(shade(REACH, bottom, w, full_b - bottom))
            .child(shade(REACH, t, l - REACH, fh))
            .child(shade(right, t, full_r - right, fh));
    }
    if !cropping {
        return area;
    }
    let line = |x: f32, y: f32, w: f32, h: f32, alpha: f32| {
        el().absolute(x, y)
            .size(w, h)
            .fill(Color::WHITE.alpha(alpha))
            .a11y_hidden()
    };
    for third in [1.0 / 3.0, 2.0 / 3.0] {
        area = area
            .child(line(l + fw * third, t, 1.0, fh, 0.35))
            .child(line(l, t + fh * third, fw, 1.0, 0.35));
    }
    area = area
        .child(line(l, t, fw, 1.0, 0.9))
        .child(line(l, bottom - 1.0, fw, 1.0, 0.9))
        .child(line(l, t, 1.0, fh, 0.9))
        .child(line(right - 1.0, t, 1.0, fh, 0.9));
    // Brackets on the corners and bars on the sides, with the cursor for what they do.
    for gy in -1..=1i8 {
        for gx in -1..=1i8 {
            let at = |g: i8, from: f32, size: f32| from + size * (f32::from(g) + 1.0) / 2.0;
            let (px, py) = (at(gx, l, fw), at(gy, t, fh));
            let cursor = match (gx, gy) {
                (0, 0) => Cursor::Grab,
                (0, _) => Cursor::ResizeNs,
                (_, 0) => Cursor::ResizeEw,
                (a, b) if a == b => Cursor::ResizeNwse,
                _ => Cursor::ResizeNesw,
            };
            let hit = if (gx, gy) == (0, 0) {
                el().absolute(l + 14.0, t + 14.0)
                    .size((fw - 28.0).max(0.0), (fh - 28.0).max(0.0))
            } else {
                el().absolute(px - 14.0, py - 14.0).size(28.0, 28.0)
            };
            area = area.child(hit.cursor(cursor).a11y_hidden());
            if (gx, gy) == (0, 0) || fw < 60.0 || fh < 60.0 {
                continue;
            }
            // Just inside the frame, so handles at the window's edge stay whole.
            let mark = |w: f32, h: f32| {
                let x = px - w * (f32::from(gx) + 1.0) / 2.0;
                let y = py - h * (f32::from(gy) + 1.0) / 2.0;
                line(x, y, w, h, 1.0)
                    .radius(1.0)
                    .box_shadow(drop(0.0, 2.0, 0.5))
            };
            if gy != 0 {
                area = area.child(mark(20.0, 3.0));
            }
            if gx != 0 {
                area = area.child(mark(3.0, 20.0));
            }
        }
    }
    area.on_drag(move |s: &mut State, d: &mut Drag, tx| {
        if d.phase == Phase::Down {
            let grip = grip_at(inner, d.x, d.y);
            if let Some(e) = &mut s.editing {
                e.grab = grip.map(|g| (g, edits.crop));
            }
            s.held.set((d.x, d.y));
            return;
        }
        let Some(size) = s.drawn_size() else { return };
        let Some(editing) = &mut s.editing else {
            return;
        };
        let Some((grip, start)) = editing.grab else {
            return;
        };
        let from = s.held.get();
        let by = ((d.x - from.0) / w, (d.y - from.1) / h);
        // At least 24 points on screen and one pixel in the file.
        let min = (
            (24.0 / w).max(1.0 / size.0 as f32),
            (24.0 / h).max(1.0 / size.1 as f32),
        );
        let ratio = editing.aspect.ratio(size);
        if d.phase == Phase::Up {
            editing.grab = None;
        }
        let mut edits = s.edits_shown();
        edits.crop = if d.phase == Phase::Up && d.cancelled() {
            start
        } else {
            drag_crop(start, grip, by, ratio, min)
        };
        s.set_edits(edits);
        tx.instant();
    })
}

/// A choice in the bar: a crop shape or a tab.
fn chip(key: String, label: String, on: bool) -> El {
    pressable(
        row()
            .key(key)
            .role("radio")
            .label(label.clone())
            .checked(on)
            .h(28.0)
            .px(10.0)
            .center()
            .radius(6.0)
            .continuous_corners()
            .fill(if on { ink(0.10) } else { Color::TRANSPARENT })
            .hover_fill(ink(0.07)),
    )
    .child(
        text(label)
            .font(LABEL)
            .color(rgb(if on { TEXT } else { TEXT_MUTED }))
            .a11y_hidden(),
    )
}

fn crop_tools(s: &State, editing: &Editing) -> (El, El) {
    let shapes = row()
        .key("crop-shapes")
        .role("radiogroup")
        .label(t("Shape"))
        .h(32.0)
        .gap(2.0)
        .center_y()
        .children(Aspect::ALL.into_iter().map(|aspect| {
            let on = editing.aspect == aspect;
            chip(format!("aspect-{aspect:?}"), aspect.label(), on)
                .on_press(move |s: &mut State| s.set_aspect(aspect))
        }));
    let turns: [(&'static str, &'static str, &'static Icon, Orient); 4] = [
        ("edit-left", t("Rotate left"), &ROTATE_LEFT, Orient::LEFT),
        (
            "edit-right",
            t("Rotate right"),
            &ROTATE_RIGHT,
            Orient::RIGHT,
        ),
        (
            "edit-flip-h",
            t("Flip horizontally"),
            &FLIP_H,
            Orient::MIRROR,
        ),
        (
            "edit-flip-v",
            t("Flip vertically"),
            &FLIP_V,
            Orient {
                flip: true,
                turn: 2,
            },
        ),
    ];
    let mut turning = row().gap(2.0).center_y();
    for (key, name, glyph, by) in turns {
        turning =
            turning.child(icon_button(key, name, glyph).on_press(move |s: &mut State| s.turn(by)));
    }
    if let Some((w, h)) = s.saved_size() {
        turning = turning.child(
            text(format!("{w} × {h}"))
                .key("crop-size")
                .font(MONO)
                .color(rgb(TEXT_FAINT))
                .ml(10.0),
        );
    }
    (shapes, turning)
}

/// A slider from -100 to 100 that fills from its middle; a double-click puts it back to 0.
fn knob((key, name, field): Knob, mut adjust: crate::edit::Adjust, w: f32) -> El {
    const TRACK: f32 = 4.0;
    const KNOB: f32 = 14.0;
    const H: f32 = 20.0;
    let value = *field(&mut adjust);
    let x = (w - KNOB) * (value + 100.0) / 200.0;
    let (middle, at) = (w / 2.0, x + KNOB / 2.0);
    let set = move |s: &mut State, value: f32| {
        let mut edits = s.edits_shown();
        *field(&mut edits.adjust) = value.clamp(-100.0, 100.0).round();
        s.set_edits(edits);
    };
    let slider = el()
        .key(key)
        .role("slider")
        .label(name)
        .size(w, H)
        .focusable(true)
        .keyboard_focus_only()
        .focus_ring(2.0, 0.0, rgb(AMBER))
        .cursor(Cursor::Pointer)
        .range_value(f64::from(value), -100.0, 100.0)
        .range_step(1.0)
        .on_step(move |s: &mut State, steps, _| set(s, value + steps as f32))
        .on_set_value(move |s: &mut State, value, _| set(s, value as f32))
        .on_double_press(move |s: &mut State| set(s, 0.0))
        .on_drag(move |s: &mut State, d: &mut Drag, tx| {
            if d.phase == Phase::Down {
                d.data = value;
            }
            // The second press of a double-click is on its way to 0.
            if d.clicks < 2 {
                let to = fraction(d.x, w, KNOB) * 200.0 - 100.0;
                // Zero is easy to find again.
                let to = if to.abs() < 3.0 { 0.0 } else { to };
                set(s, if d.cancelled() { d.data } else { to });
            }
            tx.instant();
        })
        .child(
            el().size(w, TRACK)
                .absolute(0.0, (H - TRACK) / 2.0)
                .radius(TRACK / 2.0)
                .fill(ink(0.16))
                .a11y_hidden(),
        )
        .child(
            el().size((at - middle).abs(), TRACK)
                .absolute(middle.min(at), (H - TRACK) / 2.0)
                .fill(rgb(AMBER))
                .a11y_hidden(),
        )
        .child(
            el().size(KNOB, KNOB)
                .absolute(x, (H - KNOB) / 2.0)
                .radius(KNOB / 2.0)
                .fill(rgb(TEXT))
                .box_shadow(drop(0.5, 1.5, 0.35))
                .a11y_hidden(),
        );
    col()
        .w(w)
        .gap(2.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(name)
                        .font(LABEL)
                        .color(rgb(TEXT_MUTED))
                        .grow(1.0)
                        .a11y_hidden(),
                )
                .child(
                    text(format!("{value:+.0}").replace("+0", "0"))
                        .font(FINE_MONO)
                        .color(rgb(if value == 0.0 { TEXT_FAINT } else { TEXT }))
                        .a11y_hidden(),
                ),
        )
        .child(slider)
}

/// The bar under the picture while editing.
pub(super) fn bar(s: &State, editing: &Editing, w: f32, h: f32, bar_h: f32) -> El {
    const SIDE: f32 = 16.0;
    let narrow = w < 720.0;
    let edits: Edits = s.edits_shown();
    let inner = w - 2.0 * SIDE;
    let tools_h = bar_h - ACTIONS_H;
    let tools = match editing.tab {
        EditTab::Crop => {
            let (shapes, turning) = crop_tools(s, editing);
            if narrow {
                col()
                    .size(inner, tools_h)
                    .center()
                    .gap(6.0)
                    .child(shapes)
                    .child(turning)
            } else {
                row()
                    .size(inner, tools_h)
                    .center()
                    .gap(20.0)
                    .child(shapes)
                    .child(el().w(1.0).h(18.0).fill(ink(0.14)).a11y_hidden())
                    .child(turning)
            }
        }
        EditTab::Adjust => {
            let across = if narrow { 2 } else { 4 };
            let gap = 24.0;
            let room = inner.min(860.0);
            let kw = (room - gap * (across - 1) as f32) / across as f32;
            let mut lines = col().size(inner, tools_h).center().gap(6.0);
            for line in knobs().chunks(across) {
                lines = lines.child(
                    row()
                        .gap(gap)
                        .children(line.iter().map(|k| knob(*k, edits.adjust, kw))),
                );
            }
            lines
        }
    };
    let tab = |key: &str, label: &str, tab: EditTab| {
        chip(key.into(), label.into(), editing.tab == tab).on_press(move |s: &mut State| {
            if let Some(e) = &mut s.editing {
                e.tab = tab;
            }
        })
    };
    let mut actions = row().w(inner).h(ACTIONS_H).gap(6.0).center_y().child(
        row()
            .role("tablist")
            .gap(2.0)
            .child(tab("tab-crop", t("Crop"), EditTab::Crop))
            .child(tab("tab-adjust", t("Adjust"), EditTab::Adjust)),
    );
    if !edits.is_none() && w >= 480.0 {
        actions = actions.child(
            chip("edit-reset".into(), t("Reset").into(), false).on_press(|s: &mut State| {
                s.set_edits(Edits::default());
                if let Some(e) = &mut s.editing {
                    e.aspect = Aspect::Free;
                }
            }),
        );
    }
    let overwrite = s.can_overwrite();
    actions = actions
        .child(el().grow(1.0))
        .child(dialog_button("edit-cancel", t("Cancel"), false).on_press(State::cancel_editing));
    if !edits.is_none() {
        actions = actions
            .child(dialog_button("edit-copy", t("Save a copy"), !overwrite).on_press(save_copy));
        if overwrite {
            actions = actions
                .child(dialog_button("edit-save", t("Save"), true).on_press(State::save_edits));
        }
    }
    col()
        .key("edit-bar")
        .role("toolbar")
        .label(t("Edit"))
        .dir(rune::Direction::Ltr)
        .absolute(0.0, h - bar_h)
        .size(w, bar_h)
        .px(SIDE)
        .fill(rgb(PAGE))
        .child(tools)
        .child(actions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_takes_hold_of_the_nearest_edges() {
        let crop = [100.0, 100.0, 300.0, 200.0];
        assert_eq!(grip_at(crop, 95.0, 104.0), Some((-1, -1)));
        assert_eq!(grip_at(crop, 250.0, 310.0), Some((0, 1)));
        assert_eq!(grip_at(crop, 395.0, 200.0), Some((1, 0)));
        assert_eq!(grip_at(crop, 250.0, 200.0), Some((0, 0)));
        assert_eq!(grip_at(crop, 40.0, 200.0), None);
        assert_eq!(grip_at([0.0, 0.0, 24.0, 24.0], 12.0, 12.0), Some((0, 0)));
    }
}
