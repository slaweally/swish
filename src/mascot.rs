//! The app icon (cut from the mascot picture) and the rabbit ears that sit on the drive rings.
#![allow(clippy::chunks_exact_to_as_chunks)] // plain pixel loops read better than as_chunks
use eframe::egui::{self, Color32, Pos2, Shape, Stroke, vec2};
use std::f32::consts::PI;

const ICON: &[u8] = include_bytes!("../assets/mascot/icon.png"); // 256 x 256, transparent corners

#[derive(Clone, Copy)]
struct Part {
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    /// Clockwise tilt in radians.
    angle: f32,
    rgb: [u8; 3],
    outline: bool,
}

const FUR: [u8; 3] = [250, 250, 252];
const PINK: [u8; 3] = [247, 172, 188];

/// An ear standing on a base point and leaning by `angle` radians.
fn ear(base_x: f32, base_y: f32, angle: f32, out: &mut Vec<Part>, inner: bool) {
    let (rx, ry) = if inner { (0.04, 0.17) } else { (0.072, 0.22) };
    let reach = if inner { ry * 1.18 } else { ry };
    out.push(Part {
        cx: base_x + angle.sin() * reach,
        cy: base_y - angle.cos() * reach,
        rx,
        ry,
        angle,
        rgb: if inner { PINK } else { FUR },
        outline: !inner,
    });
}

fn ellipse_points(p: &Part, origin: Pos2, s: f32) -> Vec<Pos2> {
    const N: usize = 28;
    let (sin, cos) = p.angle.sin_cos();
    (0..N)
        .map(|i| {
            let t = 2.0 * PI * i as f32 / N as f32;
            let (x, y) = (p.rx * t.cos(), p.ry * t.sin());
            origin + vec2(p.cx + x * cos - y * sin, p.cy + x * sin + y * cos) * s
        })
        .collect()
}

/// Two ears standing on `top`, for round gauges. `s` is the size of the rabbit they belong to.
pub fn paint_ears(painter: &egui::Painter, top: Pos2, s: f32, wiggle_deg: f32) {
    let origin = top - vec2(0.5, 0.5) * s; // the ear bases sit at (0.40 .. 0.60, 0.50) of the unit square
    let w = wiggle_deg.to_radians();
    let mut v = Vec::new();
    for inner in [false, true] {
        ear(0.40, 0.50, -10f32.to_radians() + w, &mut v, inner);
        ear(0.60, 0.50, 10f32.to_radians() + w * 0.6, &mut v, inner);
    }
    let line = Stroke::new((s * 0.012).max(0.8), Color32::from_rgb(190, 198, 212));
    for p in v {
        painter.add(Shape::convex_polygon(
            ellipse_points(&p, origin, s),
            Color32::from_rgb(p.rgb[0], p.rgb[1], p.rgb[2]),
            if p.outline { line } else { Stroke::NONE },
        ));
    }
}

/// The app icon at `size` x `size` as RGBA pixels (straight alpha): the mascot's head, shrunk
/// with a box filter so small sizes stay clean.
pub fn icon_rgba(size: usize) -> Vec<u8> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(ICON));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().expect("icon header");
    let mut buf = vec![0; r.output_buffer_size().expect("icon size")];
    let info = r.next_frame(&mut buf).expect("icon pixels");
    let src = info.width as usize;
    let mut out = vec![0u8; size * size * 4];
    for oy in 0..size {
        for ox in 0..size {
            let (x0, x1) = (
                ox * src / size,
                ((ox + 1) * src / size).max(ox * src / size + 1),
            );
            let (y0, y1) = (
                oy * src / size,
                ((oy + 1) * src / size).max(oy * src / size + 1),
            );
            let (mut r, mut g, mut b, mut a, mut n) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let p = &buf[(y * src + x) * 4..(y * src + x) * 4 + 4];
                    let al = p[3] as f32 / 255.0;
                    r += p[0] as f32 * al;
                    g += p[1] as f32 * al;
                    b += p[2] as f32 * al;
                    a += al;
                    n += 1.0;
                }
            }
            if a > 0.0 {
                let i = (oy * size + ox) * 4;
                out[i] = (r / a) as u8;
                out[i + 1] = (g / a) as u8;
                out[i + 2] = (b / a) as u8;
                out[i + 3] = (a / n * 255.0) as u8;
            }
        }
    }
    out
}

/// A Windows .ico with PNG pictures at the usual sizes.
#[cfg(test)]
pub fn ico_bytes() -> Vec<u8> {
    let sizes = [16usize, 24, 32, 48, 64, 128, 256];
    let pngs: Vec<Vec<u8>> = sizes
        .iter()
        .map(|&s| {
            let mut buf = Vec::new();
            let mut enc = png::Encoder::new(&mut buf, s as u32, s as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().expect("png header");
            w.write_image_data(&icon_rgba(s)).expect("png data");
            drop(w);
            buf
        })
        .collect();
    let mut out = vec![0, 0, 1, 0];
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len();
    for (s, png) in sizes.iter().zip(&pngs) {
        out.extend([
            if *s >= 256 { 0 } else { *s as u8 },
            if *s >= 256 { 0 } else { *s as u8 },
            0,
            0,
            1,
            0,
            32,
            0,
        ]);
        out.extend((png.len() as u32).to_le_bytes());
        out.extend((offset as u32).to_le_bytes());
        offset += png.len();
    }
    for png in pngs {
        out.extend(png);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_the_mascot_with_see_through_corners() {
        let n = 64;
        let px = icon_rgba(n);
        let at = |x: usize, y: usize| &px[(y * n + x) * 4..(y * n + x) * 4 + 4];
        assert_eq!(
            at(n - 1, n - 1)[3],
            0,
            "the bottom right corner is see-through"
        );
        let opaque = px.chunks_exact(4).filter(|p| p[3] == 255).count();
        assert!(opaque > n * n / 4, "most of the middle is solid");
        let fur = px
            .chunks_exact(4)
            .filter(|p| p[3] == 255 && p[0] > 220 && p[1] > 200)
            .count();
        assert!(fur > n * n / 10, "the cream fur is there");
    }

    #[test]
    fn the_ico_file_lists_every_picture() {
        let ico = ico_bytes();
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
        assert_eq!(u16::from_le_bytes([ico[4], ico[5]]), 7);
        let first = u32::from_le_bytes([ico[18], ico[19], ico[20], ico[21]]) as usize;
        assert_eq!(&ico[first..first + 4], &[0x89, b'P', b'N', b'G']);
    }

    /// Run once by hand to refresh the committed icon: `cargo test write_icon_file -- --ignored`
    #[test]
    #[ignore]
    fn write_icon_file() {
        std::fs::create_dir_all("assets").unwrap();
        std::fs::write("assets/swish.ico", ico_bytes()).unwrap();
    }
}
