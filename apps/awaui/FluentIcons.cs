namespace PulseBench;

/// <summary>
/// The shared Fluent System Icons subset for the C# contenders, as Segoe Fluent Icons glyphs (the Windows 11
/// system icon font, so nothing is bundled). Mirrors <c>pulsebench_fluent::Icon::glyph</c> in the Rust crate;
/// keep both in step.
/// </summary>
public static class FluentIcons
{
    /// <summary>The font family that holds the glyphs.</summary>
    public const string Font = "Segoe Fluent Icons";

    /// <summary>Notes page.</summary>
    public const string Notes = "\uE70B";
    /// <summary>Tasks page.</summary>
    public const string Tasks = "\uE73A";
    /// <summary>Data Lab page.</summary>
    public const string Data = "\uE80A";
    /// <summary>Settings page.</summary>
    public const string Settings = "\uE713";
    /// <summary>Controls gallery.</summary>
    public const string Controls = "\uE74C";
    /// <summary>Add a note or task.</summary>
    public const string Add = "\uE710";
    /// <summary>Archive the open note.</summary>
    public const string Archive = "\uE7B8";
    /// <summary>Mark done.</summary>
    public const string Checkmark = "\uE73E";
    /// <summary>Task priority.</summary>
    public const string Flag = "\uE7C1";

    /// <summary>Navigation glyphs in page order (Notes, Tasks, Data Lab, Settings, Controls).</summary>
    public static readonly string[] Pages = [Notes, Tasks, Data, Settings, Controls];
}
