//! The mascot artwork: still poses and two short animations, all embedded in the exe.
//! Stills are PNG with transparency. Each animation is one WebP sprite sheet (10 x 10 frames,
//! 10 per second) that is decoded off the UI thread the first time a page needs it.
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver};

const POSES: [(&str, &[u8]); 8] = [
    ("head", include_bytes!("../assets/mascot/head.png")),
    ("hero", include_bytes!("../assets/mascot/hero.png")),
    ("hello", include_bytes!("../assets/mascot/hello.png")),
    ("idle", include_bytes!("../assets/mascot/idle.png")),
    ("scan", include_bytes!("../assets/mascot/scan.png")),
    ("clean", include_bytes!("../assets/mascot/clean.png")),
    ("fast", include_bytes!("../assets/mascot/fast.png")),
    ("done", include_bytes!("../assets/mascot/done.png")),
];
const DASHBOARD: &[u8] = include_bytes!("../assets/mascot/dashboard.webp");
const UNINSTALL: &[u8] = include_bytes!("../assets/mascot/uninstall.webp");
const GRID: usize = 10; // frames per row and per column
const FPS: f64 = 10.0;

#[derive(Clone, Copy, PartialEq)]
pub enum Clip {
    Dashboard,
    Uninstall,
}

enum Sheet {
    Empty,
    Loading(Receiver<Option<ColorImage>>),
    Ready(TextureHandle, [f32; 2]), // texture, size of one frame in pixels
    Failed,
}

pub struct Art {
    stills: HashMap<&'static str, Option<TextureHandle>>,
    dashboard: Sheet,
    uninstall: Sheet,
}

impl Art {
    pub fn new() -> Self {
        Art {
            stills: HashMap::new(),
            dashboard: Sheet::Empty,
            uninstall: Sheet::Empty,
        }
    }

    /// A still pose by name ("hero", "hello", "idle", "scan", "clean", "fast", "done").
    pub fn still(&mut self, ctx: &egui::Context, name: &'static str) -> Option<&TextureHandle> {
        self.stills
            .entry(name)
            .or_insert_with(|| {
                let bytes = POSES.iter().find(|(n, _)| *n == name)?.1;
                let img = decode_png(bytes)?;
                Some(ctx.load_texture(format!("mascot-{name}"), img, TextureOptions::LINEAR))
            })
            .as_ref()
    }

    /// The current frame of an animation: texture, the part of it to show, and the frame's width/height ratio.
    /// None while the sheet is still loading. Call `release` for a clip when its page is not shown.
    pub fn frame(
        &mut self,
        ctx: &egui::Context,
        clip: Clip,
        time: f64,
    ) -> Option<(egui::TextureId, egui::Rect, f32)> {
        let (sheet, bytes) = match clip {
            Clip::Dashboard => (&mut self.dashboard, DASHBOARD),
            Clip::Uninstall => (&mut self.uninstall, UNINSTALL),
        };
        if matches!(sheet, Sheet::Empty) {
            let (tx, rx) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(decode_webp(bytes));
            });
            *sheet = Sheet::Loading(rx);
        }
        if let Sheet::Loading(rx) = sheet {
            match rx.try_recv() {
                Ok(Some(img)) => {
                    let size = [
                        (img.resolution()[0] / GRID) as f32,
                        (img.resolution()[1] / GRID) as f32,
                    ];
                    let tex = ctx.load_texture("mascot-clip", img, TextureOptions::LINEAR);
                    *sheet = Sheet::Ready(tex, size);
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => *sheet = Sheet::Failed,
                Err(mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50))
                }
            }
        }
        let Sheet::Ready(tex, size) = sheet else {
            return None;
        };
        let i = (time * FPS) as usize % (GRID * GRID);
        let (col, row) = ((i % GRID) as f32, (i / GRID) as f32);
        let (tw, th) = (size[0] * GRID as f32, size[1] * GRID as f32);
        let (cw, ch) = (1.0 / GRID as f32, 1.0 / GRID as f32);
        // half a texel in from every edge, so linear filtering never mixes in the next frame
        let uv = egui::Rect::from_min_max(
            egui::pos2(col * cw + 0.5 / tw, row * ch + 0.5 / th),
            egui::pos2((col + 1.0) * cw - 0.5 / tw, (row + 1.0) * ch - 0.5 / th),
        );
        Some((tex.id(), uv, size[0] / size[1]))
    }

    /// Frees the sheet's texture (about 30 MB) once its page is left.
    pub fn release(&mut self, clip: Clip) {
        match clip {
            Clip::Dashboard => self.dashboard = Sheet::Empty,
            Clip::Uninstall => self.uninstall = Sheet::Empty,
        }
    }
}

/// Draws a still pose so that it fits `height` pixels, and returns the rectangle it took.
pub fn show_still(ui: &mut egui::Ui, tex: &TextureHandle, height: f32) -> egui::Rect {
    let [w, h] = tex.resolution();
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(height * w as f32 / h as f32, height),
        egui::Sense::hover(),
    );
    ui.painter().image(
        tex.id(),
        rect,
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    rect
}

fn decode_png(bytes: &[u8]) -> Option<ColorImage> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let i = r.next_frame(&mut buf).ok()?;
    (i.color_type == png::ColorType::Rgba).then(|| {
        ColorImage::from_rgba_unmultiplied(
            [i.width as usize, i.height as usize],
            &buf[..i.buffer_size()],
        )
    })
}

fn decode_webp(bytes: &[u8]) -> Option<ColorImage> {
    let mut d = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).ok()?;
    let (w, h) = d.dimensions();
    if !d.has_alpha() || !(w as usize).is_multiple_of(GRID) || !(h as usize).is_multiple_of(GRID) {
        return None;
    }
    let mut buf = vec![0; d.output_buffer_size()?];
    d.read_image(&mut buf).ok()?;
    Some(ColorImage::from_rgba_unmultiplied(
        [w as usize, h as usize],
        &buf,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_picture_decodes() {
        for (name, bytes) in POSES {
            let img = decode_png(bytes).unwrap_or_else(|| panic!("{name} does not decode"));
            assert!(
                img.resolution()[0] > 100 && img.resolution()[1] > 100,
                "{name} is too small"
            );
            assert!(
                img.pixels().iter().any(|p| p.a() == 0),
                "{name} has no transparent area"
            );
        }
        for bytes in [DASHBOARD, UNINSTALL] {
            let img = decode_webp(bytes).expect("sprite sheet decodes");
            assert!(img.resolution()[0].is_multiple_of(GRID));
            assert!(img.pixels().iter().any(|p| p.a() == 0));
        }
    }
}
