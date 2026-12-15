//! Chat background: a colour plus the doodle tile on top, recoloured
//! (`ui/components/wallpaper.slint`). NOT COMPILED.
//!
//! The tile is white line-art on transparent, so tinting replaces RGB with the
//! ink colour and multiplies alpha, which is what Slint's `colorize` does for
//! this asset. GPUI has no `colorize`, so the tile is tinted on the CPU once
//! per ink colour and cached; it is then painted in a grid with `paint_image`.

use std::cell::RefCell;
use std::sync::Arc;

use gpui_kit::*;
use image::{Frame, RgbaImage};

use super::theme::{self, Color};

const TILE_PNG: &[u8] = include_bytes!("../../ui/wallpaper-tile.png");

/// Source tile edge in logical pixels (`Math.round(512 * safe-scale)`).
pub const TILE_SIZE: f32 = 512.0;
pub const MIN_SCALE: f32 = 0.5;
pub const MAX_SCALE: f32 = 2.0;

/// Slint `safe-scale`: `Math.max(0.5, Math.min(2.0, tile-scale))`.
pub fn safe_scale(scale: f32) -> f32 {
    if scale.is_nan() { 1.0 } else { scale.clamp(MIN_SCALE, MAX_SCALE) }
}

/// Slint `tile`: `Math.round(512 * safe-scale)`.
pub fn tile_edge(scale: f32) -> f32 {
    (TILE_SIZE * safe_scale(scale)).round()
}

/// Slint `cols` / `rows`: `Math.ceil(extent / tile)`.
pub fn tile_count(extent: f32, tile: f32) -> usize {
    if extent <= 0.0 || tile <= 0.0 { 0 } else { (extent / tile).ceil() as usize }
}

/// Tinted pixel in BGRA order (what GPUI uploads): ink RGB, tile alpha
/// multiplied by the ink alpha, premultiplied.
pub fn tint_pixel(src_alpha: u8, ink: Color) -> [u8; 4] {
    let [r, g, b, a] = ink.0.to_be_bytes();
    let alpha = (src_alpha as u32 * a as u32 + 127) / 255;
    let premul = |c: u8| ((c as u32 * alpha + 127) / 255) as u8;
    [premul(b), premul(g), premul(r), alpha as u8]
}

/// Tints a decoded RGBA tile with `ink`, returning a BGRA buffer.
pub fn tint_rgba(tile: &RgbaImage, ink: Color) -> RgbaImage {
    let mut out = RgbaImage::new(tile.width(), tile.height());
    for (src, dst) in tile.pixels().zip(out.pixels_mut()) {
        dst.0 = tint_pixel(src.0[3], ink);
    }
    out
}

thread_local! {
    static DECODED: RefCell<Option<RgbaImage>> = const { RefCell::new(None) };
    static TINTED: RefCell<Option<(Color, Arc<RenderImage>)>> = const { RefCell::new(None) };
}

fn decoded_tile() -> Option<RgbaImage> {
    DECODED.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = image::load_from_memory_with_format(TILE_PNG, image::ImageFormat::Png)
                .ok()
                .map(|img| img.into_rgba8());
        }
        slot.clone()
    })
}

/// The tile tinted with `ink`, rebuilt only when the ink changes.
pub fn tinted_tile(ink: Color) -> Option<Arc<RenderImage>> {
    TINTED.with(|cell| {
        let mut slot = cell.borrow_mut();
        if let Some((cached, image)) = slot.as_ref()
            && *cached == ink
        {
            return Some(image.clone());
        }
        let tile = decoded_tile()?;
        let image = Arc::new(RenderImage::new(vec![Frame::new(tint_rgba(&tile, ink))]));
        *slot = Some((ink, image.clone()));
        Some(image)
    })
}

/// The wallpaper element. Size it with the usual `.size_full()` / `.w()` / `.h()`.
#[derive(IntoElement)]
pub struct Wallpaper {
    scale: f32,
    custom: Option<(Color, Color)>,
}

impl Wallpaper {
    /// Theme wallpaper (`Theme.wallpaper-bg` / `wallpaper-fg`).
    pub fn new() -> Self {
        Self { scale: 1.0, custom: None }
    }

    /// User wallpaper colours (`Theme.wp-custom-bg` / `wp-custom-fg`).
    pub fn custom(mut self, bg: Color, fg: Color) -> Self {
        self.custom = Some((bg, fg));
        self
    }

    /// Slint `tile-scale` (`Theme.wp-scale`), clamped to 0.5..=2.0.
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }
}

impl Default for Wallpaper {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Wallpaper {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let (bg, fg) = match self.custom {
            Some((bg, fg)) => (p.wallpaper_bg(Some(bg)), p.wallpaper_fg(Some(fg))),
            None => (p.wallpaper_bg(None), p.wallpaper_fg(None)),
        };
        let edge = tile_edge(self.scale);
        div().relative().size_full().overflow_hidden().bg(bg).child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let Some(image) = tinted_tile(fg) else { return };
                    let cols = tile_count(f32::from(bounds.size.width), edge);
                    let rows = tile_count(f32::from(bounds.size.height), edge);
                    for row in 0..rows {
                        for col in 0..cols {
                            let origin = point(
                                bounds.origin.x + px(col as f32 * edge),
                                bounds.origin.y + px(row as f32 * edge),
                            );
                            let cell = Bounds { origin, size: size(px(edge), px(edge)) };
                            let _ = window.paint_image(
                                bounds.intersect(&cell),
                                cell,
                                Corners::default(),
                                image.clone(),
                                0,
                                false,
                            );
                        }
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_is_clamped_like_slint() {
        assert_eq!(safe_scale(0.1), 0.5);
        assert_eq!(safe_scale(1.0), 1.0);
        assert_eq!(safe_scale(9.0), 2.0);
        assert_eq!(safe_scale(f32::NAN), 1.0);
    }

    #[test]
    fn tile_edge_rounds_the_scaled_source() {
        assert_eq!(tile_edge(1.0), 512.0);
        assert_eq!(tile_edge(0.5), 256.0);
        assert_eq!(tile_edge(1.3), 666.0);
    }

    #[test]
    fn grid_covers_the_area() {
        assert_eq!(tile_count(0.0, 512.0), 0);
        assert_eq!(tile_count(512.0, 512.0), 1);
        assert_eq!(tile_count(513.0, 512.0), 2);
    }

    #[test]
    fn tint_keeps_shape_and_applies_ink() {
        assert_eq!(tint_pixel(0, Color(0xffff_ffff))[3], 0);
        // Opaque source pixel, opaque ink: BGRA of the ink.
        assert_eq!(tint_pixel(255, Color(0x1020_30ff)), [0x30, 0x20, 0x10, 0xff]);
        // Ink alpha scales the result (0x10 of 0xff ~ 6%) and premultiplies.
        let px = tint_pixel(255, Color(0xffff_ff10));
        assert_eq!(px[3], 0x10);
        assert_eq!(px[0], 0x10);
    }

    #[test]
    fn bundled_tile_decodes_and_is_512() {
        let tile = decoded_tile().expect("tile decodes");
        assert_eq!((tile.width(), tile.height()), (512, 512));
    }
}
