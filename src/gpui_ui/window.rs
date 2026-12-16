use gpui_kit::component::TitleBar;
use gpui_kit::*;

use super::platform::{self, ThemeStyle};
use crate::frontend::i18n::{self, Locale};

pub const DEFAULT_SIZE: (f32, f32) = (1100.0, 700.0);
pub const MIN_SIZE: (f32, f32) = (640.0, 420.0);

// Demo-only automation: the hook (and the `--gpui-hook*` flags that arm it) does
// not exist in builds without the `demo` feature.
#[cfg(feature = "demo")]
#[derive(Clone, Debug, PartialEq)]
pub struct HookConfig {
    pub select_index: Option<usize>,
    pub exit_after_ms: u64,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub dark: bool,
    pub glass: bool,
    pub locale: Locale,
    pub size: (f32, f32),
    #[cfg(feature = "demo")]
    pub hook: Option<HookConfig>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            dark: true,
            glass: true,
            locale: Locale::Pt,
            size: DEFAULT_SIZE,
            #[cfg(feature = "demo")]
            hook: None,
        }
    }
}

fn value_of(args: &[String], name: &str) -> Option<String> {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == name {
            return it.next().cloned();
        }
        if let Some(rest) = arg.strip_prefix(name).and_then(|r| r.strip_prefix('=')) {
            return Some(rest.to_string());
        }
    }
    None
}

impl Config {
    pub fn from_args(args: &[String]) -> Result<Config, String> {
        let mut cfg = Config::default();
        match value_of(args, "--demo-theme").as_deref() {
            None | Some("dark") => cfg.dark = true,
            Some("light") => cfg.dark = false,
            Some(other) => return Err(format!("unknown --demo-theme `{other}` (dark|light)")),
        }
        match value_of(args, "--demo-style").as_deref() {
            None | Some("glass") => cfg.glass = true,
            Some("opaque") => cfg.glass = false,
            Some(other) => return Err(format!("unknown --demo-style `{other}` (glass|opaque)")),
        }
        match value_of(args, "--demo-lang").as_deref() {
            None | Some("pt") => cfg.locale = Locale::Pt,
            Some("en") => cfg.locale = Locale::En,
            Some(other) => return Err(format!("unknown --demo-lang `{other}` (en|pt)")),
        }
        if let Some(text) = value_of(args, "--demo-size") {
            let parsed = text
                .split_once('x')
                .and_then(|(w, h)| Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?)))
                .filter(|(w, h)| *w >= MIN_SIZE.0 && *h >= MIN_SIZE.1);
            cfg.size = parsed.ok_or_else(|| {
                format!("invalid --demo-size `{text}` (expected WxH >= {}x{})", MIN_SIZE.0, MIN_SIZE.1)
            })?;
        }
        #[cfg(feature = "demo")]
        if args.iter().any(|a| a == "--gpui-hook" || a.starts_with("--gpui-hook-")) {
            let select_index = match value_of(args, "--gpui-hook-select") {
                Some(v) => Some(v.parse::<usize>().map_err(|_| format!("invalid --gpui-hook-select `{v}`"))?),
                None => None,
            };
            let exit_after_ms = match value_of(args, "--gpui-hook-exit") {
                Some(v) => v.parse::<u64>().map_err(|_| format!("invalid --gpui-hook-exit `{v}`"))?,
                None => 4000,
            };
            cfg.hook = Some(HookConfig { select_index, exit_after_ms });
        }
        Ok(cfg)
    }

    pub fn style(&self) -> ThemeStyle {
        if self.glass { ThemeStyle::Glass } else { ThemeStyle::Opaque }
    }

    /// Background the window is created with (the window starts focused):
    /// the platform decides whether glass is possible (Mica on Windows,
    /// vibrancy on macOS, opaque on Linux).
    pub fn backdrop(&self) -> WindowBackgroundAppearance {
        platform::initial_background(self.style())
    }

    pub fn translucent(&self) -> bool {
        self.backdrop() != WindowBackgroundAppearance::Opaque
    }
}

pub fn options(cfg: &Config, cx: &App) -> WindowOptions {
    let mut options = TitleBar::window_options();
    if let Some(titlebar) = options.titlebar.as_mut() {
        titlebar.title = Some(platform::WINDOW_TITLE.into());
    }
    options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
        None,
        size(px(cfg.size.0), px(cfg.size.1)),
        cx,
    )));
    options.window_min_size = Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1)));
    options.window_background = cfg.backdrop();
    options
}

pub fn open<V: Render>(
    cfg: &Config,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)> {
    let options = options(cfg, cx);
    gpui_kit::open_window(options, cx, build)
}

pub fn apply_locale(cfg: &Config) {
    i18n::set_locale(cfg.locale);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn defaults_are_dark_glass_pt() {
        let cfg = Config::from_args(&args(&["--demo", "--gpui"])).unwrap();
        assert!(cfg.dark && cfg.glass);
        assert_eq!(cfg.locale, Locale::Pt);
        assert_eq!(cfg.size, DEFAULT_SIZE);
        #[cfg(feature = "demo")]
        assert!(cfg.hook.is_none());
    }

    #[test]
    fn parses_theme_style_lang_size() {
        let cfg = Config::from_args(&args(&[
            "--demo-theme=light",
            "--demo-style",
            "opaque",
            "--demo-lang=en",
            "--demo-size=1280x800",
        ]))
        .unwrap();
        assert!(!cfg.dark && !cfg.glass);
        assert_eq!(cfg.locale, Locale::En);
        assert_eq!(cfg.size, (1280.0, 800.0));
        assert_eq!(cfg.backdrop(), WindowBackgroundAppearance::Opaque);
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config::from_args(&args(&["--demo-theme=blue"])).is_err());
        assert!(Config::from_args(&args(&["--demo-size=100x100"])).is_err());
    }

    #[cfg(feature = "demo")]
    #[test]
    fn hook_only_with_explicit_flag() {
        let cfg = Config::from_args(&args(&["--gpui-hook-select=2", "--gpui-hook-exit=500"])).unwrap();
        assert_eq!(cfg.hook, Some(HookConfig { select_index: Some(2), exit_after_ms: 500 }));
    }

    #[test]
    fn backdrop_follows_the_platform_contract() {
        let glass = Config::default();
        assert_eq!(glass.backdrop(), platform::initial_background(ThemeStyle::Glass));
        let opaque = Config { glass: false, ..Config::default() };
        assert_eq!(opaque.backdrop(), WindowBackgroundAppearance::Opaque);
        assert!(!opaque.translucent());
    }
}
