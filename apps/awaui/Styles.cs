namespace PulseBench.AwAUI;

/// <summary>Global stylesheet: Fluent-like light and dark palettes, matching the other contenders' colours.</summary>
internal static class Styles
{
    /// <summary>CSS applied by <see cref="WorkbenchView"/>.</summary>
    public const string Css = """
        .shell { display: flex; flex-direction: column; width: 100%; height: 100%; gap: 8px; padding: 12px;
                 background: #f3f3f3; color: #1b1b1b; }
        .shell.dark { background: #202020; color: #ffffff; }
        /* The Fluent theme paints the root with --aw-bg inside :where() (no specificity); this wins so a backdrop shows. */
        :root { background-color: transparent; }
        .shell.mica { background: transparent; }
        .shell.mica .preview, .shell.mica .row.alt { background: rgba(127, 127, 127, 0.06); }
        .shell.compact { gap: 4px; padding: 6px; }
        .nav, .bar { display: flex; flex-direction: row; gap: 8px; align-items: center; }
        .page { flex: 1; min-height: 0; display: flex; }
        .column { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 8px; }
        .split { flex: 1; min-height: 0; display: flex; flex-direction: row; gap: 12px; }
        .side { width: 340px; display: flex; flex-direction: column; gap: 8px; min-height: 0; }
        .editor { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 8px; min-height: 0; overflow: hidden; }
        .icon { font-family: "Segoe Fluent Icons"; font-size: 16px; margin-right: 10px; }
        .nav .button { justify-content: flex-start; }
        .panes { flex: 1; min-height: 0; display: flex; flex-direction: row; gap: 12px; }
        .pane { flex: 1; min-width: 0; min-height: 0; display: flex; flex-direction: column; overflow: hidden;
                border-radius: 6px; }
        .body { flex: 1; min-height: 0; width: 100%; }
        .preview { overflow: auto; background: rgba(127, 127, 127, 0.08); }
        .preview-body { padding: 12px; white-space: pre-wrap; line-height: 1.5; }
        .list { flex: 1; min-height: 0; }
        .grow { flex: 1; }
        .indent { padding-left: 52px; }
        .row { display: flex; flex-direction: row; align-items: center; gap: 8px; padding: 0 8px; height: 100%; width: 100%;
               border-radius: 4px; }
        .row:hover { background: rgba(127, 127, 127, 0.12); }
        .row.selected { background: rgba(15, 108, 189, 0.18); }
        /* Done rows dim only their title, so their controls stay lively. */
        .row.done .grow { opacity: 0.55; }
        /* Row actions are subtle buttons (clear until hovered), as in WinUI list items. */
        .row .aw-button { background-color: transparent; border-color: transparent; }
        .row .aw-button:hover { background-color: rgba(127, 127, 127, 0.16); }
        .list { background-color: transparent; }
        .row { border-bottom: 1px solid rgba(127, 127, 127, 0.12); }
        .row.alt { background: rgba(127, 127, 127, 0.06); }
        .row.head { height: 40px; padding-right: 22px; }
        .cells { gap: 0; }
        .cells .cell { padding: 0 8px; box-sizing: border-box; }
        .cell { display: flex; flex-direction: row; align-items: center; flex-shrink: 0; overflow: hidden; white-space: nowrap; }
        .c-id { width: 70px; }
        .c-name { flex: 1; min-width: 0; }
        .c-mid { width: 120px; }
        .c-num { width: 110px; justify-content: flex-end; }
        .gallery { flex: 1; min-height: 0; display: flex; flex-direction: column; gap: 8px; overflow: auto; position: relative; }
        .cards { display: flex; flex-direction: row; flex-wrap: wrap; gap: 12px; align-items: flex-start; }
        .group { display: flex; flex-direction: column; gap: 8px; padding: 12px; width: 320px; border-radius: 6px;
                 background: rgba(127, 127, 127, 0.08); }
        .leaf { padding-left: 28px; }
        .popover { padding: 8px; border-radius: 4px; background: rgba(127, 127, 127, 0.16); }
        .toast { padding: 6px 8px; border-radius: 4px; background: #0f6cbd; color: #ffffff; }
        .modal { position: absolute; left: 0; top: 0; right: 0; bottom: 0; display: flex; align-items: center;
                 justify-content: center; background: rgba(0, 0, 0, 0.5); }
        .dialog { display: flex; flex-direction: column; gap: 12px; padding: 20px; border-radius: 8px; background: #ffffff;
                  color: #1b1b1b; }
        .shell.dark .dialog { background: #2b2b2b; color: #ffffff; }
        .muted { opacity: 0.7; }
        .status { opacity: 0.8; }
        """;
}
