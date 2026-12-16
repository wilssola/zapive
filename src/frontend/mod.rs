pub mod accounts;
pub mod calls;
pub mod chat_list;
pub mod conversation;
pub mod demo_fixtures;
pub mod i18n;
pub mod info;
pub mod live;
#[cfg_attr(not(feature = "gpui"), allow(dead_code))]
pub mod live_runtime;
pub mod privacy;
pub mod settings;
pub mod status;
pub mod updates;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "gpui"), allow(dead_code))]
pub enum DataSource {
    Demo,
    Live,
}
