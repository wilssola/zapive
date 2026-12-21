#[cfg(test)]
struct EmojiVariants {
    values: slint::ModelRc<slint::SharedString>,
}

#[cfg(test)]
impl Default for EmojiVariants {
    fn default() -> Self {
        Self { values: Default::default() }
    }
}

#[cfg(test)]
impl Clone for EmojiVariants {
    fn clone(&self) -> Self {
        Self { values: self.values.clone() }
    }
}

#[cfg(test)]
struct EmojiRow {
    label: slint::SharedString,
    cells: slint::ModelRc<slint::SharedString>,
    variants: slint::ModelRc<EmojiVariants>,
}

#[cfg(test)]
impl Default for EmojiRow {
    fn default() -> Self {
        Self { label: Default::default(), cells: Default::default(), variants: Default::default() }
    }
}

#[cfg(test)]
impl Clone for EmojiRow {
    fn clone(&self) -> Self {
        Self { label: self.label.clone(), cells: self.cells.clone(), variants: self.variants.clone() }
    }
}

#[cfg(test)]
mod i18n {
    pub fn t(id: &str) -> String { format!("translated:{id}") }
}

#[cfg(test)]
#[path = "../../../src/emoji.rs"]
mod emoji;

#[cfg(test)]
mod tests {
    mod fonts {
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src/fonts.rs"));
    }

    use slint::{ComponentHandle, platform::Key, platform::WindowEvent};
    use std::time::Duration;

    slint::slint! {
        import { AccessibleList, AccessibleListItem, KeyFocus } from "../../../ui/components/a11y.slint";
        export component Harness inherits Window {
            width: 320px;
            height: 240px;
            in-out property <int> count: 60;
            in-out property <bool> variable;
            out property <length> offset: list.content-y;
            out property <length> extent: list.content-height;
            out property <int> active: list.active-index;
            out property <int> pending: list.pending-index;
            out property <bool> seeking: list.seeking;
            out property <bool> before-focused: before.has-focus;
            out property <bool> after-focused: after.has-focus;
            in-out property <int> focused-row: -1;
            in-out property <int> focused-control: -1;
            in-out property <int> activations;
            in-out property <int> control-activations;
            in-out property <int> live-rows;
            in-out property <length> focused-top;
            in-out property <length> focused-height;
            public function request(index: int) { list.request-row(index); }
            public function focus-before() { before.focus(); }
            public function focus-after() { after.focus(); }
            before := FocusScope { y: 0px; height: 20px; }
            list := AccessibleList {
                y: 20px;
                width: parent.width;
                height: 180px;
                row-count: root.count;
                fixed-row-height: root.variable ? 0px : 30px;
                for data[i] in root.count: row := AccessibleListItem {
                    init => { root.live-rows += 1; }
                    row-index: i;
                    row-count: root.count;
                    row-id: "" + i;
                    active-index: list.active-index;
                    active-id: list.active-id;
                    pending-index: list.pending-index;
                    focus-pass: list.focus-pass;
                    probe-pass: list.probe-pass;
                    scroll-y: list.content-y;
                    height: root.variable ? (i == 23 ? 260px : 24px + mod(i, 5) * 17px) : 30px;
                    has-controls: true;
                    navigate(index) => { list.request-row(index); }
                    focused(index, id) => {
                        root.focused-row = index;
                        list.row-focused(index, id);
                    }
                    geometry(index, top, size) => {
                        if (index == list.active-index) {
                            root.focused-top = top;
                            root.focused-height = size;
                        }
                        list.report-row(index, top, size);
                    }
                    activate => { root.activations += 1; }
                    enter-controls => { self.focus-controls(); }
                    controls-changed(active) => { list.controls-active = active; }
                    leave-list(backwards) => {
                        if (backwards) { before.focus(); }
                        else { after.focus(); }
                    }
                    KeyFocus {
                        focus-on-tab-navigation: row.controls-mode;
                        focus-gained => { root.focused-control = i; }
                        activate => { root.control-activations += 1; }
                    }
                }
            }
            after := FocusScope { y: 210px; height: 20px; }
            Timer {
                interval: 16ms;
                running: list.seeking;
                triggered => { list.seek-step(); }
            }
        }
    }

    slint::slint! {
        import { RovingList, RovingItem } from "../../../ui/components/a11y.slint";
        export component Grid inherits Window {
            width: 200px;
            height: 120px;
            out property <int> at-row: -1;
            out property <int> at-column: -1;
            out property <int> activations;
            public function enter() { list.go(0, 0); }
            list := RovingList {
                rows: 30;
                for r in 30: Rectangle {
                    height: 40px;
                    for c in 3: Rectangle {
                        x: c * 50px;
                        width: 40px;
                        RovingItem {
                            cell-row: r;
                            cell-column: c;
                            current-row: list.current-row;
                            current-column: list.current-column;
                            pending: list.pending;
                            pass: list.pass;
                            label: "cell";
                            go(to-row, to-column) => {
                                if (to-column >= 0 && to-column < 3) { list.go(to-row, to-column); }
                            }
                            arrived => {
                                root.at-row = r;
                                root.at-column = c;
                                list.arrived(r, c, self.absolute-position.y - list.absolute-position.y, 40px);
                            }
                            activate => { root.activations += 1; }
                        }
                    }
                }
            }
        }
    }

    slint::slint! {
        import { EmojiText } from "../../../ui/components/emoji.slint";
        export component EmojiHarness inherits Window {
            width: 128px;
            height: 128px;
            background: white;
            EmojiText {
                width: parent.width;
                height: parent.height;
                text: "😀";
                font-size: 96px;
                color: black;
            }
        }
    }

    #[test]
    fn bundled_emoji_renders_in_color() {
        slint::platform::set_platform(Box::new(i_slint_backend_testing::TestingBackend::new(
            i_slint_backend_testing::TestingBackendOptions {
                mock_time: true,
                threading: false,
                renderer_name: Some("software".into()),
                ..Default::default()
            },
        )))
        .unwrap();
        fonts::install_emoji();
        let ui = EmojiHarness::new().unwrap();
        ui.show().unwrap();
        let snapshot = ui.window().take_snapshot().unwrap();
        assert!(
            snapshot
                .as_slice()
                .iter()
                .any(|pixel| pixel.r > 150 && pixel.g > 80 && pixel.b < 100),
            "expected colored emoji pixels in software-rendered snapshot"
        );
    }

    #[test]
    fn arrows_walk_a_grid_past_what_is_on_screen() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = Grid::new().unwrap();
        ui.show().unwrap();
        settle();
        ui.invoke_enter();
        settle();
        assert_eq!((ui.get_at_row(), ui.get_at_column()), (0, 0));
        key(&ui, Key::RightArrow);
        settle();
        for _ in 0..20 {
            key(&ui, Key::DownArrow);
            settle();
        }
        assert_eq!((ui.get_at_row(), ui.get_at_column()), (20, 1));
        key(&ui, Key::UpArrow);
        key(&ui, Key::Return);
        settle();
        assert_eq!((ui.get_at_row(), ui.get_activations()), (19, 1));
    }

    slint::slint! {
        import { PickerLayer } from "../../../ui/components/chat-popovers.slint";
        export component Picker inherits Window {
            width: 600px;
            height: 700px;
            out property <string> picked;
            PickerLayer {
                open: true;
                picker-open: true;
                picker-tab: "emoji";
                conv-h: 700px;
                emoji-rows: [
                    { label: "First", cells: [], variants: [] },
                    { label: "", cells: ["a", "b", "c"], variants: [{ values: ["d1", "d2", "d3", "d4", "d5", "d6"] }, { values: [] }, { values: [] }] },
                    { label: "Second", cells: [], variants: [] },
                    { label: "", cells: ["d"], variants: [{ values: [] }] },
                ];
                emoji-pick(e) => { root.picked = e; }
            }
        }
    }

    #[test]
    fn emoji_arrows_skip_headings_and_short_rows() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = Picker::new().unwrap();
        ui.show().unwrap();
        settle();
        // Past the four picker tabs to the grid's single Tab stop.
        for _ in 0..5 {
            key(&ui, Key::Tab);
            settle();
        }
        for (keys, expected) in [
            (vec![], "a"),
            (vec![Key::RightArrow, Key::RightArrow, Key::RightArrow], "c"),
            (vec![Key::DownArrow], "d"),
            (vec![Key::UpArrow], "a"),
            (vec![Key::UpArrow], "a"),
        ] {
            for k in keys {
                key(&ui, k);
                settle();
            }
            key(&ui, Key::Return);
            settle();
            assert_eq!(ui.get_picked(), expected);
        }
    }

    #[test]
    fn keyboard_opens_and_selects_emoji_variant() {
        i_slint_backend_testing::init_no_event_loop();
        let ui = Picker::new().unwrap();
        ui.show().unwrap();
        settle();
        for _ in 0..6 {
            key(&ui, Key::Tab);
            settle();
        }
        key(&ui, Key::Return);
        settle();
        assert_eq!(ui.get_picked(), "");
        key(&ui, Key::Tab);
        settle();
        key(&ui, Key::Return);
        settle();
        assert_eq!(ui.get_picked(), "d1");
    }

    #[test]
    fn escape_closes_emoji_variant_overlay() {
        use slint::{LogicalPosition, platform::PointerEventButton};

        i_slint_backend_testing::init_no_event_loop();
        let ui = Picker::new().unwrap();
        ui.show().unwrap();
        settle();
        for _ in 0..6 {
            key(&ui, Key::Tab);
            settle();
        }
        key(&ui, Key::Return);
        settle();
        key(&ui, Key::Escape);
        settle();
        let position = LogicalPosition::new(40.0, 470.0);
        ui.window().dispatch_event(WindowEvent::PointerMoved { position });
        ui.window().dispatch_event(WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        });
        ui.window().dispatch_event(WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        });
        settle();
        assert_eq!(ui.get_picked(), "a");
    }

    #[test]
    fn clicking_tone_marker_selects_first_variant() {
        use slint::{LogicalPosition, platform::PointerEventButton};

        i_slint_backend_testing::init_no_event_loop();
        let ui = Picker::new().unwrap();
        ui.show().unwrap();
        settle();

        let click = |x, y| {
            let position = LogicalPosition::new(x, y);
            ui.window().dispatch_event(WindowEvent::PointerMoved { position });
            ui.window().dispatch_event(WindowEvent::PointerPressed {
                position,
                button: PointerEventButton::Left,
            });
            ui.window().dispatch_event(WindowEvent::PointerReleased {
                position,
                button: PointerEventButton::Left,
            });
            settle();
        };

        // First cell's bottom-right marker, then first tone in the overlay.
        click(57.0, 481.0);
        assert_eq!(ui.get_picked(), "");
        click(43.0, 439.0);
        assert_eq!(ui.get_picked(), "d1");
    }

    fn settle() {
        for _ in 0..160 {
            i_slint_backend_testing::mock_elapsed_time(Duration::from_millis(16));
        }
    }

    fn key(ui: &impl ComponentHandle, key: Key) {
        let text: slint::SharedString = key.into();
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
    }

    fn shift_tab(ui: &Harness) {
        ui.window().dispatch_event(WindowEvent::KeyPressed {
            text: Key::Shift.into(),
        });
        key(ui, Key::Tab);
        ui.window().dispatch_event(WindowEvent::KeyReleased {
            text: Key::Shift.into(),
        });
        settle();
    }

    fn harness(variable: bool) -> Harness {
        i_slint_backend_testing::init_no_event_loop();
        let ui = Harness::new().unwrap();
        ui.set_variable(variable);
        ui.show().unwrap();
        settle();
        ui
    }

    #[test]
    fn keyboard_navigation_virtualized_fixed_rows() {
        let ui = harness(false);
        assert!(ui.get_live_rows() < ui.get_count());
        ui.invoke_focus_before();
        key(&ui, Key::Tab);
        settle();
        assert_eq!(ui.get_focused_row(), 0);
        key(&ui, Key::DownArrow);
        settle();
        assert_eq!(ui.get_focused_row(), 1);
        key(&ui, Key::PageDown);
        settle();
        assert_eq!(ui.get_focused_row(), 9);
        key(&ui, Key::PageUp);
        settle();
        assert_eq!(ui.get_focused_row(), 1);
        key(&ui, Key::End);
        settle();
        assert_eq!(ui.get_focused_row(), 59);
        key(&ui, Key::Home);
        settle();
        assert_eq!(ui.get_focused_row(), 0);
        ui.invoke_request(37);
        settle();
        assert_eq!(ui.get_focused_row(), 37);
        assert!(ui.get_live_rows() < ui.get_count());
        ui.invoke_request(37);
        settle();
        assert!(!ui.get_seeking());
        assert_eq!(ui.get_pending(), -1);
        key(&ui, Key::Return);
        assert_eq!(ui.get_activations(), 1);
        key(&ui, Key::Tab);
        settle();
        assert!(ui.get_after_focused());
        shift_tab(&ui);
        assert_eq!(ui.get_focused_row(), 37);
        shift_tab(&ui);
        assert!(ui.get_before_focused());
    }

    #[test]
    fn variable_rows_seek_and_controls_are_isolated() {
        let ui = harness(true);
        for index in [0, 59, 23, 45, 2, 37, 37] {
            ui.invoke_request(index);
            settle();
            assert_eq!(
                ui.get_focused_row(),
                index,
                "offset {} extent {} pending {} seeking {}",
                ui.get_offset(),
                ui.get_extent(),
                ui.get_pending(),
                ui.get_seeking()
            );
            assert!(!ui.get_seeking(), "seek did not finish for {index}");
            let previous = ui.get_activations();
            key(&ui, Key::Return);
            assert_eq!(
                ui.get_activations(),
                previous + 1,
                "row {index} lost keyboard focus"
            );
        }
        assert_eq!(ui.get_activations(), 7);
        key(&ui, Key::Home);
        settle();
        assert_eq!(ui.get_active(), 0);
        key(&ui, Key::End);
        settle();
        assert_eq!(ui.get_active(), 59);
        ui.invoke_request(37);
        settle();
        key(&ui, Key::F2);
        settle();
        key(&ui, Key::Tab);
        settle();
        assert_eq!(ui.get_focused_control(), 37);
        key(&ui, Key::Return);
        assert_eq!(ui.get_control_activations(), 1);
        assert_eq!(ui.get_activations(), 7);
        key(&ui, Key::DownArrow);
        settle();
        assert_eq!(ui.get_active(), 37);
        shift_tab(&ui);
        assert!(ui.get_before_focused());
        ui.invoke_request(37);
        settle();
        key(&ui, Key::F2);
        settle();
        key(&ui, Key::Tab);
        settle();
        key(&ui, Key::Escape);
        settle();
        key(&ui, Key::DownArrow);
        settle();
        assert_eq!(ui.get_active(), 38);
        key(&ui, Key::F2);
        settle();
        key(&ui, Key::Tab);
        settle();
        assert_eq!(ui.get_focused_control(), 38);
        key(&ui, Key::Tab);
        settle();
        assert!(ui.get_after_focused());
    }

    #[test]
    fn empty_and_clamped_requests() {
        let ui = harness(false);
        ui.invoke_request(-10);
        settle();
        assert_eq!(ui.get_active(), 0);
        ui.invoke_request(1000);
        settle();
        assert_eq!(ui.get_active(), 59);
        ui.set_count(0);
        settle();
        ui.invoke_request(20);
        settle();
        assert!(!ui.get_seeking());
        assert_eq!(ui.get_pending(), -1);
    }

    #[test]
    fn leaving_cancels_pending_focus() {
        let ui = harness(true);
        ui.invoke_request(0);
        settle();
        ui.invoke_request(45);
        ui.invoke_focus_after();
        settle();
        assert!(ui.get_after_focused());
        assert!(!ui.get_seeking());
        assert_eq!(ui.get_pending(), -1);
    }
}
