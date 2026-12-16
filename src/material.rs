// Which system materials the glass style can sit on. The list depends only on
// the operating system and its version, so it can be tested anywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Mica,
    Acrylic,
    LiquidGlass,
    Vibrancy,
    Blur,
}

// The saved choice that follows whatever the system does best.
pub const AUTO: &str = "auto";

impl Material {
    pub fn key(self) -> &'static str {
        match self {
            Self::Mica => "mica",
            Self::Acrylic => "acrylic",
            Self::LiquidGlass => "liquid-glass",
            Self::Vibrancy => "vibrancy",
            Self::Blur => "blur",
        }
    }

    // Product names, the same in every language.
    pub fn name(self) -> &'static str {
        match self {
            Self::Mica => "Mica",
            Self::Acrylic => "Acrylic",
            Self::LiquidGlass => "Liquid Glass",
            Self::Vibrancy => "Vibrancy",
            Self::Blur => "Blur",
        }
    }
}

// Best first. `version` is the Windows build, the macOS generation with Liquid
// Glass (26, or 0 without it), or on Linux whether the compositor can blur.
pub fn materials_for(os: &str, version: u32) -> &'static [Material] {
    use Material::{Acrylic, Blur, LiquidGlass, Mica, Vibrancy};
    match os {
        "windows" if version >= 22_000 => &[Mica, Acrylic],
        "windows" if version >= 17_763 => &[Acrylic],
        "macos" if version >= 26 => &[LiquidGlass, Vibrancy],
        "macos" => &[Vibrancy],
        "linux" if version > 0 => &[Blur],
        _ => &[],
    }
}

pub fn available() -> &'static [Material] {
    materials_for(std::env::consts::OS, crate::platform::backdrop_version())
}

// A choice this system cannot show (settings copied from another computer,
// say) falls back to the automatic one.
pub fn choose(saved: &str, available: &[Material]) -> Option<Material> {
    available
        .iter()
        .copied()
        .find(|material| material.key() == saved)
        .or_else(|| available.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_system_offers_only_what_it_can_draw() {
        use Material::*;
        assert_eq!(materials_for("windows", 26_100), [Mica, Acrylic]);
        assert_eq!(materials_for("windows", 19_045), [Acrylic]);
        assert!(materials_for("windows", 10_240).is_empty());
        assert_eq!(materials_for("macos", 26), [LiquidGlass, Vibrancy]);
        assert_eq!(materials_for("macos", 0), [Vibrancy]);
        assert_eq!(materials_for("linux", 1), [Blur]);
        assert!(materials_for("linux", 0).is_empty());
    }

    #[test]
    fn an_unavailable_choice_falls_back_to_the_best() {
        let windows = materials_for("windows", 26_100);
        assert_eq!(choose("acrylic", windows), Some(Material::Acrylic));
        assert_eq!(choose(AUTO, windows), Some(Material::Mica));
        assert_eq!(choose("liquid-glass", windows), Some(Material::Mica));
        assert_eq!(choose("mica", &[]), None);
    }
}
