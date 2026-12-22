//! One-off artwork tool: removes the flat background of the mascot pictures and frames.
//!   cargo run --release --example cutout -- grey|white <in.png> <out.png> [scale_div [x y w h]]
//! It floods inwards from the picture edge through pixels that look like background, so the
//! cream fur inside the dark outline is never touched (a plain colour key would punch holes in it).
use std::collections::VecDeque;

fn load(path: &str) -> (usize, usize, Vec<[u8; 4]>) {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().unwrap();
    let mut buf = vec![0; r.output_buffer_size().unwrap()];
    let i = r.next_frame(&mut buf).unwrap();
    let n = match i.color_type {
        png::ColorType::Rgba => 4,
        png::ColorType::Rgb => 3,
        c => panic!("unsupported {c:?}"),
    };
    let px = buf[..i.buffer_size()]
        .chunks_exact(n)
        .map(|p| [p[0], p[1], p[2], if n == 4 { p[3] } else { 255 }])
        .collect();
    (i.width as usize, i.height as usize, px)
}

fn lumv(p: &[u8; 4]) -> f32 {
    0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32
}

fn is_bg(p: &[u8; 4], kind: &str, med: f32) -> bool {
    let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
    let (mx, mn) = (r.max(g).max(b), r.min(g).min(b));
    let lum = 0.299 * r + 0.587 * g + 0.114 * b;
    match kind {
        // textured grey wall: low colour, mid brightness (the white halo and the outline stop the flood)
        "grey" => mx - mn < 30.0 && lum > med - 70.0 && lum < med + 52.0,
        // green screen (30,187,55): near the key colour. Teal clothes differ in blue, so they stay.
        "green" => {
            let d = ((r - 30.0).powi(2) + (g - 187.0).powi(2) + (b - 55.0).powi(2)).sqrt();
            d < 62.0
        }
        // paper white: very bright, almost colourless (cream fur has a visible tint and is enclosed anyway)
        _ => mn > 226.0 && mx - mn < 22.0,
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (kind, src, dst) = (a[1].as_str(), &a[2], &a[3]);
    let div: usize = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1);
    let (w, h, mut px) = load(src);
    let rect: Option<(usize, usize, usize, usize)> = (a.len() >= 9).then(|| {
        (
            a[5].parse().unwrap(),
            a[6].parse().unwrap(),
            a[7].parse().unwrap(),
            a[8].parse().unwrap(),
        )
    });

    let mut border: Vec<f32> = vec![];
    for x in 0..w {
        for y in [0, h - 1] {
            let p = px[y * w + x];
            border.push(0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32);
        }
    }
    border.sort_by(|x, y| x.partial_cmp(y).unwrap());
    let med = border[border.len() / 2];

    let mut bg = vec![false; w * h];
    let mut q = VecDeque::new();
    let seed = |x: usize, y: usize, bg: &mut Vec<bool>, q: &mut VecDeque<usize>| {
        let i = y * w + x;
        if !bg[i] && is_bg(&px[i], kind, med) {
            bg[i] = true;
            q.push_back(i);
        }
    };
    for x in 0..w {
        seed(x, 0, &mut bg, &mut q);
        seed(x, h - 1, &mut bg, &mut q);
    }
    for y in 0..h {
        seed(0, y, &mut bg, &mut q);
        seed(w - 1, y, &mut bg, &mut q);
    }
    if kind == "green" {
        // the screen also shows through gaps (a hose loop): every key-coloured pixel is background
        for i in 0..w * h {
            bg[i] = is_bg(&px[i], kind, med);
        }
    }
    while let Some(i) = q.pop_front() {
        let (x, y) = (i % w, i / w);
        let mut go = |nx: usize, ny: usize| {
            let j = ny * w + nx;
            if !bg[j] && is_bg(&px[j], kind, med) {
                bg[j] = true;
                q.push_back(j);
            }
        };
        if x > 0 {
            go(x - 1, y)
        }
        if x + 1 < w {
            go(x + 1, y)
        }
        if y > 0 {
            go(x, y - 1)
        }
        if y + 1 < h {
            go(x, y + 1)
        }
    }

    // glow haze: grey pixels far from any dark outline are leftover wall under a glow or a smudge
    if kind == "grey" {
        let dark = |p: &[u8; 4]| {
            0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32 > 0.0 && lumv(p) < 105.0
        };
        let mut sat = vec![0u32; (w + 1) * (h + 1)]; // summed-area table of dark pixels
        for y in 0..h {
            let mut row = 0;
            for x in 0..w {
                row += (!bg[y * w + x] && dark(&px[y * w + x])) as u32;
                sat[(y + 1) * (w + 1) + x + 1] = sat[y * (w + 1) + x + 1] + row;
            }
        }
        let r = (w / 300).max(4);
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if bg[i] {
                    continue;
                }
                let p = &px[i];
                let (mx, mn) = (
                    p[0].max(p[1]).max(p[2]) as f32,
                    p[0].min(p[1]).min(p[2]) as f32,
                );
                let l = lumv(p);
                if mx - mn < 46.0 && l > med - 80.0 && l < med + 42.0 {
                    let (xa, xb, ya, yb) = (
                        x.saturating_sub(r),
                        (x + r + 1).min(w),
                        y.saturating_sub(r),
                        (y + r + 1).min(h),
                    );
                    let n = sat[yb * (w + 1) + xb] + sat[ya * (w + 1) + xa]
                        - sat[ya * (w + 1) + xb]
                        - sat[yb * (w + 1) + xa];
                    if n == 0 {
                        bg[i] = true;
                    }
                }
            }
        }
    }

    // drop noise: tiny specks, and (grey wall only) pieces that touch the picture edge
    let min_area = if kind == "grey" { (w * h) / 4000 } else { 0 };
    let mut comps: Vec<Vec<usize>> = vec![];
    let mut seen = vec![false; w * h];
    for s in 0..w * h {
        if bg[s] || seen[s] {
            continue;
        }
        let mut comp = vec![s];
        seen[s] = true;
        let mut k = 0;
        while k < comp.len() {
            let i = comp[k];
            k += 1;
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !bg[j] && !seen[j] {
                    seen[j] = true;
                    comp.push(j);
                }
            }
        }
        comps.push(comp);
    }
    let biggest = comps.iter().map(|c| c.len()).max().unwrap_or(0);
    for comp in comps {
        let on_edge = comp
            .iter()
            .any(|&i| i % w == 0 || i % w == w - 1 || i / w == 0 || i / w == h - 1);
        if comp.len() < min_area || (kind == "grey" && on_edge && comp.len() < biggest / 4) {
            for i in comp {
                bg[i] = true;
            }
        }
    }

    // green fringe: pixels next to the removed screen are a mix of art and green. Make them
    // more transparent the greener they are, and take the green out of what stays.
    if kind == "green" {
        let r = 7usize;
        let mut near = vec![false; w * h];
        for y in 0..h {
            for x in 0..w {
                if bg[y * w + x] {
                    for yy in y.saturating_sub(r)..(y + r + 1).min(h) {
                        for xx in x.saturating_sub(r)..(x + r + 1).min(w) {
                            near[yy * w + xx] = true;
                        }
                    }
                }
            }
        }
        for i in 0..w * h {
            if bg[i] {
                continue;
            }
            let p = px[i];
            let (rr, gg, bb) = (p[0] as f32, p[1] as f32, p[2] as f32);
            let gn = gg - rr.max(bb);
            if gn > 10.0 {
                let keep = if near[i] {
                    (1.0 - (gn - 10.0) / 62.0).clamp(0.0, 1.0)
                } else {
                    1.0
                };
                px[i][1] = (rr.max(bb) + (gg - rr.max(bb)) * 0.35) as u8;
                px[i][3] = (keep * 255.0) as u8;
            }
        }
    }

    // alpha with a 1 px soft edge
    let mut alpha: Vec<f32> = bg.iter().map(|&b| if b { 0.0 } else { 1.0 }).collect();
    let src_alpha = alpha.clone();
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if src_alpha[i] == 1.0 {
                let mut n = 0.0;
                for (dx, dy) in [(-1isize, 0isize), (1, 0), (0, -1), (0, 1)] {
                    n += src_alpha[(y as isize + dy) as usize * w + (x as isize + dx) as usize];
                }
                if n < 4.0 {
                    alpha[i] = 0.55 + 0.45 * n / 4.0;
                }
            }
        }
    }
    for i in 0..w * h {
        px[i][3] = ((alpha[i] * px[i][3] as f32 / 255.0) * 255.0) as u8;
    }

    if let Some((rx, ry, rw, rh)) = rect {
        for y in 0..h {
            for x in 0..w {
                if x < rx || y < ry || x >= rx + rw || y >= ry + rh {
                    px[y * w + x][3] = 0;
                }
            }
        }
    }

    // trim to the content, then shrink (box filter on premultiplied colour)
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if px[y * w + x][3] > 8 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x);
                y1 = y1.max(y);
            }
        }
    }
    let pad = 6;
    let (mut x0, mut y0) = (x0.saturating_sub(pad), y0.saturating_sub(pad));
    let (mut x1, mut y1) = ((x1 + pad).min(w - 1), (y1 + pad).min(h - 1));
    if let (Some((rx, ry, rw, rh)), true) = (rect, std::env::var_os("CUTOUT_FIXED").is_some()) {
        // animation frames: every frame must have the same size and position
        (x0, y0, x1, y1) = (rx, ry, rx + rw - 1, ry + rh - 1);
    }
    let (ow, oh) = ((x1 - x0 + 1) / div, (y1 - y0 + 1) / div);
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        for ox in 0..ow {
            let (mut r, mut g, mut b, mut al) = (0f32, 0f32, 0f32, 0f32);
            for dy in 0..div {
                for dx in 0..div {
                    let p = px[(y0 + oy * div + dy) * w + x0 + ox * div + dx];
                    let aa = p[3] as f32 / 255.0;
                    r += p[0] as f32 * aa;
                    g += p[1] as f32 * aa;
                    b += p[2] as f32 * aa;
                    al += aa;
                }
            }
            let o = (oy * ow + ox) * 4;
            if al > 0.0 {
                out[o] = (r / al) as u8;
                out[o + 1] = (g / al) as u8;
                out[o + 2] = (b / al) as u8;
                out[o + 3] = (al / (div * div) as f32 * 255.0) as u8;
            }
        }
    }
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(std::fs::File::create(dst).unwrap()),
        ow as u32,
        oh as u32,
    );
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::High);
    enc.write_header().unwrap().write_image_data(&out).unwrap();
    println!("{dst}: {ow}x{oh} (background median {med:.0})");
}
