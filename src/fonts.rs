use slint::fontique_011::fontique::{self, GenericFamily};

static NOTO_EMOJI: &[u8] = include_bytes!("../ui/fonts/noto_color/NotoColorEmoji.ttf");

// Color emoji everywhere text is drawn. The bundled Noto Color Emoji goes
// right after the primary UI font in the sans-serif and system-ui stacks,
// ahead of the monochrome symbol fonts fontconfig sorts in after it; the
// primary keeps letters, digits and the line height (Slint measures that
// on the first font). It is also the emoji family parley falls back to.
// Must run before the first window is created.
pub fn install_emoji() {
    let mut collection = slint::fontique_011::shared_collection();
    // The plain software renderer reads colour bitmaps and layered outlines,
    // not the paint graphs of the bundled font: use the system's emoji there.
    let system = crate::raster::plain_software()
        .then(|| {
            SYSTEM_EMOJI
                .iter()
                .find_map(|name| collection.family_id(name))
        })
        .flatten();
    let emoji = match system {
        Some(family) => family,
        None => {
            let blob = fontique::Blob::new(std::sync::Arc::new(NOTO_EMOJI));
            let Some((family, _)) = collection.register_fonts(blob, None).into_iter().next() else {
                log::warn!("[fonts] the bundled emoji font did not register");
                return;
            };
            family
        }
    };
    for generic in [GenericFamily::SansSerif, GenericFamily::SystemUi] {
        let mut stack: Vec<_> = collection.generic_families(generic).collect();
        stack.retain(|f| *f != emoji);
        stack.insert(stack.len().min(1), emoji);
        collection.set_generic_families(generic, stack.into_iter());
    }
    collection.set_generic_families(GenericFamily::Emoji, std::iter::once(emoji));
    // Names use symbols, "fancy" letters and scripts the interface font has
    // no glyph for. List installed fonts that do, after everything else.
    let extra: Vec<_> = FALLBACKS
        .iter()
        .filter_map(|name| collection.family_id(name))
        .collect();
    for generic in [GenericFamily::SansSerif, GenericFamily::SystemUi] {
        let mut stack: Vec<_> = collection.generic_families(generic).collect();
        stack.retain(|f| !extra.contains(f));
        stack.extend(extra.iter().copied());
        collection.set_generic_families(generic, stack.into_iter());
    }
}

const SYSTEM_EMOJI: &[&str] = &["Segoe UI Emoji", "Apple Color Emoji", "Noto Color Emoji"];

// Whichever of these the system has; the rest are skipped.
const FALLBACKS: &[&str] = &[
    // Windows
    "Segoe UI Symbol",
    "Cambria Math",
    "Segoe UI Historic",
    "Nirmala UI",
    "Leelawadee UI",
    "Ebrima",
    "Gadugi",
    "Myanmar Text",
    "Mongolian Baiti",
    "Microsoft Yi Baiti",
    "Microsoft Himalaya",
    "Microsoft YaHei UI",
    "Microsoft JhengHei UI",
    "Yu Gothic UI",
    "Malgun Gothic",
    "SimSun-ExtB",
    // macOS
    "Apple Symbols",
    "STIX Two Math",
    "Arial Unicode MS",
    // Linux
    "Noto Sans Symbols",
    "Noto Sans Symbols 2",
    "Noto Sans Math",
    "Noto Sans CJK SC",
    "DejaVu Sans",
];
