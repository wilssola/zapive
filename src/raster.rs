// What the plain software renderer cannot do by itself. It is the renderer that
// uses the least memory, but it clips to rectangles only, so round profile
// pictures are cut here; colour emoji need a font it can read (see fonts.rs).
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::{
    cell::RefCell,
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};

const CACHE_MAX: usize = 128;

static PLAIN: AtomicBool = AtomicBool::new(false);

thread_local! {
    static CACHE: RefCell<VecDeque<(u64, Image)>> = const { RefCell::new(VecDeque::new()) };
}

// Called once, when the renderer is chosen.
pub fn set_plain_software(plain: bool) {
    PLAIN.store(plain, Ordering::Relaxed);
}

pub fn plain_software() -> bool {
    PLAIN.load(Ordering::Relaxed)
}

pub fn install(global: &crate::Raster) {
    global.set_square_clip(plain_software());
    global.on_circle(|picture| circle(&picture));
}

// The middle square of the picture with everything outside its circle clear.
pub fn circle(source: &Image) -> Image {
    let Some(pixels) = source.to_rgba8() else {
        return source.clone();
    };
    let (w, h) = (pixels.width(), pixels.height());
    let key = crate::privacy::fingerprint(w, h, pixels.as_bytes());
    CACHE.with_borrow_mut(|cache| {
        if let Some((_, image)) = cache.iter().find(|(known, _)| *known == key) {
            return image.clone();
        }
        let side = w.min(h);
        let (left, top) = ((w - side) / 2, (h - side) / 2);
        let radius = side as f32 / 2.0;
        let mut out = SharedPixelBuffer::<Rgba8Pixel>::new(side, side);
        let from = pixels.as_slice();
        for (i, pixel) in out.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = (i as u32 % side, i as u32 / side);
            let (dx, dy) = (x as f32 + 0.5 - radius, y as f32 + 0.5 - radius);
            // One pixel of soft edge.
            let inside = (radius - dx.hypot(dy) + 0.5).clamp(0.0, 1.0);
            *pixel = from[((top + y) * w + left + x) as usize];
            pixel.a = (f32::from(pixel.a) * inside) as u8;
        }
        let image = Image::from_rgba8(out);
        cache.push_back((key, image.clone()));
        if cache.len() > CACHE_MAX {
            cache.pop_front();
        }
        image
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_corners_are_cut_and_the_middle_stays() {
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(20, 10);
        buffer
            .make_mut_slice()
            .fill(Rgba8Pixel::new(10, 20, 30, 255));
        let cut = circle(&Image::from_rgba8(buffer)).to_rgba8().unwrap();
        assert_eq!((cut.width(), cut.height()), (10, 10));
        assert_eq!(cut.as_slice()[0].a, 0);
        assert_eq!(cut.as_slice()[5 * 10 + 5], Rgba8Pixel::new(10, 20, 30, 255));
    }
}
