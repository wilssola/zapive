//! Replaces the graphics surface when it may have stopped presenting.
//!
//! After a display change on Windows (another resolution, a virtual or remote
//! monitor) the OpenGL context can go on accepting frames that never reach the
//! screen, with no error: the last picture stays, stretched over the window.

use std::cell::RefCell;

use slint::winit_030::WinitWindowAccessor;

/// Position, size and scale (in thousandths) of one monitor.
type Monitor = (i32, i32, u32, u32, u32);

#[derive(Default)]
pub struct SurfaceWatch {
    monitors: Vec<Monitor>,
    away: bool,
}

impl SurfaceWatch {
    /// True when the surface should be rebuilt: the window is back from being
    /// minimized or hidden, or the monitors changed while it was on screen.
    fn observe(&mut self, visible: bool, mut monitors: Vec<Monitor>) -> bool {
        if !visible {
            self.away = true;
            return false;
        }
        monitors.sort_unstable();
        let changed = !self.monitors.is_empty() && self.monitors != monitors;
        self.monitors = monitors;
        std::mem::take(&mut self.away) || changed
    }
}

pub fn check(window: &slint::Window, watch: &RefCell<SurfaceWatch>) {
    window.with_winit_window(|winit| {
        let visible = winit.is_minimized() != Some(true) && winit.is_visible() != Some(false);
        let monitors = winit
            .available_monitors()
            .map(|monitor| {
                let position = monitor.position();
                let size = monitor.size();
                let scale = (monitor.scale_factor() * 1000.0) as u32;
                (position.x, position.y, size.width, size.height, scale)
            })
            .collect();
        if watch.borrow_mut().observe(visible, monitors) {
            i_slint_renderer_skia::request_surface_rebuild();
            // Asked of winit directly: Slint ignores a request while it still
            // counts an earlier redraw, possibly a lost one, as pending.
            winit.request_redraw();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const DESK: Monitor = (0, 0, 2560, 1440, 1000);
    const REMOTE: Monitor = (2560, 0, 1920, 1080, 1000);

    #[test]
    fn a_steady_window_is_left_alone() {
        let mut watch = SurfaceWatch::default();
        assert!(!watch.observe(true, vec![DESK, REMOTE]));
        assert!(!watch.observe(true, vec![REMOTE, DESK]));
    }

    #[test]
    fn coming_back_rebuilds_once() {
        let mut watch = SurfaceWatch::default();
        assert!(!watch.observe(true, vec![DESK]));
        assert!(!watch.observe(false, vec![DESK]));
        assert!(watch.observe(true, vec![DESK]));
        assert!(!watch.observe(true, vec![DESK]));
    }

    #[test]
    fn a_monitor_change_rebuilds() {
        let mut watch = SurfaceWatch::default();
        assert!(!watch.observe(true, vec![DESK]));
        assert!(watch.observe(true, vec![DESK, REMOTE]));
        assert!(watch.observe(true, vec![REMOTE]));
    }
}
