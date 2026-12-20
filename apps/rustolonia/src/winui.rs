//! Windows 11 (WinUI 3) look over Avalonia's Fluent theme, the only theme the
//! Rustolonia host ships. Values are WinUI 3's light and dark theme resources
//! (`SolidBackgroundFillColorBase`, `ControlFillColorDefault` over it,
//! `ControlStrokeColorDefault`, `TextFillColorPrimary`, `ControlCornerRadius`
//! 4 px, Segoe UI Variable).
//!
//! The bindings cannot remove an app-wide sheet, and a selector matches one
//! element only, so a theme, backdrop or density change adds the sheet for the
//! new state; Avalonia lets the newest sheet win. A sheet is added only when
//! the state differs from the last one applied, so the count is bounded by the
//! number of distinct states (16), not by actions.

use pulsebench_core::Workbench;
use pulsebench_material as material;
use rustolonia::{AppScope, Color, Style, StyleSheet};
use std::cell::Cell;

/// One theme's WinUI 3 colours.
struct Palette {
    base: Color,
    control: Color,
    control_hover: Color,
    control_pressed: Color,
    stroke: Color,
    text: Color,
    text_secondary: Color,
    input: Color,
    accent: Color,
    /// The opaque card fill under all text (WinUI's content layer).
    layer: Color,
    /// Alpha of `base` over a system backdrop, seen only around the cards.
    tint: u8,
}

const LIGHT: Palette = Palette {
    base: Color::rgb(0xF3, 0xF3, 0xF3),
    control: Color::rgb(0xFB, 0xFB, 0xFB),
    control_hover: Color::rgb(0xF6, 0xF6, 0xF6),
    control_pressed: Color::rgb(0xF5, 0xF5, 0xF5),
    stroke: Color::rgb(0xE5, 0xE5, 0xE5),
    text: Color::rgb(0x1A, 0x1A, 0x1A),
    text_secondary: Color::rgb(0x60, 0x60, 0x60),
    input: Color::rgb(0xFF, 0xFF, 0xFF),
    accent: Color::rgb(0x00, 0x5F, 0xB8),
    layer: Color::rgb(0xF9, 0xF9, 0xF9),
    tint: 0x80,
};

const DARK: Palette = Palette {
    base: Color::rgb(0x20, 0x20, 0x20),
    control: Color::rgb(0x2D, 0x2D, 0x2D),
    control_hover: Color::rgb(0x32, 0x32, 0x32),
    control_pressed: Color::rgb(0x27, 0x27, 0x27),
    stroke: Color::rgb(0x30, 0x30, 0x30),
    text: Color::rgb(0xFF, 0xFF, 0xFF),
    text_secondary: Color::rgb(0xC5, 0xC5, 0xC5),
    input: Color::rgb(0x1E, 0x1E, 0x1E),
    accent: Color::rgb(0x60, 0xCD, 0xFF),
    layer: Color::rgb(0x27, 0x27, 0x27),
    tint: 0x60,
};

/// WinUI 3's text font, with Windows 10's as the fallback.
const FONT: &str = "Segoe UI Variable Text, Segoe UI";
/// WinUI 3's `ControlCornerRadius`.
const RADIUS: f64 = 4.0;
/// Where the backdrop choice is stored (Rustolonia only).
const SETTING_BACKDROP: &str = "rustolonia.backdrop";

/// The Windows 11 system backdrops (`DWM_SYSTEMBACKDROP_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backdrop {
    /// No backdrop: an opaque window.
    None,
    /// Mica: the desktop wallpaper, blurred and tinted (main windows).
    Mica,
    /// Mica Alt: a stronger wallpaper tint (tabbed windows).
    MicaAlt,
    /// Acrylic: a blur of what is behind the window (transient windows).
    Acrylic,
}

impl Backdrop {
    /// Every choice, in the order the Settings page lists them.
    pub const ALL: [Backdrop; 4] = [Backdrop::None, Backdrop::Mica, Backdrop::MicaAlt, Backdrop::Acrylic];

    fn key(self) -> &'static str {
        match self {
            Backdrop::None => "none",
            Backdrop::Mica => "mica",
            Backdrop::MicaAlt => "mica-alt",
            Backdrop::Acrylic => "acrylic",
        }
    }

    fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|b| b.key() == text)
    }

    fn dwm(self) -> i32 {
        match self {
            Backdrop::None => material::BACKDROP_NONE,
            Backdrop::Mica => material::BACKDROP_MICA,
            Backdrop::MicaAlt => material::BACKDROP_MICA_ALT,
            Backdrop::Acrylic => material::BACKDROP_ACRYLIC,
        }
    }
}

/// The state a sheet was built for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Look {
    dark: bool,
    translucent: bool,
    compact: bool,
}

thread_local! {
    /// The look whose sheet was added last.
    static APPLIED: Cell<Option<Look>> = const { Cell::new(None) };
    /// The backdrop picked on the Settings page, used while Mica is on.
    static CHOSEN: Cell<Backdrop> = const { Cell::new(Backdrop::Mica) };
}

/// Reads the stored backdrop choice; call once after opening the Workbench.
pub fn load(wb: &Workbench) {
    let chosen = wb
        .toolkit_setting(SETTING_BACKDROP)
        .and_then(|text| Backdrop::parse(&text))
        .filter(|b| *b != Backdrop::None)
        .unwrap_or(Backdrop::Mica);
    CHOSEN.with(|c| c.set(chosen));
}

/// The backdrop in force: the chosen one while the shared Mica switch is on.
pub fn effective(mica: bool) -> Backdrop {
    if mica {
        CHOSEN.with(Cell::get)
    } else {
        Backdrop::None
    }
}

/// Picks a backdrop; `None` turns the shared Mica switch off.
pub fn choose(wb: &mut Workbench, backdrop: Backdrop) {
    if backdrop != Backdrop::None && wb.set_toolkit_setting(SETTING_BACKDROP, backdrop.key()) {
        CHOSEN.with(|c| c.set(backdrop));
    }
    wb.set_mica(backdrop != Backdrop::None);
}

/// Asks DWM for `backdrop` and the title-bar theme; returns the
/// `MATERIAL_*` detail.
pub fn apply_backdrop(title: &str, backdrop: Backdrop, dark: bool) -> &'static str {
    material::apply_backdrop(title, backdrop.dwm(), dark, backdrop != Backdrop::None)
}

/// Rules that depend on the density: WinUI 3's standard and compact sizes.
fn density(sheet: StyleSheet, compact: bool) -> StyleSheet {
    let (button, item, row) = if compact {
        ((8.0, 2.0, 8.0, 3.0), (10.0, 3.0, 10.0, 3.0), 24.0)
    } else {
        ((11.0, 5.0, 11.0, 6.0), (12.0, 8.0, 12.0, 8.0), 32.0)
    };
    sheet
        .rule(Style::control("Button").padding(button))
        .rule(Style::control("ListBoxItem").padding(item).min_height(row))
        .rule(Style::control("TreeViewItem").min_height(row))
        .rule(Style::control("CheckBox").min_height(row))
        .rule(Style::control("RadioButton").min_height(row))
        .rule(Style::control("ComboBox").min_height(row))
        .rule(Style::control("TextBox").min_height(row))
}

/// Alpha of the dark layer cards over a system backdrop.
const LAYER_ALPHA_DARK: u8 = 0x80;
/// Alpha of the light layer cards over a system backdrop: high, so dark glyph edges stay crisp.
const LAYER_ALPHA_LIGHT: u8 = 0xD8;

/// The WinUI 3 sheet for one look.
fn sheet(look: Look) -> StyleSheet {
    let p = if look.dark { &DARK } else { &LIGHT };
    let window = if look.translucent { p.base.with_alpha(p.tint) } else { p.base };
    // Over a backdrop the layer cards let the material through, as WinUI's layer fill does. Dark text on a
    // light half-clear card showed fringed glyph edges (user screenshots, 17 Dec), so light cards stay
    // mostly solid; light text on dark cards stays clean at half.
    let layer_alpha = if look.dark { LAYER_ALPHA_DARK } else { LAYER_ALPHA_LIGHT };
    let layer = if look.translucent { p.layer.with_alpha(layer_alpha) } else { p.layer };
    let sheet = StyleSheet::default()
        .rule(Style::control("Window").background(window).foreground(p.text).font_family(FONT))
        .rule(
            Style::control("Border")
                .class("layer")
                .background(layer)
                .border_brush(p.stroke)
                .border_thickness(1.0)
                .corner_radius(8.0),
        )
        .rule(
            Style::control("Button")
                .background(p.control)
                .foreground(p.text)
                .border_brush(p.stroke)
                .border_thickness(1.0)
                .corner_radius(RADIUS)
                .font_family(FONT),
        )
        .rule(Style::control("Button").hover().background(p.control_hover).border_brush(p.stroke))
        .rule(
            Style::control("Button")
                .pressed()
                .background(p.control_pressed)
                .foreground(p.text_secondary),
        )
        .rule(
            Style::control("TextBox")
                .background(p.input)
                .foreground(p.text)
                .border_brush(p.stroke)
                .border_thickness((1.0, 1.0, 1.0, 1.0))
                .corner_radius(RADIUS)
                .font_family(FONT),
        )
        .rule(Style::control("TextBox").focused().border_brush(p.accent))
        .rule(
            Style::control("ComboBox")
                .background(p.control)
                .foreground(p.text)
                .border_brush(p.stroke)
                .corner_radius(RADIUS),
        )
        .rule(Style::control("TextBlock").foreground(p.text));
    density(sheet, look.compact)
}

/// Sets the theme variant and, when the look changed, the WinUI 3 sheet.
/// `translucent` is whether the window currently shows a system backdrop.
pub fn set_theme(app: &AppScope, dark: bool, translucent: bool, compact: bool) {
    let look = Look { dark, translucent, compact };
    if APPLIED.with(Cell::get) == Some(look) {
        return;
    }
    if let Err(error) = app.set_requested_theme_variant(crate::ui::variant(dark)) {
        eprintln!("theme change failed: {error:?}");
    }
    match app.apply_styles(sheet(look)) {
        Ok(_) => APPLIED.with(|applied| applied.set(Some(look))),
        Err(error) => eprintln!("WinUI styles failed: {error:?}"),
    }
}
