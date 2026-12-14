# Pilot lessons: what BUILD_PLAN.md should change

Findings from building and testing the pilot (2026-12-10). Apply them to BUILD_PLAN when Phase 1 starts.

## PhotoCraft link (§1, §11)
- **Version:** the user's PhotoCraft auto-updates (0.24.3 → 0.24.4 → 0.24.5 during the pilot) and installs to
  `C:\Program Files\ArtCraft\PhotoCraft\photocraft.exe`. Rerun the Phase 0 probe (`cargo run -p silverazo-photocraft --example probe`)
  after updates, and don't pin facts to 0.24.3.
- **Auth:** plain `auth {token}` works. The challenge/HMAC login is not needed.
- **`app.exportLayer`, `app.place` and `app.replaceContents` do not exist.** Fetch = `app.save {path}` (flattened copy; the document keeps its path).
  Return = simulated drag and drop (`ui.drop`, hover first, then drop). §1/§11.2 must describe this route, not the guessed commands.
- The drop only becomes a layer when **the real mouse pointer is over PhotoCraft's canvas** and PhotoCraft is not minimised.
  The client calls `ui.focus`, waits for the canvas, then briefly moves the pointer there (Windows only). Linux/macOS need their own equivalent, or the clipboard fallback.
- The result arrives as a **Smart Object** layer ("Place Embedded"), not a pixel layer, and PhotoCraft enters place/transform mode
  (the user presses Done). One undo removes it. The layer name comes from the file name (`Silverazo B&W.tif`).
- If a drop opens a new tab instead, the client closes it and falls back to the clipboard. Any non-"link" failure falls back to the clipboard.
- `--new-instance` is required, so the linked PhotoCraft runs beside the user's normal one. A busy port means PhotoCraft exits with code 2, and the launcher retries the next ports.
- Not yet verified: 16-bit documents (automation can't switch a doc to 16-bit), very large images, and display scaling other than 200 %.

## Build environment (§0, §2)
- Windows needs the **MSVC toolchain + Visual Studio Build Tools** (C++ workload). The GNU toolchain was blocked by Windows.
- **Smart App Control** blocks freshly built build-script executables and must be off. Note this in the setup section.
- **Git is not installed**, so the "commit after each task" rule (AGENTS.md 10) could not be followed. Install Git before Phase 1, or drop the rule.
- egui/eframe is now 0.38. Its API differs from older examples (`App::ui`, `Panel::top(..).show(ui, ..)`, `MenuBar`, `DroppedFile::path()`).
- PowerShell 5.1 treats cargo's stderr progress as errors under `ErrorActionPreference=Stop`. Scripts must check exit codes instead.

## Engine and GUI
- Speed is fine: on a 24 MP image with 12 threads, building the proxy takes 8 ms, a proxy render 21 ms (target ≤ 60 ms), and a full render 0.36 s.
  Keep the background render thread + generation counter + cached colour conversion design.
- The contrast pivot must be computed once on the proxy and reused for the full render, or preview and export differ slightly.
  Keep `RenderCtx` in the core API.
- egui sliders don't sense double-clicks. The reset uses hover + pointer double-click instead (`widgets.rs`).
- Default look for the pilot: Red filter 100 %, Contrast 40 %. In the full app, the defaults belong to preset 000 (§8.1), not `Settings::default()`.
- After Apply, Silverazo minimises itself so the user sees the result in PhotoCraft.
- EXIF/ICC copying in `silverazo-io` is still a TODO (needed for §10).
