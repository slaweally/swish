//! Program icons for the uninstall lists: from an exe, dll or ico file (Windows' own icon
//! extraction) or from a PNG file (Store apps).
#![allow(clippy::chunks_exact_to_as_chunks)] // plain pixel loops read better than as_chunks
use std::ffi::c_void;
use std::path::Path;

pub struct Rgba {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// Splits a registry `DisplayIcon` value such as `"C:\a.exe",0`, `C:\a.exe,-101` or `C:\a.ico`.
pub fn split_spec(spec: &str) -> Option<(String, i32)> {
    let s = crate::util::expand_env(spec.trim());
    let (path, idx) = match s.rfind(',') {
        Some(c) if s[c + 1..].trim().parse::<i32>().is_ok() => {
            (s[..c].to_string(), s[c + 1..].trim().parse().unwrap_or(0))
        }
        _ => (s.clone(), 0),
    };
    let path = path.trim().trim_matches('"').trim().to_string();
    (!path.is_empty()).then_some((path, idx))
}

/// Loads the icon a `DisplayIcon` value or a PNG path points to. None if there is none to show.
pub fn load(spec: &str) -> Option<Rgba> {
    let (path, idx) = split_spec(spec)?;
    if !on_fixed_drive(&path) {
        return None; // a dead network drive can block this thread for a long time
    }
    let mut icon = if path.to_lowercase().ends_with(".png") {
        from_png(Path::new(&path))
    } else {
        from_exe(&path, idx)
    }?;
    plate_white_glyph(&mut icon);
    Some(icon)
}

/// Store "unplated" logos (codec extensions, Realtek Audio Control...) are white shapes on a see-through
/// background: on a light list they look like a blank sheet. Put them on a blue plate instead.
fn plate_white_glyph(i: &mut Rgba) {
    let (mut opaque, mut white) = (0usize, 0usize);
    for p in i.px.chunks_exact(4).filter(|p| p[3] > 0) {
        opaque += 1;
        white += (p[0] > 235 && p[1] > 235 && p[2] > 235) as usize;
    }
    if opaque == 0 || white * 100 < opaque * 95 {
        return;
    }
    const PLATE: [u32; 3] = [50, 100, 170];
    for p in i.px.chunks_exact_mut(4) {
        let a = p[3] as u32;
        for c in 0..3 {
            p[c] = ((p[c] as u32 * a + PLATE[c] * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
}

/// True for paths on a local fixed drive (C:\...). Network, removable and unknown paths are skipped.
fn on_fixed_drive(path: &str) -> bool {
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    let b = path.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || (b[2] != b'\\' && b[2] != b'/')
    {
        return false;
    }
    let root: Vec<u16> = format!("{}:\\", b[0] as char)
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: NUL-terminated drive root
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // DRIVE_FIXED
}

fn from_exe(path: &str, idx: i32) -> Option<Rgba> {
    use windows_sys::Win32::UI::Shell::ExtractIconExW;
    use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
    if !Path::new(path).is_file() {
        return None;
    }
    let w: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut large = std::ptr::null_mut();
    // SAFETY: NUL-terminated path; one large icon is requested and destroyed below
    unsafe {
        if ExtractIconExW(w.as_ptr(), idx, &mut large, std::ptr::null_mut(), 1) == 0
            || large.is_null()
        {
            return None;
        }
        let r = hicon_to_rgba(large);
        DestroyIcon(large);
        r
    }
}

/// # Safety
/// `h` must be a valid icon handle.
unsafe fn hicon_to_rgba(h: windows_sys::Win32::UI::WindowsAndMessaging::HICON) -> Option<Rgba> {
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetIconInfo, ICONINFO};
    unsafe {
        let mut info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(h, &mut info) == 0 {
            return None;
        }
        let result = (|| {
            if info.hbmColor.is_null() {
                return None;
            }
            let mut bm: BITMAP = std::mem::zeroed();
            if GetObjectW(
                info.hbmColor,
                std::mem::size_of::<BITMAP>() as i32,
                &mut bm as *mut _ as *mut c_void,
            ) == 0
            {
                return None;
            }
            let (w, hgt) = (bm.bmWidth as usize, bm.bmHeight as usize);
            if w == 0 || hgt == 0 || w > 256 || hgt > 256 {
                return None;
            }
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(hgt as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut px = vec![0u8; w * hgt * 4];
            let got = GetDIBits(
                dc,
                info.hbmColor,
                0,
                hgt as u32,
                px.as_mut_ptr() as *mut c_void,
                &mut bmi,
                DIB_RGB_COLORS,
            );
            // old-style icons carry no alpha: the mask decides what is see-through
            if got != 0 && px.chunks_exact(4).all(|p| p[3] == 0) && !info.hbmMask.is_null() {
                let mut mask = vec![0u8; w * hgt * 4];
                if GetDIBits(
                    dc,
                    info.hbmMask,
                    0,
                    hgt as u32,
                    mask.as_mut_ptr() as *mut c_void,
                    &mut bmi,
                    DIB_RGB_COLORS,
                ) != 0
                {
                    for (p, m) in px.chunks_exact_mut(4).zip(mask.chunks_exact(4)) {
                        p[3] = if m[0] == 0 { 255 } else { 0 };
                    }
                }
            }
            DeleteDC(dc);
            if got == 0 {
                return None;
            }
            for p in px.chunks_exact_mut(4) {
                p.swap(0, 2); // BGRA -> RGBA
            }
            Some(Rgba { w, h: hgt, px })
        })();
        DeleteObject(info.hbmColor);
        DeleteObject(info.hbmMask);
        result
    }
}

fn from_png(path: &Path) -> Option<Rgba> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut dec = png::Decoder::new(file);
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().ok()?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w == 0 || h == 0 || w > 512 || h > 512 {
        return None; // checked before the pixel buffer is allocated
    }
    let mut buf = vec![0u8; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let px: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|p| [p[0], p[0], p[0], p[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None, // EXPAND already turns these into RGB(A)
    };
    (px.len() == w * h * 4).then_some(Rgba { w, h, px })
}

/// Picks the best small PNG for a Store app's logo from the files next to the manifest's logo path
/// (Windows ships the same logo as `Logo.scale-200.png`, `Logo.targetsize-48.png` and so on).
pub fn pick_store_logo(install_dir: &Path, logo_rel: &str) -> Option<std::path::PathBuf> {
    let logo = install_dir.join(logo_rel.replace('/', "\\"));
    let dir = logo.parent()?;
    let stem = logo.file_stem()?.to_string_lossy().to_lowercase();
    let mut cands: Vec<(u32, std::path::PathBuf)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_lowercase();
            if !name.starts_with(&stem) || !name.ends_with(".png") {
                return None;
            }
            // lower is better: a 48px unplated icon first, then 100%/200% scale, never the light/high-contrast variants
            let rank = if name.contains("contrast") || name.contains("lightunplated") {
                90
            } else if name.contains("targetsize-48") && name.contains("unplated") {
                0
            } else if name.contains("targetsize-48")
                || name.contains("targetsize-40")
                || name.contains("targetsize-44")
            {
                1
            } else if name.contains("scale-100") {
                2
            } else if name.contains("scale-200") {
                3
            } else {
                50
            };
            Some((rank, e.path()))
        })
        .collect();
    cands.sort();
    cands.into_iter().next().map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_icon_values_are_split() {
        assert_eq!(
            split_spec(r#""C:\Program Files\A\a.exe",0"#),
            Some((r"C:\Program Files\A\a.exe".into(), 0))
        );
        assert_eq!(
            split_spec(r"C:\A\a.exe,-101"),
            Some((r"C:\A\a.exe".into(), -101))
        );
        assert_eq!(split_spec(r"C:\A\a.ico"), Some((r"C:\A\a.ico".into(), 0)));
        assert_eq!(
            split_spec(r"C:\A, B\a.ico"),
            Some((r"C:\A, B\a.ico".into(), 0))
        );
        assert_eq!(split_spec("  "), None);
    }

    #[test]
    fn a_system_exe_gives_a_picture() {
        let sys = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        let i = load(&format!(r"{sys}\explorer.exe,0")).expect("explorer.exe has an icon");
        assert!(i.w >= 16 && i.px.len() == i.w * i.h * 4);
        assert!(
            i.px.chunks_exact(4).any(|p| p[3] > 0),
            "not fully transparent"
        );
        assert!(load(r"C:\definitely\not\here.exe").is_none());
    }

    #[test]
    fn a_white_glyph_gets_a_plate_but_a_coloured_icon_does_not() {
        let mut white = Rgba {
            w: 2,
            h: 1,
            px: vec![255, 255, 255, 255, 0, 0, 0, 0],
        };
        plate_white_glyph(&mut white);
        assert_eq!(white.px, vec![255, 255, 255, 255, 50, 100, 170, 255]);
        let mut red = Rgba {
            w: 1,
            h: 1,
            px: vec![200, 10, 10, 255],
        };
        plate_white_glyph(&mut red);
        assert_eq!(red.px, vec![200, 10, 10, 255]);
    }

    #[test]
    fn store_logo_prefers_the_small_plain_one() {
        let d = std::env::temp_dir().join("swish_logo_test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Assets")).unwrap();
        for n in [
            "Logo.scale-200.png",
            "Logo.targetsize-48.png",
            "Logo.targetsize-48_contrast-white.png",
            "Other.png",
        ] {
            std::fs::write(d.join("Assets").join(n), "x").unwrap();
        }
        let p = pick_store_logo(&d, "Assets\\Logo.png").unwrap();
        assert!(p.ends_with("Logo.targetsize-48.png"), "{p:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_small_png_loads_and_a_huge_one_is_refused() {
        let dir = std::env::temp_dir().join("swish_png_test");
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, w: u32, h: u32| {
            let p = dir.join(name);
            let mut enc = png::Encoder::new(std::fs::File::create(&p).unwrap(), w, h);
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::One);
            let mut wr = enc.write_header().unwrap();
            wr.write_image_data(&vec![0u8; (w as usize).div_ceil(8) * h as usize])
                .unwrap();
            drop(wr);
            p
        };
        let small = from_png(&write("small.png", 4, 4)).expect("small png");
        assert_eq!((small.w, small.h, small.px.len()), (4, 4, 64));
        assert!(from_png(&write("huge.png", 600, 600)).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_local_fixed_drives_are_read_for_icons() {
        assert!(!on_fixed_drive(r"\\server\share\app.exe"));
        assert!(!on_fixed_drive("app.exe"));
        assert!(!on_fixed_drive("1:\\app.exe"));
        let sys = std::env::var("SystemRoot").unwrap();
        assert!(on_fixed_drive(&sys));
    }
}
