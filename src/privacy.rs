// The picture shown in place of a real one while privacy mode is on: a few
// averaged colours scaled back up smoothly (the blurhash look). It keeps the
// palette and none of the detail, and is built once per picture instead of
// blurring every frame.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::{cell::RefCell, collections::VecDeque, hash::Hasher};

const GRID: u32 = 6;
const OUT: u32 = 48;
// Stand-ins are about 9 KB each.
const CACHE_MAX: usize = 128;
// Bytes sampled to tell pictures apart without keeping them alive.
const SAMPLES: usize = 1024;

thread_local! {
    static CACHE: RefCell<VecDeque<(u64, Image)>> = const { RefCell::new(VecDeque::new()) };
}

pub fn install(ui: &crate::AppWindow) {
    use slint::ComponentHandle as _;
    ui.global::<crate::Privacy>()
        .on_blurred(|picture| blurred(&picture));
}

// Empty when the source has no pixels, never the source itself.
pub fn blurred(source: &Image) -> Image {
    let Some(pixels) = source.to_rgba8() else {
        return Image::default();
    };
    let (w, h, bytes) = (pixels.width(), pixels.height(), pixels.as_bytes());
    let key = fingerprint(w, h, bytes);
    CACHE.with_borrow_mut(|cache| {
        if let Some((_, image)) = cache.iter().find(|(known, _)| *known == key) {
            return image.clone();
        }
        let Some(image) = stand_in(w, h, bytes) else {
            return Image::default();
        };
        cache.push_back((key, image.clone()));
        if cache.len() > CACHE_MAX {
            cache.pop_front();
        }
        image
    })
}

fn fingerprint(w: u32, h: u32, bytes: &[u8]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    hasher.write_u32(w);
    hasher.write_u32(h);
    for byte in bytes.iter().step_by((bytes.len() / SAMPLES).max(1)) {
        hasher.write_u8(*byte);
    }
    hasher.finish()
}

fn stand_in(w: u32, h: u32, bytes: &[u8]) -> Option<Image> {
    if w == 0 || h == 0 {
        return None;
    }
    let source = image::ImageBuffer::<image::Rgba<u8>, &[u8]>::from_raw(w, h, bytes)?;
    let tiny = image::imageops::thumbnail(&source, GRID, GRID);
    let soft = image::imageops::resize(&tiny, OUT, OUT, image::imageops::FilterType::CatmullRom);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(OUT, OUT);
    buffer.make_mut_bytes().copy_from_slice(soft.as_raw());
    Some(Image::from_rgba8(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Left half red, right half blue.
    fn halves(w: u32, h: u32) -> Image {
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
        for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
            let left = (i as u32 % w) < w / 2;
            *px = Rgba8Pixel {
                r: if left { 255 } else { 0 },
                g: 0,
                b: if left { 0 } else { 255 },
                a: 255,
            };
        }
        Image::from_rgba8(buffer)
    }

    #[test]
    fn a_stand_in_is_small_and_keeps_only_the_colours() {
        let soft = blurred(&halves(640, 480)).to_rgba8().unwrap();
        assert_eq!((soft.width(), soft.height()), (OUT, OUT));
        let row = &soft.as_slice()[..OUT as usize];
        assert!(row[0].r > 200 && row[0].b < 60);
        assert!(row[OUT as usize - 1].b > 200 && row[OUT as usize - 1].r < 60);
    }

    #[test]
    fn a_missing_picture_stays_missing() {
        assert!(blurred(&Image::default()).to_rgba8().is_none());
    }
}
