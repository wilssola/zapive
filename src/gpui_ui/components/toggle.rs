//! On/off switch (`toggle.slint`): 42x24 track, 18px thumb.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color, Palette};

pub const TRACK_W: f32 = 42.0;
pub const TRACK_H: f32 = 24.0;
pub const THUMB: f32 = 18.0;
pub const THUMB_INSET: f32 = 3.0;

/// Left edge of the thumb inside the track.
pub fn thumb_left(on: bool) -> f32 {
    if on { TRACK_W - THUMB - THUMB_INSET } else { THUMB_INSET }
}

/// Track colour for each state (Slint `toggle.slint` background expression).
pub fn track_color(p: &Palette, on: bool) -> Color {
    if on {
        p.accent
    } else if p.glass {
        if p.dark { Color(0xffff_ff30) } else { Color(0x1b2d_4033) }
    } else if p.dark {
        Color(0x3b4a_54ff)
    } else {
        Color(0xc5cc_d1ff)
    }
}

type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    label: SharedString,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, on: bool, label: impl Into<SharedString>) -> Self {
        Self { id: id.into(), on, label: label.into(), disabled: false, on_change: None }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the requested new value; the owner updates its state.
    pub fn on_change(mut self, handler: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let on = self.on;
        let rim = if p.glass { p.glass_rim_soft } else { Color::TRANSPARENT };
        let mut track = div()
            .id(self.id)
            .relative()
            .flex_shrink_0()
            .w(px(TRACK_W))
            .h(px(TRACK_H))
            .rounded(px(TRACK_H / 2.0))
            .border_1()
            .border_color(rim)
            .bg(track_color(&p, on))
            .role(Role::Switch)
            .aria_label(self.label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .when(self.disabled, |d| d.opacity(0.5))
            .when(!self.disabled, |d| {
                d.focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .focus_visible(|s| s.shadow(p.focus_ring()))
            })
            .child(
                div()
                    .absolute()
                    .top(px(THUMB_INSET - 1.0))
                    .left(px(thumb_left(on) - 1.0))
                    .size(px(THUMB))
                    .rounded_full()
                    .bg(Color::WHITE)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(0.), Color(0x0000_0040).hsla()).blur_radius(px(2.)),
                    ]),
            );
        if !self.disabled && let Some(handler) = self.on_change {
            track = track.on_click(move |_, window, cx| handler(!on, window, cx));
        }
        track
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thumb_travels_between_insets() {
        assert_eq!(thumb_left(false), 3.0);
        assert_eq!(thumb_left(true), 21.0);
    }

    #[test]
    fn track_colour_matches_slint() {
        assert_eq!(track_color(&Palette::resolve(true, false), true), Color(0x00a8_84ff));
        assert_eq!(track_color(&Palette::resolve(true, false), false), Color(0x3b4a_54ff));
        assert_eq!(track_color(&Palette::resolve(false, false), false), Color(0xc5cc_d1ff));
        assert_eq!(track_color(&Palette::resolve(true, true), false), Color(0xffff_ff30));
        assert_eq!(track_color(&Palette::resolve(false, true), false), Color(0x1b2d_4033));
    }
}
