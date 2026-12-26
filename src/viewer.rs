//! Where the picture sits on screen: zooming, panning and fitting, as plain arithmetic.
//!
//! Zoom is in screen pixels per picture pixel, so 1.0 is 100% on any display.

/// The most a picture is enlarged.
pub(crate) const MAX_ZOOM: f32 = 16.0;

/// The space the picture is fitted into, in points, and the display's pixels per point.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Viewer {
    /// `None` fits the picture to the window.
    pub zoom: Option<f32>,
    /// How far the picture's middle is from the area's, in points.
    pub pan: (f32, f32),
}

/// The zoom at which a picture of `size` fits `area`, never enlarging it.
pub(crate) fn fit((w, h): (u32, u32), area: Area) -> f32 {
    if w == 0 || h == 0 {
        return 1.0;
    }
    (area.w * area.scale / w as f32)
        .min(area.h * area.scale / h as f32)
        .clamp(0.0001, 1.0)
}

impl Viewer {
    pub(crate) fn zoom(&self, size: (u32, u32), area: Area) -> f32 {
        self.zoom.unwrap_or_else(|| fit(size, area))
    }

    /// The picture's rectangle: left, top, width, height, in points.
    pub(crate) fn rect(&self, size: (u32, u32), area: Area) -> [f32; 4] {
        let k = self.zoom(size, area) / area.scale;
        let (w, h) = (size.0 as f32 * k, size.1 as f32 * k);
        // On whole pixels, so 100% is sharp.
        let snap = |v: f32| (v * area.scale).round() / area.scale;
        [
            snap(area.x + (area.w - w) / 2.0 + self.pan.0),
            snap(area.y + (area.h - h) / 2.0 + self.pan.1),
            w,
            h,
        ]
    }

    /// Whether the picture is larger than its area, so dragging moves it.
    pub(crate) fn can_pan(&self, size: (u32, u32), area: Area) -> bool {
        let [_, _, w, h] = self.rect(size, area);
        w > area.w + 0.5 || h > area.h + 0.5
    }

    /// Zooms by `factor`, keeping the spot at `at` (points) under the pointer.
    pub(crate) fn zoom_by(&mut self, size: (u32, u32), area: Area, factor: f32, at: (f32, f32)) {
        let now = self.zoom(size, area);
        self.zoom_to(size, area, now * factor, at);
    }

    pub(crate) fn zoom_to(&mut self, size: (u32, u32), area: Area, zoom: f32, at: (f32, f32)) {
        let fitted = fit(size, area);
        let now = self.zoom(size, area);
        let next = zoom.clamp(fitted.min(1.0), MAX_ZOOM);
        // Zooming out all the way returns to following the window's size.
        if next <= fitted * 1.001 {
            *self = Viewer::default();
            return;
        }
        let k = next / now;
        let (cx, cy) = (area.x + area.w / 2.0, area.y + area.h / 2.0);
        self.pan = (
            at.0 - cx - (at.0 - cx - self.pan.0) * k,
            at.1 - cy - (at.1 - cy - self.pan.1) * k,
        );
        self.zoom = Some(next);
        self.clamp(size, area);
    }

    pub(crate) fn pan_by(&mut self, size: (u32, u32), area: Area, dx: f32, dy: f32) {
        self.pan.0 += dx;
        self.pan.1 += dy;
        self.clamp(size, area);
    }

    /// Keeps the picture's edges from coming inside the area.
    pub(crate) fn clamp(&mut self, size: (u32, u32), area: Area) {
        let k = self.zoom(size, area) / area.scale;
        let room = |side: u32, space: f32| ((side as f32 * k - space) / 2.0).max(0.0);
        let (x, y) = (room(size.0, area.w), room(size.1, area.h));
        self.pan = (self.pan.0.clamp(-x, x), self.pan.1.clamp(-y, y));
    }
}

/// The next step up or down through round percentages.
pub(crate) fn step(zoom: f32, up: bool) -> f32 {
    const STEPS: [f32; 17] = [
        0.05, 0.1, 0.15, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0,
    ];
    if up {
        *STEPS
            .iter()
            .find(|s| **s > zoom * 1.01)
            .unwrap_or(&MAX_ZOOM)
    } else {
        *STEPS
            .iter()
            .rev()
            .find(|s| **s < zoom * 0.99)
            .unwrap_or(&0.01)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Area = Area {
        x: 0.0,
        y: 40.0,
        w: 800.0,
        h: 400.0,
        scale: 1.5,
    };

    #[test]
    fn fits_without_enlarging() {
        let v = Viewer::default();
        // 1200 x 600 pixels of room: a 2400 x 600 picture is shown at half size.
        assert_eq!(v.zoom((2400, 600), AREA), 0.5);
        assert_eq!(v.rect((2400, 600), AREA), [0.0, 140.0, 800.0, 200.0]);
        assert_eq!(v.zoom((30, 30), AREA), 1.0);
        assert_eq!(v.rect((30, 30), AREA)[2], 20.0);
    }

    #[test]
    fn zooming_keeps_the_spot_under_the_pointer() {
        let (size, at) = ((3000, 2000), (500.0, 200.0));
        let mut v = Viewer::default();
        v.zoom_to(size, AREA, 1.0, at);
        let spot = |v: &Viewer| {
            let [x, y, w, h] = v.rect(size, AREA);
            ((at.0 - x) / w, (at.1 - y) / h)
        };
        let before = spot(&v);
        v.zoom_by(size, AREA, 2.0, at);
        assert_eq!(v.zoom, Some(2.0));
        let after = spot(&v);
        assert!((before.0 - after.0).abs() < 0.002 && (before.1 - after.1).abs() < 0.002);
        v.zoom_by(size, AREA, 0.001, at);
        assert_eq!(v, Viewer::default());
        v.zoom_by(size, AREA, 1000.0, at);
        assert_eq!(v.zoom, Some(MAX_ZOOM));
    }

    #[test]
    fn panning_stops_at_the_edges() {
        let size = (2400, 1200);
        let mut v = Viewer::default();
        assert!(!v.can_pan(size, AREA));
        v.zoom_to(size, AREA, 1.0, (400.0, 240.0));
        assert!(v.can_pan(size, AREA));
        v.pan_by(size, AREA, 9999.0, -9999.0);
        let [x, y, w, h] = v.rect(size, AREA);
        assert_eq!((x, y + h), (0.0, 440.0));
        assert_eq!((w, h), (1600.0, 800.0));
        assert!(y < 40.0);
    }

    #[test]
    fn steps_through_round_numbers() {
        assert_eq!(step(0.42, true), 0.5);
        assert_eq!(step(1.0, true), 1.5);
        assert_eq!(step(1.0, false), 0.75);
        assert_eq!(step(16.0, true), 16.0);
    }
}
