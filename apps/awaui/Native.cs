using System;
using System.Runtime.InteropServices;
using System.Text;

namespace PulseBench.AwAUI;

/// <summary>Layout of <c>pb_note_head</c> in <c>pulsebench_core.h</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct PbNoteHead
{
    /// <summary>Note id.</summary>
    public fixed byte Id[16];
    /// <summary>Title.</summary>
    public fixed byte Title[160];
    /// <summary>Folder.</summary>
    public fixed byte Folder[32];
}

/// <summary>Layout of <c>pb_task_view</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct PbTask
{
    /// <summary>Row in the full task list, for the task setters.</summary>
    public nuint Index;
    /// <summary>Title.</summary>
    public fixed byte Title[160];
    /// <summary>Due date, YYYY-MM-DD.</summary>
    public fixed byte Due[16];
    /// <summary>Priority name.</summary>
    public fixed byte Priority[16];
    /// <summary>1 when done.</summary>
    public int Done;
    /// <summary>1 when a reminder is set.</summary>
    public int HasReminder;
}

/// <summary>Layout of <c>pb_row_view</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct PbRow
{
    /// <summary>Row id.</summary>
    public uint Id;
    /// <summary>Quantity.</summary>
    public int Quantity;
    /// <summary>Name.</summary>
    public fixed byte Name[96];
    /// <summary>Category.</summary>
    public fixed byte Category[32];
    /// <summary>Region.</summary>
    public fixed byte Region[24];
    /// <summary>Formatted amount.</summary>
    public fixed byte Amount[32];
    /// <summary>Formatted score.</summary>
    public fixed byte Score[16];
}

/// <summary>Layout of <c>pb_settings</c>; every flag 0 or 1.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct PbSettings
{
    /// <summary>Dark theme.</summary>
    public int Dark;
    /// <summary>Compact density.</summary>
    public int Compact;
    /// <summary>90, 100, 110 or 125.</summary>
    public int FontScale;
    /// <summary>Animations.</summary>
    public int Animations;
    /// <summary>Title-bar Mica.</summary>
    public int Mica;
    /// <summary>Preview beside the editor.</summary>
    public int ShowPreview;
}

/// <summary>Layout of <c>pb_gallery</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public unsafe struct PbGallery
{
    /// <summary>Button presses.</summary>
    public uint Clicks;
    /// <summary>Switch state.</summary>
    public int SwitchOn;
    /// <summary>Checkbox state.</summary>
    public int Checked;
    /// <summary>Selected radio, -1 for none.</summary>
    public int Radio;
    /// <summary>0..100.</summary>
    public int Slider;
    /// <summary>Selected choice, -1 for none.</summary>
    public int Choice;
    /// <summary>Text field.</summary>
    public fixed byte Text[260];
    /// <summary>0..99.</summary>
    public int Number;
    /// <summary>Days since 2026-01-01.</summary>
    public int DateDay;
    /// <summary>YYYY-MM-DD, read only.</summary>
    public fixed byte Date[16];
    /// <summary>Selected tab.</summary>
    public int Tab;
    /// <summary>Open flag per tree branch.</summary>
    public fixed int BranchOpen[3];
    /// <summary>0..100.</summary>
    public int Progress;
    /// <summary>Popover open.</summary>
    public int PopoverOpen;
    /// <summary>Menu open.</summary>
    public int MenuOpen;
    /// <summary>Chosen menu item.</summary>
    public int MenuChoice;
    /// <summary>Modal open.</summary>
    public int ModalOpen;
    /// <summary>Toast text, empty when none.</summary>
    public fixed byte Toast[64];
    /// <summary>Selected tool.</summary>
    public int Tool;
}

/// <summary>Imports of the static <c>pulsebench_core_ffi</c> library (DirectPInvoke under NativeAOT).</summary>
internal static unsafe partial class Ffi
{
    const string Lib = "pulsebench_core_ffi";

    /// <summary>Success.</summary>
    public const int Ok = 0;
    /// <summary>Buffer too small.</summary>
    public const int TooSmall = 3;
    /// <summary>A note opened from a shortcut.</summary>
    public const int Opened = 5;

    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial int pb_open(string candidate, out nint wb);
    [LibraryImport(Lib)] internal static partial void pb_close(nint wb);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void pb_frame_presented(nint wb, string how);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void pb_sync_material(nint wb, string prefix);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial void pb_sync_backdrop(nint wb, string prefix, int backdrop, int clientAlpha);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial nuint pb_toolkit_setting(nint wb, string key, byte* buf, nuint cap);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)]
    internal static partial int pb_set_toolkit_setting(nint wb, string key, string value);
    [LibraryImport(Lib)] internal static partial int pb_tick(nint wb);
    [LibraryImport(Lib)] internal static partial int pb_has_unsaved(nint wb);
    [LibraryImport(Lib)] internal static partial nuint pb_status(nint wb, byte* buf, nuint cap);
    [LibraryImport(Lib)] internal static partial nuint pb_preview(byte* source, byte* buf, nuint cap);
    [LibraryImport(Lib)] internal static partial int pb_show(nint wb, int page);
    [LibraryImport(Lib)] internal static partial int pb_page(nint wb);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void pb_search(nint wb, string query);
    [LibraryImport(Lib)] internal static partial nuint pb_note_count(nint wb);
    [LibraryImport(Lib)] internal static partial int pb_note_head_at(nint wb, nuint index, PbNoteHead* head);
    [LibraryImport(Lib)] internal static partial int pb_current(nint wb, byte* id, nuint idCap, byte* title, nuint titleCap);
    [LibraryImport(Lib)] internal static partial int pb_open_note(nint wb, byte* id, byte* body, nuint cap, nuint* needed);
    [LibraryImport(Lib)] internal static partial int pb_new_note(nint wb, byte* body, nuint cap);
    [LibraryImport(Lib)] internal static partial void pb_edited(nint wb, byte* body);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void pb_rename_current(nint wb, string title);
    [LibraryImport(Lib)] internal static partial void pb_archive_current(nint wb);
    [LibraryImport(Lib)] internal static partial int pb_shortcut(nint wb, int key, int ctrl, int shift, byte* body, nuint cap);
    [LibraryImport(Lib)] internal static partial int pb_set_task_filter(nint wb, int filter);
    [LibraryImport(Lib)] internal static partial nuint pb_task_count(nint wb);
    [LibraryImport(Lib)] internal static partial int pb_task(nint wb, nuint position, PbTask* task);
    [LibraryImport(Lib)] internal static partial void pb_toggle_task(nint wb, nuint index);
    [LibraryImport(Lib)] internal static partial void pb_cycle_priority(nint wb, nuint index);
    [LibraryImport(Lib)] internal static partial void pb_shift_due(nint wb, nuint index, int days);
    [LibraryImport(Lib)] internal static partial void pb_complete_visible(nint wb);
    [LibraryImport(Lib, StringMarshalling = StringMarshalling.Utf8)] internal static partial void pb_filter_rows(nint wb, string filter);
    [LibraryImport(Lib)] internal static partial int pb_sort_rows(nint wb, int column);
    [LibraryImport(Lib)] internal static partial nuint pb_row_count(nint wb);
    [LibraryImport(Lib)] internal static partial int pb_row(nint wb, nuint position, PbRow* row);
    [LibraryImport(Lib)] internal static partial int pb_get_settings(nint wb, PbSettings* settings);
    [LibraryImport(Lib)] internal static partial int pb_set_settings(nint wb, PbSettings* settings);
    [LibraryImport(Lib)] internal static partial int pb_get_gallery(nint wb, PbGallery* gallery);
    [LibraryImport(Lib)] internal static partial int pb_set_gallery(nint wb, PbGallery* gallery);
    [LibraryImport(Lib)] internal static partial int pb_gallery_label(int list, int index, byte* buf, nuint cap);

    /// <summary>Decodes a NUL-terminated UTF-8 field of at most <paramref name="cap"/> bytes.</summary>
    internal static string Utf8(byte* field, int cap)
    {
        int len = 0;
        while (len < cap && field[len] != 0) len++;
        return Encoding.UTF8.GetString(field, len);
    }

    /// <summary>Encodes <paramref name="text"/> as NUL-terminated UTF-8.</summary>
    internal static byte[] Bytes(string text)
    {
        var bytes = new byte[Encoding.UTF8.GetByteCount(text) + 1];
        Encoding.UTF8.GetBytes(text, 0, text.Length, bytes, 0);
        return bytes;
    }
}
