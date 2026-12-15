//! Design-system components for the GPUI frontend, one per `ui/components/*.slint`
//! primitive. Each reads the palette from `theme::palette(cx)` so it follows the
//! dark/light x glass/opaque combination without branching on the style itself.

pub mod avatar;
pub mod badge;
pub mod dialog_button;
pub mod filter_chip;
pub mod icon_button;
pub mod menu_row;
pub mod modal;
pub mod reaction_bar;
pub mod settings;
pub mod toggle;

pub use avatar::Avatar;
pub use dialog_button::DialogButton;
pub use filter_chip::FilterChip;
pub use icon_button::IconButton;
pub use menu_row::MenuRow;
pub use modal::Modal;
pub use reaction_bar::{ReactionBar, ReactionTrigger};
