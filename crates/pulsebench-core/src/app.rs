//! The Workbench controller: every behaviour of the application that is not
//! drawing. A contender owns widgets and calls these methods; it never talks
//! to the store itself, so all eight behave identically.
//!
//! Errors never escape as panics or `Result`s to the UI: an operation that
//! fails leaves the state unchanged and puts the reason in `status`.

use crate::date::day_label;
use crate::fixture::{generate, Profile, DEFAULT_SEED};
use crate::identity::{data_dir, DB_FILE};
use crate::gallery::Gallery;
use crate::markdown;
use crate::markers::{
    Markers, EV_ACTION, EV_FIRST_FRAME, EV_INTERACTIVE, EV_PREVIEW, EV_PROCESS_START, EV_SAVED,
    EV_SEARCH, EV_TABLE, EV_TOUR,
};
use crate::model::{DataRow, NoteHead, Priority, Status, Task};
use crate::search::normalize;
use crate::shortcut::Action;
use crate::store::{Store, StoreError};
use crate::table::{self, SortKey};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Quiet time after the last keystroke before the note is written.
pub const AUTOSAVE_DELAY: Duration = Duration::from_millis(400);
/// How long a contender's one-shot autosave timer should wait before calling
/// `tick`. OS timers may fire slightly early; waiting exactly
/// `AUTOSAVE_DELAY` can find the edit not yet due, and a single-shot timer
/// then never saves. The margin makes the first check land after the delay;
/// contenders still re-arm while `has_unsaved` is true.
pub const AUTOSAVE_CHECK_DELAY: Duration = Duration::from_millis(450);
/// Settings key of the theme; values `dark` and `light`.
pub const SETTING_THEME: &str = "theme";
/// Settings key of the density; values `compact` and `comfortable`.
pub const SETTING_DENSITY: &str = "density";
/// Settings key of the font scale, a percentage in `FONT_SCALES`.
pub const SETTING_FONT_SCALE: &str = "font_scale";
/// Settings key of the animations switch; `on` or `off`.
pub const SETTING_ANIMATIONS: &str = "animations";
/// Settings key of the Windows Mica switch; `on` or `off`.
pub const SETTING_MICA: &str = "mica";
/// Settings key of the minimise-to-tray switch; `on` or `off` (default on).
pub const SETTING_TRAY: &str = "tray";
/// Environment variable that overrides the saved tray setting for one launch
/// (`on` or `off`); the benchmark uses it to test taskbar and tray separately.
pub const TRAY_ENV: &str = "PULSEBENCH_TRAY";
/// Settings key of the Notes layout: `split` (editor and preview) or `editor`.
pub const SETTING_LAYOUT: &str = "layout";
/// The font scales Settings offers, in percent.
pub const FONT_SCALES: [u16; 4] = [90, 100, 110, 125];
/// The preset Data Lab filters Ctrl+Shift+D cycles through.
pub const ROW_FILTERS: [&str; 4] = ["North", "00042", "zzz-nomatch", ""];
/// Where `new_note` files a note. It is one of the fixture's folders, so a
/// created note groups with seeded ones.
pub const NEW_NOTE_FOLDER: &str = "Inbox";

/// The top-level screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Notes list, editor and preview.
    Notes,
    /// Tasks and reminders.
    Tasks,
    /// The virtualised data table.
    Data,
    /// Appearance settings.
    Settings,
    /// The controls and accessibility gallery.
    Controls,
}

impl Page {
    /// Every page, in navigation order.
    pub const ALL: [Page; 5] = [
        Self::Notes,
        Self::Tasks,
        Self::Data,
        Self::Settings,
        Self::Controls,
    ];

    /// The navigation label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Notes => "Notes",
            Self::Tasks => "Tasks",
            Self::Data => "Data Lab",
            Self::Settings => "Settings",
            Self::Controls => "Controls",
        }
    }
}

/// Which tasks the task list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFilter {
    /// Every task.
    All,
    /// Not done.
    Open,
    /// Done.
    Done,
}

impl TaskFilter {
    /// Every filter, in display order.
    pub const ALL: [TaskFilter; 3] = [Self::All, Self::Open, Self::Done];

    /// The text shown on the filter's button.
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Open => "Open",
            Self::Done => "Done",
        }
    }

    fn admits(self, task: &Task) -> bool {
        match self {
            Self::All => true,
            Self::Open => task.status != Status::Done,
            Self::Done => task.status == Status::Done,
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What the contender must do after `Workbench::apply`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Redraw from the Workbench's fields; nothing else changes.
    Redraw,
    /// Load this text into the editor and give the editor keyboard focus.
    OpenEditor(String),
}

/// The whole application state behind a contender's widgets.
pub struct Workbench {
    store: Store,
    markers: Markers,
    frame_announced: bool,
    input_announced: bool,
    pending: Option<String>,
    last_edit: Option<Instant>,
    rows: Vec<DataRow>,
    rows_loaded: bool,
    actions: i64,
    row_filter: String,
    category_totals: Vec<(String, i64)>,
    sort_key: SortKey,
    sort_descending: bool,
    row_preset: usize,
    /// The screen being shown.
    pub page: Page,
    /// The search text as last submitted.
    pub query: String,
    /// The notes list: non-archived notes matching `query`, ascending id.
    pub heads: Vec<NoteHead>,
    /// The note open in the editor, if any.
    pub current: Option<NoteHead>,
    /// Every task, ascending id.
    pub tasks: Vec<Task>,
    /// Which tasks `visible_tasks` returns.
    pub task_filter: TaskFilter,
    /// The keyboard selection: a position in `visible_tasks()`.
    pub selected_task: usize,
    /// Indices into `rows()` after filter and sort; virtualise over this.
    pub row_order: Vec<u32>,
    /// The persisted theme.
    pub dark: bool,
    /// Persisted: compact rows and padding instead of comfortable.
    pub compact: bool,
    /// Persisted: text size in percent, one of `FONT_SCALES`.
    pub font_scale: u16,
    /// Persisted: whether the contender may animate transitions.
    pub animations: bool,
    /// Persisted: whether the Windows Mica backdrop is wanted (stage 5).
    pub mica: bool,
    /// Persisted: minimising hides the window to the notification area
    /// (stage 9).
    pub minimise_to_tray: bool,
    /// The same switch, shared with the tray thread (`tray_switch`).
    tray_switch: Arc<AtomicBool>,
    /// Persisted: Notes shows the preview beside the editor.
    pub show_preview: bool,
    /// The controls gallery (not persisted).
    pub gallery: Gallery,
    /// One line for the status bar: the last result or error.
    pub status: String,
}

impl Workbench {
    /// Opens the contender's own database (seeding the normal fixture on a
    /// first launch) and loads what the first screen needs: note heads,
    /// tasks and the theme. Bodies and data rows are loaded on demand.
    pub fn open(candidate: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let mut markers = Markers::from_env();
        markers.emit(EV_PROCESS_START, "", 0);
        let dir = data_dir(candidate);
        std::fs::create_dir_all(&dir)?;
        let mut store = Store::open(&dir.join(DB_FILE))?;
        if !store.is_seeded()? {
            store.seed(&generate(Profile::Normal, DEFAULT_SEED)?)?;
        }
        Ok(Self::with_store(store, markers)?)
    }

    /// Builds the controller over an already opened store.
    pub fn with_store(store: Store, markers: Markers) -> Result<Self, StoreError> {
        let heads = store.note_heads("")?;
        let tasks = store.tasks()?;
        let dark = store.setting(SETTING_THEME)?.as_deref() == Some("dark");
        let compact = store.setting(SETTING_DENSITY)?.as_deref() == Some("compact");
        let font_scale = store
            .setting(SETTING_FONT_SCALE)?
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|v| FONT_SCALES.contains(v))
            .unwrap_or(100);
        let animations = store.setting(SETTING_ANIMATIONS)?.as_deref() != Some("off");
        let mica = store.setting(SETTING_MICA)?.as_deref() == Some("on");
        let minimise_to_tray = match std::env::var(TRAY_ENV).as_deref() {
            Ok("on") => true,
            Ok("off") => false,
            _ => store.setting(SETTING_TRAY)?.as_deref() != Some("off"),
        };
        let show_preview = store.setting(SETTING_LAYOUT)?.as_deref() != Some("editor");
        let status = format!("{} notes, {} tasks", heads.len(), tasks.len());
        Ok(Self {
            store,
            markers,
            frame_announced: false,
            input_announced: false,
            pending: None,
            last_edit: None,
            rows: Vec::new(),
            rows_loaded: false,
            actions: 0,
            row_filter: String::new(),
            category_totals: Vec::new(),
            sort_key: SortKey::Id,
            sort_descending: false,
            row_preset: 0,
            page: Page::Notes,
            query: String::new(),
            heads,
            current: None,
            tasks,
            task_filter: TaskFilter::All,
            selected_task: 0,
            row_order: Vec::new(),
            dark,
            compact,
            font_scale,
            animations,
            mica,
            minimise_to_tray,
            tray_switch: Arc::new(AtomicBool::new(minimise_to_tray)),
            show_preview,
            gallery: Gallery::default(),
            status,
        })
    }

    fn fail(&mut self, error: &StoreError) {
        self.status = format!("Error: {error}");
    }

    /// Tells the hub the first frame is on screen and input is accepted.
    /// Only the first call emits; `how` says what the toolkit could observe
    /// (for example `after-present` or `first-view`).
    pub fn frame_presented(&mut self, how: &str) {
        self.first_frame(how);
        self.input_ready();
    }

    /// Reports the first rendered frame when input readiness follows separately.
    pub fn first_frame(&mut self, how: &str) {
        if !self.frame_announced {
            self.frame_announced = true;
            self.markers.emit(EV_FIRST_FRAME, how, 0);
        }
    }

    /// Reports that the window's input handlers and initial focus are ready.
    pub fn input_ready(&mut self) {
        if !self.input_announced {
            self.input_announced = true;
            self.markers.emit(EV_INTERACTIVE, "", 0);
        }
    }

    /// Stage 5: reports which window material is in effect, one of the
    /// `markers::MATERIAL_*` values. Emitted on every change of the setting
    /// as well as at start, so the hub sees the latest one.
    pub fn material_applied(&mut self, detail: &str) {
        self.markers
            .emit(crate::markers::EV_MATERIAL, detail, i64::from(self.mica));
    }

    /// Escape with no modifier: closes the gallery's top layer (dialog, then
    /// menu, popover, toast) and records the state after it. Returns whether
    /// a layer closed, so an unhandled Escape can go on to the focused widget.
    pub fn dismiss_top(&mut self) -> bool {
        let closed = self.gallery.dismiss_top();
        self.escape_seen();
        closed
    }

    /// Records the gallery state after an Escape that the toolkit's own dialog
    /// handled (egui, CUI); `dismiss_top` calls it too.
    pub fn escape_seen(&mut self) {
        let detail = self.gallery.summary();
        self.markers
            .emit(crate::markers::EV_ESCAPE, &detail, i64::from(self.gallery.modal_open));
    }

    /// Switches screen. Entering the Data Lab loads its rows once.
    pub fn show(&mut self, page: Page) {
        self.page = page;
        if page == Page::Data {
            self.ensure_rows();
        }
    }

    /// Filters the notes list and shows the Notes page.
    pub fn search(&mut self, query: &str) {
        match self.store.note_heads(query) {
            Ok(heads) => {
                self.markers
                    .emit(EV_SEARCH, &normalize(query), heads.len() as i64);
                self.status = format!("{} notes match", heads.len());
                self.heads = heads;
                self.query = query.to_string();
                self.page = Page::Notes;
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Opens a note and returns its body for the editor widget. Any pending
    /// edit of the previous note is written first; if that write fails the
    /// previous note stays open and `None` is returned.
    pub fn open_note(&mut self, id: &str) -> Option<String> {
        if !self.flush() && self.pending.is_some() {
            return None;
        }
        match self.store.note(id) {
            Ok(Some(note)) => {
                let blocks = markdown::parse(&note.body).len();
                self.markers.emit(EV_PREVIEW, &note.id, blocks as i64);
                self.current = Some(NoteHead {
                    id: note.id,
                    title: note.title,
                    folder: note.folder,
                });
                self.status = "Opened".to_string();
                Some(note.body)
            }
            Ok(None) => {
                self.status = "That note no longer exists".to_string();
                None
            }
            Err(error) => {
                self.fail(&error);
                None
            }
        }
    }

    /// Records the editor's new text. Nothing is written until the autosave
    /// delay has passed without another edit (`tick`) or `flush` is called.
    pub fn edited(&mut self, text: String) {
        self.edited_at(text, Instant::now());
    }

    /// `edited` with an explicit clock, for tests.
    pub fn edited_at(&mut self, text: String, now: Instant) {
        if self.current.is_some() {
            self.pending = Some(text);
            self.last_edit = Some(now);
        }
    }

    /// True while an edit is waiting to be written.
    pub fn has_unsaved(&self) -> bool {
        self.pending.is_some()
    }

    /// Call from a timer or once per frame: writes the pending edit when the
    /// autosave delay has elapsed. Returns true when a write happened.
    pub fn tick(&mut self) -> bool {
        self.tick_at(Instant::now())
    }

    /// `tick` with an explicit clock, for tests.
    pub fn tick_at(&mut self, now: Instant) -> bool {
        match self.last_edit {
            Some(edit) if now.saturating_duration_since(edit) >= AUTOSAVE_DELAY => self.flush(),
            _ => false,
        }
    }

    /// Writes the pending edit now. Returns true when a write happened. On
    /// failure the text is kept so a later attempt can still save it.
    pub fn flush(&mut self) -> bool {
        let Some(id) = self.current.as_ref().map(|head| head.id.clone()) else {
            return false;
        };
        let Some(body) = self.pending.take() else {
            return false;
        };
        match self.store.save_note_body(&id, &body, now_ms()) {
            Ok(_) => {
                self.markers.emit(EV_SAVED, &id, body.len() as i64);
                self.last_edit = None;
                self.status = "Saved".to_string();
                true
            }
            Err(error) => {
                self.pending = Some(body);
                self.fail(&error);
                false
            }
        }
    }

    fn reload_heads(&mut self) {
        match self.store.note_heads(&self.query) {
            Ok(heads) => self.heads = heads,
            Err(error) => self.fail(&error),
        }
    }

    /// Creates an empty note, opens it and returns its body.
    pub fn new_note(&mut self) -> Option<String> {
        let created = self.store.next_note_id().and_then(|id| {
            self.store
                .create_note(&id, "Untitled", NEW_NOTE_FOLDER, now_ms())
                .map(|()| id)
        });
        match created {
            Ok(id) => {
                self.reload_heads();
                self.open_note(&id)
            }
            Err(error) => {
                self.fail(&error);
                None
            }
        }
    }

    /// Renames the open note. A blank title is refused.
    pub fn rename_current(&mut self, title: &str) {
        let title = title.trim();
        let Some(id) = self.current.as_ref().map(|head| head.id.clone()) else {
            return;
        };
        if title.is_empty() {
            self.status = "A note needs a title".to_string();
            return;
        }
        match self.store.rename_note(&id, title) {
            Ok(_) => {
                if let Some(head) = self.current.as_mut() {
                    head.title = title.to_string();
                }
                self.reload_heads();
                self.status = "Renamed".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Archives the open note (after saving it) and closes the editor.
    pub fn archive_current(&mut self) {
        let Some(id) = self.current.as_ref().map(|head| head.id.clone()) else {
            return;
        };
        if !self.flush() && self.pending.is_some() {
            return;
        }
        match self.store.set_note_archived(&id, true) {
            Ok(_) => {
                self.current = None;
                self.reload_heads();
                self.status = "Archived".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Runs a keyboard action (see `shortcut`) and emits an `action` marker
    /// once its effect is stored, so the hub can wait for it. Task actions
    /// work on the selected visible task.
    pub fn apply(&mut self, action: Action) -> Effect {
        let effect = match action {
            Action::Show(page) => {
                self.show(page);
                Effect::Redraw
            }
            Action::NewNote => {
                self.page = Page::Notes;
                match self.new_note() {
                    Some(body) => Effect::OpenEditor(body),
                    None => Effect::Redraw,
                }
            }
            Action::NextTask => {
                let count = self.visible_tasks().len();
                if self.selected_task + 1 < count {
                    self.selected_task += 1;
                }
                Effect::Redraw
            }
            Action::PrevTask => {
                self.selected_task = self.selected_task.saturating_sub(1);
                Effect::Redraw
            }
            Action::ToggleTask => self.on_selected(Self::toggle_task),
            Action::CyclePriority => self.on_selected(Self::cycle_priority),
            Action::DueLater => self.on_selected(|wb, index| wb.shift_due(index, 1)),
            Action::DueEarlier => self.on_selected(|wb, index| wb.shift_due(index, -1)),
            Action::CycleFilter => {
                let next = match self.task_filter {
                    TaskFilter::All => TaskFilter::Open,
                    TaskFilter::Open => TaskFilter::Done,
                    TaskFilter::Done => TaskFilter::All,
                };
                self.set_task_filter(next);
                Effect::Redraw
            }
            Action::CompleteVisible => {
                self.complete_visible();
                self.clamp_selection();
                Effect::Redraw
            }
            Action::ToggleTheme => {
                self.set_dark(!self.dark);
                Effect::Redraw
            }
            Action::OpenFirst => {
                self.page = Page::Notes;
                let first = self.heads.first().map(|head| head.id.clone());
                match first.and_then(|id| self.open_note(&id)) {
                    Some(body) => Effect::OpenEditor(body),
                    None => Effect::Redraw,
                }
            }
            Action::SortNext => {
                self.show(Page::Data);
                let keys = SortKey::ALL;
                let at = keys.iter().position(|k| *k == self.sort_key).unwrap_or(0);
                self.sort_key = keys[(at + 1) % keys.len()];
                self.sort_descending = false;
                self.reorder_rows();
                Effect::Redraw
            }
            Action::SortReverse => {
                self.show(Page::Data);
                self.sort_rows(self.sort_key);
                Effect::Redraw
            }
            Action::RowFilterNext => {
                self.show(Page::Data);
                let filter = ROW_FILTERS[self.row_preset % ROW_FILTERS.len()];
                self.row_preset += 1;
                self.filter_rows(filter);
                Effect::Redraw
            }
            Action::TourStep => {
                self.page = Page::Controls;
                let step = self.gallery.next_step();
                let detail = format!("{}|{}", step.name(), self.gallery.summary());
                self.markers
                    .emit(EV_TOUR, &detail, self.gallery.tour_index as i64);
                Effect::Redraw
            }
        };
        self.actions += 1;
        self.markers.emit(EV_ACTION, action.name(), self.actions);
        effect
    }

    fn on_selected(&mut self, op: impl FnOnce(&mut Self, usize)) -> Effect {
        if let Some(index) = self.selected_index() {
            op(self, index);
        }
        self.clamp_selection();
        Effect::Redraw
    }

    /// The index into `tasks` of the keyboard selection, if any task is visible.
    pub fn selected_index(&self) -> Option<usize> {
        self.visible_task_at(self.selected_task)
    }

    /// The index into `tasks` of the `position`-th task the filter admits, without building the list:
    /// toolkits call this per row and per cell, so it must not allocate.
    pub fn visible_task_at(&self, position: usize) -> Option<usize> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| self.task_filter.admits(task))
            .nth(position)
            .map(|(index, _)| index)
    }

    /// How many tasks the filter admits, without building the list.
    pub fn visible_task_count(&self) -> usize {
        self.tasks.iter().filter(|task| self.task_filter.admits(task)).count()
    }

    /// Changes the task filter and keeps the selection inside the new list.
    pub fn set_task_filter(&mut self, filter: TaskFilter) {
        self.task_filter = filter;
        self.clamp_selection();
    }

    fn clamp_selection(&mut self) {
        let count = self.visible_task_count();
        self.selected_task = self.selected_task.min(count.saturating_sub(1));
    }

    /// SHA-256 of the stored tasks, comparable with the hub's expectation.
    pub fn task_digest(&self) -> Result<String, StoreError> {
        Ok(self.store.digests()?.tasks)
    }

    /// Indices into `tasks` admitted by `task_filter`, ascending.
    pub fn visible_tasks(&self) -> Vec<usize> {
        self.tasks
            .iter()
            .enumerate()
            .filter(|(_, task)| self.task_filter.admits(task))
            .map(|(index, _)| index)
            .collect()
    }

    /// Flips a task between done and to-do. `index` is into `tasks`.
    pub fn toggle_task(&mut self, index: usize) {
        let Some(task) = self.tasks.get(index) else {
            return;
        };
        let status = if task.status == Status::Done {
            Status::Todo
        } else {
            Status::Done
        };
        let result = self.store.set_task_status(&task.id, status);
        match result {
            Ok(_) => {
                self.tasks[index].status = status;
                self.status = "Task updated".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Moves a task to the next priority, wrapping from urgent to low.
    pub fn cycle_priority(&mut self, index: usize) {
        let Some(task) = self.tasks.get(index) else {
            return;
        };
        let next = match task.priority {
            Priority::Low => Priority::Normal,
            Priority::Normal => Priority::High,
            Priority::High => Priority::Urgent,
            Priority::Urgent => Priority::Low,
        };
        let result = self.store.set_task_priority(&task.id, next);
        match result {
            Ok(_) => {
                self.tasks[index].priority = next;
                self.status = "Priority updated".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Moves a task's due date by `days`, never before the fixture epoch.
    pub fn shift_due(&mut self, index: usize, days: i32) {
        let Some(task) = self.tasks.get(index) else {
            return;
        };
        let due = task.due_day.saturating_add(days).max(0);
        let result = self.store.set_task_due(&task.id, due);
        match result {
            Ok(_) => {
                self.tasks[index].due_day = due;
                self.status = "Due date updated".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// Marks every visible, not-done task done, in one transaction.
    pub fn complete_visible(&mut self) {
        let targets: Vec<usize> = self
            .visible_tasks()
            .into_iter()
            .filter(|&index| self.tasks[index].status != Status::Done)
            .collect();
        let ids: Vec<String> = targets
            .iter()
            .map(|&index| self.tasks[index].id.clone())
            .collect();
        match self.store.complete_tasks(&ids) {
            Ok(changed) => {
                for index in targets {
                    self.tasks[index].status = Status::Done;
                }
                self.status = format!("{changed} tasks completed");
            }
            Err(error) => self.fail(&error),
        }
    }

    /// A task's due date as an ISO date.
    pub fn due_label(task: &Task) -> String {
        day_label(task.due_day)
    }

    /// Sets and persists the theme.
    pub fn set_dark(&mut self, dark: bool) {
        let value = if dark { "dark" } else { "light" };
        match self.store.set_setting(SETTING_THEME, value) {
            Ok(()) => {
                self.dark = dark;
                self.status = "Theme saved".to_string();
            }
            Err(error) => self.fail(&error),
        }
    }

    /// A setting only one toolkit has (such as its backdrop kind), stored
    /// with the shared ones. `None` when unset or unreadable.
    pub fn toolkit_setting(&self, key: &str) -> Option<String> {
        self.store.setting(key).ok().flatten()
    }

    /// Persists a toolkit-only setting; `false` (with a status) on failure.
    pub fn set_toolkit_setting(&mut self, key: &str, value: &str) -> bool {
        self.save_setting(key, value)
    }

    fn save_setting(&mut self, key: &str, value: &str) -> bool {
        match self.store.set_setting(key, value) {
            Ok(()) => {
                self.status = "Setting saved".to_string();
                true
            }
            Err(error) => {
                self.fail(&error);
                false
            }
        }
    }

    /// Sets and persists the density.
    pub fn set_compact(&mut self, compact: bool) {
        let value = if compact { "compact" } else { "comfortable" };
        if self.save_setting(SETTING_DENSITY, value) {
            self.compact = compact;
        }
    }

    /// Sets and persists the font scale; values outside `FONT_SCALES` are refused.
    pub fn set_font_scale(&mut self, percent: u16) {
        if !FONT_SCALES.contains(&percent) {
            self.status = "Unsupported font scale".to_string();
            return;
        }
        if self.save_setting(SETTING_FONT_SCALE, &percent.to_string()) {
            self.font_scale = percent;
        }
    }

    /// Sets and persists the animations switch.
    pub fn set_animations(&mut self, on: bool) {
        if self.save_setting(SETTING_ANIMATIONS, if on { "on" } else { "off" }) {
            self.animations = on;
        }
    }

    /// Sets and persists the Mica switch; the contender then applies it and
    /// calls `material_applied`.
    pub fn set_mica(&mut self, on: bool) {
        if self.save_setting(SETTING_MICA, if on { "on" } else { "off" }) {
            self.mica = on;
        }
    }

    /// Sets and persists the minimise-to-tray switch. A running tray sees the
    /// change at the next minimise.
    pub fn set_minimise_to_tray(&mut self, on: bool) {
        if self.save_setting(SETTING_TRAY, if on { "on" } else { "off" }) {
            self.minimise_to_tray = on;
            self.tray_switch.store(on, Ordering::Relaxed);
        }
    }

    /// The minimise-to-tray switch as a shared flag, for `pulsebench-tray`.
    pub fn tray_switch(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.tray_switch)
    }

    /// Sets and persists the Notes layout.
    pub fn set_show_preview(&mut self, on: bool) {
        if self.save_setting(SETTING_LAYOUT, if on { "split" } else { "editor" }) {
            self.show_preview = on;
        }
    }

    /// `base` scaled by the font-scale setting, for a toolkit's text size.
    pub fn text_size(&self, base: f32) -> f32 {
        base * f32::from(self.font_scale) / 100.0
    }

    /// Row height for lists and tables under the density setting.
    pub fn row_height(&self) -> f32 {
        if self.compact {
            26.0
        } else {
            34.0
        }
    }

    /// Padding/spacing unit under the density setting.
    pub fn spacing(&self) -> f32 {
        if self.compact {
            4.0
        } else {
            8.0
        }
    }

    fn ensure_rows(&mut self) {
        if self.rows_loaded {
            return;
        }
        match self.store.all_rows() {
            Ok(rows) => {
                self.rows = rows;
                self.rows_loaded = true;
                self.reorder_rows();
                self.refresh_category_totals();
            }
            Err(error) => self.fail(&error),
        }
    }

    fn reorder_rows(&mut self) {
        self.row_order = table::order(
            &self.rows,
            &self.row_filter,
            self.sort_key,
            self.sort_descending,
        );
        self.status = format!("{} of {} rows", self.row_order.len(), self.rows.len());
        let first = self.row_at(0).map_or(0, |row| row.id);
        let direction = if self.sort_descending { "desc" } else { "asc" };
        let detail = format!("{}:{direction}:{first}", self.sort_key.label());
        self.markers
            .emit(EV_TABLE, &detail, self.row_order.len() as i64);
    }

    /// The loaded data rows; empty until the Data Lab has been shown.
    pub fn rows(&self) -> &[DataRow] {
        &self.rows
    }

    /// The row at position `position` of the current order.
    pub fn row_at(&self, position: usize) -> Option<&DataRow> {
        let index = *self.row_order.get(position)?;
        self.rows.get(index as usize)
    }

    /// The current sort column and direction (true = descending).
    pub fn sort(&self) -> (SortKey, bool) {
        (self.sort_key, self.sort_descending)
    }

    /// The current Data Lab filter text.
    pub fn row_filter(&self) -> &str {
        &self.row_filter
    }

    /// Filters the Data Lab rows by the search rule.
    pub fn filter_rows(&mut self, filter: &str) {
        self.ensure_rows();
        self.row_filter = filter.to_string();
        self.reorder_rows();
        self.refresh_category_totals();
    }

    /// Sorts by `key`; choosing the current key again flips the direction.
    pub fn sort_rows(&mut self, key: SortKey) {
        self.ensure_rows();
        if self.sort_key == key {
            self.sort_descending = !self.sort_descending;
        } else {
            self.sort_key = key;
            self.sort_descending = false;
        }
        self.reorder_rows();
    }

    /// Amount totals per category over the current order: the chart's data.
    pub fn category_totals(&self) -> Vec<(String, i64)> {
        self.category_totals.clone()
    }

    fn refresh_category_totals(&mut self) {
        self.category_totals = table::totals_by_category(&self.rows, &self.row_order);
    }
}

/// A pending edit is written when the Workbench is dropped, so every
/// contender saves on close even where its toolkit has no close hook. A
/// process killed without unwinding still loses at most the edits of the
/// last `AUTOSAVE_DELAY`.
impl Drop for Workbench {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropping_saves_the_pending_edit() {
        let dir = std::env::temp_dir().join(format!("pulsebench-drop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pulsebench.db");
        let _ = std::fs::remove_file(&path);
        let fixture = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let id = {
            let mut store = Store::open(&path).unwrap();
            store.seed(&fixture).unwrap();
            let mut wb = Workbench::with_store(store, Markers::disabled()).unwrap();
            let id = wb.heads[0].id.clone();
            wb.open_note(&id);
            wb.edited("written on drop".to_string());
            assert!(wb.has_unsaved());
            id
        };
        let store = Store::open(&path).unwrap();
        assert_eq!(store.note(&id).unwrap().unwrap().body, "written on drop");
    }

    fn bench() -> (Workbench, crate::Fixture) {
        let fixture = generate(Profile::Normal, DEFAULT_SEED).unwrap();
        let mut store = Store::open_in_memory().unwrap();
        store.seed(&fixture).unwrap();
        (
            Workbench::with_store(store, Markers::disabled()).unwrap(),
            fixture,
        )
    }

    #[test]
    fn starts_with_heads_tasks_and_no_rows() {
        let (wb, fixture) = bench();
        assert_eq!(wb.tasks.len(), 300);
        assert_eq!(
            wb.heads.len(),
            fixture.notes.iter().filter(|n| !n.archived).count()
        );
        assert!(wb.rows().is_empty());
        assert!(!wb.dark);
    }

    #[test]
    fn tray_switch_defaults_on_persists_and_reaches_the_shared_flag() {
        let (mut wb, _) = bench();
        let flag = wb.tray_switch();
        assert!(wb.minimise_to_tray && flag.load(Ordering::Relaxed));
        wb.set_minimise_to_tray(false);
        assert!(!wb.minimise_to_tray && !flag.load(Ordering::Relaxed));
        assert_eq!(wb.store.setting(SETTING_TRAY).unwrap().as_deref(), Some("off"));
    }

    #[test]
    fn search_filters_and_returns_to_notes() {
        let (mut wb, _) = bench();
        wb.show(Page::Tasks);
        wb.search("  LATENCY ");
        assert_eq!(wb.page, Page::Notes);
        assert!(!wb.heads.is_empty());
        let filtered = wb.heads.len();
        wb.search("");
        assert!(wb.heads.len() > filtered);
        wb.search("zzz-nomatch");
        assert!(wb.heads.is_empty());
    }

    #[test]
    fn autosave_waits_for_quiet_then_writes_once() {
        let (mut wb, _) = bench();
        let id = wb.heads[0].id.clone();
        assert!(wb.open_note(&id).is_some());
        let start = Instant::now();
        wb.edited_at("one".to_string(), start);
        wb.edited_at("two".to_string(), start + Duration::from_millis(300));
        assert!(!wb.tick_at(start + Duration::from_millis(300)));
        assert!(!wb.tick_at(start + Duration::from_millis(650)));
        assert!(wb.tick_at(start + Duration::from_millis(700)));
        assert!(!wb.has_unsaved());
        assert!(!wb.tick_at(start + Duration::from_millis(2_000)));
        assert_eq!(wb.open_note(&id).as_deref(), Some("two"));
    }

    #[test]
    fn switching_notes_saves_the_pending_edit() {
        let (mut wb, _) = bench();
        let (first, second) = (wb.heads[0].id.clone(), wb.heads[1].id.clone());
        wb.open_note(&first);
        wb.edited("kept".to_string());
        wb.open_note(&second);
        assert!(!wb.has_unsaved());
        assert_eq!(wb.open_note(&first).as_deref(), Some("kept"));
    }

    #[test]
    fn edits_without_an_open_note_are_ignored() {
        let (mut wb, _) = bench();
        wb.edited("lost".to_string());
        assert!(!wb.has_unsaved());
        assert!(!wb.flush());
    }

    #[test]
    fn note_lifecycle() {
        let (mut wb, _) = bench();
        let before = wb.heads.len();
        let body = wb.new_note().unwrap();
        assert!(body.starts_with("# Untitled"));
        assert_eq!(wb.heads.len(), before + 1);
        assert_eq!(wb.current.as_ref().unwrap().id, "n-0101");
        wb.rename_current("   ");
        assert_eq!(wb.current.as_ref().unwrap().title, "Untitled");
        wb.rename_current(" Plan ");
        assert_eq!(wb.current.as_ref().unwrap().title, "Plan");
        assert!(wb.heads.iter().any(|h| h.title == "Plan"));
        wb.archive_current();
        assert!(wb.current.is_none());
        assert_eq!(wb.heads.len(), before);
    }

    #[test]
    fn task_operations_persist() {
        let (mut wb, _) = bench();
        let was_done = wb.tasks[0].status == Status::Done;
        wb.toggle_task(0);
        assert_eq!(wb.tasks[0].status == Status::Done, !was_done);
        let priority = wb.tasks[0].priority;
        for _ in 0..4 {
            wb.cycle_priority(0);
        }
        assert_eq!(wb.tasks[0].priority, priority);
        wb.shift_due(0, -10_000);
        assert_eq!(wb.tasks[0].due_day, 0);
        wb.toggle_task(9_999);
        wb.cycle_priority(9_999);
        wb.shift_due(9_999, 1);

        wb.task_filter = TaskFilter::Open;
        let open = wb.visible_tasks().len();
        assert!(open > 0 && open < 300);
        wb.complete_visible();
        assert!(wb.visible_tasks().is_empty());
        wb.task_filter = TaskFilter::Done;
        assert_eq!(wb.visible_tasks().len(), 300);
        assert_eq!(wb.store.tasks().unwrap(), wb.tasks);
    }

    #[test]
    fn keyboard_actions_drive_the_selected_task() {
        let (mut wb, _) = bench();
        assert_eq!(wb.apply(Action::Show(Page::Tasks)), Effect::Redraw);
        assert_eq!(wb.page, Page::Tasks);
        wb.apply(Action::PrevTask);
        assert_eq!(wb.selected_task, 0);
        wb.apply(Action::NextTask);
        assert_eq!(wb.selected_index(), Some(1));
        let was_done = wb.tasks[1].status == Status::Done;
        wb.apply(Action::ToggleTask);
        assert_eq!(wb.tasks[1].status == Status::Done, !was_done);
        let due = wb.tasks[1].due_day;
        wb.apply(Action::DueLater);
        wb.apply(Action::DueLater);
        wb.apply(Action::DueEarlier);
        assert_eq!(wb.tasks[1].due_day, due + 1);
        wb.apply(Action::CompleteVisible);
        assert!(wb.tasks.iter().all(|t| t.status == Status::Done));
        wb.apply(Action::CycleFilter);
        assert_eq!(wb.task_filter, TaskFilter::Open);
        assert_eq!(wb.selected_task, 0);
        assert_eq!(wb.selected_index(), None);
        wb.apply(Action::ToggleTask);
        for _ in 0..400 {
            wb.apply(Action::NextTask);
        }
        assert_eq!(wb.selected_task, 0);
        assert_eq!(wb.store.tasks().unwrap(), wb.tasks);
        assert_eq!(wb.actions, 410);
    }

    #[test]
    fn new_note_action_opens_the_editor() {
        let (mut wb, _) = bench();
        wb.show(Page::Settings);
        match wb.apply(Action::NewNote) {
            Effect::OpenEditor(body) => assert!(body.starts_with("# Untitled")),
            Effect::Redraw => panic!("new note did not open the editor"),
        }
        assert_eq!(wb.page, Page::Notes);
        assert!(wb.current.is_some());
        let dark = wb.dark;
        wb.apply(Action::ToggleTheme);
        assert_eq!(wb.dark, !dark);
    }

    #[test]
    fn theme_persists_in_the_store() {
        let (mut wb, _) = bench();
        wb.set_dark(true);
        assert!(wb.dark);
        assert_eq!(
            wb.store.setting(SETTING_THEME).unwrap().as_deref(),
            Some("dark")
        );
    }

    #[test]
    fn data_lab_loads_lazily_and_orders() {
        let (mut wb, _) = bench();
        wb.show(Page::Data);
        assert_eq!(wb.rows().len(), 1_000);
        assert_eq!(wb.row_order.len(), 1_000);
        assert_eq!(wb.row_at(0).unwrap().id, 1);
        let totals = wb.category_totals();
        wb.sort_rows(SortKey::Id);
        assert_eq!(wb.sort(), (SortKey::Id, true));
        assert_eq!(wb.row_at(0).unwrap().id, 1_000);
        assert_eq!(wb.category_totals(), totals);
        wb.filter_rows("north");
        assert!(wb.row_order.len() < 1_000);
        assert!(wb.row_at(wb.row_order.len()).is_none());
        assert_eq!(
            wb.category_totals(),
            table::totals_by_category(wb.rows(), &wb.row_order)
        );
        wb.filter_rows("");
        assert_eq!(wb.category_totals(), totals);
    }
}
