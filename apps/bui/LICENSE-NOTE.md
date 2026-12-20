# BUI licensing note

- `blenderui` 0.6.0 (crates.io, repository ppmpreetham/BUI) is licensed GPL-3.0-or-later; releases 0.1.0–0.4.0 were
  GPL-2.0-or-later. Its C kit is derived from Blender's UI code.
- `pulsebench-bui.exe` links it statically, so that executable is distributed under GPL-3.0-or-later and its
  source (this folder plus `crates/pulsebench-core`, `pulsebench-material`, `pulsebench-tray`) must accompany it.
- `apps/bui` is its own Cargo workspace (`[workspace]` in Cargo.toml, own `Cargo.lock`), so no other contender's
  executable links BUI code. The shared crates stay MIT; MIT code may be combined into a GPL work.
- Not legal advice. Status: NOT VERIFIED by a licensing review.
