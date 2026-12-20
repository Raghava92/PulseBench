//! The one keyboard contract every contender honours.
//!
//! A contender translates its toolkit's key event into `(key, ctrl, shift)`
//! and calls [`action_for`]; the resulting [`Action`] goes to
//! `Workbench::apply`. Every shortcut is a Ctrl chord, so plain typing in a
//! text box never triggers one. The hub drives scenarios S06 and S07 through
//! exactly these chords, so the mapping lives here, once.

/// A command reachable from the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Ctrl+1 .. Ctrl+5: show that page.
    Show(crate::app::Page),
    /// Ctrl+N: create a note, open it and focus the editor.
    NewNote,
    /// Ctrl+J: select the next visible task.
    NextTask,
    /// Ctrl+K: select the previous visible task.
    PrevTask,
    /// Ctrl+T: toggle the selected task between done and to-do.
    ToggleTask,
    /// Ctrl+P: cycle the selected task's priority.
    CyclePriority,
    /// Ctrl+L: move the selected task's due date one day later.
    DueLater,
    /// Ctrl+E: move the selected task's due date one day earlier.
    DueEarlier,
    /// Ctrl+Shift+F: cycle the task filter All, Open, Done.
    CycleFilter,
    /// Ctrl+Enter: complete every visible task.
    CompleteVisible,
    /// Ctrl+D: toggle and persist the dark theme.
    ToggleTheme,
    /// Ctrl+O: open the first note of the list and focus the editor.
    OpenFirst,
    /// Ctrl+Shift+S: sort the Data Lab by the next column, ascending.
    SortNext,
    /// Ctrl+Shift+R: reverse the Data Lab sort.
    SortReverse,
    /// Ctrl+Shift+D: apply the next preset Data Lab filter.
    RowFilterNext,
    /// Ctrl+G: apply the next step of the controls tour.
    TourStep,
}

impl Action {
    /// A short stable name, used in markers and the hub's script.
    pub fn name(self) -> &'static str {
        use crate::app::Page;
        match self {
            Self::Show(Page::Notes) => "show-notes",
            Self::Show(Page::Tasks) => "show-tasks",
            Self::Show(Page::Data) => "show-data",
            Self::Show(Page::Settings) => "show-settings",
            Self::Show(Page::Controls) => "show-controls",
            Self::NewNote => "new-note",
            Self::NextTask => "next-task",
            Self::PrevTask => "prev-task",
            Self::ToggleTask => "toggle-task",
            Self::CyclePriority => "cycle-priority",
            Self::DueLater => "due-later",
            Self::DueEarlier => "due-earlier",
            Self::CycleFilter => "cycle-filter",
            Self::CompleteVisible => "complete-visible",
            Self::ToggleTheme => "toggle-theme",
            Self::OpenFirst => "open-first",
            Self::SortNext => "sort-next",
            Self::SortReverse => "sort-reverse",
            Self::RowFilterNext => "row-filter-next",
            Self::TourStep => "tour-step",
        }
    }

    /// The chord that triggers this action: (key, ctrl, shift). `key` is a
    /// lowercase ASCII letter or digit, or `'\n'` for Enter.
    pub fn chord(self) -> (char, bool, bool) {
        use crate::app::Page;
        match self {
            Self::Show(Page::Notes) => ('1', true, false),
            Self::Show(Page::Tasks) => ('2', true, false),
            Self::Show(Page::Data) => ('3', true, false),
            Self::Show(Page::Settings) => ('4', true, false),
            Self::Show(Page::Controls) => ('5', true, false),
            Self::NewNote => ('n', true, false),
            Self::NextTask => ('j', true, false),
            Self::PrevTask => ('k', true, false),
            Self::ToggleTask => ('t', true, false),
            Self::CyclePriority => ('p', true, false),
            Self::DueLater => ('l', true, false),
            Self::DueEarlier => ('e', true, false),
            Self::CycleFilter => ('f', true, true),
            Self::CompleteVisible => ('\n', true, false),
            Self::ToggleTheme => ('d', true, false),
            Self::OpenFirst => ('o', true, false),
            Self::SortNext => ('s', true, true),
            Self::SortReverse => ('r', true, true),
            Self::RowFilterNext => ('d', true, true),
            Self::TourStep => ('g', true, false),
        }
    }

    /// Every action, for exhaustive tests and help text.
    pub const ALL: [Action; 20] = [
        Self::Show(crate::app::Page::Notes),
        Self::Show(crate::app::Page::Tasks),
        Self::Show(crate::app::Page::Data),
        Self::Show(crate::app::Page::Settings),
        Self::Show(crate::app::Page::Controls),
        Self::NewNote,
        Self::NextTask,
        Self::PrevTask,
        Self::ToggleTask,
        Self::CyclePriority,
        Self::DueLater,
        Self::DueEarlier,
        Self::CycleFilter,
        Self::CompleteVisible,
        Self::ToggleTheme,
        Self::OpenFirst,
        Self::SortNext,
        Self::SortReverse,
        Self::RowFilterNext,
        Self::TourStep,
    ];
}

/// The action for a key press, if it is one of the contract's chords.
/// `key` is matched case-insensitively; Enter is `'\n'` (a `'\r'` is
/// accepted too). Alt chords are never shortcuts: pass Alt-modified presses
/// as no match by not calling this.
pub fn action_for(key: char, ctrl: bool, shift: bool) -> Option<Action> {
    if !ctrl {
        return None;
    }
    let key = if key == '\r' { '\n' } else { key.to_ascii_lowercase() };
    Action::ALL
        .into_iter()
        .find(|action| action.chord() == (key, true, shift))
}

/// One line listing every shortcut, for a help label or status bar.
pub fn help_line() -> &'static str {
    "Ctrl+1-5 pages · Ctrl+N new note · Ctrl+O open first · Ctrl+J/K select task · Ctrl+T toggle · \
     Ctrl+P priority · Ctrl+L/E due ± · Ctrl+Shift+F filter · Ctrl+Enter complete · Ctrl+D theme · \
     Ctrl+Shift+S/R sort · Ctrl+Shift+D row filter · Ctrl+G tour"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Page;

    #[test]
    fn every_chord_maps_back_to_its_action() {
        for action in Action::ALL {
            let (key, ctrl, shift) = action.chord();
            assert_eq!(action_for(key, ctrl, shift), Some(action), "{}", action.name());
        }
    }

    #[test]
    fn plain_typing_is_never_a_shortcut() {
        for key in "abcdefghijklmnopqrstuvwxyz0123456789\n".chars() {
            assert_eq!(action_for(key, false, false), None);
            assert_eq!(action_for(key, false, true), None);
        }
    }

    #[test]
    fn case_and_carriage_return_are_normalised() {
        assert_eq!(action_for('N', true, false), Some(Action::NewNote));
        assert_eq!(action_for('\r', true, false), Some(Action::CompleteVisible));
        assert_eq!(action_for('2', true, false), Some(Action::Show(Page::Tasks)));
        assert_eq!(action_for('f', true, false), None);
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<_> = Action::ALL.iter().map(|a| a.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Action::ALL.len());
    }
}
