// A left-button drag over the conversation, followed from the window events:
// the bubble's text field keeps the pointer for itself, so nothing inside
// the UI sees the drag leave it.
use super::*;

const SCROLL_STEP: f32 = 18.0;
const SCROLL_EVERY: Duration = Duration::from_millis(30);

#[derive(Default)]
pub struct MessageDrag {
    from: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    scroll: slint::Timer,
    heading: f32,
}

impl MessageDrag {
    pub fn pressed(&mut self, ui: &AppWindow, x: f32, y: f32) {
        let at = ui.invoke_message_drag_y(x, y);
        self.from.set((at >= 0.0).then_some(at));
    }

    pub fn moved(&mut self, ui: &AppWindow, x: f32, y: f32) {
        let Some(from) = self.from.get() else {
            return;
        };
        let to = ui.invoke_message_drag_y(x, y);
        if to >= 0.0 {
            ui_apply(move |b| b.text_drag(from, to));
        }
        let direction = ui.invoke_message_drag_edge(y);
        if direction == 0.0 {
            self.scroll.stop();
            return;
        }
        // Restarting on every move would keep a moving pointer from ever
        // reaching the next tick.
        if self.scroll.running() && self.heading == direction {
            return;
        }
        self.heading = direction;
        let weak = ui.as_weak();
        let held = self.from.clone();
        self.scroll
            .start(slint::TimerMode::Repeated, SCROLL_EVERY, move || {
                let (Some(ui), Some(from)) = (weak.upgrade(), held.get()) else {
                    return;
                };
                if !ui.get_select_mode() {
                    return;
                }
                ui.invoke_scroll_messages_by(direction * SCROLL_STEP);
                let edge = if direction < 0.0 { 0.0 } else { f32::MAX };
                ui_apply(move |b| b.text_drag(from, edge));
            });
    }

    pub fn released(&mut self) {
        self.from.set(None);
        self.scroll.stop();
        ui_apply(|b| b.drag_anchor = None);
    }
}
