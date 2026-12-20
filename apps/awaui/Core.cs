using System;
using System.Collections;

namespace PulseBench.AwAUI;

/// <summary>One note row of the list.</summary>
public readonly record struct NoteHead(string Id, string Title, string Folder);

/// <summary>One task row of the filtered list.</summary>
public readonly record struct TaskView(nuint Index, string Title, string Due, string Priority, bool Done);

/// <summary>One Data Lab row.</summary>
public readonly record struct RowView(uint Id, string Name, string Category, string Region, string Amount, int Quantity, string Score);

/// <summary>
/// The shared Rust <c>Workbench</c> behind the C ABI. Single-threaded: every call comes from the UI thread,
/// as the header's contract requires. Out-strings reuse one buffer, so a read allocates only its result string.
/// </summary>
public sealed unsafe class Core : IDisposable
{
    const int StartCap = 64 * 1024;
    nint _wb;
    byte[] _buf = new byte[StartCap];

    Core(nint wb) => _wb = wb;

    /// <summary>Opens the workbench for <paramref name="candidate"/>; null on failure.</summary>
    public static Core? Open(string candidate) =>
        Ffi.pb_open(candidate, out nint wb) == Ffi.Ok && wb != 0 ? new Core(wb) : null;

    /// <summary>Writes any pending edit and frees the handle.</summary>
    public void Dispose()
    {
        if (_wb == 0) return;
        Ffi.pb_close(_wb);
        _wb = 0;
    }

    /// <summary>Status line.</summary>
    public string Status => ReadOut((b, c) => Ffi.pb_status(_wb, b, c));

    /// <summary>Shared plain-text preview of <paramref name="markdown"/>.</summary>
    public string Preview(string markdown)
    {
        byte[] source = Ffi.Bytes(markdown);
        nuint len;
        fixed (byte* s = source)
        {
            fixed (byte* b = _buf) len = Ffi.pb_preview(s, b, (nuint)_buf.Length);
            if ((int)len >= _buf.Length)
            {
                _buf = new byte[(int)len + 1];
                fixed (byte* b = _buf) len = Ffi.pb_preview(s, b, (nuint)_buf.Length);
            }
        }
        return System.Text.Encoding.UTF8.GetString(_buf, 0, (int)len);
    }

    /// <summary>Marks the first frame and applies saved Mica/theme to the window titled <paramref name="title"/>.</summary>
    public void FramePresented(string title)
    {
        Ffi.pb_sync_material(_wb, title);
        Ffi.pb_frame_presented(_wb, "frame-presented");
    }

    /// <summary>Re-applies Mica/theme after a settings change.</summary>
    public void SyncMaterial(string title) => Ffi.pb_sync_material(_wb, title);

    /// <summary>Applies backdrop <paramref name="kind"/> (1 none, 2 Mica, 3 Acrylic, 4 Mica Alt) and the theme.</summary>
    public void SyncBackdrop(string title, int kind, bool clientAlpha) => Ffi.pb_sync_backdrop(_wb, title, kind, clientAlpha ? 1 : 0);

    /// <summary>A toolkit-only setting, empty when unset.</summary>
    public string ToolkitSetting(string key) => ReadOut((b, c) => Ffi.pb_toolkit_setting(_wb, key, b, c));

    /// <summary>Persists a toolkit-only setting.</summary>
    public void SetToolkitSetting(string key, string value) => Ffi.pb_set_toolkit_setting(_wb, key, value);

    /// <summary>Autosave step; true when a note was written.</summary>
    public bool Tick() => Ffi.pb_tick(_wb) == 1;

    /// <summary>True while an edit waits to be written.</summary>
    public bool HasUnsaved => Ffi.pb_has_unsaved(_wb) == 1;

    /// <summary>Current page, 0..4.</summary>
    public int Page => Ffi.pb_page(_wb);

    /// <summary>Shows page 0..4.</summary>
    public void Show(int page) => Ffi.pb_show(_wb, page);

    /// <summary>Sets the note search query.</summary>
    public void Search(string query) => Ffi.pb_search(_wb, query);

    /// <summary>Notes matching the search.</summary>
    public int NoteCount => (int)Ffi.pb_note_count(_wb);

    /// <summary>Note head at <paramref name="index"/>.</summary>
    public NoteHead NoteAt(int index)
    {
        PbNoteHead h;
        if (Ffi.pb_note_head_at(_wb, (nuint)index, &h) != Ffi.Ok) return default;
        return new NoteHead(Ffi.Utf8(h.Id, 16), Ffi.Utf8(h.Title, 160), Ffi.Utf8(h.Folder, 32));
    }

    /// <summary>Id and title of the open note, or nulls when none is open.</summary>
    public (string? Id, string? Title) Current()
    {
        byte* id = stackalloc byte[16];
        byte* title = stackalloc byte[160];
        // pb_current returns 1 when a note is open and 0 when none is.
        if (Ffi.pb_current(_wb, id, 16, title, 160) == 0) return (null, null);
        return (Ffi.Utf8(id, 16), Ffi.Utf8(title, 160));
    }

    /// <summary>Opens note <paramref name="id"/>; returns its body, or null on failure.</summary>
    public string? OpenNote(string id)
    {
        byte[] key = Ffi.Bytes(id);
        while (true)
        {
            nuint needed = 0;
            int code;
            fixed (byte* k = key)
            fixed (byte* b = _buf) code = Ffi.pb_open_note(_wb, k, b, (nuint)_buf.Length, &needed);
            if (code == Ffi.Ok) return Decode();
            if (code != Ffi.TooSmall || (int)needed < _buf.Length) return null;
            _buf = new byte[(int)needed + 1];
        }
    }

    /// <summary>Creates a note; returns its body, or null on failure.</summary>
    public string? NewNote()
    {
        int code;
        fixed (byte* b = _buf) code = Ffi.pb_new_note(_wb, b, (nuint)_buf.Length);
        return code == Ffi.Ok ? Decode() : null;
    }

    /// <summary>Reports the editor body after a change.</summary>
    public void Edited(string body)
    {
        fixed (byte* b = Ffi.Bytes(body)) Ffi.pb_edited(_wb, b);
    }

    /// <summary>Renames the open note.</summary>
    public void Rename(string title) => Ffi.pb_rename_current(_wb, title);

    /// <summary>Archives the open note.</summary>
    public void Archive() => Ffi.pb_archive_current(_wb);

    /// <summary>
    /// Runs the shared Ctrl shortcut for <paramref name="key"/> (letter, digit, or 10 for Enter).
    /// Returns (handled, body of a note it opened or null).
    /// </summary>
    public (bool Handled, string? Body) Shortcut(int key, bool shift)
    {
        int code;
        fixed (byte* b = _buf) code = Ffi.pb_shortcut(_wb, key, 1, shift ? 1 : 0, b, (nuint)_buf.Length);
        return code switch
        {
            Ffi.Opened => (true, Decode()),
            Ffi.TooSmall => (true, Current().Id is { } id ? OpenNote(id) : null),
            Ffi.Ok => (true, null),
            _ => (false, null),
        };
    }

    /// <summary>Sets the task filter: 0 all, 1 open, 2 done.</summary>
    public void SetTaskFilter(int filter) => Ffi.pb_set_task_filter(_wb, filter);

    /// <summary>Tasks in the filtered list.</summary>
    public int TaskCount => (int)Ffi.pb_task_count(_wb);

    /// <summary>Task at <paramref name="position"/> of the filtered list.</summary>
    public TaskView TaskAt(int position)
    {
        PbTask t;
        if (Ffi.pb_task(_wb, (nuint)position, &t) != Ffi.Ok) return default;
        return new TaskView(t.Index, Ffi.Utf8(t.Title, 160), Ffi.Utf8(t.Due, 16), Ffi.Utf8(t.Priority, 16), t.Done != 0);
    }

    /// <summary>Toggles done on task <paramref name="index"/>.</summary>
    public void ToggleTask(nuint index) => Ffi.pb_toggle_task(_wb, index);

    /// <summary>Cycles the priority of task <paramref name="index"/>.</summary>
    public void CyclePriority(nuint index) => Ffi.pb_cycle_priority(_wb, index);

    /// <summary>Moves the due date of task <paramref name="index"/>.</summary>
    public void ShiftDue(nuint index, int days) => Ffi.pb_shift_due(_wb, index, days);

    /// <summary>Completes every visible task.</summary>
    public void CompleteVisible() => Ffi.pb_complete_visible(_wb);

    /// <summary>Sets the Data Lab filter.</summary>
    public void FilterRows(string filter) => Ffi.pb_filter_rows(_wb, filter);

    /// <summary>Sorts by column 0..6 (toggles direction on repeat).</summary>
    public void SortRows(int column) => Ffi.pb_sort_rows(_wb, column);

    /// <summary>Rows after filtering.</summary>
    public int RowCount => (int)Ffi.pb_row_count(_wb);

    /// <summary>Row at <paramref name="position"/> of the sorted, filtered order.</summary>
    public RowView RowAt(int position)
    {
        PbRow r;
        if (Ffi.pb_row(_wb, (nuint)position, &r) != Ffi.Ok) return default;
        return new RowView(r.Id, Ffi.Utf8(r.Name, 96), Ffi.Utf8(r.Category, 32), Ffi.Utf8(r.Region, 24),
            Ffi.Utf8(r.Amount, 32), r.Quantity, Ffi.Utf8(r.Score, 16));
    }

    /// <summary>Current settings.</summary>
    public PbSettings Settings
    {
        get { PbSettings s; Ffi.pb_get_settings(_wb, &s); return s; }
        set => Ffi.pb_set_settings(_wb, &value);
    }

    /// <summary>Current gallery state.</summary>
    public PbGallery Gallery
    {
        get { PbGallery g; Ffi.pb_get_gallery(_wb, &g); return g; }
        set => Ffi.pb_set_gallery(_wb, &value);
    }

    /// <summary>The gallery's text input value.</summary>
    public static string GalleryText(in PbGallery g)
    {
        fixed (byte* p = g.Text) return Ffi.Utf8(p, 260);
    }

    /// <summary>The toast message, empty when none shows.</summary>
    public static string GalleryToast(in PbGallery g)
    {
        fixed (byte* p = g.Toast) return Ffi.Utf8(p, 64);
    }

    /// <summary>The date input as an ISO date.</summary>
    public static string GalleryDate(in PbGallery g)
    {
        fixed (byte* p = g.Date) return Ffi.Utf8(p, 16);
    }

    /// <summary>Sets the text input value (the core trims it to its limit).</summary>
    public static void SetGalleryText(ref PbGallery g, string text)
    {
        fixed (byte* p = g.Text) Put(p, 260, text);
    }

    /// <summary>Shows <paramref name="text"/> as the toast; empty hides it.</summary>
    public static void SetGalleryToast(ref PbGallery g, string text)
    {
        fixed (byte* p = g.Toast) Put(p, 64, text);
    }

    /// <summary>Closes the topmost open layer (dialog, menu, popover, toast); false when none was open.</summary>
    public static bool DismissTop(ref PbGallery g)
    {
        if (g.ModalOpen != 0) g.ModalOpen = 0;
        else if (g.MenuOpen != 0) g.MenuOpen = 0;
        else if (g.PopoverOpen != 0) g.PopoverOpen = 0;
        else if (g.Toast[0] != 0) g.Toast[0] = 0;
        else return false;
        return true;
    }

    static void Put(byte* dst, int cap, string text)
    {
        var bytes = System.Text.Encoding.UTF8.GetBytes(text);
        int n = Math.Min(bytes.Length, cap - 1);
        while (n > 0 && n < bytes.Length && (bytes[n] & 0xC0) == 0x80) n--;
        for (int i = 0; i < n; i++) dst[i] = bytes[i];
        dst[n] = 0;
    }
    /// <summary>Label <paramref name="index"/> of gallery list <paramref name="list"/>.</summary>
    public static string GalleryLabel(int list, int index)
    {
        byte* buf = stackalloc byte[64];
        return Ffi.pb_gallery_label(list, index, buf, 64) == Ffi.Ok ? Ffi.Utf8(buf, 64) : "";
    }

    delegate nuint OutFn(byte* buf, nuint cap);

    string ReadOut(OutFn fn)
    {
        nuint len;
        fixed (byte* b = _buf) len = fn(b, (nuint)_buf.Length);
        if ((int)len >= _buf.Length)
        {
            _buf = new byte[(int)len + 1];
            fixed (byte* b = _buf) len = fn(b, (nuint)_buf.Length);
        }
        return System.Text.Encoding.UTF8.GetString(_buf, 0, (int)len);
    }

    string Decode()
    {
        int len = Array.IndexOf(_buf, (byte)0);
        return System.Text.Encoding.UTF8.GetString(_buf, 0, len < 0 ? _buf.Length : len);
    }
}

/// <summary>
/// Read-only list of the indices 0..Count-1. The repeater reads only the realized range, so no row data is copied
/// out of the core until a row scrolls into view.
/// </summary>
internal sealed class IndexList(int count) : IList
{
    /// <inheritdoc />
    public int Count { get; } = count;
    /// <inheritdoc />
    public object? this[int index] { get => index; set => throw new NotSupportedException(); }
    /// <inheritdoc />
    public bool IsFixedSize => true;
    /// <inheritdoc />
    public bool IsReadOnly => true;
    /// <inheritdoc />
    public bool IsSynchronized => false;
    /// <inheritdoc />
    public object SyncRoot => this;
    /// <inheritdoc />
    public int Add(object? value) => throw new NotSupportedException();
    /// <inheritdoc />
    public void Clear() => throw new NotSupportedException();
    /// <inheritdoc />
    public bool Contains(object? value) => value is int i && i >= 0 && i < Count;
    /// <inheritdoc />
    public int IndexOf(object? value) => Contains(value) ? (int)value! : -1;
    /// <inheritdoc />
    public void Insert(int index, object? value) => throw new NotSupportedException();
    /// <inheritdoc />
    public void Remove(object? value) => throw new NotSupportedException();
    /// <inheritdoc />
    public void RemoveAt(int index) => throw new NotSupportedException();
    /// <inheritdoc />
    public void CopyTo(Array array, int index)
    {
        for (int i = 0; i < Count; i++) array.SetValue(i, index + i);
    }
    /// <inheritdoc />
    public IEnumerator GetEnumerator()
    {
        for (int i = 0; i < Count; i++) yield return i;
    }
}
