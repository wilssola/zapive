//! Design tokens for the GPUI frontend.
//!
//! Mirrors `ui/components/theme.slint`: every surface colour is resolved here
//! for the four dark/light x glass/opaque combinations, so components never
//! branch on the style themselves. `Palette` and `Palette::resolve` were
//! generated from the Slint expressions; the tests pin representative values.
//!
//! Glass policy: on Windows the window asks for the Mica backdrop and falls
//! back to opaque (`effective_glass`); there is no custom acrylic. `glass` is
//! true only while the OS backdrop is live, the "glass" style is selected and
//! the window is active.

use gpui_kit::*;

pub const MOTION_SLOW_MS: u64 = 300;

/// An sRGB colour with straight alpha, stored as `0xRRGGBBAA` like Slint's
/// `#rrggbbaa` literals.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color(pub u32);

impl Color {
    pub const TRANSPARENT: Color = Color(0x0000_0000);
    pub const WHITE: Color = Color(0xffff_ffff);

    pub fn rgba(self) -> Rgba {
        gpui_kit::rgba(self.0)
    }

    pub fn hsla(self) -> Hsla {
        self.rgba().into()
    }

    pub fn alpha_u8(self) -> u8 {
        (self.0 & 0xff) as u8
    }

    /// Slint `with-alpha`: replaces the alpha channel.
    pub fn with_alpha(self, alpha: f32) -> Color {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
        Color((self.0 & 0xffff_ff00) | a)
    }

    /// Slint `brighter(factor)`: HSV value multiplied by `1 + factor`, clamped
    /// at full value, which scales every RGB channel by the same amount.
    pub fn brighter(self, factor: f32) -> Color {
        let [r, g, b, a] = self.0.to_be_bytes();
        let max = r.max(g).max(b) as f32;
        let scale = if max <= 0.0 { 1.0 } else { (1.0 + factor).min(255.0 / max) };
        let channel = |v: u8| ((v as f32) * scale).clamp(0.0, 255.0).round() as u8;
        Color(u32::from_be_bytes([channel(r), channel(g), channel(b), a]))
    }

    /// Slint `darker(factor)`: HSV value divided by `1 + factor`, which scales
    /// every RGB channel by the same amount.
    pub fn darker(self, factor: f32) -> Color {
        let [r, g, b, a] = self.0.to_be_bytes();
        let scale = 1.0 / (1.0 + factor);
        let channel = |v: u8| ((v as f32) * scale).clamp(0.0, 255.0).round() as u8;
        Color(u32::from_be_bytes([channel(r), channel(g), channel(b), a]))
    }
}

impl From<Color> for Hsla {
    fn from(color: Color) -> Hsla {
        color.hsla()
    }
}

impl From<Color> for Rgba {
    fn from(color: Color) -> Rgba {
        color.rgba()
    }
}

impl From<Color> for Fill {
    fn from(color: Color) -> Fill {
        color.rgba().into()
    }
}

impl From<Color> for Background {
    fn from(color: Color) -> Background {
        color.rgba().into()
    }
}

/// Window backdrop rule shared with Slint's `AppWindow.glass`: glass only while
/// the native backdrop is live, the glass style is chosen and the window is
/// focused (an unfocused backdrop turns grey, so fall back to opaque).
pub fn effective_glass(backdrop_live: bool, style_glass: bool, window_active: bool) -> bool {
    backdrop_live && style_glass && window_active
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub glass: bool,
    pub glass_fill: Color,
    pub glass_fill_strong: Color,
    pub glass_fill_soft: Color,
    pub glass_rim: Color,
    pub glass_rim_soft: Color,
    pub glass_shadow: Color,
    pub glass_divider: Color,
    pub bg: Color,
    pub panel: Color,
    pub header: Color,
    pub sidebar: Color,
    pub rail: Color,
    pub field: Color,
    pub field_border: Color,
    pub card: Color,
    pub tile: Color,
    pub well: Color,
    pub text: Color,
    pub text_dim: Color,
    pub border: Color,
    pub hover: Color,
    pub menu_hover: Color,
    pub selected: Color,
    pub conv_bg: Color,
    pub wp_default_bg: Color,
    pub wp_default_fg: Color,
    pub day_bg: Color,
    pub day_border: Color,
    pub conversation_divider: Color,
    pub bubble_in: Color,
    pub bubble_out: Color,
    pub bubble_rim: Color,
    pub bubble_text: Color,
    pub time_out: Color,
    pub bubble_action: Color,
    pub accent: Color,
    pub accent_text: Color,
    pub chip_bg: Color,
    pub chip_active_bg: Color,
    pub chip_active_border: Color,
    pub rail_active: Color,
    pub chat_active: Color,
    pub chat_active_border: Color,
    pub icon: Color,
    pub pill: Color,
    pub sender: Color,
    pub danger: Color,
    pub glass_fill_cover: Color,
    pub glass_fill_panel: Color,
    pub dock: Color,
    pub viewer: Color,
    pub badge_cut: Color,
    pub media_chip: Color,
    pub media_chip_soft: Color,
    pub media_track: Color,
    pub read: Color,
    pub selection: Color,
    pub warning: Color,
    pub danger_solid: Color,
    pub send: Color,
    pub control: Color,
    pub scrim: Color,
}

impl Palette {
    pub fn resolve(dark: bool, glass: bool) -> Palette {
        let glass_fill = if dark { Color(0x121c_2466) } else { Color(0xffff_ffa6) };
        let glass_fill_strong = if dark { Color(0x1a26_32d9) } else { Color(0xffff_fff0) };
        let glass_fill_soft = if dark { Color(0xffff_ff16) } else { Color(0xffff_ffb8) };
        let glass_rim = if dark { Color(0xffff_ff2a) } else { Color(0xffff_ffff) };
        let glass_rim_soft = if dark { Color(0xffff_ff1c) } else { Color(0xffff_ffcc) };
        let glass_shadow = if dark { Color(0x0000_0066) } else { Color(0x1b2d_4040) };
        let glass_divider = if dark { Color(0xffff_ff18) } else { Color(0x1b2d_4026) };
        let bg = if dark { Color(0x111b_21ff) } else { Color(0xf0f2_f5ff) };
        let panel = if glass { glass_fill_strong } else { if dark { Color(0x202c_33ff) } else { Color(0xffff_ffff) } };
        let header = if glass { glass_fill } else { if dark { Color(0x202c_33ff) } else { Color(0xf0f2_f5ff) } };
        let sidebar = if glass { glass_fill } else { if dark { Color(0x111b_21ff) } else { Color(0xffff_ffff) } };
        let rail = if glass { glass_fill } else { if dark { Color(0x1c2c_35ff) } else { Color(0xf0f2_f5ff) } };
        let field = if glass { glass_fill_soft } else { if dark { Color(0x1e2b_34ff) } else { Color(0xffff_ffff) } };
        let field_border = if glass { glass_rim_soft } else { if dark { Color(0x2b3b_46ff) } else { Color(0xe0e4_e7ff) } };
        let card = if glass { glass_fill_soft } else { if dark { Color(0x101f_27ff) } else { Color(0xffff_ffff) } };
        let tile = if glass { if dark { Color(0xffff_ff1c) } else { Color(0xffff_ffb0) } } else { if dark { Color(0x2939_44ff) } else { Color(0xf0f2_f5ff) } };
        let well = if glass { if dark { Color(0x0000_002e) } else { Color(0x1b2d_4014) } } else { if dark { Color(0x1721_26ff) } else { Color(0xdfe5_e8ff) } };
        let text = if dark { Color(0xe9ed_efff) } else { if glass { Color(0x0b14_1aff) } else { Color(0x111b_21ff) } };
        let text_dim = if glass { if dark { Color(0xb4c2_caff) } else { Color(0x4354_5eff) } } else { if dark { Color(0x8696_a0ff) } else { Color(0x6677_81ff) } };
        let border = if glass { glass_divider } else { if dark { Color(0x222d_34ff) } else { Color(0xe0e4_e7ff) } };
        let hover = if glass { if dark { Color(0xffff_ff16) } else { Color(0xffff_ff99) } } else { if dark { Color(0x202c_33ff) } else { Color(0xf5f6_f6ff) } };
        let menu_hover = if glass { if dark { Color(0xffff_ff26) } else { Color(0x1b2d_401a) } } else { if dark { Color(0x2a39_42ff) } else { Color(0xe9ed_efff) } };
        let selected = if glass { if dark { Color(0xffff_ff26) } else { Color(0xffff_ffbf) } } else { if dark { Color(0x2a39_42ff) } else { Color(0xf0f2_f5ff) } };
        let conv_bg = if dark { Color(0x101c_23ff) } else { Color(0xefea_e2ff) };
        let wp_default_bg = if dark { Color(0x0b1a_20ff) } else { Color(0xefea_e2ff) };
        let wp_default_fg = if dark { Color(0xffff_ff10) } else { Color(0x111b_2116) };
        let day_bg = if glass { glass_fill_strong } else { if dark { Color(0x1b2a_33ff) } else { Color(0xffff_ffff) } };
        let day_border = if glass { if dark { glass_rim_soft } else { Color(0x1b2d_4026) } } else { if dark { Color(0x2637_41ff) } else { Color(0xe0e4_e7ff) } };
        let conversation_divider = if glass { glass_divider } else { if dark { Color(0x293b_45ff) } else { Color(0xd5dc_d9ff) } };
        let bubble_in = if glass { if dark { Color(0x2b3f_4f88) } else { Color(0xffff_ffee) } } else { if dark { Color(0x1f2e_37ff) } else { Color(0xffff_ffff) } };
        let bubble_out = if glass { if dark { Color(0x0082_6ad0) } else { Color(0xd3f6_cdf0) } } else { if dark { Color(0x005c_4bff) } else { Color(0xd9fd_d3ff) } };
        let bubble_rim = if glass { if dark { Color(0xffff_ff2a) } else { Color(0x1b2d_4029) } } else { Color::TRANSPARENT };
        let bubble_text = if dark { Color(0xf1f5_f6ff) } else { Color(0x0b14_1aff) };
        let time_out = if glass { if dark { Color(0xd6ef_e8ff) } else { Color(0x3d5f_4fff) } } else { if dark { Color(0x99be_b5ff) } else { Color(0x587a_68ff) } };
        let bubble_action = if dark { Color(0xffff_ffff) } else { Color(0x005c_4bff) };
        let accent = if dark { Color(0x00a8_84ff) } else { Color(0x0080_69ff) };
        let accent_text = if dark { Color(0x39d9_9bff) } else { Color(0x0080_69ff) };
        let chip_bg = if glass { glass_fill_soft } else { if dark { Color(0x202c_33ff) } else { Color(0xf0f2_f5ff) } };
        let chip_active_bg = if glass { if dark { Color(0x00a8_8442) } else { Color(0x0080_6522) } } else { if dark { Color(0x1647_37ff) } else { Color(0xd9fd_d3ff) } };
        let chip_active_border = if dark { Color(0x239b_66ff) } else { Color(0x0080_69ff) };
        let rail_active = if glass { if dark { Color(0x00a8_8440) } else { Color(0x0080_6526) } } else { if dark { Color(0x1a3d_37ff) } else { Color(0xd9fd_d3ff) } };
        let chat_active = if glass { if dark { Color(0x00a8_8430) } else { Color(0x0080_6522) } } else { if dark { Color(0x182f_30ff) } else { Color(0xe2f3_e9ff) } };
        let chat_active_border = if dark { Color(0x2550_44ff) } else { Color(0xa6d8_bfff) };
        let icon = if dark { Color(0xaeba_c1ff) } else { Color(0x5465_6fff) };
        let pill = if glass { glass_fill_strong } else { if dark { Color(0x2331_38ff) } else { Color(0xffff_ffff) } };
        let sender = if dark { Color(0x39c8_edff) } else { Color(0x027e_b5ff) };
        let danger = if dark { Color(0xf477_83ff) } else { Color(0xd93a_49ff) };
        let glass_fill_cover = if dark { Color(0x141f_28f0) } else { Color(0xfafc_fcf6) };
        let glass_fill_panel = if dark { Color(0x1622_2cb0) } else { Color(0xffff_fff0) };
        let dock = if glass { glass_fill } else { if dark { Color(0x0b14_1a28) } else { Color(0xffff_ff28) } };
        let viewer = if glass { glass_fill_strong } else { if dark { Color(0x0b14_1aff) } else { Color(0xe9ed_efff) } };
        let badge_cut = if glass { Color(0x0000_0000) } else { rail };
        let media_chip = Color(0x0000_00a0);
        let media_chip_soft = Color(0x0000_0050);
        let media_track = Color(0x8696_a060);
        let read = Color(0x53bd_ebff);
        let selection = Color(0x3390_ecff);
        let warning = Color(0xd990_28ff);
        let danger_solid = Color(0xf05d_4dff);
        let send = Color(0x2188_5bff);
        let control = if glass { if dark { Color(0xffff_ff26) } else { Color(0xffff_ffb0) } } else { if dark { Color(0x2a39_42ff) } else { Color(0xd1d7_dbff) } };
        let scrim = if glass { if dark { Color(0x0000_004d) } else { Color(0x1b2d_4033) } } else { Color(0x0000_0088) };
        Palette {
            dark,
            glass,
            glass_fill,
            glass_fill_strong,
            glass_fill_soft,
            glass_rim,
            glass_rim_soft,
            glass_shadow,
            glass_divider,
            bg,
            panel,
            header,
            sidebar,
            rail,
            field,
            field_border,
            card,
            tile,
            well,
            text,
            text_dim,
            border,
            hover,
            menu_hover,
            selected,
            conv_bg,
            wp_default_bg,
            wp_default_fg,
            day_bg,
            day_border,
            conversation_divider,
            bubble_in,
            bubble_out,
            bubble_rim,
            bubble_text,
            time_out,
            bubble_action,
            accent,
            accent_text,
            chip_bg,
            chip_active_bg,
            chip_active_border,
            rail_active,
            chat_active,
            chat_active_border,
            icon,
            pill,
            sender,
            danger,
            glass_fill_cover,
            glass_fill_panel,
            dock,
            viewer,
            badge_cut,
            media_chip,
            media_chip_soft,
            media_track,
            read,
            selection,
            warning,
            danger_solid,
            send,
            control,
            scrim,
        }
    }

    pub fn tokens(&self) -> Vec<(&'static str, Color)> {
        vec![
            ("glass-fill", self.glass_fill),
            ("glass-fill-strong", self.glass_fill_strong),
            ("glass-fill-soft", self.glass_fill_soft),
            ("glass-rim", self.glass_rim),
            ("glass-rim-soft", self.glass_rim_soft),
            ("glass-shadow", self.glass_shadow),
            ("glass-divider", self.glass_divider),
            ("bg", self.bg),
            ("panel", self.panel),
            ("header", self.header),
            ("sidebar", self.sidebar),
            ("rail", self.rail),
            ("field", self.field),
            ("field-border", self.field_border),
            ("card", self.card),
            ("tile", self.tile),
            ("well", self.well),
            ("text", self.text),
            ("text-dim", self.text_dim),
            ("border", self.border),
            ("hover", self.hover),
            ("menu-hover", self.menu_hover),
            ("selected", self.selected),
            ("conv-bg", self.conv_bg),
            ("wp-default-bg", self.wp_default_bg),
            ("wp-default-fg", self.wp_default_fg),
            ("day-bg", self.day_bg),
            ("day-border", self.day_border),
            ("conversation-divider", self.conversation_divider),
            ("bubble-in", self.bubble_in),
            ("bubble-out", self.bubble_out),
            ("bubble-rim", self.bubble_rim),
            ("bubble-text", self.bubble_text),
            ("time-out", self.time_out),
            ("bubble-action", self.bubble_action),
            ("accent", self.accent),
            ("accent-text", self.accent_text),
            ("chip-bg", self.chip_bg),
            ("chip-active-bg", self.chip_active_bg),
            ("chip-active-border", self.chip_active_border),
            ("rail-active", self.rail_active),
            ("chat-active", self.chat_active),
            ("chat-active-border", self.chat_active_border),
            ("icon", self.icon),
            ("pill", self.pill),
            ("sender", self.sender),
            ("danger", self.danger),
            ("glass-fill-cover", self.glass_fill_cover),
            ("glass-fill-panel", self.glass_fill_panel),
            ("dock", self.dock),
            ("viewer", self.viewer),
            ("badge-cut", self.badge_cut),
            ("media-chip", self.media_chip),
            ("media-chip-soft", self.media_chip_soft),
            ("media-track", self.media_track),
            ("read", self.read),
            ("selection", self.selection),
            ("warning", self.warning),
            ("danger-solid", self.danger_solid),
            ("send", self.send),
            ("control", self.control),
            ("scrim", self.scrim),
        ]
    }

    /// Slint `wallpaper-bg`: translucent in glass so the backdrop shows through.
    /// `custom` is the user wallpaper colour (`Theme.wp-custom-bg`) when set.
    pub fn wallpaper_bg(&self, custom: Option<Color>) -> Color {
        let base = custom.unwrap_or(self.wp_default_bg);
        if self.glass {
            base.with_alpha(if self.dark { 0.5 } else { 0.62 })
        } else {
            base
        }
    }

    /// Slint `wallpaper-fg` (doodle ink).
    pub fn wallpaper_fg(&self, custom: Option<Color>) -> Color {
        custom.unwrap_or(self.wp_default_fg)
    }

    /// Slint `glass-sheen`. GPUI gradients have two stops, so the four Slint
    /// stops collapse to the bright start fading out at 60% (the faint tail
    /// at 100% is dropped).
    pub fn glass_sheen(&self) -> Background {
        let (from, to) = if self.dark {
            (Color(0xffff_ff24), Color(0xffff_ff00))
        } else {
            (Color(0xffff_ffb0), Color(0xffff_ff00))
        };
        linear_gradient(135.0, linear_color_stop(from.hsla(), 0.0), linear_color_stop(to.hsla(), 0.6))
    }

}

impl Palette {
    /// Keyboard focus outline (Slint `FocusRing`): 2px accent ring drawn
    /// outside the element, so it never shifts the layout.
    pub fn focus_ring(&self) -> Vec<BoxShadow> {
        vec![BoxShadow::new(px(0.), px(0.), self.accent.hsla()).spread_radius(px(2.))]
    }

    /// Border colour of a card-like surface: bright rim on glass, divider otherwise
    /// (Slint `glass ? glass-rim-soft : border`).
    pub fn card_border(&self) -> Color {
        if self.glass { self.glass_rim_soft } else { self.border }
    }
}

/// Global theme state read by every component through `palette(cx)`.
pub struct ThemeState {
    pub palette: Palette,
}

impl Global for ThemeState {}

/// Installs (or replaces) the theme. Callers refresh windows afterwards.
pub fn install(cx: &mut App, dark: bool, glass: bool) {
    cx.set_global(ThemeState { palette: Palette::resolve(dark, glass) });
}

/// Current palette; resolves the default (dark, opaque) when nothing was installed.
pub fn palette(cx: &App) -> Palette {
    cx.try_global::<ThemeState>()
        .map(|state| state.palette)
        .unwrap_or_else(|| Palette::resolve(true, false))
}

/// Initials-avatar colours (`ui/components/avatar.slint`).
pub const AVATAR_COLORS: [Color; 8] = [
    Color(0x6bcb_efff),
    Color(0xe17a_b0ff),
    Color(0x91ab_01ff),
    Color(0xf05d_4dff),
    Color(0xffbc_38ff),
    Color(0x8b7a_ddff),
    Color(0x02a6_98ff),
    Color(0xee6e_51ff),
];

pub fn avatar_color(color_idx: usize) -> Color {
    AVATAR_COLORS[color_idx % AVATAR_COLORS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_combinations_match_slint() {
        let dark_opaque = Palette::resolve(true, false);
        assert_eq!(dark_opaque.bg, Color(0x111b_21ff));
        assert_eq!(dark_opaque.panel, Color(0x202c_33ff));
        assert_eq!(dark_opaque.text, Color(0xe9ed_efff));
        assert_eq!(dark_opaque.accent, Color(0x00a8_84ff));

        let dark_glass = Palette::resolve(true, true);
        assert_eq!(dark_glass.panel, Color(0x1a26_32d9));
        assert_eq!(dark_glass.header, Color(0x121c_2466));
        assert_eq!(dark_glass.text_dim, Color(0xb4c2_caff));

        let light_opaque = Palette::resolve(false, false);
        assert_eq!(light_opaque.bg, Color(0xf0f2_f5ff));
        assert_eq!(light_opaque.text, Color(0x111b_21ff));
        assert_eq!(light_opaque.accent, Color(0x0080_69ff));
        assert_eq!(light_opaque.sidebar, Color(0xffff_ffff));

        let light_glass = Palette::resolve(false, true);
        assert_eq!(light_glass.text, Color(0x0b14_1aff));
        assert_eq!(light_glass.glass_fill_soft, Color(0xffff_ffb8));
        assert_eq!(light_glass.hover, Color(0xffff_ff99));
        assert_eq!(light_glass.bubble_rim, Color(0x1b2d_4029));
    }

    #[test]
    fn opaque_palette_has_no_translucent_surfaces() {
        for dark in [true, false] {
            let p = Palette::resolve(dark, false);
            for (name, color) in [
                ("panel", p.panel),
                ("header", p.header),
                ("sidebar", p.sidebar),
                ("rail", p.rail),
                ("field", p.field),
                ("card", p.card),
                ("bg", p.bg),
            ] {
                assert_eq!(color.alpha_u8(), 0xff, "{name} dark={dark}");
            }
            assert_eq!(p.badge_cut, p.rail);
        }
        assert_eq!(Palette::resolve(true, true).badge_cut, Color::TRANSPARENT);
    }

    #[test]
    fn wallpaper_is_translucent_only_in_glass() {
        let opaque = Palette::resolve(true, false);
        assert_eq!(opaque.wallpaper_bg(None), Color(0x0b1a_20ff));
        let glass = Palette::resolve(true, true);
        assert_eq!(glass.wallpaper_bg(None).alpha_u8(), 128);
        assert_eq!(Palette::resolve(false, true).wallpaper_bg(None).alpha_u8(), 158);
        assert_eq!(glass.wallpaper_bg(Some(Color(0x1234_56ff))).0 >> 8, 0x12_3456);
    }

    #[test]
    fn color_helpers() {
        assert_eq!(Color(0x00a8_84ff).with_alpha(0.0), Color(0x00a8_8400));
        assert_eq!(Color(0xff00_00ff).darker(1.0), Color(0x8000_00ff));
        assert_eq!(Color(0x00a8_84ff).darker(0.0), Color(0x00a8_84ff));
        assert_eq!(Color(0x4000_00ff).brighter(1.0), Color(0x8000_00ff));
        assert_eq!(Color(0x00a8_84ff).brighter(0.0), Color(0x00a8_84ff));
        assert_eq!(Color(0x8000_00ff).brighter(5.0), Color(0xff00_00ff));
    }

    #[test]
    fn glass_needs_backdrop_style_and_focus() {
        assert!(effective_glass(true, true, true));
        assert!(!effective_glass(false, true, true));
        assert!(!effective_glass(true, false, true));
        assert!(!effective_glass(true, true, false));
    }

    #[test]
    fn avatar_colors_wrap() {
        assert_eq!(avatar_color(0), Color(0x6bcb_efff));
        assert_eq!(avatar_color(8), avatar_color(0));
    }

    #[test]
    fn token_list_covers_every_field() {
        assert_eq!(Palette::resolve(true, false).tokens().len(), 62);
    }
}
