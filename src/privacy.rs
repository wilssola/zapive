// The picture shown in place of a real one while privacy mode is on: a small
// copy under a wide Gaussian blur. It keeps the colours and the rough shapes
// and none of the detail, and is built once per picture instead of blurring
// every frame.
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::{cell::RefCell, collections::VecDeque, hash::Hasher};

// Sides of the stand-in, enough for a round picture on a high-density screen.
const OUT: u32 = 96;
// Blur radius in stand-in pixels: an eighth of the side, past telling a face.
const SIGMA: f32 = 8.0;
// Stand-ins are 36 KB each.
const CACHE_MAX: usize = 96;
// Bytes sampled to tell pictures apart without keeping them alive.
const SAMPLES: usize = 1024;

thread_local! {
    static CACHE: RefCell<VecDeque<(u64, Image)>> = const { RefCell::new(VecDeque::new()) };
}

pub fn install(ui: &crate::AppWindow) {
    use slint::ComponentHandle as _;
    ui.global::<crate::Privacy>()
        .on_blurred(|picture| blurred(&picture));
    ui.global::<crate::Privacy>()
        .on_blurred_face(|picture| blurred_face(&picture));
    ui.global::<crate::Privacy>()
        .on_cipher(|text, clear| cipher(&text, clear).into());
    crate::raster::install(&ui.global::<crate::Raster>());
}

// The call window has its own copy of the globals.
pub fn install_call(window: &crate::CallWindow, photos: bool) {
    use slint::ComponentHandle as _;
    let global = window.global::<crate::Privacy>();
    global.set_photos(photos);
    crate::raster::install(&window.global::<crate::Raster>());
    global.on_blurred(|picture| blurred(&picture));
    global.on_blurred_face(|picture| blurred_face(&picture));
}

// What a hidden text looks like: made-up characters that always come out the
// same for the same text. `clear` (0 to 1) is how much is already decoded,
// left to right. Spaces stay, and each character is replaced by one of a
// similar width so bubbles keep their shape.
pub fn cipher(text: &str, clear: f32) -> String {
    let clear = clear.clamp(0.0, 1.0);
    if clear >= 1.0 {
        return text.to_string();
    }
    let seed = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let shown = (text.chars().count() as f32 * clear) as usize;
    // The few characters about to be decoded flicker while it happens.
    let frame = (clear * 24.0) as u64;
    text.chars()
        // Joiners and variation selectors would leave stray symbols.
        .filter(|c| !matches!(c, '\u{200d}' | '\u{fe0f}' | '\u{0300}'..='\u{036f}'))
        .enumerate()
        .map(|(i, c)| {
            if i < shown || c.is_whitespace() {
                return c;
            }
            let tick = if clear > 0.0 && i < shown + 4 {
                frame
            } else {
                0
            };
            glyph(c, scramble(seed ^ (i as u64) << 8 ^ tick))
        })
        .collect()
}

fn scramble(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn glyph(original: char, roll: u64) -> char {
    let set: &[u8] = match original {
        'i' | 'j' | 'l' | 't' | 'f' | 'r' | 'I' | '1' | '!' | '|' | ':' | ';' | '.' | ',' => {
            b"ijlt!;:|"
        }
        'm' | 'w' | 'M' | 'W' | '@' | '%' => b"MW@%&",
        '0'..='9' => b"0123456789",
        c if c.is_uppercase() => b"ABCDEFGHJKLNPQRSTUVXYZ",
        c if c.is_lowercase() => b"abcdeghknopqsuvxyz",
        _ => b"#$%&*+=?<>",
    };
    char::from(set[(roll % set.len() as u64) as usize])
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

// The same for a picture shown round. The corners are never seen sharp, so
// light ones would bleed into the rim as bright patches: each is filled with
// the colour at the edge of the circle in its direction. The picture keeps its
// framing, so the blur does not look zoomed in.
pub fn blurred_face(source: &Image) -> Image {
    let Some(pixels) = source.to_rgba8() else {
        return Image::default();
    };
    let (w, h) = (pixels.width(), pixels.height());
    if w == 0 || h == 0 {
        return blurred(source);
    }
    let (cx, cy) = ((w as f32 - 1.0) / 2.0, (h as f32 - 1.0) / 2.0);
    // Just inside the edge, clear of the antialiased pixels.
    let radius = cx.min(cy) * 0.96;
    let mut round = SharedPixelBuffer::<Rgba8Pixel>::new(w, h);
    for (i, px) in round.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i % w as usize) as f32, (i / w as usize) as f32);
        let (dx, dy) = (x - cx, y - cy);
        let distance = (dx * dx + dy * dy).sqrt();
        let pull = if distance > radius {
            radius / distance
        } else {
            1.0
        };
        let from_x = (cx + dx * pull).round() as usize;
        let from_y = (cy + dy * pull).round() as usize;
        *px = pixels.as_slice()[from_y * w as usize + from_x];
    }
    blurred(&Image::from_rgba8(round))
}

pub fn fingerprint(w: u32, h: u32, bytes: &[u8]) -> u64 {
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
    let small = image::imageops::thumbnail(&source, OUT, OUT);
    let soft = image::imageops::fast_blur(&small, SIGMA);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(OUT, OUT);
    buffer.make_mut_bytes().copy_from_slice(soft.as_raw());
    Some(Image::from_rgba8(buffer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cipher_is_stable_keeps_spaces_and_hides_the_text() {
        let text = "Meet me at 10, Ana! \u{1f600}";
        let hidden = cipher(text, 0.0);
        assert_eq!(hidden, cipher(text, 0.0));
        assert_eq!(hidden.chars().count(), text.chars().count());
        assert_ne!(hidden, text);
        assert!(!hidden.contains("Meet"));
        assert!(!hidden.contains('\u{1f600}'));
        for (a, b) in text.chars().zip(hidden.chars()) {
            assert_eq!(a == ' ', b == ' ');
        }
        assert_ne!(hidden, cipher("Meet me at 11, Ana! \u{1f600}", 0.0));
    }

    #[test]
    fn decoding_reveals_from_the_left_until_the_text_is_whole() {
        let text = "abcdefghij";
        assert!(cipher(text, 0.5).starts_with("abcde"));
        assert_eq!(cipher(text, 1.0), text);
        assert_eq!(cipher("", 0.0), "");
    }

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
    fn a_round_picture_takes_no_colour_from_its_corners() {
        // A red disc on white, like a logo saved on a light square.
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(96, 96);
        for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = ((i % 96) as f32 - 47.5, (i / 96) as f32 - 47.5);
            let v = if x * x + y * y <= 48.0 * 48.0 { 0 } else { 255 };
            *px = Rgba8Pixel {
                r: 255,
                g: v,
                b: v,
                a: 255,
            };
        }
        let soft = blurred_face(&Image::from_rgba8(buffer)).to_rgba8().unwrap();
        assert!(soft.as_slice().iter().all(|px| px.g < 20 && px.b < 20));
    }

    #[test]
    fn a_round_picture_is_blurred_without_zooming() {
        // Red in the middle, blue from three quarters of the radius outwards.
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(96, 96);
        for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
            let (x, y) = ((i % 96) as f32 - 47.5, (i / 96) as f32 - 47.5);
            let outer = x * x + y * y > 36.0 * 36.0;
            *px = Rgba8Pixel {
                r: if outer { 0 } else { 255 },
                g: 0,
                b: if outer { 255 } else { 0 },
                a: 255,
            };
        }
        let soft = blurred_face(&Image::from_rgba8(buffer)).to_rgba8().unwrap();
        // The ring is still there, at the rim.
        let width = soft.width() as usize;
        let edge = soft.as_slice()[width / 2 * width + 1];
        assert!(edge.b > edge.r, "{} {}", edge.r, edge.b);
    }

    #[test]
    fn a_stand_in_has_no_fine_detail_and_no_blocks() {
        // One-pixel stripes: detail that must not survive.
        let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(96, 96);
        for (i, px) in buffer.make_mut_slice().iter_mut().enumerate() {
            let v = if (i % 96) % 2 == 0 { 0 } else { 255 };
            *px = Rgba8Pixel {
                r: v,
                g: v,
                b: v,
                a: 255,
            };
        }
        let soft = blurred(&Image::from_rgba8(buffer)).to_rgba8().unwrap();
        for pair in soft.as_slice()[..OUT as usize].windows(2) {
            assert!(pair[0].r.abs_diff(pair[1].r) < 4);
        }
        assert!(soft.as_slice()[OUT as usize / 2].r.abs_diff(127) < 8);
    }

    #[test]
    fn a_missing_picture_stays_missing() {
        assert!(blurred(&Image::default()).to_rgba8().is_none());
    }
}
