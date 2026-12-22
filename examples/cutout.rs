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
        // (the white sticker halo around the art counts as background too)
        "grey" => {
            (mx - mn < 30.0 && lum > med - 70.0 && lum < med + 52.0)
                || (mn > 212.0 && mx - mn < 18.0)
        }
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
    let div: f32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(1.0);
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

    // Soft edges. A pixel next to the removed background is a mix of the picture and the
    // background: pixel = a * art + (1 - a) * background. Estimate the art colour from the solid
    // pixels around it and solve for a, so the edge is anti-aliased and carries no background tint.
    let mut alpha = vec![1.0f32; w * h];
    for i in 0..w * h {
        if bg[i] {
            alpha[i] = 0.0;
        }
    }
    let reach = 3isize;
    let at = |x: isize, y: isize| -> Option<usize> {
        (x >= 0 && y >= 0 && x < w as isize && y < h as isize).then(|| y as usize * w + x as usize)
    };
    let mut near_bg = vec![false; w * h];
    for y in 0..h as isize {
        for x in 0..w as isize {
            if bg[y as usize * w + x as usize] {
                for dy in -reach..=reach {
                    for dx in -reach..=reach {
                        if let Some(j) = at(x + dx, y + dy) {
                            near_bg[j] = true;
                        }
                    }
                }
            }
        }
    }
    let src = px.clone();
    for y in 0..h as isize {
        for x in 0..w as isize {
            let i = y as usize * w + x as usize;
            if bg[i] || !near_bg[i] {
                continue;
            }
            // background reference: mean of background pixels close by
            let (mut b, mut nb) = ([0f32; 3], 0f32);
            // art colour: mean of solid pixels close by (or the darkest pixel if there are few)
            let (mut f, mut nf) = ([0f32; 3], 0f32);
            let (mut dark, mut dark_l) = ([0f32; 3], f32::MAX);
            for dy in -6..=6isize {
                for dx in -6..=6isize {
                    let Some(j) = at(x + dx, y + dy) else {
                        continue;
                    };
                    let p = src[j];
                    let c = [p[0] as f32, p[1] as f32, p[2] as f32];
                    if bg[j] {
                        if dx.abs() <= 5 && dy.abs() <= 5 {
                            for k in 0..3 {
                                b[k] += c[k];
                            }
                            nb += 1.0;
                        }
                    } else if !near_bg[j] {
                        for k in 0..3 {
                            f[k] += c[k];
                        }
                        nf += 1.0;
                    } else if dx.abs() <= 4 && dy.abs() <= 4 {
                        let l = lumv(&p);
                        if l < dark_l {
                            dark_l = l;
                            dark = c;
                        }
                    }
                }
            }
            if nb == 0.0 {
                continue;
            }
            let bref = [b[0] / nb, b[1] / nb, b[2] / nb];
            let art = if nf >= 3.0 {
                [f[0] / nf, f[1] / nf, f[2] / nf]
            } else if dark_l < f32::MAX {
                dark
            } else {
                continue;
            };
            let p = src[i];
            let (dp, da) = (
                [
                    p[0] as f32 - bref[0],
                    p[1] as f32 - bref[1],
                    p[2] as f32 - bref[2],
                ],
                [art[0] - bref[0], art[1] - bref[1], art[2] - bref[2]],
            );
            let den = da[0] * da[0] + da[1] * da[1] + da[2] * da[2];
            if den < 1200.0 {
                continue; // the art is as light as the background here: nothing to separate
            }
            let a = ((dp[0] * da[0] + dp[1] * da[1] + dp[2] * da[2]) / den).clamp(0.0, 1.0);
            alpha[i] = a;
            if a < 0.97 {
                px[i][0] = art[0] as u8;
                px[i][1] = art[1] as u8;
                px[i][2] = art[2] as u8;
            }
        }
    }
    if kind == "green" {
        // green spill left in soft smoke and sparkles: the greener a pixel is, the less of it stays
        // (teal clothes are only mildly green, so they are untouched)
        for i in 0..w * h {
            if bg[i] {
                continue;
            }
            let p = px[i];
            let gn = p[1] as f32 - (p[0] as f32).max(p[2] as f32);
            if gn > 32.0 {
                alpha[i] *= (1.0 - (gn - 32.0) / 60.0).clamp(0.0, 1.0);
                px[i][1] = (p[0].max(p[2]) as f32 + 30.0) as u8;
            }
        }
    }
    for i in 0..w * h {
        px[i][3] = (alpha[i] * 255.0) as u8;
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
    let (ow, oh) = (
        ((x1 - x0 + 1) as f32 / div) as usize,
        ((y1 - y0 + 1) as f32 / div) as usize,
    );
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        for ox in 0..ow {
            // area average over the source box this output pixel covers (the box may start and end between pixels)
            let (sx0, sx1) = (ox as f32 * div, (ox + 1) as f32 * div);
            let (sy0, sy1) = (oy as f32 * div, (oy + 1) as f32 * div);
            let (mut r, mut g, mut b, mut al, mut wsum) = (0f32, 0f32, 0f32, 0f32, 0f32);
            for yy in sy0 as usize..(sy1.ceil() as usize).min(y1 - y0 + 1) {
                let wy = (sy1.min(yy as f32 + 1.0) - sy0.max(yy as f32)).max(0.0);
                for xx in sx0 as usize..(sx1.ceil() as usize).min(x1 - x0 + 1) {
                    let wx = (sx1.min(xx as f32 + 1.0) - sx0.max(xx as f32)).max(0.0);
                    let wgt = wx * wy;
                    let p = px[(y0 + yy) * w + x0 + xx];
                    let aa = p[3] as f32 / 255.0 * wgt;
                    r += p[0] as f32 * aa;
                    g += p[1] as f32 * aa;
                    b += p[2] as f32 * aa;
                    al += aa;
                    wsum += wgt;
                }
            }
            let o = (oy * ow + ox) * 4;
            if al > 0.0 && wsum > 0.0 {
                out[o] = (r / al) as u8;
                out[o + 1] = (g / al) as u8;
                out[o + 2] = (b / al) as u8;
                out[o + 3] = (al / wsum * 255.0) as u8;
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
