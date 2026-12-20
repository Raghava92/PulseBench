//! Reusable Fluent components over Iced's own widget styling: a WinUI-like theme built from the
//! shared `pulsebench_fluent` tokens, accent / standard / subtle button styles with hover, pressed and
//! disabled states, Fluent System Icon glyphs and a NavigationView item with the selection pill.
//! Icons come from Segoe Fluent Icons (a Windows 11 system font), so nothing is bundled and no SVG
//! rasteriser is added to Iced's start-up.

use iced::widget::{button, container, row, text, Button};
use iced::{border, Background, Border, Color, Element, Font, Length, Shadow, Theme};
use pulsebench_fluent::{tokens, Icon, Rgba, ICON_FONT};
use std::sync::LazyLock;

/// The Fluent dark and light themes, built once.
static DARK: LazyLock<Theme> = LazyLock::new(|| build_theme("Fluent Dark", true));
static LIGHT: LazyLock<Theme> = LazyLock::new(|| build_theme("Fluent Light", false));

fn color(c: Rgba) -> Color {
    let [r, g, b, a] = c.bytes();
    Color::from_rgba8(r, g, b, f32::from(a) / 255.0)
}

fn build_theme(name: &'static str, dark: bool) -> Theme {
    let p = tokens::palette(dark);
    Theme::custom(
        name,
        iced::theme::Palette {
            background: color(p.solid_background),
            text: color(p.text),
            primary: color(p.accent),
            success: Color::from_rgb8(0x6c, 0xcb, 0x5f),
            warning: Color::from_rgb8(0xfc, 0xe1, 0x00),
            danger: Color::from_rgb8(0xff, 0x99, 0xa4),
        },
    )
}

/// The Fluent theme for `dark`; a cheap clone of a theme built once.
pub fn theme(dark: bool) -> Theme {
    if dark { DARK.clone() } else { LIGHT.clone() }
}

/// Whether `theme` is the dark Fluent theme (or any dark theme).
fn is_dark(theme: &Theme) -> bool {
    theme.extended_palette().is_dark
}

fn control_border(theme: &Theme, accent: bool) -> Border {
    let p = tokens::palette(is_dark(theme));
    Border {
        color: if accent { color(p.accent) } else { color(p.stroke) },
        width: 1.0,
        radius: border::radius(tokens::RADIUS_CONTROL),
    }
}

fn style(background: Option<Rgba>, text_color: Rgba, border: Border) -> button::Style {
    button::Style {
        background: background.map(|c| Background::Color(color(c))),
        text_color: color(text_color),
        border,
        shadow: Shadow::default(),
        snap: true,
    }
}

/// A standard (secondary) button: layer fill and hairline border; lighter under the pointer,
/// dimmer while pressed, disabled text when disabled.
pub fn standard(theme: &Theme, status: button::Status) -> button::Style {
    let p = tokens::palette(is_dark(theme));
    let (fill, text_color) = match status {
        button::Status::Active => (p.control, p.text),
        button::Status::Hovered => (p.control_hover, p.text),
        button::Status::Pressed => (p.control_pressed, p.text_secondary),
        button::Status::Disabled => (p.control_pressed, p.text_disabled),
    };
    style(Some(fill), text_color, control_border(theme, false))
}

/// An accent (primary) button: accent fill, faded under the pointer and when pressed.
pub fn accent(theme: &Theme, status: button::Status) -> button::Style {
    let p = tokens::palette(is_dark(theme));
    let fill = color(p.accent);
    let fill = match status {
        button::Status::Active => fill,
        button::Status::Hovered => fill.scale_alpha(0.9),
        button::Status::Pressed => fill.scale_alpha(0.8),
        button::Status::Disabled => fill.scale_alpha(0.4),
    };
    button::Style {
        background: Some(Background::Color(fill)),
        ..style(None, p.on_accent, control_border(theme, true))
    }
}

/// A subtle button (list and navigation rows): clear at rest, the subtle fills under the pointer,
/// and the selected fill while `selected`.
pub fn subtle(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let p = tokens::palette(is_dark(theme));
        let fill = match (selected, status) {
            (_, button::Status::Disabled) => None,
            (true, button::Status::Hovered) | (false, button::Status::Pressed) => Some(p.subtle_hover),
            (true, _) => Some(p.subtle_selected),
            (false, button::Status::Hovered) => Some(p.subtle_hover),
            (false, button::Status::Active) => None,
        };
        let text_color = if status == button::Status::Disabled { p.text_disabled } else { p.text };
        let border = Border { radius: border::radius(tokens::RADIUS_CONTROL), ..Border::default() };
        style(fill, text_color, border)
    }
}

/// `icon` as a Segoe Fluent Icons glyph at the token icon size, in the surrounding text colour.
pub fn icon<'a, M: 'a>(icon: Icon) -> Element<'a, M> {
    text(icon.glyph().to_string()).font(Font::with_name(ICON_FONT)).size(tokens::ICON_SIZE).into()
}

/// A button with a leading icon and a label.
pub fn icon_button<'a, M: Clone + 'a>(glyph: Icon, label: &'a str) -> Button<'a, M> {
    button(row![icon(glyph), text(label)].spacing(tokens::SPACING[1]).align_y(iced::Alignment::Center))
        .padding([5.0, 11.0])
        .style(standard)
}

/// An icon-only button whose accessible name is the icon's label.
pub fn icon_only<'a, M: Clone + 'a>(glyph: Icon) -> Button<'a, M> {
    button(icon(glyph)).padding([6.0, 8.0]).style(standard)
}

/// A NavigationView item: full-width subtle row with the accent selection pill at its leading edge,
/// the icon (filled look via the accent colour when selected) and the label.
pub fn nav_item<'a, M: Clone + 'a>(glyph: Icon, label: &'a str, selected: bool, on_press: M) -> Element<'a, M> {
    let pill = container(text(""))
        .width(Length::Fixed(tokens::SELECTION_PILL_WIDTH))
        .height(Length::Fixed(tokens::SELECTION_PILL_HEIGHT))
        .style(move |theme: &Theme| {
            let p = tokens::palette(is_dark(theme));
            container::Style {
                background: selected.then(|| Background::Color(color(p.accent))),
                border: Border { radius: border::radius(1.5), ..Border::default() },
                ..container::Style::default()
            }
        });
    let content = row![pill, icon(glyph), text(label)]
        .spacing(tokens::SPACING[2])
        .align_y(iced::Alignment::Center);
    button(content)
        .width(Length::Fill)
        .height(Length::Fixed(tokens::NAV_ITEM_HEIGHT))
        .padding([0.0, 4.0])
        .style(subtle(selected))
        .on_press(on_press)
        .into()
}

/// A card: the layer fill, hairline stroke and overlay radius, padded on the 4 px grid.
pub fn card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    container(content)
        .padding(tokens::SPACING[3])
        .style(|theme: &Theme| {
            let p = tokens::palette(is_dark(theme));
            container::Style {
                background: Some(Background::Color(color(p.layer))),
                border: Border { color: color(p.stroke), width: 1.0, radius: border::radius(tokens::RADIUS_OVERLAY) },
                ..container::Style::default()
            }
        })
        .into()
}

/// The icon for a page in the navigation.
pub fn page_icon(page: pulsebench_core::Page) -> Icon {
    match page {
        pulsebench_core::Page::Notes => Icon::Notes,
        pulsebench_core::Page::Tasks => Icon::Tasks,
        pulsebench_core::Page::Data => Icon::Data,
        pulsebench_core::Page::Settings => Icon::Settings,
        pulsebench_core::Page::Controls => Icon::Controls,
    }
}

/// A list row that is not itself pressable (its children are): the selection fill and accent pill
/// while `selected`, clear otherwise.
pub fn nav_row<'a, M: 'a>(content: impl Into<Element<'a, M>>, selected: bool) -> Element<'a, M> {
    let pill = container(text(""))
        .width(Length::Fixed(tokens::SELECTION_PILL_WIDTH))
        .height(Length::Fixed(tokens::SELECTION_PILL_HEIGHT))
        .style(move |theme: &Theme| container::Style {
            background: selected.then(|| Background::Color(color(tokens::palette(is_dark(theme)).accent))),
            border: Border { radius: border::radius(1.5), ..Border::default() },
            ..container::Style::default()
        });
    container(row![pill, content.into()].spacing(tokens::SPACING[1]).align_y(iced::Alignment::Center))
        .width(Length::Fill)
        .padding([2.0, 4.0])
        .style(move |theme: &Theme| container::Style {
            background: selected.then(|| Background::Color(color(tokens::palette(is_dark(theme)).subtle_selected))),
            border: Border { radius: border::radius(tokens::RADIUS_CONTROL), ..Border::default() },
            ..container::Style::default()
        })
        .into()
}