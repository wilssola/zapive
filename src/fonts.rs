use slint::fontique_011::fontique::{self, GenericFamily};

static NOTO_EMOJI: &[u8] = include_bytes!("../ui/fonts/noto_color/NotoColorEmoji.ttf");

// Color emoji everywhere text is drawn. The bundled emoji is registered under
// a private family and goes right after the primary UI font in the sans-serif
// and system-ui stacks, ahead of monochrome symbol fonts; the primary keeps
// letters, digits and line height. It is also parley’s emoji fallback.
// Must run before the first window is created.
pub fn install_emoji() {
    let mut collection = slint::fontique_011::shared_collection();
    let blob = fontique::Blob::new(std::sync::Arc::new(NOTO_EMOJI));
    let Some((emoji, _)) = collection
        .register_fonts(
            blob,
            Some(fontique::FontInfoOverride {
                family_name: Some("Zapive Bundled Emoji"),
                ..Default::default()
            }),
        )
        .into_iter()
        .next()
    else {
        log::warn!("[fonts] the bundled emoji font did not register");
        return;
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
