# Project history

What has been built so far, the decisions behind it, and what we learned on the way. For the full
specification see `BUILD_PLAN.md` (kept locally, not in the repository since 2026-12-19); for the details of each topic follow the links.

Written 2026-12-13, at version 0.1.6, just before the rename from **Argento** to **Silverazo** (done 2026-12-14, version 0.2.0).

## The idea

A black-and-white photo editor in Rust, feature-equal to the B&W chapter of a well-known plug-in collection,
with a live preview and a link to the PhotoCraft image editor. Built by Claude Code with the user directing and
testing; the user is not a Rust developer. Clean-room rule throughout: no original product, technique or film
brand names in the app.

Planned family (decided 2026-12-12): **Silverazo** (this editor, renamed from Argento because that name already
exists on GitHub), **Colorazo** (colour effects) and **Dynamazo** (HDR). Open question for later: one shared
repository with common parts (UI, file I/O, PhotoCraft link, local adjustments, installer) or separate copies.
Recommendation: shared, so a fix is made once.

## Timeline

| Date | Version | What happened |
|---|---|---|
| 2026-12-10 | – | **Pilot** (`PILOT.md`): small high-contrast B&W app to prove the stack and the PhotoCraft link. Build tools installed (MSVC Build Tools; the GNU toolchain is blocked by Windows). Lessons in `docs/pilot-lessons.md`. |
| 2026-12-10/11 | – | **Phases 0–7**: engine `silverazo-core` (film types, filters, tones, grain, toning, vignette, borders, 50+ presets), CLI, editor window, presets/history/snapshots, local adjustments (control points, lines, polygons, masks), files and standalone workflow. Git and GitHub set up; repo `btx-007/Argento`, later renamed `btx-007/Silverazo` (public, SHA-256). |
| 2026-12-11 | – | **Phase 8** PhotoCraft link (global hotkey Ctrl+Alt+A, Apply as a new layer, tray icon, mock tests, CI). **Phase 9** WASM filter plug-in for inside PhotoCraft. **Phase 10** installers (Windows MSI per user, macOS app, Linux tar.gz) and the user guide. |
| 2026-12-11/12 | 0.1.0 | **Phase 11** AI masks: Object and Area Selection (MobileSAM) and Depth Mask (Depth Anything V2 Small), on the CPU with candle, models downloaded once on first use. "Add or remove parts" to refine a selection. |
| 2026-12-12 | 0.1.1–0.1.2 | LightCraft → PhotoCraft: the launcher accepts photos, so LightCraft's "Edit in PhotoCraft" reaches the linked PhotoCraft instead of a second, unlinked one. |
| 2026-12-12 | 0.1.3–0.1.4 | Launch log (`launch.log`). Fixed Silverazo opening at 77 × 100 pixels (an old saved window size) and the crash on Ctrl+Alt+A that the tiny window caused. |
| 2026-12-12 | 0.1.5 | Fixed Ctrl+S in PhotoCraft asking for a location: the linked PhotoCraft may now write to drive C:. Full round trip LightCraft → PhotoCraft → Silverazo → PhotoCraft → Ctrl+S → LightCraft confirmed by the user. **First public release** `v0.1.5` on GitHub Releases. |
| 2026-12-13 | 0.1.6 | A newly opened image no longer inherits the previous image's local adjustments. Enter and Esc work in every dialog. Released and installed. |
| 2026-12-14 | 0.2.0 | **Renamed Argento → Silverazo** everywhere (programs, crates, plug-in, texts, installer, GitHub repo). Settings, library, link file and AI models move from the old folders on first start. Quick Export suffix `_ARG` → `_SLZ`. Sample photos replaced by the user's own photo (`samples/photo/milestone.jpg`); all samples and guide screenshots re-made from it. |
| 2026-12-14 | 0.2.1 | **+ Add filter** under the right panel's filters brings back a filter removed with its ✕; clearer ✕ tooltip. Programs carry name and version (needed for code signing); README has a privacy statement and code signing policy. |
| 2026-12-15 | 0.2.2 | A section's on/off switch now also turns off what control points do with its sliders (before, it acted like the eye); clearer eye tooltip. Releases no longer wait for the macOS build (GitHub had no macOS machine for 0.2.1, which was published by hand without a macOS package). |
| 2026-12-18 | 0.3.0 | **Shared with Colorazo** (the colour sister app): engine, files, PhotoCraft link, AI masks and UI widgets moved into shared `azo-*` crates (pictures unchanged, checked by a golden test). One shared PhotoCraft link folder `%APPDATA%\azo-link` (Silverazo's link settings move there on first start), so Silverazo and Colorazo work with the same linked PhotoCraft; either launcher starts PhotoCraft with every installed app in the tray (`--tray`). AI models are kept once for both apps. Fixed 16-bit PNG export (wrong colours). |
| 2026-12-18 | 0.3.1 | Two new filters, shared with Colorazo: **Dodge & Burn** (small spots darker or brighter than their surroundings get stronger) and **Light Shaping** (broad areas of light and shade, like many soft radial filters on a landscape). Both tried by the user in the installed app. |
| 2026-12-19 | 0.3.2 | **Strength** slider for Dodge & Burn and Light Shaping, **full-screen preview** (F / F11), shorter slider labels, and a Dodge & Burn slider in the PhotoCraft plug-in. |

## Decisions (and why)

- **PhotoCraft plug-ins cannot start programs** (WASM, no imports). So the editor is a separate program, linked
  through PhotoCraft's control channel, plus a separate filter plug-in for inside PhotoCraft.
- **Separate editor with its own live preview**, because PhotoCraft's plug-in dialogs don't update the preview live.
- **GUI with egui/eframe; one engine crate** (`silverazo-core`) that also builds for WebAssembly.
- **Installer per user** (no admin rights), "Open with" entry only, never the default program. macOS and Linux
  packages are built by GitHub but untested.
- **AI masks first**, GPU only if the editor feels slow. Models are downloaded on first use (installer stays ~10 MB).
- **Linked PhotoCraft may write to the whole drive C:** (user's choice, 2026-12-12). PhotoCraft keeps a photo's file
  only when the photo lies inside its single write folder; Silverazo's exchange folder and the photos share only the drive.
- **Releases**: a version tag (`v0.1.5`, …) makes GitHub publish the installers on the Releases page. Each push and
  each release needs the user's OK. The installer is unsigned (Windows shows "unknown publisher").

## What we learned about PhotoCraft and LightCraft

Details and test tables: `docs/photocraft-api-findings.md`.

- The control-channel commands guessed from secondary sources (`app.exportLayer`, `app.place`,
  `app.replaceContents`) **don't exist**. Fetch = `app.save {path}`; return = simulated drag and drop, which only
  works while the real mouse pointer is over PhotoCraft's canvas. The result arrives as a Smart Object layer.
- Starting `photocraft.exe photo.jpg` never reaches an already running linked PhotoCraft; `app.open` does.
- PhotoCraft **drops a photo's file** (Save then asks where to save) unless the photo lies inside the write root.
  It accepts only one `--automation-write-root`; two make it exit at start.
- PhotoCraft **"rescues" unsaved tabs** of closed or killed windows into the next window it starts, without their
  file. So test PhotoCraft windows must not run while the user has unsaved work.
- PhotoCraft updates itself (0.24.3 → 0.24.6 during this work) and can close running copies when it does.
- Filter plug-ins installed with "Install Plug-in…" are forgotten on restart; a lasting install needs the
  Additional Plug-ins Folder (one folder only).
- LightCraft's "Edit in PhotoCraft" writes a 16-bit PSD copy next to the original and waits for PhotoCraft to save
  it. Its path is set by the user in LightCraft's settings (now the launcher). LightCraft's own message
  "the edit copy could not be added" appeared for photos that already had many edit copies.

## Working notes for future sessions

- Checks after every task: `scripts\check.ps1`. Commits: `phase N: <task>`. Push only with the user's OK.
- Bump the workspace version before each install: an MSI with the same version doesn't replace the installed one.
- `silverazo-launch` writes `%APPDATA%\silverazo\Silverazo\config\launch.log` (photo, PhotoCraft tabs, whether each has its file).
- Measurements and formula notes per phase: `docs/tuning.md`.

## Open points

- LightCraft's editor path points at the Silverazo launcher (done 2026-12-14). PhotoCraft's additional plug-ins folder
  should point at `%LOCALAPPDATA%\Programs\Silverazo\plugins` (check).
- Programs started from Claude's own shell see a private copy of `%APPDATA%` (Claude desktop app sandbox), not the
  user's settings: test GUI runs there are isolated; real settings need the user's terminal.
- The old sample images (stock photos) are still in the git history before 0.2.0.
- Photos on drives other than C: still lose their file in the linked PhotoCraft (save by hand).
- GPU pipeline: shelved (2026-12-14: the editor feels fine). NPU support for the AI masks: dropped.
- Signing the Windows installer through SignPath Foundation (free for open source), decided 2026-12-14: the
  repository side is ready (`docs/code-signing.md`); waiting for the user's application and the SignPath setup.
- Affinity Photo link (a `.8bf` filter plug-in): discarded by the user on 2026-12-16.
- Colorazo: decided 2026-12-15 to give it its own repository and move the common parts of Silverazo into shared
  `azo-*` crates in this repository (Colorazo plan, phase 0). Colorazo is built in its own sessions; that phase 0
  changes this repository, so check for its commits before editing the same files.
- Dodge & Burn filter (user's idea, 2026-12-17): **built 2026-12-18**, released in 0.3.1. The maths is in
  `azo-core/src/filters/dodge_burn.rs` (shared with Colorazo); Silverazo has it as the section **Dodge & Burn**
  (pipeline step 4b, after Selective Tones): Burn, Dodge, Size, Threshold. The PhotoCraft
  plug-in has it as one slider (2026-12-18). Not yet: local-adjustment sliders. Sample: `samples/dodge_burn/compare.jpg`.
- **Light Shaping** (2026-12-18, from the user's original idea: landscapes dodged and burned as with many radial
  filters), released in 0.3.1: shared `azo-core/src/filters/light_shaping.rs`, Silverazo section after Dodge &
  Burn (Brighten, Darken, Area size, Follow edges, Protect highlights). Tile margins may
  now reach 100 % of `S` (was 25 %). Sample: `samples/light_shaping/bw_light_shaping.jpg`.
- **Strength** slider for Dodge & Burn and Light Shaping (2026-12-19, user's idea): fades the whole filter, default
  100 % so older photos and presets look the same. Released in 0.3.2.
- **Full-screen preview** (2026-12-19, user's idea): `F` / `F11`, View menu or ⛶ in the toolbar; `Esc` or `F` ends it.
  The photo is rendered from the full-size image (up to 64 MP) and shrunk to the screen, so it is sharper than the
  1600 px preview. Silverazo only so far. Released in 0.3.2.
