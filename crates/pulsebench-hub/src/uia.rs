//! Stage 8: what a screen reader, voice control or test tool can see of the
//! contender, through UI Automation (the Windows accessibility API).
//!
//! Counts the elements under the window, the interactive ones, how many of
//! those carry a name, and the distinct control types. A canvas that exposes
//! nothing scores zero here; that is a real limit of the app on Windows.

use serde::Serialize;
use std::collections::BTreeSet;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_ButtonControlTypeId, UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId, UIA_DataItemControlTypeId, UIA_EditControlTypeId, UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId, UIA_MenuItemControlTypeId, UIA_RadioButtonControlTypeId, UIA_SliderControlTypeId,
    UIA_SpinnerControlTypeId, UIA_SplitButtonControlTypeId, UIA_TabItemControlTypeId, UIA_TreeItemControlTypeId,
    UIA_CONTROLTYPE_ID,
};

/// Elements read per page at most, so a huge tree cannot stall the run.
const ELEMENT_CAP: i32 = 4_000;

/// Control types a person acts on.
const INTERACTIVE: [UIA_CONTROLTYPE_ID; 14] = [
    UIA_ButtonControlTypeId,
    UIA_CheckBoxControlTypeId,
    UIA_ComboBoxControlTypeId,
    UIA_EditControlTypeId,
    UIA_HyperlinkControlTypeId,
    UIA_ListItemControlTypeId,
    UIA_MenuItemControlTypeId,
    UIA_RadioButtonControlTypeId,
    UIA_SliderControlTypeId,
    UIA_SpinnerControlTypeId,
    UIA_TabItemControlTypeId,
    UIA_TreeItemControlTypeId,
    UIA_DataItemControlTypeId,
    UIA_SplitButtonControlTypeId,
];

/// The accessibility tree of one window at one moment.
#[derive(Serialize, Default, Clone, Debug)]
pub struct TreeStats {
    /// Every element under the window (capped at `ELEMENT_CAP`).
    pub elements: usize,
    /// Elements of an interactive control type.
    pub interactive: usize,
    /// Interactive elements with a non-empty name.
    pub named_interactive: usize,
    /// Elements that take keyboard focus.
    pub focusable: usize,
    /// Distinct UIA control type ids seen.
    pub control_types: BTreeSet<i32>,
    /// Why the tree could not be read, if so.
    pub error: Option<String>,
}

/// Reads the tree under `hwnd` on a fresh COM thread (UIA calls into the
/// target app; the hub's own threads stay free of COM).
pub fn tree_stats(hwnd: isize) -> TreeStats {
    std::thread::spawn(move || {
        // SAFETY: initialises COM for this new thread; balanced below.
        let init = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let stats = if init.is_ok() {
            read_tree(hwnd).unwrap_or_else(|e| TreeStats { error: Some(e), ..TreeStats::default() })
        } else {
            TreeStats { error: Some(format!("CoInitializeEx: {init:?}")), ..TreeStats::default() }
        };
        if init.is_ok() {
            // SAFETY: matches the successful CoInitializeEx on this thread.
            unsafe { CoUninitialize() };
        }
        stats
    })
    .join()
    .unwrap_or_else(|_| TreeStats { error: Some("UIA thread panicked".into()), ..TreeStats::default() })
}

fn read_tree(hwnd: isize) -> Result<TreeStats, String> {
    // SAFETY: standard in-process creation of the UIA client object.
    let uia: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) }.map_err(|e| format!("CUIAutomation: {e}"))?;
    // SAFETY: a live top-level window handle of the contender.
    let root = unsafe { uia.ElementFromHandle(HWND(hwnd as *mut _)) }.map_err(|e| format!("ElementFromHandle: {e}"))?;
    // SAFETY: plain condition factory.
    let all = unsafe { uia.CreateTrueCondition() }.map_err(|e| format!("CreateTrueCondition: {e}"))?;
    // SAFETY: searches the subtree of a valid element.
    let found = unsafe { root.FindAll(TreeScope_Descendants, &all) }.map_err(|e| format!("FindAll: {e}"))?;
    // SAFETY: reads the length of a valid array.
    let length = unsafe { found.Length() }.map_err(|e| format!("Length: {e}"))?;
    let mut stats = TreeStats::default();
    for i in 0..length.min(ELEMENT_CAP) {
        // SAFETY: `i` is within the array's length.
        let Ok(element) = (unsafe { found.GetElement(i) }) else { continue };
        stats.elements += 1;
        // SAFETY: property reads on a valid element; a vanished element errors.
        let kind = unsafe { element.CurrentControlType() }.unwrap_or_default();
        stats.control_types.insert(kind.0);
        // SAFETY: as above.
        if unsafe { element.CurrentIsKeyboardFocusable() }.is_ok_and(|b| b.as_bool()) {
            stats.focusable += 1;
        }
        if INTERACTIVE.contains(&kind) {
            stats.interactive += 1;
            // SAFETY: as above.
            if unsafe { element.CurrentName() }.is_ok_and(|n| !n.is_empty()) {
                stats.named_interactive += 1;
            }
        }
    }
    Ok(stats)
}
