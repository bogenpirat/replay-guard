//! Draws the tray icons in code, at whatever size the system asks for.
//!
//! Every icon is a clockwise "replay" ring arrow. Its colour and centre show the status;
//! a yellow badge in the corner means the NVIDIA API is unavailable and the hotkey
//! fallback is in use. Shapes are point-in-shape tests in unit coordinates
//! (0..1, y down), averaged over 4×4 samples per pixel for anti-aliasing.

use std::f32::consts::PI;

use crate::guard::Status;

type Rgb = [u8; 3];

const GREEN: Rgb = [0x2e, 0xa0, 0x43];
const ORANGE: Rgb = [0xf0, 0x88, 0x3e];
const GREY: Rgb = [0x8b, 0x94, 0x9e];
const BADGE: Rgb = [0xff, 0xd3, 0x3d];
const BADGE_MARK: Rgb = [0x1f, 0x23, 0x28];

const CENTER: (f32, f32) = (0.5, 0.5);
const RING_RADIUS: f32 = 0.35;
const RING_WIDTH: f32 = 0.12;
/// The ring is open between these angles (screen coordinates, clockwise from +x).
const GAP: (f32, f32) = (-0.5 * PI, -0.22 * PI);
const BADGE_CENTER: (f32, f32) = (0.79, 0.79);
const BADGE_RADIUS: f32 = 0.21;
/// Transparent margin around the badge, so it stands apart on any taskbar colour.
const BADGE_CLEARANCE: f32 = 0.27;
/// With a badge, the glyph shrinks towards the top-left so the badge only notches it.
const BADGED_GLYPH_CENTER: (f32, f32) = (0.43, 0.43);
const BADGED_GLYPH_SCALE: f32 = 0.84;

const SAMPLES: u32 = 4;

/// What one icon shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IconSpec {
    pub status: Status,
    /// The NVIDIA API is known to be broken, so restores use the hotkey.
    pub hotkey_fallback: bool,
}

/// Straight (non-premultiplied) RGBA pixels, `size × size`, row by row.
pub fn render(spec: IconSpec, size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            rgba.extend(render_pixel(spec, px, py, size));
        }
    }
    rgba
}

fn render_pixel(spec: IconSpec, px: u32, py: u32, size: u32) -> [u8; 4] {
    let mut sum = [0f32; 4];
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / size as f32;
            let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / size as f32;
            if let Some(rgb) = color_at(spec, x, y) {
                for (channel, value) in sum.iter_mut().zip(rgb) {
                    *channel += f32::from(value);
                }
                sum[3] += 255.0;
            }
        }
    }
    let covered = sum[3] / 255.0;
    if covered == 0.0 {
        return [0; 4];
    }
    let samples = (SAMPLES * SAMPLES) as f32;
    [
        (sum[0] / covered).round() as u8,
        (sum[1] / covered).round() as u8,
        (sum[2] / covered).round() as u8,
        (sum[3] / samples).round() as u8,
    ]
}

/// Colour of the topmost shape at a point, or `None` where the icon is transparent.
fn color_at(spec: IconSpec, x: f32, y: f32) -> Option<Rgb> {
    if spec.hotkey_fallback {
        let d = distance((x, y), BADGE_CENTER);
        if d <= BADGE_RADIUS {
            return Some(if in_exclamation_mark(x, y) { BADGE_MARK } else { BADGE });
        }
        if d <= BADGE_CLEARANCE {
            return None;
        }
    }
    let (x, y) = if spec.hotkey_fallback {
        (
            (x - BADGED_GLYPH_CENTER.0) / BADGED_GLYPH_SCALE + CENTER.0,
            (y - BADGED_GLYPH_CENTER.1) / BADGED_GLYPH_SCALE + CENTER.1,
        )
    } else {
        (x, y)
    };
    let color = status_color(spec.status);
    (in_ring_arrow(x, y) || in_center_mark(spec.status, x, y)).then_some(color)
}

fn status_color(status: Status) -> Rgb {
    match status {
        Status::On => GREEN,
        Status::WaitingToRestore => ORANGE,
        Status::OffByUser | Status::Paused | Status::Unknown => GREY,
    }
}

fn in_ring_arrow(x: f32, y: f32) -> bool {
    let d = distance((x, y), CENTER);
    let angle = (y - CENTER.1).atan2(x - CENTER.0);
    let in_ring = (d - RING_RADIUS).abs() <= RING_WIDTH / 2.0 && !(GAP.0 < angle && angle < GAP.1);
    in_ring || in_arrowhead(x, y)
}

/// Arrowhead at the top end of the ring, pointing clockwise (to the right).
fn in_arrowhead(x: f32, y: f32) -> bool {
    let top = (CENTER.0, CENTER.1 - RING_RADIUS);
    let half_base = 0.17;
    let length = 0.2;
    in_triangle(
        (x, y),
        (top.0 + length, top.1),
        (top.0 - 0.02, top.1 - half_base),
        (top.0 - 0.02, top.1 + half_base),
    )
}

fn in_center_mark(status: Status, x: f32, y: f32) -> bool {
    let d = distance((x, y), CENTER);
    match status {
        // Recording: solid dot.
        Status::On => d <= 0.15,
        // Off: hollow dot.
        Status::WaitingToRestore | Status::OffByUser => (d - 0.12).abs() <= 0.045,
        // Paused: two bars.
        Status::Paused => {
            let in_bar = |left: f32| (left..=left + 0.09).contains(&x);
            (0.38..=0.62).contains(&y) && (in_bar(0.39) || in_bar(0.52))
        }
        // Unknown: small dot.
        Status::Unknown => d <= 0.07,
    }
}

fn in_exclamation_mark(x: f32, y: f32) -> bool {
    let (cx, cy) = BADGE_CENTER;
    let half_width = 0.035;
    let in_stem = (x - cx).abs() <= half_width && (cy - 0.13..=cy + 0.03).contains(&y);
    let in_dot = distance((x, y), (cx, cy + 0.1)) <= 0.04;
    in_stem || in_dot
}

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let side = |p1: (f32, f32), p2: (f32, f32)| (p.0 - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (p.1 - p2.1);
    let (d1, d2, d3) = (side(a, b), side(b, c), side(c, a));
    let has_negative = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let has_positive = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(has_negative && has_positive)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Status; 5] = [
        Status::Unknown,
        Status::On,
        Status::OffByUser,
        Status::WaitingToRestore,
        Status::Paused,
    ];

    fn pixel(rgba: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        rgba[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn renders_every_variant_at_tray_sizes() {
        for status in ALL {
            for hotkey_fallback in [false, true] {
                for size in [16, 20, 24, 32, 64] {
                    let rgba = render(IconSpec { status, hotkey_fallback }, size);
                    assert_eq!(rgba.len(), (size * size * 4) as usize);
                    assert!(rgba.chunks(4).any(|p| p[3] == 255), "{status:?} {size} has no solid pixel");
                }
            }
        }
    }

    #[test]
    fn corners_are_transparent() {
        let rgba = render(IconSpec { status: Status::On, hotkey_fallback: false }, 32);
        assert_eq!(pixel(&rgba, 32, 0, 0)[3], 0);
        assert_eq!(pixel(&rgba, 32, 31, 0)[3], 0);
    }

    #[test]
    fn status_sets_the_ring_colour() {
        let ring_left = |status| {
            let rgba = render(IconSpec { status, hotkey_fallback: false }, 64);
            let p = pixel(&rgba, 64, (64.0 * (0.5 - RING_RADIUS)) as u32, 32);
            [p[0], p[1], p[2]]
        };
        assert_eq!(ring_left(Status::On), GREEN);
        assert_eq!(ring_left(Status::WaitingToRestore), ORANGE);
        assert_eq!(ring_left(Status::Paused), GREY);
    }

    #[test]
    fn fallback_adds_the_badge() {
        let at_badge = |hotkey_fallback| {
            let rgba = render(IconSpec { status: Status::On, hotkey_fallback }, 64);
            // Left part of the badge, clear of the exclamation mark.
            pixel(&rgba, 64, (64.0 * (BADGE_CENTER.0 - 0.15)) as u32, (64.0 * BADGE_CENTER.1) as u32)
        };
        assert_eq!(at_badge(true), [BADGE[0], BADGE[1], BADGE[2], 255]);
        assert_ne!(&at_badge(false)[..3], &BADGE[..]);
    }
}
