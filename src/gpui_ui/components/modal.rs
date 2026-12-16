//! Modal layer with scrim and a centred panel (`modal.slint` +
//! `message-dialogs.slint`). Pointer clicks on the scrim and Esc dismiss when
//! `dismissible`; the panel itself swallows clicks. The open animation fades the
//! panel in; GPUI has no element scale transform, so `panel_scale` is only
//! informational (Slint also scales 0.96 -> 1.0).

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::gpui_ui::theme::{self, Color};

pub const PANEL_RADIUS: f32 = 20.0;
pub const PANEL_MARGIN: f32 = 16.0;
pub const OPEN_MS: u64 = 180;

/// Panel scale during the open animation (`0.96 + 0.04 * progress`).
pub fn panel_scale(progress: f32) -> f32 {
    0.96 + 0.04 * progress.clamp(0.0, 1.0)
}

/// Panel width: the preferred width capped by the window minus the margin
/// (`min(480px, win-width - 32px)`).
pub fn panel_width(preferred: f32, window_width: f32) -> f32 {
    preferred.min(window_width - PANEL_MARGIN * 2.0).max(0.0)
}

type DismissHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;

#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    width: f32,
    dismissible: bool,
    label: Option<SharedString>,
    on_dismiss: Option<DismissHandler>,
    children: Vec<AnyElement>,
}

impl Modal {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            width: 480.0,
            dismissible: true,
            label: None,
            on_dismiss: None,
            children: Vec::new(),
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn dismissible(mut self, dismissible: bool) -> Self {
        self.dismissible = dismissible;
        self
    }

    /// Accessible name of the dialog.
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Box::new(handler));
        self
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = theme::palette(cx);
        let width = panel_width(self.width, f32::from(window.viewport_size().width));
        let dismissible = self.dismissible;
        let handler = self.on_dismiss.map(std::rc::Rc::new);
        let on_scrim = handler.clone();
        let on_key = handler;
        let id = self.id;
        let anim_id = ElementId::NamedChild(std::sync::Arc::new(id.clone()), "open".into());
        // Esc only reaches `on_key_down` while focus is inside the overlay, so
        // the modal takes focus when it opens and keeps it unless a child
        // (e.g. a text field) already holds it.
        let focus = window
            .use_keyed_state(
                ElementId::NamedChild(std::sync::Arc::new(id.clone()), "focus".into()),
                cx,
                |_, cx| cx.focus_handle(),
            )
            .read(cx)
            .clone();
        if !focus.contains_focused(window, cx) {
            focus.focus(window, cx);
        }

        let panel = div()
            .id("modal-panel")
            .relative()
            .flex()
            .flex_col()
            .w(px(width))
            .rounded(px(PANEL_RADIUS))
            .overflow_hidden()
            .bg(p.panel)
            .when(p.glass, |d| d.border_1().border_color(p.glass_rim))
            .shadow(vec![
                BoxShadow::new(px(0.), px(12.), Color(0x0000_0059).hsla()).blur_radius(px(32.)),
            ])
            .occlude()
            .when(p.glass, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .rounded(px(PANEL_RADIUS))
                        .bg(p.glass_sheen()),
                )
            })
            .child(div().relative().flex().flex_col().children(self.children))
            .with_animation(
                anim_id,
                Animation::new(Duration::from_millis(OPEN_MS)).with_easing(ease_out_quint()),
                |panel, progress| panel.opacity(progress),
            );

        div()
            .id(id)
            .track_focus(&focus)
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(p.scrim)
            .occlude()
            .role(Role::Dialog)
            .when_some(self.label, |d, label| d.aria_label(label))
            .on_key_down(move |event, window, cx| {
                if dismissible && event.keystroke.key == "escape" {
                    if let Some(handler) = &on_key {
                        handler(window, cx);
                        cx.stop_propagation();
                    }
                }
            })
            .on_click(move |_, window, cx| {
                if dismissible && let Some(handler) = &on_scrim {
                    handler(window, cx);
                }
            })
            .child(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_runs_from_96_to_100_percent() {
        assert!((panel_scale(0.0) - 0.96).abs() < 1e-6);
        assert!((panel_scale(1.0) - 1.0).abs() < 1e-6);
        assert!((panel_scale(2.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn width_is_capped_by_the_window() {
        assert_eq!(panel_width(480.0, 1100.0), 480.0);
        assert_eq!(panel_width(480.0, 400.0), 368.0);
        assert_eq!(panel_width(480.0, 10.0), 0.0);
    }
}
