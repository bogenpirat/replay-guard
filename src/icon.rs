//! Draws the tray icons in code, at whatever size the system asks for.
//!
//! Every icon is a clockwise "replay" ring arrow. Its colour and centre show the status.
//! Shapes are point-in-shape tests in unit coordinates
//! (0..1, y down), averaged over 4×4 samples per pixel for anti-aliasing.

use std::f32::consts::PI;

use crate::guard::Status;

type Rgb = [u8; 3];

const GREEN: Rgb = [0x2e, 0xa0, 0x43];
const ORANGE: Rgb = [0xf0, 0x88, 0x3e];
const GREY: Rgb = [0x8b, 0x94, 0x9e];

const CENTER: (f32, f32) = (0.5, 0.5);
const RING_RADIUS: f32 = 0.35;
const RING_WIDTH: f32 = 0.12;
/// The ring is open between these angles (screen coordinates, clockwise from +x).
const GAP: (f32, f32) = (-0.5 * PI, -0.22 * PI);

const SAMPLES: u32 = 4;

/// Straight (non-premultiplied) RGBA pixels, `size × size`, row by row.
pub fn render(status: Status, size: u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            rgba.extend(render_pixel(status, px, py, size));
        }
    }
    rgba
}

fn render_pixel(status: Status, px: u32, py: u32, size: u32) -> [u8; 4] {
    let mut sum = [0f32; 4];
    for sy in 0..SAMPLES {
        for sx in 0..SAMPLES {
            let x = (px as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / size as f32;
            let y = (py as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / size as f32;
            if let Some(rgb) = color_at(status, x, y) {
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
fn color_at(status: Status, x: f32, y: f32) -> Option<Rgb> {
    (in_ring_arrow(x, y) || in_center_mark(status, x, y)).then_some(status_color(status))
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

fn distance(a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let side = |p1: (f32, f32), p2: (f32, f32)| {
        (p.0 - p2.0) * (p1.1 - p2.1) - (p1.0 - p2.0) * (p.1 - p2.1)
    };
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
            for size in [16, 20, 24, 32, 64] {
                let rgba = render(status, size);
                assert_eq!(rgba.len(), (size * size * 4) as usize);
                assert!(
                    rgba.chunks(4).any(|p| p[3] == 255),
                    "{status:?} {size} has no solid pixel"
                );
            }
        }
    }

    #[test]
    fn corners_are_transparent() {
        let rgba = render(Status::On, 32);
        assert_eq!(pixel(&rgba, 32, 0, 0)[3], 0);
        assert_eq!(pixel(&rgba, 32, 31, 0)[3], 0);
    }

    #[test]
    fn status_sets_the_ring_colour() {
        let ring_left = |status| {
            let rgba = render(status, 64);
            let p = pixel(&rgba, 64, (64.0 * (0.5 - RING_RADIUS)) as u32, 32);
            [p[0], p[1], p[2]]
        };
        assert_eq!(ring_left(Status::On), GREEN);
        assert_eq!(ring_left(Status::WaitingToRestore), ORANGE);
        assert_eq!(ring_left(Status::Paused), GREY);
    }
}
