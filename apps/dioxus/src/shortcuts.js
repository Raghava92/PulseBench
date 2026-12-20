const [bindings, tracing] = await dioxus.recv();

function traceInput(event, dispatch = "") {
    const target = event.target;
    const active = document.activeElement;
    const elementName = element => element?.id || element?.tagName || "window";
    const fields = [event.type, event.code || "-", event.ctrlKey ? "ctrl" : "-", dispatch,
        `target=${elementName(target)}`, `active=${elementName(active)}`, `hasFocus=${document.hasFocus()}`];
    dioxus.send([-3, fields.join(" ")]);
}

function dispatchShortcut(event) {
    let index = -1;
    if (event.key !== "Escape") {
        if (!event.ctrlKey || event.altKey || event.metaKey || event.isComposing) {
            if (tracing) traceInput(event);
            return;
        }
        const key = event.key.toLowerCase();
        index = bindings.findIndex(([binding, shift]) => binding === key && shift === event.shiftKey);
        if (index < 0) {
            if (tracing) traceInput(event, "unmatched");
            return;
        }
    }
    if (tracing) traceInput(event, `action=${index}`);
    event.preventDefault();
    dioxus.send([index, null]);
}

window.addEventListener("keydown", dispatchShortcut, { capture: true });
if (tracing) {
    for (const name of ["focus", "blur", "input"]) {
        window.addEventListener(name, event => traceInput(event), { capture: true });
    }
}
window.addEventListener("pagehide", () => window.removeEventListener("keydown", dispatchShortcut, true), { once: true });
dioxus.send([-2, null]);
// Keep the bridge open while the document handles keys.
await dioxus.recv();
