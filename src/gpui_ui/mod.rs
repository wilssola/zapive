pub mod accounts;
pub mod app;
pub mod calls;
pub mod chat_list;
pub mod chat_popovers;
pub mod chat_row_menu;
pub mod components;
pub mod composer;
pub mod conversation;
pub mod dialogs;
pub mod emoji;
pub mod icons;
pub mod info_panel;
pub mod login;
pub mod media;
pub mod media_viewer;
pub mod mention_picker;
pub mod message_list;
pub mod message_menu;
pub mod message_parts;
pub mod overlays;
pub mod perf;
pub mod platform;
pub mod poll_composer;
pub mod privacy_veil;
pub mod search;
pub mod settings_pane;
pub mod shell;
pub mod shortcuts_dialog;
pub mod status_viewer;
pub mod theme;
pub mod translation;
pub mod update_banner;
pub mod wallpaper;
pub mod whats_new;
pub mod window;

pub fn run(source: crate::frontend::DataSource) -> i32 {
    match source {
        crate::frontend::DataSource::Demo => app::run(),
        crate::frontend::DataSource::Live => match crate::frontend::live_runtime::build_source() {
            Ok(source) => app::run_with(source),
            Err(error) => {
                eprintln!("[gpui] failed to start the live data source: {error}");
                1
            }
        },
    }
}
