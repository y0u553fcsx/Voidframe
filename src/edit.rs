//! Edits to a picture: turning, mirroring, cropping and light and color, all on plain RGBA
//! buffers. Turning a JPEG only rewrites its orientation tag, so the picture itself is untouched.

/// A picture in memory: straight-alpha sRGB, 4 bytes per pixel, rows from the top.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Rgba {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

/// One of the eight ways a picture can lie: mirrored left to right or not, then turned clockwise
/// by `turn` quarter turns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Orient {
    pub flip: bool,
    pub turn: u8,
}

impl Orient {
    pub(crate) const RIGHT: Orient = Orient {
        flip: false,
        turn: 1,
    };
    pub(crate) const LEFT: Orient = Orient {
        flip: false,
        turn: 3,
    };
    pub(crate) const MIRROR: Orient = Orient {
        flip: true,
        turn: 0,
    };

    /// From an Exif orientation tag; anything unknown is upright.
    pub(crate) fn from_exif(tag: u16) -> Orient {
        let (flip, turn) = match tag {
            2 => (true, 0),
            3 => (false, 2),
            4 => (true, 2),
            5 => (true, 3),
            6 => (false, 1),
            7 => (true, 1),
            8 => (false, 3),
            _ => (false, 0),
        };
        Orient { flip, turn }
    }

    pub(crate) fn exif(self) -> u16 {
        match (self.flip, self.turn % 4) {
            (false, 0) => 1,
            (true, 0) => 2,
            (false, 2) => 3,
            (true, 2) => 4,
            (true, 3) => 5,
            (false, 1) => 6,
            (true, 1) => 7,
            _ => 8,
        }
    }

    /// This, and then `next`. Mirroring reverses the direction of the turns before it.
    pub(crate) fn then(self, next: Orient) -> Orient {
        let before = if next.flip {
            (4 - self.turn % 4) % 4
        } else {
            self.turn
        };
        Orient {
            flip: self.flip != next.flip,
            turn: (before + next.turn) % 4,
        }
    }

    /// The size of a `w` by `h` picture lying this way.
    pub(crate) fn size(self, w: u32, h: u32) -> (u32, u32) {
        if self.turn % 2 == 1 { (h, w) } else { (w, h) }
    }

    pub(crate) fn apply(self, src: Rgba) -> Rgba {
        if self == Orient::default() || src.data.is_empty() {
            return src;
        }
        let (sw, sh) = (src.w as isize, src.h as isize);
        // Where the first pixel comes from, and how far to move for the next one and next row.
        let (x0, y0, right, down) = match self.turn % 4 {
            0 => (0, 0, (1, 0), (0, 1)),
            1 => (0, sh - 1, (0, -1), (1, 0)),
            2 => (sw - 1, sh - 1, (-1, 0), (0, -1)),
            _ => (sw - 1, 0, (0, 1), (-1, 0)),
        };
        let mirror = |x: isize| if self.flip { sw - 1 - x } else { x };
        let sign = if self.flip { -1 } else { 1 };
        let start = y0 * sw + mirror(x0);
        let step = right.1 * sw + right.0 * sign;
        let line = down.1 * sw + down.0 * sign;
        let (w, h) = self.size(src.w, src.h);
        let mut data = Vec::with_capacity(src.data.len());
        for y in 0..h as isize {
            let mut at = start + y * line;
            for _ in 0..w {
                let i = at as usize * 4;
                data.extend_from_slice(&src.data[i..i + 4]);
                at += step;
            }
        }
        Rgba { w, h, data }
    }
}

/// Light and color, each from -100 to 100 with 0 leaving the picture alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Adjust {
    pub light: f32,
    pub contrast: f32,
    pub color: f32,
    pub warmth: f32,
}

impl Adjust {
    fn curves(&self) -> [[u8; 256]; 3] {
        let gain = 2f32.powf(self.light / 100.0);
        let contrast = if self.contrast >= 0.0 {
            1.0 + self.contrast / 100.0 * 1.2
        } else {
            1.0 + self.contrast / 100.0 * 0.7
        };
        let warm = self.warmth / 100.0 * 0.22;
        [1.0 + warm, 1.0, 1.0 - warm].map(|tint| {
            std::array::from_fn(|v| {
                // Exposure and warmth act on light itself, contrast on what the eye sees.
                let linear = (v as f32 / 255.0).powf(2.2) * gain * tint;
                let seen = linear.powf(1.0 / 2.2);
                (((seen - 0.5) * contrast + 0.5) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8
            })
        })
    }

    pub(crate) fn apply(&self, picture: &mut Rgba) {
        if *self == Adjust::default() {
            return;
        }
        let [r, g, b] = self.curves();
        // Fixed point, 1024 = unchanged color, 0 = gray.
        let keep = ((1.0 + self.color / 100.0) * 1024.0).round() as i32;
        let work = |part: &mut [u8]| {
            for p in part.as_chunks_mut::<4>().0.iter_mut() {
                let c = [
                    i32::from(r[p[0] as usize]),
                    i32::from(g[p[1] as usize]),
                    i32::from(b[p[2] as usize]),
                ];
                let gray = (c[0] * 218 + c[1] * 732 + c[2] * 74) >> 10;
                for (d, v) in p.iter_mut().zip(c) {
                    *d = (gray + (((v - gray) * keep) >> 10)).clamp(0, 255) as u8;
                }
            }
        };
        // Four strips at once, so the picture keeps up with the sliders.
        let strip = (picture.data.len() / 4).next_multiple_of(4).max(1 << 18);
        std::thread::scope(|scope| {
            for part in picture.data.chunks_mut(strip) {
                scope.spawn(|| work(part));
            }
        });
    }
}

/// A part of the picture, as fractions of its upright size: left, top, width, height.
pub(crate) type Rect = [f32; 4];
pub(crate) const WHOLE: Rect = [0.0, 0.0, 1.0, 1.0];

/// Everything done to one picture that hasn't been saved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Edits {
    pub orient: Orient,
    pub crop: Rect,
    pub adjust: Adjust,
}

impl Default for Edits {
    fn default() -> Self {
        Edits {
            orient: Orient::default(),
            crop: WHOLE,
            adjust: Adjust::default(),
        }
    }
}

impl Edits {
    pub(crate) fn is_none(&self) -> bool {
        *self == Edits::default()
    }

    /// Whether the edits only turn or mirror the picture.
    pub(crate) fn only_turns(&self) -> bool {
        self.crop == WHOLE && self.adjust == Adjust::default()
    }

    /// Turns or mirrors the picture further, taking the crop with it.
    pub(crate) fn turn(&mut self, by: Orient) {
        self.orient = self.orient.then(by);
        let [mut x, mut y, mut w, mut h] = self.crop;
        if by.flip {
            x = 1.0 - x - w;
        }
        for _ in 0..by.turn % 4 {
            (x, y, w, h) = (1.0 - y - h, x, h, w);
        }
        self.crop = [x, y, w, h];
    }

    pub(crate) fn apply(&self, picture: Rgba) -> Rgba {
        let mut out = crop(self.orient.apply(picture), self.crop);
        self.adjust.apply(&mut out);
        out
    }

    /// The size a `w` by `h` picture has after these edits.
    pub(crate) fn size(&self, w: u32, h: u32) -> (u32, u32) {
        let (w, h) = self.orient.size(w, h);
        let (_, _, w, h) = crop_pixels(w, h, self.crop);
        (w, h)
    }
}

/// Which edges of the crop a drag moves: -1 the left or top, 1 the right or bottom, 0 neither.
/// `(0, 0)` moves the whole crop.
pub(crate) type Grip = (i8, i8);

/// The crop after dragging `grip` by `(dx, dy)` (fractions of the picture). `ratio` keeps the
/// crop's width to height, also in fractions; `min` is the smallest side.
pub(crate) fn drag_crop(
    [x, y, w, h]: Rect,
    (gx, gy): Grip,
    (dx, dy): (f32, f32),
    ratio: Option<f32>,
    min: (f32, f32),
) -> Rect {
    if (gx, gy) == (0, 0) {
        let at = |from: f32, by: f32, size: f32| (from + by).clamp(0.0, (1.0 - size).max(0.0));
        return [at(x, dx, w), at(y, dy, h), w, h];
    }
    let (min_w, min_h) = (min.0.min(1.0), min.1.min(1.0));
    let Some(ratio) = ratio else {
        let side = |from: f32, size: f32, grip: i8, by: f32, min: f32| match grip {
            -1 => {
                let end = from + size;
                let start = (from + by).clamp(0.0, (end - min).max(0.0));
                (start, end - start)
            }
            1 => (from, (size + by).clamp(min.min(1.0 - from), 1.0 - from)),
            _ => (from, size),
        };
        let ((x, w), (y, h)) = (side(x, w, gx, dx, min_w), side(y, h, gy, dy, min_h));
        return [x, y, w, h];
    };
    let (want_w, want_h) = (w + f32::from(gx) * dx, h + f32::from(gy) * dy);
    let wanted = match (gx, gy) {
        (_, 0) => want_w,
        (0, _) => want_h * ratio,
        _ => want_w.max(want_h * ratio),
    };
    // How far the crop can grow away from the edge (or middle) that stays put.
    let room = |from: f32, size: f32, grip: i8| match grip {
        -1 => from + size,
        1 => 1.0 - from,
        _ => 2.0 * (from + size / 2.0).min(1.0 - from - size / 2.0),
    };
    let most = room(x, w, gx).min(room(y, h, gy) * ratio);
    let new_w = wanted.clamp(min_w.max(min_h * ratio).min(most), most);
    let new_h = new_w / ratio;
    let place = |from: f32, size: f32, new: f32, grip: i8| match grip {
        -1 => from + size - new,
        1 => from,
        _ => from + (size - new) / 2.0,
    };
    [
        place(x, w, new_w, gx).max(0.0),
        place(y, h, new_h, gy).max(0.0),
        new_w,
        new_h,
    ]
}

/// The largest centered crop with this ratio of fractions.
pub(crate) fn centered_crop(ratio: f32) -> Rect {
    let (w, h) = (ratio.min(1.0), (1.0 / ratio).min(1.0));
    [(1.0 - w) / 2.0, (1.0 - h) / 2.0, w, h]
}

fn crop_pixels(w: u32, h: u32, [x, y, cw, ch]: Rect) -> (u32, u32, u32, u32) {
    let edge = |f: f32, size: u32| (f64::from(f) * f64::from(size)).round() as u32;
    let (left, top) = (
        edge(x, w).min(w.saturating_sub(1)),
        edge(y, h).min(h.saturating_sub(1)),
    );
    let (right, bottom) = (
        edge(x + cw, w).clamp(left + 1, w.max(left + 1)),
        edge(y + ch, h).clamp(top + 1, h.max(top + 1)),
    );
    (left, top, right - left, bottom - top)
}

fn crop(src: Rgba, rect: Rect) -> Rgba {
    if rect == WHOLE || src.data.is_empty() {
        return src;
    }
    let (x, y, w, h) = crop_pixels(src.w, src.h, rect);
    let mut data = Vec::with_capacity(w as usize * h as usize * 4);
    for row in y..y + h {
        let at = (row as usize * src.w as usize + x as usize) * 4;
        data.extend_from_slice(&src.data[at..at + w as usize * 4]);
    }
    Rgba { w, h, data }
}

/// A smaller copy by averaging, for the pictures WIC's scaler can't reach: GIF canvases, and
/// previews in a small window.
pub(crate) fn shrink((sw, sh): (u32, u32), data: &[u8], w: u32, h: u32) -> Rgba {
    let (sw, sh) = (sw as usize, sh as usize);
    let mut out = Vec::with_capacity(w as usize * h as usize * 4);
    let span = |i: usize, n: usize, size: usize| {
        let from = i * size / n;
        (from, ((i + 1) * size / n).max(from + 1))
    };
    for y in 0..h as usize {
        let (y0, y1) = span(y, h as usize, sh);
        for x in 0..w as usize {
            let (x0, x1) = span(x, w as usize, sw);
            let (mut sum, mut alpha) = ([0u32; 3], 0u32);
            for row in y0..y1 {
                for p in data[(row * sw + x0) * 4..(row * sw + x1) * 4]
                    .as_chunks::<4>()
                    .0
                    .iter()
                {
                    let a = u32::from(p[3]);
                    for (s, c) in sum.iter_mut().zip(p) {
                        *s += u32::from(*c) * a / 255;
                    }
                    alpha += a;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let color = |s: u32| (s * 255).checked_div(alpha).unwrap_or(0).min(255) as u8;
            out.extend([
                color(sum[0]),
                color(sum[1]),
                color(sum[2]),
                (alpha / n) as u8,
            ]);
        }
    }
    Rgba { w, h, data: out }
}

/// A copy of a JPEG file with its orientation tag set to `tag`, or `None` when the file isn't
/// one this understands. The compressed picture is copied byte for byte.
pub(crate) fn jpeg_with_orientation(jpeg: &[u8], tag: u16) -> Option<Vec<u8>> {
    if jpeg.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    let mut at = 2;
    let mut insert = 2;
    loop {
        let head = jpeg.get(at..at + 4)?;
        if head[0] != 0xff {
            return None;
        }
        let marker = head[1];
        // The picture data starts here, so there is no Exif block: add one.
        if marker == 0xda || marker == 0xd9 {
            break;
        }
        let len = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let body = jpeg.get(at + 4..at + 2 + len)?;
        if marker == 0xe1 && body.starts_with(b"Exif\0\0") {
            let tiff = tiff_with_orientation(&body[6..], tag)?;
            return splice(jpeg, at, at + 2 + len, &tiff);
        }
        at += 2 + len;
        if marker == 0xe0 {
            insert = at;
        }
    }
    let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01".to_vec();
    tiff.extend(tag.to_be_bytes());
    tiff.extend([0; 6]);
    splice(jpeg, insert, insert, &tiff)
}

/// `jpeg` with the bytes from `from` to `to` replaced by an Exif segment holding `tiff`.
fn splice(jpeg: &[u8], from: usize, to: usize, tiff: &[u8]) -> Option<Vec<u8>> {
    let len = u16::try_from(tiff.len() + 8).ok()?;
    let mut out = Vec::with_capacity(jpeg.len() + tiff.len() + 10);
    out.extend_from_slice(&jpeg[..from]);
    out.extend([0xff, 0xe1]);
    out.extend(len.to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(tiff);
    out.extend_from_slice(&jpeg[to..]);
    Some(out)
}

fn tiff_with_orientation(tiff: &[u8], tag: u16) -> Option<Vec<u8>> {
    let little = match tiff.get(..4)? {
        b"II\x2a\0" => true,
        b"MM\0\x2a" => false,
        _ => return None,
    };
    let get16 = |at: usize| {
        let b: [u8; 2] = tiff.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    };
    let put16 = |v: u16| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let put32 = |v: u32| {
        if little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    };
    let b: [u8; 4] = tiff.get(4..8)?.try_into().ok()?;
    let ifd = if little {
        u32::from_le_bytes(b)
    } else {
        u32::from_be_bytes(b)
    } as usize;
    let count = usize::from(get16(ifd)?);
    let entries = tiff.get(ifd + 2..ifd + 2 + count * 12)?;
    let mut entry = Vec::with_capacity(12);
    entry.extend(put16(0x0112));
    entry.extend(put16(3));
    entry.extend(put32(1));
    entry.extend(put16(tag));
    entry.extend([0, 0]);
    let mut out = tiff.to_vec();
    if let Some(i) = (0..count).find(|i| get16(ifd + 2 + i * 12) == Some(0x0112)) {
        let at = ifd + 2 + i * 12;
        out[at..at + 12].copy_from_slice(&entry);
        return Some(out);
    }
    // No tag yet: write the directory again at the end with it added, in tag order. Everything
    // else in the block keeps its place, so the offsets pointing at it stay right.
    let next = tiff.get(ifd + 2 + count * 12..ifd + 6 + count * 12)?;
    let before = (0..count)
        .take_while(|i| get16(ifd + 2 + i * 12).is_some_and(|t| t < 0x0112))
        .count();
    if out.len() % 2 == 1 {
        out.push(0);
    }
    let moved = u32::try_from(out.len()).ok()?;
    out[4..8].copy_from_slice(&put32(moved));
    out.extend(put16(u16::try_from(count + 1).ok()?));
    out.extend_from_slice(&entries[..before * 12]);
    out.extend(entry);
    out.extend_from_slice(&entries[before * 12..]);
    out.extend_from_slice(next);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture whose pixels are numbered 0, 1, 2… in the red channel.
    fn numbered(w: u32, h: u32) -> Rgba {
        let data = (0..w * h).flat_map(|i| [i as u8, 0, 0, 255]).collect();
        Rgba { w, h, data }
    }

    fn reds(p: &Rgba) -> Vec<u8> {
        p.data.chunks(4).map(|c| c[0]).collect()
    }

    #[test]
    fn turns_and_mirrors() {
        // 0 1 2
        // 3 4 5
        let p = numbered(3, 2);
        let right = Orient::RIGHT.apply(p.clone());
        assert_eq!((right.w, right.h), (2, 3));
        assert_eq!(reds(&right), [3, 0, 4, 1, 5, 2]);
        assert_eq!(reds(&Orient::LEFT.apply(p.clone())), [2, 5, 1, 4, 0, 3]);
        assert_eq!(reds(&Orient::MIRROR.apply(p.clone())), [2, 1, 0, 5, 4, 3]);
        let half = Orient {
            flip: false,
            turn: 2,
        };
        assert_eq!(reds(&half.apply(p)), [5, 4, 3, 2, 1, 0]);
    }

    #[test]
    fn combining_ways_equals_doing_one_after_the_other() {
        let all: Vec<Orient> = (1..=8).map(Orient::from_exif).collect();
        for (tag, a) in (1..).zip(&all) {
            assert_eq!(a.exif(), tag);
            for b in &all {
                let p = numbered(3, 2);
                assert_eq!(a.then(*b).apply(p.clone()), b.apply(a.apply(p)));
            }
        }
    }

    #[test]
    fn the_crop_turns_with_the_picture() {
        for by in [Orient::RIGHT, Orient::LEFT, Orient::MIRROR] {
            let mut e = Edits {
                crop: [0.25, 0.5, 0.5, 0.5],
                ..Edits::default()
            };
            let p = numbered(4, 2);
            let cropped = e.apply(p.clone());
            assert_eq!(reds(&cropped), [5, 6]);
            e.turn(by);
            assert_eq!(e.apply(p.clone()), by.apply(cropped));
            assert_eq!(e.size(4, 2), by.size(2, 1));
        }
    }

    #[test]
    fn dragging_the_crop_stays_inside_and_keeps_its_shape() {
        let min = (0.1, 0.1);
        let start = [0.2, 0.2, 0.4, 0.4];
        let near = |a: Rect, b: Rect| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        let free = |grip, by| drag_crop(start, grip, by, None, min);
        assert!(near(free((0, 0), (9.0, -9.0)), [0.6, 0.0, 0.4, 0.4]));
        assert!(near(free((-1, 0), (-0.1, 5.0)), [0.1, 0.2, 0.5, 0.4]));
        assert!(near(free((1, 1), (9.0, 9.0)), [0.2, 0.2, 0.8, 0.8]));
        assert!(near(free((-1, -1), (9.0, 9.0)), [0.5, 0.5, 0.1, 0.1]));
        for gx in -1..=1i8 {
            for gy in -1..=1i8 {
                for by in [(-9.0, -9.0), (0.07, -0.02), (9.0, 9.0)] {
                    let [x, y, w, h] = drag_crop(start, (gx, gy), by, Some(1.0), min);
                    assert!((w - h).abs() < 1e-5 && w > 0.099, "{gx} {gy} {by:?}");
                    assert!(x > -1e-5 && y > -1e-5 && x + w < 1.00001 && y + h < 1.00001);
                }
            }
        }
        assert!(near(centered_crop(0.5), [0.25, 0.0, 0.5, 1.0]));
        assert!(near(centered_crop(2.0), [0.0, 0.25, 1.0, 0.5]));
    }

    #[test]
    fn adjustments_leave_gray_gray_and_zero_changes_nothing() {
        let gray = Rgba {
            w: 1,
            h: 1,
            data: vec![120, 120, 120, 77],
        };
        let with = |a: Adjust| {
            let mut p = gray.clone();
            a.apply(&mut p);
            p.data
        };
        assert_eq!(with(Adjust::default()), gray.data);
        let brighter = with(Adjust {
            light: 50.0,
            ..Adjust::default()
        });
        assert!(brighter[0] > 120 && brighter[0] == brighter[2] && brighter[3] == 77);
        let warm = with(Adjust {
            warmth: 60.0,
            ..Adjust::default()
        });
        assert!(warm[0] > warm[1] && warm[1] > warm[2]);
        let mut red = Rgba {
            w: 1,
            h: 1,
            data: vec![200, 20, 20, 255],
        };
        Adjust {
            color: -100.0,
            ..Adjust::default()
        }
        .apply(&mut red);
        assert_eq!(red.data[0], red.data[1]);
        assert_eq!(red.data[1], red.data[2]);
    }

    #[test]
    fn shrinking_averages() {
        let data = [[0, 0, 0, 255], [200, 100, 50, 255]].concat();
        let p = shrink((2, 1), &data, 1, 1);
        assert_eq!(p.data, [100, 50, 25, 255]);
    }

    fn orientation(jpeg: &[u8]) -> Option<u16> {
        let at = jpeg.windows(6).position(|w| w == b"Exif\0\0")? + 6;
        let t = &jpeg[at..];
        let little = t[0] == b'I';
        let n16 = |a: usize| {
            let b = [t[a], t[a + 1]];
            if little {
                u16::from_le_bytes(b)
            } else {
                u16::from_be_bytes(b)
            }
        };
        let ifd = if little {
            u32::from_le_bytes(t[4..8].try_into().unwrap())
        } else {
            u32::from_be_bytes(t[4..8].try_into().unwrap())
        } as usize;
        (0..n16(ifd) as usize)
            .map(|i| ifd + 2 + i * 12)
            .find(|e| n16(*e) == 0x0112)
            .map(|e| n16(e + 8))
    }

    #[test]
    fn writes_the_orientation_tag_into_any_jpeg() {
        let tail = b"\xff\xda\0\x02picture\xff\xd9";
        // No Exif at all, after a JFIF header.
        let plain = [&b"\xff\xd8\xff\xe0\0\x04ab"[..], tail].concat();
        let out = jpeg_with_orientation(&plain, 6).unwrap();
        assert_eq!(orientation(&out), Some(6));
        assert!(out.starts_with(b"\xff\xd8\xff\xe0\0\x04ab\xff\xe1") && out.ends_with(tail));
        // It has the tag now: change it in place.
        let again = jpeg_with_orientation(&out, 3).unwrap();
        assert_eq!((orientation(&again), again.len()), (Some(3), out.len()));
        // Exif without the tag, little-endian, with one entry before and one after.
        let mut tiff = b"II\x2a\0\x08\0\0\0\x02\0".to_vec();
        tiff.extend(b"\x0f\x01\x02\0\x01\0\0\0A\0\0\0");
        tiff.extend(b"\x69\x87\x04\0\x01\0\0\0\x99\0\0\0");
        tiff.extend([7, 0, 0, 0]);
        let mut with = vec![0xff, 0xd8, 0xff, 0xe1];
        with.extend((tiff.len() as u16 + 8).to_be_bytes());
        with.extend(b"Exif\0\0");
        with.extend(&tiff);
        with.extend(tail);
        let out = jpeg_with_orientation(&with, 8).unwrap();
        assert_eq!(orientation(&out), Some(8));
        assert!(out.ends_with(tail));
        assert!(jpeg_with_orientation(b"not a jpeg", 1).is_none());
        assert!(jpeg_with_orientation(b"\xff\xd8\xff\xe1\xff", 1).is_none());
    }
}
