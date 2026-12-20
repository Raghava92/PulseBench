//! The clickable list on the Notes and Tasks pages. Note rows are text; task
//! rows are a Fluent CheckBox (done or open) beside the priority, the due
//! date and the title, so a task is completed where it is shown.
//!
//! Row controls are pooled per kind: row `i` of the list box is always
//! `pool[i]`, controls are made only when a list is longer than every list of
//! its kind before it, and switching pages re-texts rows instead of creating
//! .NET controls.

use pulsebench_core::{Page, Status, Workbench};
use rustolonia::{AppScope, CheckBox, ListBox, Orientation, Result, Signal, StackPanel, TextBlock, VerticalAlignment};
use std::cell::RefCell;

/// One task as its row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskLine {
    done: bool,
    priority: String,
    due: String,
    title: String,
}

/// What one list row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row {
    Note(String),
    Task(TaskLine),
}

/// The rows of the list for the shown page: notes or the visible tasks.
/// Empty on the other pages. No selection marks, so selecting a row does not
/// change the rows (and does not rebuild the list).
pub(crate) fn list_items(wb: &Workbench) -> Vec<Row> {
    match wb.page {
        Page::Notes => wb.heads.iter().map(|h| Row::Note(format!("{}  ·  {}", h.title, h.folder))).collect(),
        Page::Tasks => wb
            .visible_tasks()
            .iter()
            .map(|&index| {
                let t = &wb.tasks[index];
                Row::Task(TaskLine {
                    done: t.status == Status::Done,
                    priority: t.priority.label().to_string(),
                    due: format!("{}{}", Workbench::due_label(t), if t.reminder_day.is_some() { "  ⏰" } else { "" }),
                    title: t.title.clone(),
                })
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The controls of one task row.
struct TaskRow {
    panel: StackPanel,
    check: CheckBox,
    priority: TextBlock,
    due: TextBlock,
    title: TextBlock,
}

impl TaskRow {
    /// Row `at`: its check box asks for that visible task to be toggled.
    fn new(scope: &AppScope, at: usize, toggle: Signal<i32>) -> Result<Self> {
        let panel = StackPanel::new()?;
        panel.set_orientation(Orientation::Horizontal)?;
        panel.set_spacing(12.0)?;
        let check = CheckBox::new()?;
        let row = i32::try_from(at).unwrap_or(i32::MAX);
        check.on_click(scope, move |()| toggle.set(row))?;
        let priority = TextBlock::new()?;
        priority.set_width(64.0)?;
        let due = TextBlock::new()?;
        due.set_width(120.0)?;
        let title = TextBlock::new()?;
        let children = panel.children()?;
        children.add(&check)?;
        for text in [&priority, &due, &title] {
            text.set_vertical_alignment(VerticalAlignment::Center)?;
            children.add(text)?;
        }
        Ok(TaskRow { panel, check, priority, due, title })
    }

    fn show(&self, line: &TaskLine) -> Result<()> {
        self.check.set_checked(Some(line.done))?;
        self.priority.set_text(&line.priority)?;
        self.due.set_text(&line.due)?;
        self.title.set_text(&line.title)?;
        Ok(())
    }
}

/// What the list box shows, and every row control made for it so far.
#[derive(Default)]
pub(crate) struct ListRows {
    shown: Vec<Row>,
    notes: Vec<TextBlock>,
    tasks: Vec<TaskRow>,
}

/// Makes the list box show `items`, reusing the pooled row controls.
fn fill_rows(scope: &AppScope, list_box: &ListBox, rows: &mut ListRows, items: &[Row], toggle: Signal<i32>) -> Result<()> {
    let list = list_box.items()?;
    let same_kind = matches!(
        (rows.shown.first(), items.first()),
        (Some(Row::Note(_)), Some(Row::Note(_))) | (Some(Row::Task(_)), Some(Row::Task(_)))
    );
    if !same_kind {
        // The other kind's rows leave the list; their controls stay pooled.
        list.clear()?;
        rows.shown.clear();
    }
    for (i, item) in items.iter().enumerate() {
        if rows.shown.get(i) == Some(item) {
            continue;
        }
        match item {
            Row::Note(text) => {
                while rows.notes.len() <= i {
                    rows.notes.push(TextBlock::new()?);
                }
                rows.notes[i].set_text(text)?;
            }
            Row::Task(line) => {
                while rows.tasks.len() <= i {
                    let at = rows.tasks.len();
                    rows.tasks.push(TaskRow::new(scope, at, toggle)?);
                }
                rows.tasks[i].show(line)?;
            }
        }
    }
    let mut len = list.len()?;
    while len > items.len() {
        len -= 1;
        list.remove(len)?;
    }
    // The list box wraps each row in its own ListBoxItem.
    for (i, item) in items.iter().enumerate().skip(len) {
        match item {
            Row::Note(_) => list.add(&rows.notes[i])?,
            Row::Task(_) => list.add(&rows.tasks[i].panel)?,
        }
    }
    Ok(())
}

/// Updates the list box when `items` differ from the rows it shows.
pub(crate) fn sync_list(scope: &AppScope, list_box: Option<&ListBox>, rows: &RefCell<ListRows>, items: Vec<Row>, toggle: Signal<i32>) {
    // Before the view is mounted there is no list box to fill yet.
    let Some(list_box) = list_box else {
        return;
    };
    let mut rows = rows.borrow_mut();
    if rows.shown == items {
        return;
    }
    if let Err(error) = fill_rows(scope, list_box, &mut rows, &items, toggle) {
        eprintln!("list update failed: {error:?}");
    }
    rows.shown = items;
}
