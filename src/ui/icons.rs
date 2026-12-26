use rune::Icon;

/// The voidframe mark on a 64 pt grid: two blades of a shutter around a mountain, and its sun
/// apart so it can take a color of its own. `tools/make_icon.py` draws the same shapes.
pub(super) static LOGO: Icon = Icon::svg(
    "voidframe-1-logo",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="currentColor"><path d="M4.43 27.14A28 28 0 0 1 59.57 27.14L53.75 27.01A23 23 0 0 0 9.89 28.16Z"/><path d="M59.57 36.86A28 28 0 0 1 4.43 36.86L10.25 36.99A23 23 0 0 0 54.11 35.84Z"/><path d="M17 43 28 28 35 37 39 32.5 47 43Z"/></svg>"#,
);
pub(super) static LOGO_SUN: Icon = Icon::svg(
    "voidframe-1-sun",
    r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="currentColor"><circle cx="40" cy="24" r="3.6"/></svg>"#,
);

// One family: a 24 pt grid, 1.75 pt round strokes, and solid shapes only where a glyph is the
// state itself (a favorite). Drawn at 14–20 pt.
macro_rules! glyph {
    ($name:ident, $content:literal) => {
        pub(super) static $name: Icon = Icon::svg(
            concat!("voidframe-1-", stringify!($name)),
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round">"#,
                $content,
                "</svg>"
            ),
        );
    };
}

glyph!(
    FOLDER,
    r#"<path d="M3.75 8.25V6.5a1.75 1.75 0 0 1 1.75-1.75h3.6c.5 0 .97.21 1.3.58l1.35 1.5c.33.37.8.58 1.3.58h5.45a1.75 1.75 0 0 1 1.75 1.75v.09"/><path d="M3.9 10.6a1.75 1.75 0 0 1 1.72-1.43h13.9a1.4 1.4 0 0 1 1.37 1.7l-1.5 7a1.75 1.75 0 0 1-1.71 1.38H5.5a1.75 1.75 0 0 1-1.75-1.75Z"/>"#
);
glyph!(
    EXPAND,
    r#"<path d="M4.75 9V6.5a1.75 1.75 0 0 1 1.75-1.75H9"/><path d="M15 4.75h2.5a1.75 1.75 0 0 1 1.75 1.75V9"/><path d="M19.25 15v2.5a1.75 1.75 0 0 1-1.75 1.75H15"/><path d="M9 19.25H6.5a1.75 1.75 0 0 1-1.75-1.75V15"/>"#
);
glyph!(
    SEARCH,
    r#"<circle cx="10.75" cy="10.75" r="6"/><path d="m15.25 15.25 4 4"/>"#
);
glyph!(
    LIBRARY,
    r#"<rect x="3.75" y="4.75" width="7" height="6.5" rx="1.5"/><rect x="13.25" y="4.75" width="7" height="6.5" rx="1.5"/><rect x="3.75" y="13.75" width="7" height="6.5" rx="1.5"/><rect x="13.25" y="13.75" width="7" height="6.5" rx="1.5"/>"#
);
// Settings and home are Lucide's `settings` and `house` (ISC licence, lucide.dev).
glyph!(
    GEAR,
    r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#
);
glyph!(
    HOME,
    r#"<path d="M15 21v-8a1 1 0 0 0-1-1h-4a1 1 0 0 0-1 1v8"/><path d="M3 10a2 2 0 0 1 .709-1.528l7-6a2 2 0 0 1 2.582 0l7 6A2 2 0 0 1 21 10v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#
);
glyph!(
    PALETTE,
    r#"<path d="M12 4.25a7.75 7.75 0 0 0 0 15.5c1.1 0 1.75-.75 1.75-1.6 0-.45-.2-.8-.45-1.1-.25-.3-.45-.65-.45-1.1 0-.9.75-1.6 1.65-1.6h1.9a3.75 3.75 0 0 0 3.35-3.7c0-3.45-3.5-6.4-7.75-6.4Z"/><circle cx="8" cy="11.25" r="1" fill="currentColor" stroke="none"/><circle cx="10.25" cy="7.9" r="1" fill="currentColor" stroke="none"/><circle cx="14.25" cy="7.9" r="1" fill="currentColor" stroke="none"/>"#
);
glyph!(
    KEYBOARD,
    r#"<rect x="3.25" y="6.25" width="17.5" height="11.5" rx="2.25"/><path d="M7 10h.01M10 10h.01M13 10h.01M16.5 10h.01M8.5 14h7"/>"#
);
glyph!(
    INFO,
    r#"<circle cx="12" cy="12" r="7.75"/><path d="M12 11v4.75"/><path d="M12 8.25h.01"/>"#
);
glyph!(
    PIN,
    r#"<path d="M9.25 4.75h5.5M10.25 4.75v5l-2.5 3.25h8.5l-2.5-3.25v-5M12 13v6.25"/>"#
);
glyph!(
    DOWNLOAD,
    r#"<path d="M12 4.75v10.5M7.75 11l4.25 4.25L16.25 11M5.75 19.25h12.5"/>"#
);
glyph!(
    ARROW_LEFT,
    r#"<path d="M18.25 12H5.75M11 6.75 5.75 12 11 17.25"/>"#
);
glyph!(
    SLIDERS,
    r#"<path d="M4.75 7.25h8.5M17.25 7.25h2M4.75 16.75h2M10.75 16.75h8.5"/><circle cx="15.25" cy="7.25" r="2"/><circle cx="8.75" cy="16.75" r="2"/>"#
);
glyph!(PLUS, r#"<path d="M12 5.75v12.5M5.75 12h12.5"/>"#);
glyph!(
    CLOSE,
    r#"<path d="m6.75 6.75 10.5 10.5m0-10.5-10.5 10.5"/>"#
);
glyph!(CHECK, r#"<path d="m5.75 12.5 4 4 8.5-9"/>"#);
glyph!(
    COLLAPSE,
    r#"<path d="M9 4.75V7.5A1.5 1.5 0 0 1 7.5 9H4.75"/><path d="M19.25 9H16.5A1.5 1.5 0 0 1 15 7.5V4.75"/><path d="M15 19.25V16.5a1.5 1.5 0 0 1 1.5-1.5h2.75"/><path d="M4.75 15H7.5A1.5 1.5 0 0 1 9 16.5v2.75"/>"#
);
glyph!(
    IMAGE,
    r#"<rect x="3.75" y="4.75" width="16.5" height="14.5" rx="2.25"/><circle cx="8.75" cy="9.5" r="1.5"/><path d="m4.25 17 4.4-4.1a1.5 1.5 0 0 1 2.05 0l2.05 1.95 1.7-1.6a1.5 1.5 0 0 1 2.05 0l3.5 3.3"/>"#
);
glyph!(
    IMAGE_OFF,
    r#"<path d="M8 4.75h10a2.25 2.25 0 0 1 2.25 2.25v9.5"/><path d="M17.5 19.25H6A2.25 2.25 0 0 1 3.75 17V7c0-.8.42-1.5 1.05-1.9"/><path d="m4.25 17 4.4-4.1a1.5 1.5 0 0 1 2.05 0l2.05 1.95"/><path d="m3.5 3.5 17 17"/>"#
);
glyph!(
    CHEVRON_LEFT,
    r#"<path d="m14.25 6.25-5.75 5.75 5.75 5.75"/>"#
);
glyph!(
    CHEVRON_RIGHT,
    r#"<path d="m9.75 6.25 5.75 5.75-5.75 5.75"/>"#
);
glyph!(MINUS, r#"<path d="M5.75 12h12.5"/>"#);
glyph!(
    ROTATE_RIGHT,
    r#"<path d="M19.25 12a7.25 7.25 0 1 1-2.12-5.13L19.25 9"/><path d="M19.25 4.75V9H15"/>"#
);
glyph!(
    ROTATE_LEFT,
    r#"<path d="M4.75 12a7.25 7.25 0 1 0 2.12-5.13L4.75 9"/><path d="M4.75 4.75V9H9"/>"#
);
glyph!(
    FLIP_H,
    r#"<path d="M12 4.25v15.5" stroke-dasharray="2 2.75"/><path d="M8.75 7.25v9.5h-4.5Z"/><path d="M15.25 7.25v9.5h4.5Z"/>"#
);
glyph!(
    FLIP_V,
    r#"<path d="M4.25 12h15.5" stroke-dasharray="2 2.75"/><path d="M7.25 8.75h9.5v-4.5Z"/><path d="M7.25 15.25h9.5v4.5Z"/>"#
);
glyph!(
    CROP,
    r#"<path d="M7.25 3.75v11.25a1.75 1.75 0 0 0 1.75 1.75h11.25"/><path d="M3.75 7.25H15a1.75 1.75 0 0 1 1.75 1.75v11.25"/>"#
);
glyph!(
    TRASH,
    r#"<path d="M4.75 7h14.5"/><path d="M9 7V5.5c0-.4.35-.75.75-.75h4.5c.4 0 .75.35.75.75V7"/><path d="m6.5 7 .7 10.6a1.75 1.75 0 0 0 1.75 1.65h6.1a1.75 1.75 0 0 0 1.75-1.65L17.5 7"/><path d="M10.25 10.75v5M13.75 10.75v5"/>"#
);
glyph!(
    HEART,
    r#"<path d="M12 19.25C8.5 16.9 4.25 13.7 4.25 9.75A4.2 4.2 0 0 1 8.5 5.5c1.45 0 2.75.75 3.5 1.9.75-1.15 2.05-1.9 3.5-1.9a4.2 4.2 0 0 1 4.25 4.25c0 3.95-4.25 7.15-7.75 9.5Z"/>"#
);
glyph!(
    HEART_FULL,
    r#"<path fill="currentColor" d="M12 19.25C8.5 16.9 4.25 13.7 4.25 9.75A4.2 4.2 0 0 1 8.5 5.5c1.45 0 2.75.75 3.5 1.9.75-1.15 2.05-1.9 3.5-1.9a4.2 4.2 0 0 1 4.25 4.25c0 3.95-4.25 7.15-7.75 9.5Z"/>"#
);
glyph!(
    MORE,
    r#"<circle cx="6" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="18" cy="12" r="1.4" fill="currentColor" stroke="none"/>"#
);
