use pulsebench_core::{Action, Page};

pub(crate) const LIST_ROW_HEIGHT: f32 = 34.0;
pub(crate) const AREA_COUNT: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Area {
    Page,
    Notes,
    Tasks,
    Rows,
    Settings,
    Gallery,
    Status,
}

impl Area {
    pub(crate) const fn for_action(action: Action) -> Self {
        match action {
            Action::Show(Page::Data) => Self::Rows,
            Action::Show(_) => Self::Page,
            Action::NewNote | Action::OpenFirst => Self::Notes,
            Action::SortNext | Action::SortReverse | Action::RowFilterNext => Self::Rows,
            Action::ToggleTheme => Self::Settings,
            Action::TourStep => Self::Gallery,
            Action::NextTask
            | Action::PrevTask
            | Action::ToggleTask
            | Action::CyclePriority
            | Action::DueLater
            | Action::DueEarlier
            | Action::CycleFilter
            | Action::CompleteVisible => Self::Tasks,
        }
    }

    pub(crate) const fn for_page(page: Page) -> Self {
        match page {
            Page::Notes => Self::Notes,
            Page::Tasks => Self::Tasks,
            Page::Data => Self::Rows,
            Page::Settings => Self::Settings,
            Page::Controls => Self::Gallery,
        }
    }
}
