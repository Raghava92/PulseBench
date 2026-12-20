//! Fluent 2 / WinUI 3 design tokens shared by every contender, as plain values: colours are
//! `0xRRGGBB` with a separate alpha byte where a fill is translucent, sizes are device-independent pixels.
//! Values follow WinUI 3's default theme resources (the WinUI Gallery look).

/// An sRGB colour plus alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rgba {
    /// `0xRRGGBB`.
    pub rgb: u32,
    /// 0 (clear) to 255 (opaque).
    pub alpha: u8,
}

impl Rgba {
    /// An opaque colour.
    #[must_use]
    pub const fn opaque(rgb: u32) -> Self {
        Self { rgb, alpha: 255 }
    }

    /// A colour at `alpha`.
    #[must_use]
    pub const fn with_alpha(rgb: u32, alpha: u8) -> Self {
        Self { rgb, alpha }
    }

    /// The red, green, blue and alpha bytes.
    #[must_use]
    pub const fn bytes(self) -> [u8; 4] {
        [(self.rgb >> 16) as u8, (self.rgb >> 8) as u8, self.rgb as u8, self.alpha]
    }

    /// `0xRRGGBBAA`, the order several toolkits take.
    #[must_use]
    pub const fn rgba_u32(self) -> u32 {
        (self.rgb << 8) | self.alpha as u32
    }

    /// `#RRGGBBAA` for CSS-styled toolkits.
    #[must_use]
    pub fn css(self) -> String {
        format!("#{:06x}{:02x}", self.rgb, self.alpha)
    }
}

/// One theme's colour tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Palette {
    /// The window's solid background (Solid material); clear over a backdrop.
    pub solid_background: Rgba,
    /// A card or content layer; translucent so a backdrop tints through it.
    pub layer: Rgba,
    /// A control's resting fill.
    pub control: Rgba,
    /// A control's fill under the pointer.
    pub control_hover: Rgba,
    /// A control's fill while pressed.
    pub control_pressed: Rgba,
    /// A list or navigation row's fill under the pointer.
    pub subtle_hover: Rgba,
    /// A selected list or navigation row's fill.
    pub subtle_selected: Rgba,
    /// Hairline borders and dividers.
    pub stroke: Rgba,
    /// Primary text.
    pub text: Rgba,
    /// Secondary text.
    pub text_secondary: Rgba,
    /// Disabled text and glyphs.
    pub text_disabled: Rgba,
    /// The accent: primary buttons, selection indicators, focus-adjacent marks, links.
    pub accent: Rgba,
    /// Text and glyphs on an accent fill.
    pub on_accent: Rgba,
    /// The keyboard focus ring (outer stroke).
    pub focus: Rgba,
}

/// The dark theme (WinUI 3 defaults with the default Windows blue accent).
pub const DARK: Palette = Palette {
    solid_background: Rgba::opaque(0x202020),
    layer: Rgba::with_alpha(0x3a3a3a, 0x4d),
    control: Rgba::with_alpha(0xffffff, 0x0f),
    control_hover: Rgba::with_alpha(0xffffff, 0x15),
    control_pressed: Rgba::with_alpha(0xffffff, 0x08),
    subtle_hover: Rgba::with_alpha(0xffffff, 0x0f),
    subtle_selected: Rgba::with_alpha(0xffffff, 0x15),
    stroke: Rgba::with_alpha(0xffffff, 0x12),
    text: Rgba::opaque(0xffffff),
    text_secondary: Rgba::with_alpha(0xffffff, 0xc5),
    text_disabled: Rgba::with_alpha(0xffffff, 0x5d),
    accent: Rgba::opaque(0x60cdff),
    on_accent: Rgba::opaque(0x000000),
    focus: Rgba::opaque(0xffffff),
};

/// The light theme (WinUI 3 defaults with the default Windows blue accent).
pub const LIGHT: Palette = Palette {
    solid_background: Rgba::opaque(0xf3f3f3),
    layer: Rgba::with_alpha(0xffffff, 0x80),
    control: Rgba::with_alpha(0xffffff, 0xb3),
    control_hover: Rgba::with_alpha(0xf9f9f9, 0x80),
    control_pressed: Rgba::with_alpha(0xf9f9f9, 0x4d),
    subtle_hover: Rgba::with_alpha(0x000000, 0x09),
    subtle_selected: Rgba::with_alpha(0x000000, 0x06),
    stroke: Rgba::with_alpha(0x000000, 0x0f),
    text: Rgba::with_alpha(0x000000, 0xe4),
    text_secondary: Rgba::with_alpha(0x000000, 0x9e),
    text_disabled: Rgba::with_alpha(0x000000, 0x5c),
    accent: Rgba::opaque(0x005fb8),
    on_accent: Rgba::opaque(0xffffff),
    focus: Rgba::with_alpha(0x000000, 0xe4),
};

/// The palette for a theme.
#[must_use]
pub const fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// Corner radius of buttons, inputs, list rows (WinUI `ControlCornerRadius`).
pub const RADIUS_CONTROL: f32 = 4.0;
/// Corner radius of cards, flyouts, dialogs (WinUI `OverlayCornerRadius`).
pub const RADIUS_OVERLAY: f32 = 8.0;
/// The 4 px spacing grid: 4, 8, 12, 16, 24, 32.
pub const SPACING: [f32; 6] = [4.0, 8.0, 12.0, 16.0, 24.0, 32.0];
/// Standard control height.
pub const CONTROL_HEIGHT: f32 = 32.0;
/// NavigationView item height.
pub const NAV_ITEM_HEIGHT: f32 = 36.0;
/// Width of the accent pill drawn at a selected navigation or list item's leading edge.
pub const SELECTION_PILL_WIDTH: f32 = 3.0;
/// The pill's length, vertically centred on its row; shorter than the row so the pill reads as a mark.
pub const SELECTION_PILL_HEIGHT: f32 = 16.0;
/// Icon size in navigation and buttons.
pub const ICON_SIZE: f32 = 16.0;
/// Body text size (Fluent "Body").
pub const TEXT_BODY: f32 = 14.0;
/// Caption text size.
pub const TEXT_CAPTION: f32 = 12.0;
/// Subtitle size.
pub const TEXT_SUBTITLE: f32 = 20.0;
/// Title size.
pub const TEXT_TITLE: f32 = 28.0;
/// The UI text family; Segoe UI is the fallback where the variable font is not resolved.
pub const FONT_TEXT: &str = "Segoe UI Variable Text";
/// The display family for titles.
pub const FONT_DISPLAY: &str = "Segoe UI Variable Display";
/// Monospaced family for code.
pub const FONT_MONO: &str = "Cascadia Mono";
/// Fast motion (hover, press), milliseconds.
pub const MOTION_FAST_MS: u32 = 83;
/// Normal motion (selection pill, expand), milliseconds.
pub const MOTION_NORMAL_MS: u32 = 167;
/// Slow motion (page and dialog entrance), milliseconds.
pub const MOTION_SLOW_MS: u32 = 250;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_split_and_format() {
        let c = Rgba::with_alpha(0x60cdff, 0x80);
        assert_eq!(c.bytes(), [0x60, 0xcd, 0xff, 0x80]);
        assert_eq!(c.rgba_u32(), 0x60cd_ff80);
        assert_eq!(c.css(), "#60cdff80");
        assert_eq!(palette(true), DARK);
    }
}
