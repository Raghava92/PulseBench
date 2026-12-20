# cui-sys 0.1.3 (CUI 1.4.0) with one PulseBench input fix

This folder is the crates.io package `cui-sys 0.1.3+cui1.4.0`, unchanged
except for `c/cui.c`. The root `Cargo.toml` uses it through
`[patch.crates-io]`.

## The defect

`cui_input_key` stores the modifiers on every key press and on every
modifier-only change. `cui_shortcut` reads them when the frame runs.
A whole chord (Ctrl down, K down, K up, Ctrl up) can arrive during one
slow frame, for example the first frame after the window is restored. The
Ctrl release then sets the modifiers to 0 before the frame sees K, so
`cui_shortcut(CTRL, K)` fails and the key is lost.

Stage 8 measured this: a shortcut 150 ms after the first restore was lost
in 3 of 3 runs; from 200 ms on, it was answered.

## The fix

A modifier release that arrives while a key press is still pending is held
in `mods_after`. It is applied when the frame clears its per-frame input.
A new key press cancels the held release. Nothing else changes.

Changed lines: the two fields after `int mods;` in the context struct, the
body of `cui_input_key`, and one line after `memset(ui->kpressed, ...)` in
the frame end.

This fix belongs upstream in CUI.
