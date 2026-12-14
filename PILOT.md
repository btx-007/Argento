# PILOT.md — first build step: "Silverazo Pilot" (high-contrast B&W)

**Do this before anything else in BUILD_PLAN.md.** The pilot is the first slice of the real Silverazo project, not a throwaway.
It uses the same workspace, crate names and code that the full plan expects (BUILD_PLAN §2). When the pilot is done,
continue with the full plan and extend this code. Don't rewrite it.

Goal: check, cheaply and early, the three biggest risks:
1. Can we fetch an image from PhotoCraft 0.24.3 and send it back? (control channel)
2. Does the live preview in a Rust/egui window feel instant while dragging sliders?
3. Does build → run → install work on the user's computer?

---

## 1. Scope

### In
- **Engine (`silverazo-core`):** image types + sRGB conversion (BUILD_PLAN §3), B&W conversion with **colour filter** (§6.1, sensitivity sliders fixed at 0),
  **brightness** and **contrast** (§6.3 formulas: brightness `L = L^(2^(−0.9·t))`; contrast around pivot `p` = mean L, with the soft clip).
  Use the parameter-field type `Field { global, delta: Option<..> }` (§5) even though the pilot only uses `global`, so local adjustments can be added later without refactoring.
- **Settings for the pilot** (put them in `settings.rs`, in the same struct the full plan will extend):

  | Param | Range | Default |
  |---|---|---|
  | color_filter preset | Neutral, Red, Orange, Yellow, Green, Blue | **Red** |
  | color_filter strength | 0..200 % | 100 (Neutral = 0) |
  | brightness | −100..100 % | 0 |
  | contrast | −100..100 % | **+40** (the pilot is "high contrast" by default) |

  Preset hues: Red 0°, Orange 30°, Yellow 60°, Green 120°, Blue 225° (§6.1).
- **CLI (`silverazo-cli`):** `silverazo-cli apply --in a.jpg --out b.tif --filter red --contrast 40 --brightness 0`.
- **IO (`silverazo-io`):** open JPEG, PNG, TIFF 8/16-bit; save TIFF (8/16, LZW) and JPEG (quality 90). Keep EXIF/ICC if easy; otherwise note it as a TODO.
- **GUI (`silverazo-app`, eframe/egui), one window:**
  - Image view: fit to window; mouse wheel zoom; drag to pan; **hold P** (or press-and-hold the Compare button) to show the original.
  - Right panel: colour filter as 6 buttons (with a coloured dot each) + a Strength slider; Brightness slider; Contrast slider.
  - Slider behaviour: value shown in %, double-click resets to default, Up/Down ±1, Shift ±10.
  - **Live preview:** render on a background thread on a proxy (long edge ≤ 1600 px); drop stale renders (generation counter); full-resolution render only on Save/Apply.
  - Bottom bar: **Cancel**, **Apply** (linked mode) or **Save / Save As** (standalone).
  - Menu: File › Open, Save, Save As, Quit; PhotoCraft › Start linked PhotoCraft, Fetch current image (Ctrl+Alt+A), Paste from clipboard.
  - Drag and drop an image file into the window to open it.
- **PhotoCraft link:**
  - Phase 0 probe exactly as BUILD_PLAN §11.1 → write `docs/photocraft-api-findings.md`.
  - Minimal client (§11.2): connect, authenticate, fetch the active image, send back as a new layer named "Silverazo B&W".
  - Launcher `silverazo-launch` (§11.3) that starts PhotoCraft with the control flags + Silverazo. A system tray icon is optional in the pilot. A **global hotkey Ctrl+Alt+A** is required.
  - Fallback if the probe shows fetch/return commands are missing: **clipboard** (Copy in PhotoCraft → "Paste from clipboard" in Silverazo; Apply copies the result to the clipboard and shows "Press Ctrl+V in PhotoCraft").

### Out (later, from BUILD_PLAN)
Presets, left panel, history/snapshots, other filters (grain, toning, vignette…), local adjustments, preferences window,
loupe/histogram, WASM filter plug-in, installer. Leave clean extension points; don't stub UI for them.

---

## 2. Steps

1. **Setup:** Cargo workspace with only these crates: `silverazo-core`, `silverazo-io`, `silverazo-cli`, `silverazo-app`, `silverazo-photocraft`, `silverazo-launch`.
   Add `scripts/check` (fmt + clippy -D warnings + test). Initialise git; commit after each step.
2. **Probe (on the user's machine, PhotoCraft 0.24.3 installed):** run the probe, then show the user the findings in plain language:
   which way of fetching and returning works. Ask the user to confirm before installing or changing anything in PhotoCraft.
3. **Engine + CLI + tests** (section 3 below). Render `samples/` for the user: one colourful test photo (landscape with sky + foliage, or the user's own image)
   in Neutral/Red/Orange/Yellow/Green/Blue at contrast 40, combined into one contact sheet `samples/pilot_filters.jpg`.
   **Show it to the user and ask whether the look is right** before building the GUI.
4. **GUI** with live preview, standalone open/save.
5. **PhotoCraft link** + launcher + hotkey (or the clipboard fallback).
6. **Build release binaries** for the user's OS, put them in `dist/`, and write `docs/pilot-howto.md`: a 10-line guide for a non-developer (how to start, fetch, edit, apply).

---

## 3. Acceptance checks (all must pass)

Automated (`cargo test`):
- Neutral filter, brightness 0, contrast 0 → `L == srgb(luma709(linear RGB))` within 1e-6.
- Red filter: a pure red patch gets brighter and a cyan patch darker than with Neutral; Blue filter does the opposite.
- Brightness +50 raises mean L; contrast +50 raises the standard deviation of L; all-black and all-white images stay finite (no NaN).
- 16-bit TIFF round trip changes no value by more than 1 LSB.
- Proxy render of a 24 MP image at the pilot settings takes ≤ 60 ms (release build, record actual number in `docs/tuning.md`).

Manual (with the user):
- Dragging Contrast or Brightness updates the image **continuously while dragging**, not only on release.
- Holding P shows the original; releasing returns to the edit.
- Open → edit → Save As TIFF and JPEG works; the file opens correctly in PhotoCraft.
- **Linked round trip:** start via `silverazo-launch`, open a photo in PhotoCraft, press Ctrl+Alt+A → the photo appears in Silverazo in ≤ 3 s →
  adjust → Apply → a new layer "Silverazo B&W" appears above the active layer in PhotoCraft, and one Undo in PhotoCraft removes it. Cancel changes nothing.
  (If only the clipboard fallback is possible: copy → paste → edit → Apply → Ctrl+V in PhotoCraft works.)

## 4. Report back
At the end, give the user a short plain-language summary: what works, what doesn't, the measured preview speed,
which PhotoCraft route is used (control channel or clipboard), and any change needed in BUILD_PLAN.md because of what the pilot showed.
Record those plan changes in `docs/pilot-lessons.md`, then continue with BUILD_PLAN.md Phase 1 (skipping what the pilot already finished).
