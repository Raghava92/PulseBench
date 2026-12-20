/* PulseBench Workbench, CUI contender (C99).
 * Presentation only: every behaviour lives behind pulsebench_core.h.
 *
 * Ownership:
 * - app_state.wb   : owned here; created by pb_open, freed by pb_close in main.
 * - app_state.body : owned here; BODY_CAP bytes from calloc, freed in main.
 * - everything else is a fixed array inside app_state, which lives on main's
 *   stack for the whole run.
 * Threading: single thread; CUI calls frame() on the thread that called
 * cui_app_run.
 */
#include <limits.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include <cui/cui.h>
#include <cui/cui_app.h>

#include "pulsebench_core.h"

#define CANDIDATE "cui"
#define TITLE "PulseBench Workbench (CUI)"
#define BODY_CAP ((size_t)512 * 1024)
#define ROW_HEIGHT 34.0f
#define AUTOSAVE_WAKE_SECONDS 0.45f

typedef enum task_action_kind {
    TASK_NONE = 0,
    TASK_TOGGLE,
    TASK_PRIORITY,
    TASK_DUE
} task_action_kind;

typedef struct task_action {
    task_action_kind kind;
    size_t index;
    int days;
} task_action;

typedef struct app_state {
    pb_workbench *wb;
    char *body;
    bool body_editable; /* false when the open note did not fit in body */
    char current_id[16];
    char query[128];
    char title[160];
    char row_filter[128];
    char status[256];
    int frames;
    bool focus_body; /* the next editor to appear takes keyboard focus */
    bool toast_shown; /* the gallery toast was queued with cui_toast */
} app_state;

#define PAGE_COUNT 5
static const char *const PAGE_LABELS[PAGE_COUNT] = {"Notes", "Tasks", "Data Lab", "Settings", "Controls"};
#define FONT_SCALE_COUNT 4
static const int FONT_SCALES[FONT_SCALE_COUNT] = {90, 100, 110, 125};
static const char *const FONT_SCALE_LABELS[FONT_SCALE_COUNT] = {"90%", "100%", "110%", "125%"};
#define GALLERY_MAX_ITEMS 4
#define GALLERY_LABEL_CAP 32
#define HELP_TEXT                                                                                  \
    "Ctrl+1-5 pages, Ctrl+N new note, Ctrl+O open first, Ctrl+J/K select task, Ctrl+T toggle, "   \
    "Ctrl+P priority, Ctrl+L/E due, Ctrl+Shift+F filter, Ctrl+Enter complete, Ctrl+D theme, "     \
    "Ctrl+Shift+S/R sort, Ctrl+Shift+D row filter, Ctrl+G tour"
static const char *const FILTER_LABELS[3] = {"All", "Open", "Done"};
static const char *const COLUMN_LABELS[PB_COLUMN_COUNT] = {
    "Id", "Name", "Category", "Region", "Amount", "Qty", "Score"};
static const float COLUMN_WIDTHS[PB_COLUMN_COUNT] = {
    60.0f, 220.0f, 110.0f, 90.0f, 110.0f, 60.0f, 80.0f};

/* The shared keyboard contract (pulsebench_core::shortcut): every chord is
 * Ctrl plus this key; `ascii` is what pb_shortcut expects (10 for Enter). */
typedef struct chord {
    cui_key key;
    int ascii;
    int shift;
} chord;

static const chord CHORDS[] = {
    {CUI_KEY_1, '1', 0}, {CUI_KEY_2, '2', 0}, {CUI_KEY_3, '3', 0}, {CUI_KEY_4, '4', 0},
    {CUI_KEY_N, 'n', 0}, {CUI_KEY_J, 'j', 0}, {CUI_KEY_K, 'k', 0}, {CUI_KEY_T, 't', 0},
    {CUI_KEY_P, 'p', 0}, {CUI_KEY_L, 'l', 0}, {CUI_KEY_E, 'e', 0}, {CUI_KEY_F, 'f', 1},
    {CUI_KEY_ENTER, 10, 0}, {CUI_KEY_D, 'd', 0}, {CUI_KEY_5, '5', 0}, {CUI_KEY_O, 'o', 0},
    {CUI_KEY_S, 's', 1}, {CUI_KEY_R, 'r', 1}, {CUI_KEY_D, 'd', 1}, {CUI_KEY_G, 'g', 0},
};
#define CHORD_COUNT (sizeof CHORDS / sizeof CHORDS[0])

/* A count for CUI's int-based list API; never negative, never overflows. */
static int list_count(size_t count) {
    return count > (size_t)INT_MAX ? INT_MAX : (int)count;
}

/* Bounded equality for NUL-terminated ids held in arrays of cap bytes. */
static bool same_id(const char *a, const char *b, size_t cap) {
    for (size_t i = 0; i < cap; i++) {
        if (a[i] != b[i]) {
            return false;
        }
        if (a[i] == '\0') {
            return true;
        }
    }
    return true;
}

/* Refreshes current_id and title from the core after a note was opened. */
static void sync_current(app_state *a) {
    if (pb_current(a->wb, a->current_id, sizeof a->current_id, a->title, sizeof a->title) == 0) {
        a->current_id[0] = '\0';
        a->title[0] = '\0';
    }
}

static void open_result(app_state *a, int code) {
    /* PB_TOO_SMALL leaves body empty; editing is disabled so the empty
     * buffer can never be written back over the real note. */
    a->body_editable = (code == PB_OK);
    if (code != PB_OK) {
        a->body[0] = '\0';
    }
    sync_current(a);
}

static void sidebar(cui_ctx *ui, app_state *a) {
    cui_column(ui, .width = CUI_PX(180), .height = CUI_FILL, .pad = 12, .gap = 6) {
        cui_heading(ui, "PulseBench", 3);
        int page = pb_page(a->wb);
        for (int i = 0; i < PAGE_COUNT; i++) {
            cui_push_id_int(ui, i);
            if (cui_button(ui, PAGE_LABELS[i],
                           .variant = (i == page) ? CUI_BUTTON_PRIMARY : CUI_BUTTON_GHOST)) {
                (void)pb_show(a->wb, i);
            }
            cui_pop_id(ui);
        }
        cui_spacer(ui);
        cui_secondary(ui, a->status);
        cui_secondary(ui, HELP_TEXT);
    }
}

static void notes_list(cui_ctx *ui, app_state *a) {
    cui_column(ui, .width = CUI_PX(300), .height = CUI_FILL, .gap = 6) {
        if (cui_button(ui, "New note")) {
            open_result(a, pb_new_note(a->wb, a->body, BODY_CAP));
        }
        int count = list_count(pb_note_count(a->wb));
        int first = 0;
        int last = 0;
        int open_index = -1;
        cui_virtual_list(ui, "notes", count, ROW_HEIGHT, CUI_FILL, &first, &last) {
            for (int i = first; i < last && i < count; i++) {
                pb_note_head head;
                if (pb_note_head_at(a->wb, (size_t)i, &head) != PB_OK) {
                    continue;
                }
                cui_push_id_int(ui, i);
                if (cui_list_item(ui, head.title, .trailing = head.folder,
                                  .selected = same_id(head.id, a->current_id, sizeof head.id))) {
                    open_index = i;
                }
                cui_pop_id(ui);
            }
        }
        if (open_index >= 0) {
            pb_note_head head;
            if (pb_note_head_at(a->wb, (size_t)open_index, &head) == PB_OK) {
                open_result(a, pb_open_note(a->wb, head.id, a->body, BODY_CAP, NULL));
            }
        }
    }
}

static void note_editor(cui_ctx *ui, app_state *a) {
    cui_column(ui, .width = CUI_FILL, .height = CUI_FILL, .gap = 8) {
        if (a->current_id[0] == '\0') {
            cui_secondary(ui, "Select a note");
        } else if (!a->body_editable) {
            cui_secondary(ui, "This note is larger than the editor buffer and cannot be edited here.");
        } else {
            cui_row(ui, .gap = 8) {
                cui_input(ui, "title", a->title, sizeof a->title, .placeholder = "Title");
                if (cui_button(ui, "Rename")) {
                    pb_rename_current(a->wb, a->title);
                }
                if (cui_button(ui, "Archive")) {
                    pb_archive_current(a->wb);
                    a->body[0] = '\0';
                    sync_current(a);
                }
            }
            cui_row(ui, .width = CUI_FILL, .height = CUI_FILL, .gap = 8) {
                cui_column(ui, .width = CUI_FILL, .height = CUI_FILL) {
                    /* One editor id per note: a newly opened note's editor
                     * "appears", so autofocus applies to it. */
                    char body_id[sizeof a->current_id + 8];
                    int written = snprintf(body_id, sizeof body_id, "body-%s", a->current_id);
                    if (written < 0 || (size_t)written >= sizeof body_id) {
                        body_id[0] = '\0';
                    }
                    bool focus = a->focus_body;
                    a->focus_body = false;
                    if (cui_textarea(ui, body_id[0] != '\0' ? body_id : "body", a->body, BODY_CAP,
                                     .placeholder = "Start writing", .height = -1,
                                     .autofocus = focus)) {
                        pb_edited(a->wb, a->body);
                    }
                }
                pb_settings s = {0};
                if (pb_get_settings(a->wb, &s) == PB_OK && s.show_preview) {
                    cui_scroll(ui, .id = "preview", .width = CUI_FILL, .height = CUI_FILL) {
                        cui_markdown(ui, "preview-md", a->body);
                    }
                }
            }
        }
    }
}

static void notes_page(cui_ctx *ui, app_state *a) {
    cui_row(ui, .width = CUI_FILL, .height = CUI_FILL, .gap = 8) {
        notes_list(ui, a);
        cui_separator(ui);
        note_editor(ui, a);
    }
}

static void apply_task_action(app_state *a, task_action action) {
    switch (action.kind) {
    case TASK_TOGGLE:
        pb_toggle_task(a->wb, action.index);
        break;
    case TASK_PRIORITY:
        pb_cycle_priority(a->wb, action.index);
        break;
    case TASK_DUE:
        pb_shift_due(a->wb, action.index, action.days);
        break;
    case TASK_NONE:
    default:
        break;
    }
}

static void task_row(cui_ctx *ui, const pb_task_view *task, bool selected, task_action *action) {
    cui_row(ui, .gap = 8) {
        cui_text(ui, selected ? ">" : " ", .nowrap = true);
        bool done = task->done != 0;
        if (cui_checkbox(ui, "", &done)) {
            *action = (task_action){TASK_TOGGLE, task->index, 0};
        }
        if (cui_button(ui, task->priority)) {
            *action = (task_action){TASK_PRIORITY, task->index, 0};
        }
        if (cui_button(ui, "-")) {
            *action = (task_action){TASK_DUE, task->index, -1};
        }
        cui_text(ui, task->due, .nowrap = true);
        if (cui_button(ui, "+")) {
            *action = (task_action){TASK_DUE, task->index, 1};
        }
        cui_text(ui, task->has_reminder ? "reminder" : "", .nowrap = true);
        cui_text(ui, task->title, .nowrap = true, .width = CUI_FILL);
    }
}

static void tasks_page(cui_ctx *ui, app_state *a) {
    cui_row(ui, .gap = 6) {
        for (int i = 0; i < 3; i++) {
            cui_push_id_int(ui, i);
            if (cui_button(ui, FILTER_LABELS[i])) {
                (void)pb_set_task_filter(a->wb, i);
            }
            cui_pop_id(ui);
        }
        if (cui_button(ui, "Complete visible", .variant = CUI_BUTTON_PRIMARY)) {
            pb_complete_visible(a->wb);
        }
    }
    int count = list_count(pb_task_count(a->wb));
    int first = 0;
    int last = 0;
    /* One action per frame, applied after the list is drawn, so the list is
     * never changed while it is being walked. */
    task_action action = {TASK_NONE, 0, 0};
    size_t selected = pb_selected_task(a->wb);
    cui_virtual_list(ui, "tasks", count, ROW_HEIGHT, CUI_FILL, &first, &last) {
        for (int i = first; i < last && i < count; i++) {
            pb_task_view task;
            if (pb_task(a->wb, (size_t)i, &task) != PB_OK) {
                continue;
            }
            cui_push_id_int(ui, i);
            task_row(ui, &task, (size_t)i == selected, &action);
            cui_pop_id(ui);
        }
    }
    apply_task_action(a, action);
}

static void data_row(cui_ctx *ui, const pb_row_view *row) {
    char id_text[16];
    char quantity_text[16];
    (void)snprintf(id_text, sizeof id_text, "%u", (unsigned)row->id);
    (void)snprintf(quantity_text, sizeof quantity_text, "%d", row->quantity);
    cui_row(ui, .gap = 4) {
        cui_text(ui, id_text, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[0]));
        cui_text(ui, row->name, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[1]));
        cui_text(ui, row->category, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[2]));
        cui_text(ui, row->region, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[3]));
        cui_text(ui, row->amount, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[4]));
        cui_text(ui, quantity_text, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[5]));
        cui_text(ui, row->score, .nowrap = true, .width = CUI_PX(COLUMN_WIDTHS[6]));
    }
}

static void data_page(cui_ctx *ui, app_state *a) {
    if (cui_input(ui, "row-filter", a->row_filter, sizeof a->row_filter,
                  .placeholder = "Filter rows")) {
        pb_filter_rows(a->wb, a->row_filter);
    }
    cui_row(ui, .gap = 4) {
        for (int column = 0; column < PB_COLUMN_COUNT; column++) {
            cui_push_id_int(ui, column);
            cui_box(ui, .width = CUI_PX(COLUMN_WIDTHS[column])) {
                if (cui_button(ui, COLUMN_LABELS[column], .variant = CUI_BUTTON_GHOST)) {
                    (void)pb_sort_rows(a->wb, column);
                }
            }
            cui_pop_id(ui);
        }
    }
    int count = list_count(pb_row_count(a->wb));
    int first = 0;
    int last = 0;
    cui_virtual_list(ui, "rows", count, ROW_HEIGHT, CUI_FILL, &first, &last) {
        for (int i = first; i < last && i < count; i++) {
            pb_row_view row;
            if (pb_row(a->wb, (size_t)i, &row) != PB_OK) {
                continue;
            }
            data_row(ui, &row);
        }
    }
}

/* Theme, font scale and reduced motion from the saved settings. */
static void apply_appearance(cui_ctx *ui, app_state *a) {
    pb_settings s = {0};
    if (pb_get_settings(a->wb, &s) != PB_OK) {
        return;
    }
    cui_set_theme(ui, s.dark ? CUI_THEME_DARK : CUI_THEME_LIGHT);
    cui_theme *t = cui_theme_get(ui);
    if (t != NULL) {
        t->font_scale = (float)s.font_scale / 100.0f;
    }
    cui_set_reduced_motion(ui, s.animations == 0);
}

static void settings_page(cui_ctx *ui, app_state *a) {
    pb_settings s = {0};
    if (pb_get_settings(a->wb, &s) != PB_OK) {
        cui_secondary(ui, "Settings are unavailable.");
        return;
    }
    bool dark = s.dark != 0;
    bool compact = s.compact != 0;
    bool animations = s.animations != 0;
    bool mica = s.mica != 0;
    bool split = s.show_preview != 0;
    bool changed = false;
    cui_heading(ui, "Appearance", 3);
    changed |= cui_switch(ui, "Dark theme", &dark);
    changed |= cui_switch(ui, "Compact density", &compact);
    cui_text(ui, "Font scale");
    int scale = 1;
    for (int i = 0; i < FONT_SCALE_COUNT; i++) {
        if (FONT_SCALES[i] == s.font_scale) {
            scale = i;
        }
    }
    if (cui_radio_group(ui, "font-scale", FONT_SCALE_LABELS, FONT_SCALE_COUNT, &scale)) {
        changed = true;
    }
    changed |= cui_switch(ui, "Animations", &animations);
    changed |= cui_switch(ui, "Windows Mica backdrop (title bar)", &mica);
    changed |= cui_switch(ui, "Show preview beside the editor", &split);
    cui_heading(ui, "Keyboard shortcuts", 3);
    cui_text(ui, HELP_TEXT);
    if (changed) {
        s.dark = dark ? 1 : 0;
        s.compact = compact ? 1 : 0;
        s.animations = animations ? 1 : 0;
        s.mica = mica ? 1 : 0;
        s.show_preview = split ? 1 : 0;
        if (scale >= 0 && scale < FONT_SCALE_COUNT) {
            s.font_scale = FONT_SCALES[scale];
        }
        (void)pb_set_settings(a->wb, &s);
        apply_appearance(ui, a);
    }
}

/* Labels of one gallery list, fetched from the core into fixed buffers. */
typedef struct label_list {
    char text[GALLERY_MAX_ITEMS][GALLERY_LABEL_CAP];
    const char *items[GALLERY_MAX_ITEMS];
    int count;
} label_list;

static void load_labels(label_list *out, int list, int count) {
    out->count = 0;
    for (int i = 0; i < count && i < GALLERY_MAX_ITEMS; i++) {
        if (pb_gallery_label(list, i, out->text[i], GALLERY_LABEL_CAP) != PB_OK) {
            out->text[i][0] = '\0';
        }
        out->items[i] = out->text[i];
        out->count = i + 1;
    }
}

static void gallery_inputs(cui_ctx *ui, pb_gallery *g) {
    char label[64];
    label_list choices;
    label_list radios;
    load_labels(&choices, PB_LIST_CHOICES, PB_CHOICE_COUNT);
    load_labels(&radios, PB_LIST_RADIOS, PB_RADIO_COUNT);
    (void)snprintf(label, sizeof label, "Pressed %u times", (unsigned)g->clicks);
    if (cui_button(ui, label) && g->clicks < UINT32_MAX) {
        g->clicks++;
    }
    if (cui_button(ui, "Favourite (icon button)") && g->clicks < UINT32_MAX) {
        g->clicks++;
    }
    bool on = g->switch_on != 0;
    if (cui_switch(ui, on ? "Switch: on" : "Switch: off", &on)) {
        g->switch_on = on ? 1 : 0;
    }
    bool checked = g->checked != 0;
    if (cui_checkbox(ui, "Remember me", &checked)) {
        g->checked = checked ? 1 : 0;
    }
    (void)cui_radio_group(ui, "radio", radios.items, radios.count, &g->radio);
    float slider = (float)g->slider;
    if (cui_slider(ui, "Slider", &slider, 0.0f, 100.0f)) {
        g->slider = (int)(slider + 0.5f);
    }
    (void)cui_select(ui, "choice", choices.items, choices.count, &g->choice);
    (void)cui_input(ui, "gallery-text", g->text, sizeof g->text, .placeholder = "Type here");
    double number = (double)g->number;
    if (cui_number(ui, "number", &number, 0.0, 99.0)) {
        g->number = (int)(number + 0.5);
    }
    cui_row(ui, .gap = 8) {
        if (cui_button(ui, "Previous day") && g->date_day > 0) {
            g->date_day--;
        }
        cui_text(ui, g->date, .nowrap = true);
        if (cui_button(ui, "Next day") && g->date_day < INT_MAX) {
            g->date_day++;
        }
    }
    cui_progress_ring(ui, "Progress", (float)g->progress / 100.0f, 36.0f);
}

static void gallery_structure(cui_ctx *ui, pb_gallery *g) {
    label_list tools;
    label_list tabs;
    label_list branches;
    load_labels(&tools, PB_LIST_TOOLBAR, PB_TOOLBAR_COUNT);
    load_labels(&tabs, PB_LIST_TABS, PB_TAB_COUNT);
    load_labels(&branches, PB_LIST_BRANCHES, PB_BRANCH_COUNT);
    cui_row(ui, .gap = 4) {
        for (int i = 0; i < tools.count; i++) {
            cui_push_id_int(ui, i);
            if (cui_button(ui, tools.items[i],
                           .variant = (g->tool == i) ? CUI_BUTTON_PRIMARY : CUI_BUTTON_GHOST)) {
                g->tool = i;
            }
            cui_pop_id(ui);
        }
    }
    (void)cui_tabs(ui, "tabs", tabs.items, tabs.count, &g->tab);
    if (g->tab >= 0 && g->tab < tabs.count) {
        cui_text(ui, tabs.items[g->tab]);
    }
    for (int b = 0; b < branches.count; b++) {
        char head[GALLERY_LABEL_CAP + 8];
        (void)snprintf(head, sizeof head, "%s %s", g->branch_open[b] ? "-" : "+", branches.items[b]);
        cui_push_id_int(ui, b);
        if (cui_button(ui, head, .variant = CUI_BUTTON_GHOST)) {
            g->branch_open[b] = g->branch_open[b] ? 0 : 1;
        }
        cui_pop_id(ui);
        if (g->branch_open[b]) {
            label_list leaves;
            load_labels(&leaves, PB_LIST_LEAVES + b, GALLERY_MAX_ITEMS);
            for (int l = 0; l < leaves.count; l++) {
                if (leaves.items[l][0] != '\0') {
                    cui_secondary(ui, leaves.items[l]);
                }
            }
        }
    }
}

static void gallery_overlays(cui_ctx *ui, app_state *a, pb_gallery *g) {
    label_list menu;
    load_labels(&menu, PB_LIST_MENU, PB_MENU_COUNT);
    cui_row(ui, .gap = 8) {
        if (cui_button(ui, "Popover")) {
            g->popover_open = g->popover_open ? 0 : 1;
        }
        (void)cui_button(ui, "Right-click me");
        cui_context_menu(ui, "gallery-menu") {
            for (int i = 0; i < menu.count; i++) {
                if (cui_menu_item(ui, menu.items[i])) {
                    g->menu_choice = i;
                }
            }
        }
        if (cui_button(ui, "Open dialog")) {
            g->modal_open = 1;
        }
        if (cui_button(ui, "Show toast")) {
            (void)snprintf(g->toast, sizeof g->toast, "%s", "Saved to Inbox");
        }
        if (g->menu_choice >= 0 && g->menu_choice < menu.count) {
            cui_text(ui, menu.items[g->menu_choice], .nowrap = true);
        }
    }
    if (g->popover_open) {
        cui_column(ui, .pad = 8, .gap = 4) {
            cui_text(ui, "A popover anchored to its button");
            if (cui_button(ui, "Close popover")) {
                g->popover_open = 0;
            }
        }
    }
    if (g->menu_open) {
        cui_column(ui, .pad = 8, .gap = 2) {
            for (int i = 0; i < menu.count; i++) {
                cui_push_id_int(ui, i);
                if (cui_button(ui, menu.items[i])) {
                    g->menu_choice = i;
                    g->menu_open = 0;
                }
                cui_pop_id(ui);
            }
        }
    }
    bool open = g->modal_open != 0;
    cui_dialog(ui, "Dialog", &open) {
        cui_text(ui, "A modal dialog: Close or Escape dismisses it.");
        if (cui_button(ui, "Close")) {
            open = false;
        }
    }
    g->modal_open = open ? 1 : 0;
    if (g->toast[0] != '\0') {
        if (!a->toast_shown) {
            (void)cui_toast(ui, g->toast);
            a->toast_shown = true;
        }
        cui_row(ui, .gap = 8) {
            cui_secondary(ui, g->toast);
            if (cui_button(ui, "Dismiss toast")) {
                g->toast[0] = '\0';
            }
        }
    } else {
        a->toast_shown = false;
    }
}

static void controls_page(cui_ctx *ui, app_state *a) {
    pb_gallery g;
    if (pb_get_gallery(a->wb, &g) != PB_OK) {
        cui_secondary(ui, "The gallery is unavailable.");
        return;
    }
    cui_heading(ui, "Controls & accessibility", 3);
    cui_scroll(ui, .id = "gallery", .width = CUI_FILL, .height = CUI_FILL) {
        gallery_structure(ui, &g);
        gallery_inputs(ui, &g);
        gallery_overlays(ui, a, &g);
    }
    (void)pb_set_gallery(a->wb, &g);
}

static void page_body(cui_ctx *ui, app_state *a) {
    switch (pb_page(a->wb)) {
    case PB_PAGE_TASKS:
        tasks_page(ui, a);
        break;
    case PB_PAGE_DATA:
        data_page(ui, a);
        break;
    case PB_PAGE_SETTINGS:
        settings_page(ui, a);
        break;
    case PB_PAGE_CONTROLS:
        controls_page(ui, a);
        break;
    case PB_PAGE_NOTES:
    default:
        notes_page(ui, a);
        break;
    }
}

/* The shared keyboard contract, checked before anything is drawn. */
static void shortcuts(cui_ctx *ui, app_state *a) {
    for (size_t i = 0; i < CHORD_COUNT; i++) {
        const chord *c = &CHORDS[i];
        int mods = c->shift ? (CUI_MOD_CTRL | CUI_MOD_SHIFT) : CUI_MOD_CTRL;
        if (!cui_shortcut(ui, mods, c->key)) {
            continue;
        }
        bool was_dark = pb_dark(a->wb) != 0;
        int code = pb_shortcut(a->wb, c->ascii, 1, c->shift, a->body, BODY_CAP);
        if (code == PB_OPENED) {
            open_result(a, PB_OK);
            a->focus_body = true;
        } else if (code == PB_TOO_SMALL) {
            open_result(a, code);
        }
        bool dark = pb_dark(a->wb) != 0;
        if (dark != was_dark) {
            apply_appearance(ui, a);
        }
    }
}

static void frame(cui_ctx *ui, void *user) {
    app_state *a = user;
    if (a->frames < INT_MAX) {
        a->frames++;
    }
    if (a->frames == 1) {
        apply_appearance(ui, a);
    }
    if (a->frames == 2) {
        /* The first frame has been drawn and presented when the second
         * begins. */
        pb_frame_presented(a->wb, "second-frame");
    }
    if (a->frames >= 2) {
        /* Stage 5: title-bar Mica; acts only when the setting changed. */
        pb_sync_material(a->wb, TITLE);
    }
    shortcuts(ui, a);
    (void)pb_tick(a->wb);
    if (pb_has_unsaved(a->wb)) {
        /* CUI redraws on events only; ask for one more frame so the
         * autosave check runs even if the user stops typing. */
        cui_request_wakeup(ui, AUTOSAVE_WAKE_SECONDS);
    }
    (void)pb_status(a->wb, a->status, sizeof a->status);

    cui_row(ui, .width = CUI_FILL, .height = CUI_FILL) {
        sidebar(ui, a);
        cui_separator(ui);
        cui_column(ui, .width = CUI_FILL, .height = CUI_FILL, .pad = 8, .gap = 8) {
            if (cui_search(ui, "q", a->query, sizeof a->query,
                           .placeholder = "Search notes", .autofocus = true)) {
                pb_search(a->wb, a->query);
            }
            page_body(ui, a);
        }
    }
}

/* Acquires a->body and a->wb and runs the window until it closes. Whatever
 * it acquired stays in *a for main to release, on success and on failure. */
static int run(app_state *a) {
    a->body = calloc(BODY_CAP, 1);
    if (a->body == NULL) {
        (void)fprintf(stderr, "out of memory for the editor buffer\n");
        return 1;
    }
    if (pb_open(CANDIDATE, &a->wb) != PB_OK || a->wb == NULL) {
        (void)fprintf(stderr, "cannot open the workbench database\n");
        return 1;
    }
    return cui_app_run(
        &(cui_app_desc){
            .title = TITLE,
            .width = 1180,
            .height = 760,
            .min_width = 720,
            .min_height = 480,
            .theme = pb_dark(a->wb) ? CUI_THEME_DARK : CUI_THEME_LIGHT,
        },
        frame, a);
}

int main(void) {
    app_state a = {0};
    int exit_code = run(&a);
    /* Single cleanup path: pb_close writes any pending edit, then frees. */
    pb_close(a.wb);
    a.wb = NULL;
    free(a.body);
    a.body = NULL;
    return exit_code;
}
