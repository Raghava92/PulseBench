//! Shared Fluent design for every PulseBench contender: the bundled Fluent System Icons subset and the
//! Fluent 2 / WinUI 3 design tokens, so all toolkits draw the same icons, colours, radii and spacing.

pub mod icons;
pub mod tokens;

pub use icons::{Icon, ICON_FONT};
pub use tokens::{palette, Palette, Rgba};
