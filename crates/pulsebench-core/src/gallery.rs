//! State behind the Controls & Accessibility gallery (stage 4).
//!
//! Every contender draws the same controls with its own widgets and binds
//! them to these fields; nothing here is persisted. The scripted tour
//! (`TourStep`, Ctrl+G) changes the same fields one step at a time so the
//! hub can check every contender reaches identical states (scenario S11).

/// Dropdown choices.
pub const CHOICES: [&str; 4] = ["Low", "Normal", "High", "Urgent"];
/// Radio options.
pub const RADIOS: [&str; 3] = ["List", "Board", "Calendar"];
/// Tab titles.
pub const TABS: [&str; 3] = ["General", "Editor", "Advanced"];
/// Tree: each branch and its leaves.
pub const TREE: [(&str, &[&str]); 3] = [
    ("Projects", &["Alpha", "Beta"]),
    ("Areas", &["Health", "Home"]),
    ("Archive", &["2025"]),
];
/// Context menu entries.
pub const MENU: [&str; 3] = ["Copy", "Rename", "Archive"];
/// Toolbar buttons.
pub const TOOLBAR: [&str; 4] = ["Bold", "Italic", "Code", "Link"];
/// Inclusive slider range.
pub const SLIDER_MAX: i32 = 100;
/// Inclusive number-input range.
pub const NUMBER_RANGE: (i32, i32) = (0, 99);
/// The longest text the text input keeps, in characters.
pub const TEXT_MAX: usize = 64;

/// The gallery's state; a contender's widgets read and write these fields
/// directly and call `clamp` after an edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gallery {
    /// Times the plain button was pressed.
    pub clicks: u32,
    /// The toggle switch.
    pub switch_on: bool,
    /// The checkbox.
    pub checked: bool,
    /// Index into `RADIOS`.
    pub radio: usize,
    /// 0 ..= `SLIDER_MAX`.
    pub slider: i32,
    /// Index into `CHOICES`.
    pub choice: usize,
    /// The text input.
    pub text: String,
    /// The number input, within `NUMBER_RANGE`.
    pub number: i32,
    /// The date input, days since the fixture epoch (2026-01-01).
    pub date_day: i32,
    /// Index into `TABS`.
    pub tab: usize,
    /// Whether each `TREE` branch is expanded.
    pub tree_open: [bool; 3],
    /// 0 ..= 100.
    pub progress: i32,
    /// The popover is showing.
    pub popover_open: bool,
    /// The context menu is showing.
    pub menu_open: bool,
    /// The last chosen context-menu entry (index into `MENU`).
    pub menu_choice: Option<usize>,
    /// The modal dialog is showing.
    pub modal_open: bool,
    /// The toast message, while one is showing.
    pub toast: Option<String>,
    /// The last toolbar button pressed (index into `TOOLBAR`).
    pub tool: Option<usize>,
    /// Steps of the scripted tour applied so far.
    pub tour_index: usize,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            clicks: 0,
            switch_on: false,
            checked: false,
            radio: 0,
            slider: 50,
            choice: 1,
            text: String::new(),
            number: 5,
            date_day: 0,
            tab: 0,
            tree_open: [true, false, false],
            progress: 25,
            popover_open: false,
            menu_open: false,
            menu_choice: None,
            modal_open: false,
            toast: None,
            tool: None,
            tour_index: 0,
        }
    }
}

/// One step of the scripted controls tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourStep {
    Click,
    Switch,
    Check,
    RadioNext,
    SliderUp,
    SliderDown,
    ChoiceNext,
    Type,
    NumberUp,
    NumberDown,
    DateNext,
    TabNext,
    TreeToggle(usize),
    ToolBold,
    ProgressUp,
    PopoverOpen,
    PopoverClose,
    MenuOpen,
    MenuPick,
    ModalOpen,
    ModalClose,
    ToastShow,
    ToastDismiss,
}

/// The 25-step tour of S11, in order.
pub const TOUR: [TourStep; 25] = [
    TourStep::Click,
    TourStep::Switch,
    TourStep::Check,
    TourStep::RadioNext,
    TourStep::SliderUp,
    TourStep::SliderDown,
    TourStep::ChoiceNext,
    TourStep::Type,
    TourStep::NumberUp,
    TourStep::NumberDown,
    TourStep::DateNext,
    TourStep::TabNext,
    TourStep::TreeToggle(0),
    TourStep::TreeToggle(1),
    TourStep::ToolBold,
    TourStep::ProgressUp,
    TourStep::PopoverOpen,
    TourStep::PopoverClose,
    TourStep::MenuOpen,
    TourStep::MenuPick,
    TourStep::ModalOpen,
    TourStep::ModalClose,
    TourStep::ToastShow,
    TourStep::ToastDismiss,
    TourStep::TabNext,
];

impl TourStep {
    /// A stable name for markers.
    pub fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Switch => "switch",
            Self::Check => "check",
            Self::RadioNext => "radio",
            Self::SliderUp => "slider-up",
            Self::SliderDown => "slider-down",
            Self::ChoiceNext => "choice",
            Self::Type => "type",
            Self::NumberUp => "number-up",
            Self::NumberDown => "number-down",
            Self::DateNext => "date",
            Self::TabNext => "tab",
            Self::TreeToggle(_) => "tree",
            Self::ToolBold => "toolbar",
            Self::ProgressUp => "progress",
            Self::PopoverOpen => "popover-open",
            Self::PopoverClose => "popover-close",
            Self::MenuOpen => "menu-open",
            Self::MenuPick => "menu-pick",
            Self::ModalOpen => "modal-open",
            Self::ModalClose => "modal-close",
            Self::ToastShow => "toast-show",
            Self::ToastDismiss => "toast-dismiss",
        }
    }
}

impl Gallery {
    /// Keeps every field inside its range after a widget wrote it.
    pub fn clamp(&mut self) {
        self.radio = self.radio.min(RADIOS.len() - 1);
        self.slider = self.slider.clamp(0, SLIDER_MAX);
        self.choice = self.choice.min(CHOICES.len() - 1);
        self.number = self.number.clamp(NUMBER_RANGE.0, NUMBER_RANGE.1);
        self.date_day = self.date_day.max(0);
        self.tab = self.tab.min(TABS.len() - 1);
        self.progress = self.progress.clamp(0, 100);
        if let Some((cut, _)) = self.text.char_indices().nth(TEXT_MAX) {
            self.text.truncate(cut);
        }
    }

    /// The date input's value as an ISO date.
    pub fn date_label(&self) -> String {
        crate::date::day_label(self.date_day)
    }

    /// Shows a toast.
    pub fn notify(&mut self, message: &str) {
        self.toast = Some(message.to_string());
    }

    /// Applies one tour step.
    pub fn step(&mut self, step: TourStep) {
        match step {
            TourStep::Click => self.clicks += 1,
            TourStep::Switch => self.switch_on = !self.switch_on,
            TourStep::Check => self.checked = !self.checked,
            TourStep::RadioNext => self.radio = (self.radio + 1) % RADIOS.len(),
            TourStep::SliderUp => self.slider += 10,
            TourStep::SliderDown => self.slider -= 5,
            TourStep::ChoiceNext => self.choice = (self.choice + 1) % CHOICES.len(),
            TourStep::Type => self.text.push_str("Fluent ✓"),
            TourStep::NumberUp => self.number += 1,
            TourStep::NumberDown => self.number -= 1,
            TourStep::DateNext => self.date_day += 1,
            TourStep::TabNext => self.tab = (self.tab + 1) % TABS.len(),
            TourStep::TreeToggle(branch) => {
                if let Some(open) = self.tree_open.get_mut(branch) {
                    *open = !*open;
                }
            }
            TourStep::ToolBold => self.tool = Some(0),
            TourStep::ProgressUp => self.progress += 25,
            TourStep::PopoverOpen => self.popover_open = true,
            TourStep::PopoverClose => self.popover_open = false,
            TourStep::MenuOpen => self.menu_open = true,
            TourStep::MenuPick => {
                self.menu_choice = Some(1);
                self.menu_open = false;
            }
            TourStep::ModalOpen => self.modal_open = true,
            TourStep::ModalClose => self.modal_open = false,
            TourStep::ToastShow => self.notify("Saved to Inbox"),
            TourStep::ToastDismiss => self.toast = None,
        }
        self.clamp();
    }

    /// Escape: closes the topmost open layer (dialog, then menu, then
    /// popover, then toast). Returns whether anything closed, so a contender
    /// passes an unhandled Escape on to its focused widget.
    pub fn dismiss_top(&mut self) -> bool {
        let layer = if self.modal_open {
            &mut self.modal_open
        } else if self.menu_open {
            &mut self.menu_open
        } else if self.popover_open {
            &mut self.popover_open
        } else if self.toast.is_some() {
            self.toast = None;
            return true;
        } else {
            return false;
        };
        *layer = false;
        true
    }

    /// Applies the next tour step (wrapping after the last) and returns it.
    pub fn next_step(&mut self) -> TourStep {
        let step = TOUR[self.tour_index % TOUR.len()];
        self.step(step);
        self.tour_index += 1;
        step
    }

    /// A compact, stable summary of every field, compared by the hub.
    pub fn summary(&self) -> String {
        let flag = |b: bool| if b { '1' } else { '0' };
        let tree: String = self.tree_open.iter().map(|&b| flag(b)).collect();
        format!(
            "c{} s{} k{} r{} v{} o{} t{} n{} d{} b{} tr{} g{} p{} m{}{} x{} q{} tb{}",
            self.clicks,
            flag(self.switch_on),
            flag(self.checked),
            self.radio,
            self.slider,
            self.choice,
            self.text.chars().count(),
            self.number,
            self.date_day,
            self.tab,
            tree,
            self.progress,
            flag(self.popover_open),
            flag(self.menu_open),
            self.menu_choice.map_or('-', |i| char::from(b'0' + i as u8)),
            flag(self.modal_open),
            flag(self.toast.is_some()),
            self.tool.map_or('-', |i| char::from(b'0' + i as u8)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_ends_in_a_known_state() {
        let mut g = Gallery::default();
        for _ in 0..TOUR.len() {
            g.next_step();
        }
        assert_eq!(
            g.summary(),
            "c1 s1 k1 r1 v55 o2 t8 n5 d1 b2 tr010 g50 p0 m01 x0 q0 tb0"
        );
    }

    #[test]
    fn escape_closes_the_top_layer_first() {
        let mut g = Gallery {
            modal_open: true,
            menu_open: true,
            popover_open: true,
            toast: Some("t".into()),
            ..Gallery::default()
        };
        let mut closed = Vec::new();
        while g.dismiss_top() {
            closed.push((g.modal_open, g.menu_open, g.popover_open, g.toast.is_some()));
        }
        assert_eq!(
            closed,
            [
                (false, true, true, true),
                (false, false, true, true),
                (false, false, false, true),
                (false, false, false, false),
            ]
        );
        assert!(!g.dismiss_top());
    }

    #[test]
    fn clamp_keeps_ranges() {
        let mut g = Gallery {
            slider: 500,
            number: -4,
            radio: 9,
            text: "x".repeat(200),
            ..Gallery::default()
        };
        g.clamp();
        assert_eq!((g.slider, g.number, g.radio), (SLIDER_MAX, 0, 2));
        assert_eq!(g.text.chars().count(), TEXT_MAX);
    }
}
