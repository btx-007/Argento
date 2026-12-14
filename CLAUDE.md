# CLAUDE.md — handoff for Claude Code

@AGENTS.md

## What this project is
**Silverazo**: a black-and-white photo editor in Rust, feature-equivalent to the Silver Efex chapter of the
Nik Collection 9 manual, plus a link to the PhotoCraft image editor (storytold/photocraft). PhotoCraft updates itself;
`docs/photocraft-api-findings.md` records which version each result was tested on.
The complete spec, with formulas, ranges, presets, UI, phases and acceptance checks, is **`BUILD_PLAN.md`**. It is the source of truth.
Read sections 0–1 and the current phase before writing code.

## Decisions already made (don't re-open them unless asked)
- **A PhotoCraft plug-in cannot launch an exe.** Plug-ins are WASM with no imports and no WASI, and command plug-ins were never merged.
  So the "plugin calls the exe" requirement is met by: (A) `silverazo.exe` desktop app, (B) a link through PhotoCraft's authenticated
  loopback **control channel** (launcher starts PhotoCraft with `--control`, global hotkey Ctrl+Alt+A fetches the image,
  Apply places it back as a new layer), (C) a separate no-import WASM filter plug-in that applies the looks inside PhotoCraft. See BUILD_PLAN §1, §11.
- **Clean-room naming:** product "Silverazo", generic film/preset names, no Nik/DxO/Silver Efex/U Point/ClearView/film brand names in UI or assets.
- GUI: eframe/egui. One engine crate `silverazo-core` (must also build `no_std + alloc` for wasm). Full workspace layout in BUILD_PLAN §2.
- Phase 11: AI masks (object/area/depth) are built (CPU, candle, models downloaded on first use). The GPU pipeline and
  Affinity `.af` support are still deferred.

## PhotoCraft control channel
- What works on the user's PhotoCraft is recorded in `docs/photocraft-api-findings.md`; new probe results go there too.
  The PR #4733 names (`app.exportLayer`, `app.place`, `app.replaceContents`) do not exist; the image is fetched with
  `app.save` and returned with `ui.drop`.
- Facts that shape the design: JSON lines on 127.0.0.1; the first message is a plain `auth {token}`; token file must not be
  group/other readable on Unix; only one `--automation-write-root` (two make PhotoCraft exit at start); 1 MiB request /
  8 MiB reply limits; 60 s reply deadline; port in use → PhotoCraft exits with code 2.
- In the user's earlier tests, PhotoCraft's auto-generated plug-in dialog did **not** update the preview live (only after Apply).
  That's why the main editor is a separate exe with its own live preview.

## Where the work stands
Phases 0–10 and the Phase 11 AI masks are done and released; `docs/HISTORY.md` has the timeline and the open points.
New work comes from the user's requests. Every tone filter takes `Field { global, delta }`, not scalars (BUILD_PLAN §5, §7.5).

## Working with the user
- The user is not a Rust developer; explain results in plain language and show images/screenshots rather than code when asking for feedback.
- Ask before anything hard to undo (installing into the PhotoCraft plug-ins folder, changing PhotoCraft settings).
- The user may hand some phases to OpenCode + DeepSeek. Keep the code modular, tested and commented so another agent can continue.
