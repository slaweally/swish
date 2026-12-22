//! The Swish rabbit. The shapes are described once, in a unit square: the window draws them
//! with egui (and moves them), and the app icon is rasterised from the same description.
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, vec2};
use std::f32::consts::PI;

#[derive(Clone, Copy)]
pub struct Part {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    /// Clockwise tilt in radians.
    pub angle: f32,
    pub rgb: [u8; 3],
    pub outline: bool,
}

/// What the rabbit is doing right now.
#[derive(Clone, Copy)]
pub struct Pose {
    /// Ear tilt in degrees.
    pub ear: f32,
    /// 1 = eyes open, 0 = shut.
    pub eyes: f32,
    /// Moves the whole rabbit down (positive) or up (negative), in units of its own height.
    pub dy: f32,
    /// Draws the body and paws below the head.
    pub body: bool,
}

impl Default for Pose {
    fn default() -> Self {
        Pose {
            ear: 0.0,
            eyes: 1.0,
            dy: 0.0,
            body: false,
        }
    }
}

const FUR: [u8; 3] = [250, 250, 252];
const PINK: [u8; 3] = [247, 172, 188];
const EYE: [u8; 3] = [34, 40, 52];
const NOSE: [u8; 3] = [236, 120, 142];
const GREEN: [u8; 3] = [46, 194, 126];

fn part(cx: f32, cy: f32, rx: f32, ry: f32, angle: f32, rgb: [u8; 3], outline: bool) -> Part {
    Part {
        cx,
        cy,
        rx,
        ry,
        angle,
        rgb,
        outline,
    }
}

/// An ear standing on a base point and leaning by `angle` radians.
fn ear(base_x: f32, base_y: f32, angle: f32, out: &mut Vec<Part>, inner: bool) {
    let (rx, ry) = if inner { (0.04, 0.17) } else { (0.072, 0.22) };
    let reach = if inner { ry * 1.18 } else { ry };
    out.push(part(
        base_x + angle.sin() * reach,
        base_y - angle.cos() * reach,
        rx,
        ry,
        angle,
        if inner { PINK } else { FUR },
        !inner,
    ));
}

/// The shapes from back to front.
pub fn parts(p: &Pose) -> Vec<Part> {
    let mut v = Vec::with_capacity(12);
    let d = p.dy;
    if p.body {
        v.push(part(0.5, 0.92 + d, 0.23, 0.17, 0.0, FUR, true));
        v.push(part(0.37, 0.985 + d, 0.07, 0.045, 0.0, FUR, true));
        v.push(part(0.63, 0.985 + d, 0.07, 0.045, 0.0, FUR, true));
    }
    let wiggle = p.ear.to_radians();
    let (left, right) = (
        -8f32.to_radians() + wiggle,
        8f32.to_radians() + wiggle * 0.6,
    );
    ear(0.40, 0.50 + d, left, &mut v, false);
    ear(0.60, 0.50 + d, right, &mut v, false);
    ear(0.40, 0.50 + d, left, &mut v, true);
    ear(0.60, 0.50 + d, right, &mut v, true);
    v.push(part(0.5, 0.64 + d, 0.27, 0.235, 0.0, FUR, true));
    let open = p.eyes.clamp(0.0, 1.0);
    for x in [0.41, 0.59] {
        v.push(part(
            x,
            0.62 + d,
            0.032,
            (0.037 * open).max(0.006),
            0.0,
            EYE,
            false,
        ));
    }
    v.push(part(0.5, 0.695 + d, 0.028, 0.02, 0.0, NOSE, false));
    v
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

/// Draws the rabbit into the largest square that fits in `rect`.
pub fn paint(painter: &egui::Painter, rect: Rect, pose: &Pose) {
    let s = rect.width().min(rect.height());
    let origin = rect.center() - vec2(s, s) / 2.0;
    let line = Stroke::new((s * 0.009).max(0.8), Color32::from_rgb(190, 198, 212));
    for p in parts(pose) {
        let stroke = if p.outline { line } else { Stroke::NONE };
        painter.add(Shape::convex_polygon(
            ellipse_points(&p, origin, s),
            Color32::from_rgb(p.rgb[0], p.rgb[1], p.rgb[2]),
            stroke,
        ));
    }
}

fn inside(p: &Part, u: f32, v: f32) -> bool {
    let (dx, dy) = (u - p.cx, v - p.cy);
    let (sin, cos) = p.angle.sin_cos();
    let (x, y) = (dx * cos + dy * sin, -dx * sin + dy * cos);
    (x / p.rx).powi(2) + (y / p.ry).powi(2) <= 1.0
}

/// The app icon: the rabbit's head on a green disc, as RGBA pixels (straight alpha).
pub fn icon_rgba(size: usize) -> Vec<u8> {
    const SS: usize = 3;
    let shapes = parts(&Pose::default());
    let mut out = vec![0u8; size * size * 4];
    for py in 0..size {
        for px in 0..size {
            let (mut r, mut g, mut b, mut a) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let u = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let v = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    // the rabbit sits slightly smaller and lower than the disc
                    let (ru, rv) = ((u - 0.5) / 0.9 + 0.5, (v - 0.56) / 0.9 + 0.5);
                    let rgb = shapes
                        .iter()
                        .rev()
                        .find(|p| inside(p, ru, rv))
                        .map(|p| p.rgb)
                        .or_else(|| ((u - 0.5).hypot(v - 0.5) <= 0.5).then_some(GREEN));
                    if let Some(c) = rgb {
                        r += c[0] as f32;
                        g += c[1] as f32;
                        b += c[2] as f32;
                        a += 1.0;
                    }
                }
            }
            if a > 0.0 {
                let i = (py * size + px) * 4;
                out[i] = (r / a) as u8;
                out[i + 1] = (g / a) as u8;
                out[i + 2] = (b / a) as u8;
                out[i + 3] = (a / (SS * SS) as f32 * 255.0) as u8;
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
    fn the_icon_has_a_green_disc_and_a_white_rabbit() {
        let n = 64;
        let px = icon_rgba(n);
        let at = |x: usize, y: usize| &px[(y * n + x) * 4..(y * n + x) * 4 + 4];
        assert_eq!(at(0, 0)[3], 0, "the corner is see-through");
        let green = at(8, 40);
        assert!(
            green[3] == 255 && green[1] > green[0],
            "disc is green: {green:?}"
        );
        let fur = at(32, 38);
        assert!(
            fur[3] == 255 && fur[0] > 230 && fur[1] > 230,
            "head is white: {fur:?}"
        );
    }

    #[test]
    fn closed_eyes_are_flatter_than_open_ones() {
        let eye = |open: f32| {
            parts(&Pose {
                eyes: open,
                ..Pose::default()
            })
            .iter()
            .filter(|p| p.rgb == EYE)
            .map(|p| p.ry)
            .sum::<f32>()
        };
        assert!(eye(0.0) < eye(1.0) / 4.0);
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
        let mut png_bytes = Vec::new();
        let mut enc = png::Encoder::new(&mut png_bytes, 256, 256);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&icon_rgba(256))
            .unwrap();
        std::fs::write("assets/swish.png", png_bytes).unwrap();
    }
}
