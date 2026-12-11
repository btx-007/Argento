# CLAUDE.md — handoff for Claude Code

@AGENTS.md

## What this project is
**Argento**: a black-and-white photo editor in Rust, feature-equivalent to the Silver Efex chapter of the
Nik Collection 9 manual, plus a link to the PhotoCraft image editor (storytold/photocraft, user runs **v0.24.3**).
The complete spec, with formulas, ranges, presets, UI, phases and acceptance checks, is **`BUILD_PLAN.md`**. It is the source of truth.
Read sections 0–1 and the current phase before writing code.

## Decisions already made (don't re-open them unless asked)
- **A PhotoCraft plug-in cannot launch an exe.** Plug-ins are WASM with no imports and no WASI, and command plug-ins were never merged.
  So the "plugin calls the exe" requirement is met by: (A) `argento.exe` desktop app, (B) a link through PhotoCraft's authenticated
  loopback **control channel** (launcher starts PhotoCraft with `--control`, global hotkey Ctrl+Alt+A fetches the image,
  Apply places it back as a new layer), (C) a separate no-import WASM filter plug-in that applies the looks inside PhotoCraft. See BUILD_PLAN §1, §11.
- **Clean-room naming:** product "Argento", generic film/preset names, no Nik/DxO/Silver Efex/U Point/ClearView/film brand names in UI or assets.
- GUI: eframe/egui. One engine crate `argento-core` (must also build `no_std + alloc` for wasm). Full workspace layout in BUILD_PLAN §2.
- AI masks (object/area/depth), GPU pipeline and Affinity `.af` support are deferred (Phase 11).

## Not verified yet — check, don't assume
- The control-channel commands for getting and returning pixels (`app.exportLayer`, `app.place`, `app.replaceContents`, `app.save {path}`, `app.open`)
  are known only from secondary sources. The PR that added them (#4733) could not be read. **Phase 0 must probe them on the user's
  PhotoCraft 0.24.3** and write `docs/photocraft-api-findings.md`. If they're missing, use the clipboard fallback (BUILD_PLAN §1).
- Known control-channel facts: JSON lines on 127.0.0.1; first message must authenticate (`auth {token}`, or since v0.23 `auth.challenge` + HMAC);
  token file must not be group/other readable on Unix; read/write roots via `--automation-read-root/--automation-write-root`;
  1 MiB request / 8 MiB reply limits; 60 s reply deadline; port in use → PhotoCraft exits with code 2.
- In the user's earlier tests, PhotoCraft's auto-generated plug-in dialog did **not** update the preview live (only after Apply).
  That's why the main editor is a separate exe with its own live preview.

## Suggested order of work
0. **Start with `PILOT.md`**: a small high-contrast B&W app (colour filters + brightness + contrast, live preview, PhotoCraft link)
   built as the first slice of Argento. Finish its checks and report to the user before continuing below.
1. Phase 0 (setup + PhotoCraft probe), already covered by the pilot. The probe needs the user's machine with PhotoCraft installed.
2. Phases 1–3: the `argento-core` engine + `argento-cli`. These are the quality-critical parts. Produce before/after sample
   renders of several presets (e.g. 000, 002, 021, 033, 040, 045) into `samples/` so the user can judge the look early.
3. Phase 6 parameter-field design early: every tone filter takes `Field { global, delta }`, not scalars (BUILD_PLAN §5, §7.5).
4. Then Phases 4–10 in order.

## Working with the user
- The user is not a Rust developer; explain results in plain language and show images/screenshots rather than code when asking for feedback.
- Ask before anything hard to undo (installing into the PhotoCraft plug-ins folder, changing PhotoCraft settings).
- The user may hand some phases to OpenCode + DeepSeek. Keep the code modular, tested and commented so another agent can continue.
