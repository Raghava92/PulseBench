//! The PulseBench subset of Microsoft's Fluent System Icons (MIT, `assets/fluent-icons/LICENSE`), 20 px,
//! regular and filled. Toolkits that draw SVG take [`Icon::svg`]; toolkits that only draw text take
//! [`Icon::glyph`], the matching Segoe Fluent Icons code point (Windows 11's system icon font, so
//! nothing is bundled for them).

/// One bundled icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Notes page.
    Notes,
    /// Tasks page.
    Tasks,
    /// Data Lab page.
    Data,
    /// Settings page.
    Settings,
    /// Controls gallery.
    Controls,
    /// Add.
    Add,
    /// Archive.
    Archive,
    /// Search.
    Search,
    /// Done.
    Checkmark,
    /// Priority.
    Flag,
    /// Earlier.
    ChevronLeft,
    /// Later.
    ChevronRight,
    /// Sorted ascending.
    SortUp,
    /// Sorted descending.
    SortDown,
    /// Close.
    Dismiss,
    /// Information.
    Info,
    /// Delete.
    Delete,
    /// Dark theme.
    Moon,
    /// Light theme.
    Sun,
}

impl Icon {
    /// The navigation icons in `pulsebench_core::Page::ALL` order: Notes, Tasks, Data Lab, Settings, Controls.
    pub const PAGES: [Self; 5] = [Self::Notes, Self::Tasks, Self::Data, Self::Settings, Self::Controls];

    /// The navigation glyph for the page at `index` in page order; the Notes glyph past the end.
    #[must_use]
    pub const fn page_glyph(index: usize) -> char {
        if index < Self::PAGES.len() { Self::PAGES[index].glyph() } else { Self::Notes.glyph() }
    }

    /// Every bundled icon.
    pub const ALL: [Self; 19] = [Self::Notes, Self::Tasks, Self::Data, Self::Settings, Self::Controls, Self::Add, Self::Archive, Self::Search, Self::Checkmark, Self::Flag, Self::ChevronLeft, Self::ChevronRight, Self::SortUp, Self::SortDown, Self::Dismiss, Self::Info, Self::Delete, Self::Moon, Self::Sun];

    /// The file stem under `assets/fluent-icons` (`{stem}_regular.svg`, `{stem}_filled.svg`).
    #[must_use]
    pub const fn file_stem(self) -> &'static str {
        match self {
            Self::Notes => "notepad",
            Self::Tasks => "checkbox_checked",
            Self::Data => "table",
            Self::Settings => "settings",
            Self::Controls => "apps",
            Self::Add => "add",
            Self::Archive => "archive",
            Self::Search => "search",
            Self::Checkmark => "checkmark",
            Self::Flag => "flag",
            Self::ChevronLeft => "chevron_left",
            Self::ChevronRight => "chevron_right",
            Self::SortUp => "arrow_sort_up",
            Self::SortDown => "arrow_sort_down",
            Self::Dismiss => "dismiss",
            Self::Info => "info",
            Self::Delete => "delete",
            Self::Moon => "weather_moon",
            Self::Sun => "weather_sunny",
        }
    }

    /// The SVG source: `filled` for the selected or active state, regular otherwise. The single
    /// path is filled `#212121`; tint it with the text colour (an alpha mask), not this fill.
    #[must_use]
    pub const fn svg(self, filled: bool) -> &'static str {
        match (self, filled) {
            (Self::Notes, false) => include_str!("../../../assets/fluent-icons/notepad_regular.svg"),
            (Self::Notes, true) => include_str!("../../../assets/fluent-icons/notepad_filled.svg"),
            (Self::Tasks, false) => include_str!("../../../assets/fluent-icons/checkbox_checked_regular.svg"),
            (Self::Tasks, true) => include_str!("../../../assets/fluent-icons/checkbox_checked_filled.svg"),
            (Self::Data, false) => include_str!("../../../assets/fluent-icons/table_regular.svg"),
            (Self::Data, true) => include_str!("../../../assets/fluent-icons/table_filled.svg"),
            (Self::Settings, false) => include_str!("../../../assets/fluent-icons/settings_regular.svg"),
            (Self::Settings, true) => include_str!("../../../assets/fluent-icons/settings_filled.svg"),
            (Self::Controls, false) => include_str!("../../../assets/fluent-icons/apps_regular.svg"),
            (Self::Controls, true) => include_str!("../../../assets/fluent-icons/apps_filled.svg"),
            (Self::Add, false) => include_str!("../../../assets/fluent-icons/add_regular.svg"),
            (Self::Add, true) => include_str!("../../../assets/fluent-icons/add_filled.svg"),
            (Self::Archive, false) => include_str!("../../../assets/fluent-icons/archive_regular.svg"),
            (Self::Archive, true) => include_str!("../../../assets/fluent-icons/archive_filled.svg"),
            (Self::Search, false) => include_str!("../../../assets/fluent-icons/search_regular.svg"),
            (Self::Search, true) => include_str!("../../../assets/fluent-icons/search_filled.svg"),
            (Self::Checkmark, false) => include_str!("../../../assets/fluent-icons/checkmark_regular.svg"),
            (Self::Checkmark, true) => include_str!("../../../assets/fluent-icons/checkmark_filled.svg"),
            (Self::Flag, false) => include_str!("../../../assets/fluent-icons/flag_regular.svg"),
            (Self::Flag, true) => include_str!("../../../assets/fluent-icons/flag_filled.svg"),
            (Self::ChevronLeft, false) => include_str!("../../../assets/fluent-icons/chevron_left_regular.svg"),
            (Self::ChevronLeft, true) => include_str!("../../../assets/fluent-icons/chevron_left_filled.svg"),
            (Self::ChevronRight, false) => include_str!("../../../assets/fluent-icons/chevron_right_regular.svg"),
            (Self::ChevronRight, true) => include_str!("../../../assets/fluent-icons/chevron_right_filled.svg"),
            (Self::SortUp, false) => include_str!("../../../assets/fluent-icons/arrow_sort_up_regular.svg"),
            (Self::SortUp, true) => include_str!("../../../assets/fluent-icons/arrow_sort_up_filled.svg"),
            (Self::SortDown, false) => include_str!("../../../assets/fluent-icons/arrow_sort_down_regular.svg"),
            (Self::SortDown, true) => include_str!("../../../assets/fluent-icons/arrow_sort_down_filled.svg"),
            (Self::Dismiss, false) => include_str!("../../../assets/fluent-icons/dismiss_regular.svg"),
            (Self::Dismiss, true) => include_str!("../../../assets/fluent-icons/dismiss_filled.svg"),
            (Self::Info, false) => include_str!("../../../assets/fluent-icons/info_regular.svg"),
            (Self::Info, true) => include_str!("../../../assets/fluent-icons/info_filled.svg"),
            (Self::Delete, false) => include_str!("../../../assets/fluent-icons/delete_regular.svg"),
            (Self::Delete, true) => include_str!("../../../assets/fluent-icons/delete_filled.svg"),
            (Self::Moon, false) => include_str!("../../../assets/fluent-icons/weather_moon_regular.svg"),
            (Self::Moon, true) => include_str!("../../../assets/fluent-icons/weather_moon_filled.svg"),
            (Self::Sun, false) => include_str!("../../../assets/fluent-icons/weather_sunny_regular.svg"),
            (Self::Sun, true) => include_str!("../../../assets/fluent-icons/weather_sunny_filled.svg"),
        }
    }

    /// The Segoe Fluent Icons code point with the same meaning.
    #[must_use]
    pub const fn glyph(self) -> char {
        match self {
            Self::Notes => '\u{E70B}',
            Self::Tasks => '\u{E73A}',
            Self::Data => '\u{E80A}',
            Self::Settings => '\u{E713}',
            Self::Controls => '\u{E74C}',
            Self::Add => '\u{E710}',
            Self::Archive => '\u{E7B8}',
            Self::Search => '\u{E721}',
            Self::Checkmark => '\u{E73E}',
            Self::Flag => '\u{E7C1}',
            Self::ChevronLeft => '\u{E76B}',
            Self::ChevronRight => '\u{E76C}',
            Self::SortUp => '\u{E74A}',
            Self::SortDown => '\u{E74B}',
            Self::Dismiss => '\u{E711}',
            Self::Info => '\u{E946}',
            Self::Delete => '\u{E74D}',
            Self::Moon => '\u{E708}',
            Self::Sun => '\u{E706}',
        }
    }

    /// The accessible name, for an icon-only control.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Notes => "Notes page",
            Self::Tasks => "Tasks page",
            Self::Data => "Data Lab page",
            Self::Settings => "Settings page",
            Self::Controls => "Controls gallery",
            Self::Add => "Add",
            Self::Archive => "Archive",
            Self::Search => "Search",
            Self::Checkmark => "Done",
            Self::Flag => "Priority",
            Self::ChevronLeft => "Earlier",
            Self::ChevronRight => "Later",
            Self::SortUp => "Sorted ascending",
            Self::SortDown => "Sorted descending",
            Self::Dismiss => "Close",
            Self::Info => "Information",
            Self::Delete => "Delete",
            Self::Moon => "Dark theme",
            Self::Sun => "Light theme",
        }
    }
}

/// The font family holding [`Icon::glyph`].
pub const ICON_FONT: &str = "Segoe Fluent Icons";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_has_both_svgs_and_a_private_use_glyph() {
        for icon in Icon::ALL {
            assert!(icon.svg(false).starts_with("<svg"), "{icon:?}");
            assert!(icon.svg(true).starts_with("<svg"), "{icon:?}");
            assert!(('\u{E000}'..='\u{F8FF}').contains(&icon.glyph()), "{icon:?}");
        }
    }
}