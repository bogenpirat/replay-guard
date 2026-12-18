//! Renders the tray icons to PNG: `cargo run --example render_icons -- [out dir] [--preview]`.
//!
//! Writes one 64 px PNG per variant (default dir `docs/icons`, used by the README). With
//! `--preview` it also writes `preview.png`: every variant at real tray sizes on a dark and
//! a light taskbar, magnified.

use std::path::{Path, PathBuf};

use replay_guard::guard::Status;
use replay_guard::icon::{IconSpec, render};

const VARIANTS: [(&str, Status, bool); 7] = [
    ("on", Status::On, false),
    ("waiting", Status::WaitingToRestore, false),
    ("off", Status::OffByUser, false),
    ("paused", Status::Paused, false),
    ("unknown", Status::Unknown, false),
    ("on-fallback", Status::On, true),
    ("waiting-fallback", Status::WaitingToRestore, true),
];
const PREVIEW_SIZES: [u32; 3] = [16, 24, 32];
const BACKGROUNDS: [[u8; 3]; 2] = [[0x20, 0x20, 0x20], [0xf3, 0xf3, 0xf3]];
const ZOOM: u32 = 5;
const CELL: u32 = 32 * ZOOM + 12;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let preview = args.iter().any(|a| a == "--preview");
    let out = PathBuf::from(args.iter().find(|a| *a != "--preview").map_or("docs/icons", String::as_str));
    std::fs::create_dir_all(&out).expect("create output dir");
    for (name, status, hotkey_fallback) in VARIANTS {
        let size = 64;
        let rgba = render(IconSpec { status, hotkey_fallback }, size);
        write_png(&out.join(format!("{name}.png")), size, size, &rgba);
    }
    if preview {
        write_preview(&out.join("preview.png"));
    }
    println!("wrote icons to {}", out.display());
}

fn write_preview(path: &Path) {
    let columns = (PREVIEW_SIZES.len() * BACKGROUNDS.len()) as u32;
    let (width, height) = (columns * CELL, VARIANTS.len() as u32 * CELL);
    let mut sheet = vec![255u8; (width * height * 4) as usize];
    for (row, (_, status, hotkey_fallback)) in VARIANTS.into_iter().enumerate() {
        for (b, background) in BACKGROUNDS.iter().enumerate() {
            for (s, &size) in PREVIEW_SIZES.iter().enumerate() {
                let icon = render(IconSpec { status, hotkey_fallback }, size);
                let column = (b * PREVIEW_SIZES.len() + s) as u32;
                let (x0, y0) = (column * CELL, row as u32 * CELL);
                for y in 0..CELL {
                    for x in 0..CELL {
                        let (ix, iy) = ((x / ZOOM) as i64 - 1, (y / ZOOM) as i64 - 1);
                        let mut rgb = *background;
                        if (0..size as i64).contains(&ix) && (0..size as i64).contains(&iy) {
                            let i = ((iy as u32 * size + ix as u32) * 4) as usize;
                            let alpha = f32::from(icon[i + 3]) / 255.0;
                            for c in 0..3 {
                                rgb[c] = (f32::from(icon[i + c]) * alpha
                                    + f32::from(background[c]) * (1.0 - alpha))
                                    .round() as u8;
                            }
                        }
                        let o = (((y0 + y) * width + x0 + x) * 4) as usize;
                        sheet[o..o + 3].copy_from_slice(&rgb);
                    }
                }
            }
        }
    }
    write_png(path, width, height, &sheet);
}

/// Minimal PNG writer: 8-bit RGBA, uncompressed deflate blocks.
fn write_png(path: &Path, width: u32, height: u32, rgba: &[u8]) {
    let mut raw = Vec::with_capacity(rgba.len() + height as usize);
    for row in rgba.chunks((width * 4) as usize) {
        raw.push(0); // filter: none
        raw.extend_from_slice(row);
    }
    let mut zlib = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        zlib.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        zlib.extend(len.to_le_bytes());
        zlib.extend((!len).to_le_bytes());
        zlib.extend_from_slice(block);
    }
    zlib.extend(adler32(&raw).to_be_bytes());

    let mut ihdr = Vec::new();
    ihdr.extend(width.to_be_bytes());
    ihdr.extend(height.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]); // 8-bit, RGBA, deflate, no filter, no interlace

    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", &ihdr), (b"IDAT", &zlib), (b"IEND", &Vec::new())] {
        png.extend((data.len() as u32).to_be_bytes());
        let start = png.len();
        png.extend_from_slice(kind);
        png.extend_from_slice(data);
        let crc = crc32(&png[start..]);
        png.extend(crc.to_be_bytes());
    }
    std::fs::write(path, png).expect("write png");
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xedb8_8320 } else { crc >> 1 };
        }
    }
    !crc
}
