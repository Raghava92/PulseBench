/* C interface of the PulseBench core (crate pulsebench-core-ffi).
 *
 * Contract for every function:
 * - Threading: all calls for one handle come from one thread (the UI thread).
 * - Strings in: NUL-terminated UTF-8, borrowed for the call only. NULL or
 *   invalid UTF-8 is treated as the empty string.
 * - Strings out: copied into the caller's buffer of the stated capacity,
 *   always NUL-terminated when the capacity is non-zero, cut on a character
 *   boundary. Functions that return size_t return the full length in bytes
 *   without the NUL, so a result >= capacity means the text was cut.
 * - Ownership: pb_open allocates the handle; only pb_close frees it. No
 *   other pointer changes owner. The handle must not be used after pb_close.
 * - Errors: return codes below; pb_status gives the reason as text.
 * - The struct layouts must match the Rust definitions in src/lib.rs.
 */
#ifndef PULSEBENCH_CORE_H
#define PULSEBENCH_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define PB_OK 0        /* success */
#define PB_INVALID 1   /* NULL where required, or an index/code out of range */
#define PB_FAILED 2    /* the operation failed; see pb_status */
#define PB_TOO_SMALL 3 /* the body does not fit; the buffer holds "" */
#define PB_NOT_SHORTCUT 4 /* pb_shortcut: not one of the contract's chords */
#define PB_OPENED 5 /* pb_shortcut: a note opened; its body is in the buffer */

#define PB_PAGE_NOTES 0
#define PB_PAGE_TASKS 1
#define PB_PAGE_DATA 2
#define PB_PAGE_SETTINGS 3
#define PB_PAGE_CONTROLS 4

#define PB_FILTER_ALL 0
#define PB_FILTER_OPEN 1
#define PB_FILTER_DONE 2

#define PB_COLUMN_COUNT 7 /* id, name, category, region, amount, quantity, score */

typedef struct pb_workbench pb_workbench; /* opaque */

typedef struct pb_note_head {
    char id[16];
    char title[160];
    char folder[32];
} pb_note_head;

typedef struct pb_task_view {
    size_t index; /* pass to pb_toggle_task, pb_cycle_priority, pb_shift_due */
    char title[160];
    char due[16]; /* YYYY-MM-DD */
    char priority[16];
    int done;
    int has_reminder;
} pb_task_view;

typedef struct pb_row_view {
    uint32_t id;
    int quantity;
    char name[96];
    char category[32];
    char region[24];
    char amount[32];
    char score[16];
} pb_row_view;

/* Lifetime. pb_open stores NULL in *out on failure. pb_close(NULL) is a no-op
 * and otherwise writes any pending edit before freeing. */
int pb_open(const char *candidate, pb_workbench **out);
void pb_close(pb_workbench *wb);

/* Per frame. */
void pb_frame_presented(pb_workbench *wb, const char *how);
/* Stage 5: applies the saved Mica and theme settings to the window whose title
   starts with title_prefix (title-bar Mica only); acts only on a change. */
void pb_sync_material(pb_workbench *wb, const char *title_prefix);
/* backdrop: 1 none, 2 Mica, 3 Acrylic, 4 Mica Alt; client_alpha 1 when the surface is see-through. */
void pb_sync_backdrop(pb_workbench *wb, const char *title_prefix, int backdrop, int client_alpha);
/* Toolkit-only settings (such as a backdrop kind), stored with the shared ones. */
size_t pb_toolkit_setting(pb_workbench *wb, const char *key, char *buf, size_t cap);
int pb_set_toolkit_setting(pb_workbench *wb, const char *key, const char *value);
int pb_tick(pb_workbench *wb);        /* 1 when a note was written */
int pb_has_unsaved(pb_workbench *wb); /* 1 while an edit waits */
size_t pb_status(pb_workbench *wb, char *buf, size_t cap);
/* Shared plain-text markdown preview of source; no handle needed. */
size_t pb_preview(const char *source, char *buf, size_t cap);

/* Navigation. */
int pb_show(pb_workbench *wb, int page);
int pb_page(pb_workbench *wb);

/* Notes. */
void pb_search(pb_workbench *wb, const char *query);
size_t pb_note_count(pb_workbench *wb);
int pb_note_head_at(pb_workbench *wb, size_t index, pb_note_head *out);
int pb_current(pb_workbench *wb, char *id, size_t id_cap, char *title, size_t title_cap);
int pb_open_note(pb_workbench *wb, const char *id, char *body, size_t body_cap, size_t *needed);
int pb_new_note(pb_workbench *wb, char *body, size_t body_cap);
void pb_edited(pb_workbench *wb, const char *body);
void pb_rename_current(pb_workbench *wb, const char *title);
void pb_archive_current(pb_workbench *wb);

/* Shared keyboard contract: key is a lowercase ASCII letter or digit, or
   10 for Enter; ctrl and shift are 0 or 1. */
int pb_shortcut(pb_workbench *wb, int key, int ctrl, int shift, char *body, size_t body_cap);
size_t pb_selected_task(pb_workbench *wb); /* position in the task list */

/* Tasks. Positions index the filtered list. */
int pb_set_task_filter(pb_workbench *wb, int filter);
size_t pb_task_count(pb_workbench *wb);
int pb_task(pb_workbench *wb, size_t position, pb_task_view *out);
void pb_toggle_task(pb_workbench *wb, size_t index);
void pb_cycle_priority(pb_workbench *wb, size_t index);
void pb_shift_due(pb_workbench *wb, size_t index, int days);
void pb_complete_visible(pb_workbench *wb);

/* Data Lab. Positions index the sorted, filtered order. */
void pb_filter_rows(pb_workbench *wb, const char *filter);
int pb_sort_rows(pb_workbench *wb, int column);
size_t pb_row_count(pb_workbench *wb);
int pb_row(pb_workbench *wb, size_t position, pb_row_view *out);

/* Settings. */
int pb_dark(pb_workbench *wb);
void pb_set_dark(pb_workbench *wb, int dark);

/* Settings & appearance: every flag 0 or 1; font_scale 90, 100, 110 or 125.
 * pb_set_settings persists the fields that changed; PB_INVALID for an
 * unsupported font scale (the other fields are still applied). */
typedef struct pb_settings {
    int dark;
    int compact;
    int font_scale;
    int animations;
    int mica;
    int show_preview;
} pb_settings;
int pb_get_settings(pb_workbench *wb, pb_settings *out);
int pb_set_settings(pb_workbench *wb, const pb_settings *settings);

/* Controls gallery. Read with pb_get_gallery, change fields from widgets,
 * write back with pb_set_gallery (values are clamped; date is read only).
 * Indices are into pb_gallery_label's lists; -1 means none. */
#define PB_LIST_CHOICES 0
#define PB_LIST_RADIOS 1
#define PB_LIST_TABS 2
#define PB_LIST_BRANCHES 3
#define PB_LIST_MENU 4
#define PB_LIST_TOOLBAR 5
#define PB_LIST_LEAVES 6 /* + branch index: that branch's leaves */
#define PB_CHOICE_COUNT 4
#define PB_RADIO_COUNT 3
#define PB_TAB_COUNT 3
#define PB_BRANCH_COUNT 3
#define PB_MENU_COUNT 3
#define PB_TOOLBAR_COUNT 4
#define PB_GALLERY_TEXT_CAP 260

typedef struct pb_gallery {
    uint32_t clicks;
    int switch_on;
    int checked;
    int radio;
    int slider;   /* 0..100 */
    int choice;
    char text[PB_GALLERY_TEXT_CAP];
    int number;   /* 0..99 */
    int date_day; /* days since 2026-01-01 */
    char date[16]; /* YYYY-MM-DD, read only */
    int tab;
    int branch_open[PB_BRANCH_COUNT];
    int progress; /* 0..100 */
    int popover_open;
    int menu_open;
    int menu_choice;
    int modal_open;
    char toast[64]; /* "" when no toast shows */
    int tool;
} pb_gallery;
int pb_get_gallery(pb_workbench *wb, pb_gallery *out);
int pb_set_gallery(pb_workbench *wb, const pb_gallery *gallery);
int pb_gallery_label(int list, int index, char *buf, size_t cap);

#ifdef __cplusplus
}
#endif

#endif /* PULSEBENCH_CORE_H */
