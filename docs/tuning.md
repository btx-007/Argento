# Tuning notes and measurements

## Performance (pilot)

Measured 2026-12-10 on the user's PC (12 logical cores), release build, `silverazo-cli bench --megapixels 24 --runs 20`:

| What | Time |
|---|---|
| Source | 6000×4000 (24.0 MP), synthetic |
| Proxy creation (once per opened image) | 8 ms |
| **Proxy render** (1600×1067, pilot defaults: Red filter 100 %, contrast +40), incl. conversion to 8-bit display values | **median 20.6 ms** (min 17.7, max 22.3) — target ≤ 60 ms ✅ |
| Full-resolution render (24 MP) | 362 ms — target ≤ 3 s ✅ |

In the app, dragging Brightness/Contrast reuses the cached colour conversion, so it is faster than the numbers above.

## Formula deviations

None yet: the colour filter (§6.1), brightness and contrast (§6.3) are implemented exactly as written.
Interpretation choices:
- Contrast soft clip "only outside 0.05..0.95, blended": blend weight `b = max(1 − smooth(0, 0.05, y), smooth(0.95, 1, y))`,
  `L = clamp01(lerp(y, sigmoid_clip(y), b))`.
- Contrast pivot = mean L after brightness, computed on the proxy and reused for the full-resolution render.

## Phase 1 (2026-12-10)

Benchmark after Phase 1 (same machine, 12 threads, 24 MP synthetic): proxy render median 26.6 ms (target ≤ 60 ✅),
full render 427 ms. Real 12 MP photo (3023×4031) with preset 021: render 246 ms, 16-bit LZW TIFF save 1.4 s.

Interpretation choices:
- **Film curve vs. Levels & Curves (§5 step 5, §6.2):** selecting a film writes its curve into the Film Types RGB curve,
  so the pipeline applies *one* curve (levels first, then that curve). Applying a separate film curve as well would
  apply it twice.
- **Curve characters without numbers in §6.2:** "strong S, crushed blacks" (Push 1600) = strong S plus point (0.1, 0.02);
  "lifted greens glow" (Infrared) = (0.25, 0.2), (0.6, 0.7), with the glow coming from the +80 green sensitivity;
  "inverted-ish toe" (Medical Film) = (0, 0.06), (0.3, 0.16), (0.7, 0.78), (1, 0.96);
  "medium S, soft shoulder" (Cinema Pan) = (0.25, 0.19), (0.75, 0.80), (0.9, 0.89).
- **Sensitivity lobes:** hue difference wrapped to ±180° before `cos(1.5·Δ)`, so each lobe reaches ±60°; every hue is
  covered by at least one lobe (the widest gap, violet 285° → red 360°, is 75°).
- **Channel curves (step 11)** act on the sRGB-encoded values of the final RGB, like a curves dialog in an editor.
- **Defaults:** `Settings::default()` is now 000 Neutral (colour-filter strength 0, contrast 0) as in §4; the pilot
  look moved to `Settings::pilot()`. In the pilot app, double-clicking Strength/Contrast now resets to 0 (plan default).

First visual check (the Phase 1 film sheets): on low-saturation scenes several films (Pan 50/100/125, T-Grain)
look nearly identical; their differences are mostly grain, which arrives in Phase 3. Revisit after Phase 3.

## Phase 2 — Basic Adjustments, Selective Tones, Haze removal

### Benchmark (24 MP synthetic, 6000×4000, 12 threads, release build)
| Settings | Preview render (1600×1067 proxy, median of 15) | Full-resolution render |
|---|---|---|
| Pilot look (red filter + contrast 40) | 29.5 ms | 504 ms |
| Every tone tool on (film, all Basic groups, Selective Tones, haze 30) | 172 ms | 2.0 s |

Haze removal and the B&W conversion are cached in the preview worker, so dragging any other slider skips
them (≈ 70 ms of the 172 ms). Before the speed-ups below, the "every tool" case was 332 ms / 4.7 s.

### Interpretation notes (formulas are as written in §6.3–6.6 unless listed here)
- **Wide blurs** (σ ≥ 8 px) run on a copy reduced by ⌊σ/4⌋ with a corrected σ and are enlarged bilinearly
  (`blur::gaussian_blur`). Max difference from the exact blur in tests < 0.02; 2.6× faster at σ = 43 px.
  `gaussian_blur_exact` remains available.
- **Guided filter** with r ≥ 8 px uses the "fast guided filter" (coefficients on a ⌊r/4⌋-reduced copy, applied
  to the full-size guide, so edges stay sharp). ~4× faster; mean difference < 0.01 in tests.
- **Amplify whites/blacks** share one local mean μ (gaussian, 3 % of the short side).
- **Contrast pivot** is measured after the brightness group when Contrast *or* Soft contrast ≠ 0; it is shared
  by both and reused at full resolution (`RenderCtx`).
- **Haze**: the dark channel is refined by a guided filter with the luminance as guide, eps = 1e-3. The
  atmospheric light A is a single value (mean of the brightest 0.1 % of the dark channel), measured on the
  preview and reused at full resolution.
- **Fine structure** uses σ = 1.2 px at 1:1, scaled with the proxy (`RenderCtx::scale`). On a ~1600 px preview of
  a 24 MP image this is σ ≈ 0.3 px, about the smallest blur that still has an effect, so fine structure shows
  only weakly in the preview. Phase 4's 1:1 zoom view will render a full-resolution crop.
- **Hide global adjustments** sets every global value of that section to 0 (local deltas arrive in Phase 6).

## Phase 3 — Grain, toning, selective colorization hook, vignette, burn edges, borders

### Benchmark (24 MP synthetic, 6000×4000, 12 threads, release build)
| Settings | Preview render (1600×1067 proxy) | Full resolution |
|---|---|---|
| Pilot look | 22.8 ms | 390 ms |
| Every tone tool on | 199 ms | 2.36 s |
| Every tone tool + both grains, toning, vignette, burn edges, border | 326 ms | 2.94 s |

The full-resolution worst case meets the §6.13 target (≤ 3 s). The preview worst case is above the 60 ms drag target; the
GUI work in Phase 4 (render while dragging at a lower proxy size, caching the tone stage while only finishing sliders move)
is where that gets addressed.

### Interpretation notes
- **Grain noise** uses `noise::gaussian_fast` (sum of four 16-bit uniforms, unit variance) instead of Box–Muller: ~2×
  cheaper, visually identical for grain. The blur is a direct separable convolution with a ⌈3σ⌉ margin summed in fixed order,
  so tiles are bit-identical to a whole render (tested). Normalisation to unit std is analytic (1/Σk²).
- **Grain on the proxy** samples the full-resolution noise at each proxy pixel's position and scales σ by the proxy scale; for
  σ·scale < 0.3 px the grain is unblurred white noise at proxy resolution. The preview therefore shows the grain's strength
  and tonal distribution, but its texture is only true at 1:1.
- **Film-grain profiles** (size σ px, amplitude, hardness, clumping) in `presets/mod.rs` are first guesses, ordered by film
  speed. Clumping mixes a 2.2× coarser octave: `N = ((1−c)·N₁ + c·N₂)/√((1−c)² + c²)`.
- **Toning "re-normalise, clamp"**: the chroma term has zero luminance by construction, so instead of rescaling RGB the chroma is
  shortened just enough that every channel stays in 0..1. Luminance error < 1e-6 (test bound 1e-3). Hues are HSL(h, 1, 0.5)
  in sRGB, converted to linear.
- **Vignette / burn edges on toned RGB** change the luminance (sRGB-encoded L) and scale R, G, B by the ratio, so hue is kept.
  The two are fused into one pass (identical result; one sRGB round trip instead of two).
- **Burn edges** with size 0 use a hard step instead of `smooth(0, 0, ·)` (which would divide by zero).
- **Borders**: the perturbation noise is evaluated at the pixel's 2-D canvas position (in units of S) instead of a 1-D
  perimeter coordinate, so the edge is continuous around corners and independent of tiling/proxy size. Spread's "second faint
  layer" is drawn at 35 % · spread/100 opacity with its own noise. The inner line (types with `inner_line`) sits just beyond the
  maximum perturbation. Border noise is only evaluated near the frame. The 15 type designs are in `presets/borders.rs`.
- **Selective colorization** is implemented (`filters/selective_color.rs`) and called with a zero field until local adjustments
  provide the StC field in Phase 6.
- **Tiles**: `RenderCtx` now has `origin`, `canvas` and `seed`. Grain, vignette, burn edges and borders use canvas coordinates.
  The whole-image tone steps (pivot, blurs, haze) are not tile-aware; that is the wasm plug-in's concern in Phase 9.

## Phase 4 — Editor window (2026-12-10)

- **Blur radii follow the canvas, not the rendered piece.** Every blur-based tool (dynamic brightness,
  amplify, soft contrast, structure, haze) takes its radius from the short side of the *whole* image
  (`RenderCtx::canvas_short`). This makes a 1:1 region render (`pipeline::render_region`) match the same
  area of a whole-image render: exact for per-pixel tools, < 1/255 for blur tools (tested).
- **Region margin:** `tile_margin` = 2σ of the widest active blur, capped at 25 % of the short side, +4 px.
- **Whole-image measurements** (contrast pivot, haze light) are always taken on the 1600 px preview
  proxy and reused for 1:1 tiles, the loupe, and Save/Export, so all of them match the preview.
- **Adaptive preview:** while a slider is dragged the editor renders a 640 px proxy, then the 1600 px proxy
  250 ms after the last change. The worker caches the colour conversion and the toned image, so finishing
  sliders (grain, toning, vignette, edges, borders) only re-run the finishing pass.
- **Drag speed, 24 MP image, 12 threads** (`silverazo-cli bench`):

  | Settings | Film/colour slider | Other sliders |
  |---|---|---|
  | pilot look | 203 fps | 598 fps |
  | every tone tool on | 19 fps | 41 fps |
  | every tool + finishing | 15 fps | 25 fps |

  An 800 px drag proxy gave only 11–14 fps in the two worst cases, so it was reduced to 640 px.
- **Zone overlay:** zone *z* covers display values L with ⌊L·11/256⌋ = z (11 equal bands, 0 … X).
- **Clipping overlay:** display value 0 (blue) and 255 (red) of the 8-bit preview.
- **Icons:** the built-in font lacks some symbols; the system symbol font (Segoe UI Symbol on Windows)
  is added as a fallback.
- **Testing note:** the screen-control tool used for checks sometimes keeps mouse input from reaching
  the right part of the screen. Slider clicks, double-click reset and arrow keys are therefore covered by
  tests that send events through egui itself (`widgets::tests`). Debug builds started with
  `SILVERAZO_DEBUG_UI=1` outline widgets under the pointer and show the pointer position in the toolbar.

## Phase 5 — Presets, history, snapshots

- **64 built-in presets.** The six extra "trending" looks (T1–T6) are now numbered 048–053 (Cinematic Matte, Clean
  Minimal, Deep Shadows, Analog Fade, Punchy Mono, Soft Glow). To keep exactly 64, six overlapping looks were dropped
  (Lith Print, Grainy Street, Gritty Urban, Silky Long Exposure, Matte Fade, Vintage Postcard).
  Category counts (a preset can be in more than one category): Classic 16, Landscape 5, Modern 16, Portrait 11,
  Street 7, Tinted 10, Trending 6, Vintage 18. Test: `category_counts_match_the_manual`.
- **Preset file** (`silverazo-core/src/presets/file.rs`): `{format:"silverazo-preset", version:1, id, name, categories,
  include_local, settings}`. Import assigns a new id and puts the preset in "Imported". Files with another format tag
  or a newer version are refused with a message.
- **Library** (`library.json` next to `prefs.json`): custom/imported presets, personal categories, favourites,
  hidden categories, 20 recently used presets, 15 Last Edits (date + time, newest first, duplicates collapsed).
  Written through a temporary file so a crash can't corrupt it.
- **Name rules in Save Preset:** case-insensitive. A built-in preset's name, with or without its number
  ("Dark Sky", "021 Dark Sky"), is refused (red). A custom preset with the same name is updated (yellow).
  Imported presets never match, so saving with an imported preset's name creates a new custom one.
- **History:** at most 500 steps. Beyond that the oldest edit (not "Open") is dropped. Committing settings equal to
  the current step adds nothing.
- **Snapshots:** live only while the image is open. Applying one adds a step in a "Snapshot" group.
  Update and delete ask inline (Yes / No).
- **Thumbnails:** 160 px proxy made from the 1600 px preview proxy. They render in a FIFO queue after all other
  render jobs. They are cached per image and per settings fingerprint (a hash of the settings JSON), so a look
  thumbnail is re-rendered when the settings it builds on change. Only visible thumbnails are requested.
- **History "before" selector:** a toolbar dropdown, shown in Split / Side by side
  (the manual has it on the left edge of the view). The 1:1 detail tile uses the same step for its before side.
- **Left panel deviations:** the "Make a copy to…" submenu has no search field yet. Category tiles show a lock on
  built-in categories. The preset ⋯ menu holds rename / update / export / delete instead of separate hover buttons.
- **Floating scroll bar:** the left panel keeps a strip on its right edge free. Buttons placed there sat under
  egui's floating scroll bar, and a click jumped the list instead (found while testing the look arrows).
- **Toolbar** wraps onto a second row in narrow windows.
## Phase 6 — Local adjustments

- **Where they live:** `Settings.local` (`LocalAdjustments { present, enabled, list }`). Each `LocalAdj` has a
  `shape` (Point / Line / Polygon / Luminosity / Color / Imported), 11 slider values, Lm, Chr, opacity, picker,
  invert, neutral flag and link group. Ranges are in `settings.rs` (`POINT_SIZE_RANGE`, `SELECTIVITY_RANGE`, …).
  Positions are fractions of the image, so proxy, tiles and full resolution agree.
- **Control point size** = radius in % of the short image side (1–100, default 15).
- **Lm / Chr** use the §7.2 formula exactly: `σ = 4 + 56·Lm` (Lab units). A higher value means a *wider*
  colour match, so a lower value is more selective.
- **Colour similarity** compares each pixel's Lab to the reference colour. The reference is the 3×3 mean at the
  picker (or the dot) and is measured once on the proxy. It is stored in `RenderCtx.local_refs`, so the 1:1 tiles
  and the export use the same reference.
- **Luminosity mask** works on the *original* image's luminance (sRGB-encoded luma), not on the B&W result, so
  the mask does not move while you change sliders. The **colour mask** uses the original's HSV hue,
  × `smooth(0.05, 0.2, S)`.
- **Locals apply independently of the Basic Adjustments / Selective Tones sections:** a local Br works even when
  the Basic Adjustments section is closed. The global part counts only when the section is active and its eye is
  open (hide global).
- **Selective colorization** makes the output RGB only where an adjustment uses StC.
- **Tile margin** also counts local Str / AW / AB and polygon feather (2σ).
- **Imported masks:** the file's luminance (white = full effect), stored downscaled to 1024 px (long edge) as
  base64 inside the settings, shared between History steps (no copies).
- **Presets:** `apply_preset(preset, include_local, current)`. A preset saved with "include local adjustments"
  restores its adjustments. Built-in presets and presets saved without them keep the image's current
  adjustments (also for the hover preview).
- **Section reset:** ⟲ on Basic Adjustments or Selective Tones also deletes local adjustments; Alt+⟲ keeps them.
  ⟲ on Local Adjustments deletes all of them.
- **UI deviations:**
  - Ellipse handles both stretch and rotate (the handle follows the pointer); there is no separate rotate-cursor
    zone.
  - Rubber-band linking is Ctrl + drag on an empty spot, because a plain drag pans the view.
  - Rename by double-click works on any row.
  - Range masks are added straight from the menu (centred at mid-grey / red); a click on the image then re-centres
    the selected one on the tone or hue under the pointer.
  - Overlay colour is not saved between sessions.
  - AI tools are listed but disabled (Phase 11).
- **On-image sliders:** Size (points), Br, Ct, Str by default; ⏷ shows all, plus Lm / Chr / Df / Fe. They edit
  the same values as the panel. Test: `on_image_and_panel_sliders_stay_in_sync`.
## Phase 7 — Files & standalone workflow

- **Save and edit later file layout:** first TIFF directory = the processed image (what every other program
  shows, with the ICC profile); second directory = the original pixels at their own bit depth, plus private tag
  65000 (ASCII) with the `Settings` JSON. Non-ASCII characters in the JSON are written as `\uXXXX` escapes. The
  tag is read without the TIFF reader's 1 MiB tag limit, because imported masks can be larger.
- **The checkbox works for every image opened from a file**, not only TIFFs. With a JPEG/PNG, Save asks for a
  TIFF name (only TIFF is offered). Save All writes `<name>.tif` next to it (numbered `_SLZ_2…` if taken).
  The checkbox is remembered per open image.
- **Opening an edit-later TIFF asks "Continue editing?"** Continue: the original comes back with the saved
  settings (first History step) and the checkbox ticked, and Save writes back to the same TIFF. "Open the result"
  opens the processed image like any other file. A broken settings tag just opens the file normally.
- **Save closes the image after it was written** (§10). A failed save keeps it open and shows the error.
- **Several images:** every opened file (Open dialog, Open Recent, drag and drop, command line, second launch)
  is added next to the open images; nothing is replaced (user's choice, 2026-12-11; the spec said "single
  file replaces"). A PhotoCraft fetch or clipboard paste still replaces the current image. The strip at the bottom of the view switches between them; each image
  keeps its own settings, History, snapshots and local adjustments. With several images the bottom button
  becomes "Save all". Images that were never shown display their colour original in the strip until shown.
- **Second launch:** `silverazo a.jpg b.tif` while Silverazo runs sends `open <absolute path>` lines plus `show`
  to the running one (instance port) and exits. Forwarded files are added like any other open.
- **Unsupported files:** 32-bit float files are refused with a message; CMYK/Lab TIFFs fail in the decoder and
  get the same explanation. CMYK JPEGs are converted to RGB by the decoder and do open.
- **Not done:** EXIF inside TIFF (encoder limitation, see io docs); tagging sRGB when a file has no ICC profile;
  file associations (installer, Phase 10).
## Phase 8 — PhotoCraft link

- **Tray ("Keep running in the notification area"):** Windows only. Closing the window hides it (Win32 `SW_HIDE`);
  the icon's menu has Show, Edit current PhotoCraft image (Ctrl+Alt+A), Quit; a left click shows the window. A hidden
  window gets no paint events, so the hotkey, the tray menu and a second launch call `tray::reveal()` before they
  send their message. With the tray on, Apply/Cancel in linked mode hide the window instead of minimising it.
  Turning the option on or off takes effect when Preferences are saved (no restart).
- **Window icon:** the same mark as the tray icon (half light, half dark disc), drawn in code (`tray::icon_rgba`).
- **Mock PhotoCraft tests** (`crates/azo-link/tests/mock_photocraft.rs`) model the 0.24.5/0.24.6 behaviour,
  including the failure where a drop opens a tab. They run in CI (`.github/workflows/ci.yml`, Windows).
- **Real-PhotoCraft check:** `examples/link_check.rs` (not part of CI); results in `docs/photocraft-api-findings.md`.
- Settings carry over from one fetched image to the next (as for files); Cancel does not reset them.
## Phase 9 — WASM filter plug-in (2026-12-11)

Measured on PhotoCraft 0.24.6 (headless `photocraft-cli`), 12 cores, a 6230×4153 photo.

- **Lite pipeline** (`silverazo-core/src/lite.rs`), shared by the plug-in and `silverazo-cli lite`: the chosen look,
  plus brightness / contrast / structure / vignette sliders *added* to the look's values (clamped to their ranges),
  plus colour filter / grain / toning choices. Haze removal and dynamic brightness are switched off (they need the
  whole image); local adjustments are ignored. The contrast pivot is fixed at 0.5 (§11.4).
- **Choices instead of the spec's bool:** `grain` is "Off" or a grain profile, `color_filter` and `toning` start with
  "Look" (keep what the look has). `toning` lists the toning presets without "Neutral" (that is the same as "None").
- **Strength** = opacity of the result over the original (100 = full result), exact at 0 and 100.
- **Input encoding:** PhotoCraft hands the plug-in the *stored* values at every bit depth, 32-bit included
  (#808040 → 0.50196), so they are treated as sRGB-encoded everywhere.
- **Tile border (overlap) 64 px**, as the spec says. PhotoCraft allows up to 256, but its tiles are 1024×256, so a
  256 px border meant computing 4.5× the pixels (26 MP, look 027: 27.6 s at 256 against 14 s at 64).
- **Blur cap:** all blurs together (structure, soft contrast, amplify) must reach at most `overlap − 2` px, so a
  tile sees everything it needs and tiles match a whole render exactly. Where the look's radii are larger (big
  images), one common cap on σ is found by bisection (`lite::blur_cap`). On a 24 MP photo soft contrast and
  amplify are therefore smaller-radius than in the desktop app; structure is unaffected up to ~1600 px short side.
  `silverazo-cli lite` applies the same cap, so it shows exactly what the plug-in produces.
- **Plug-in links std** (feature `std-math` of silverazo-core) instead of the spec's `no_std` + own allocator: on stable
  Rust, `core` has no `f32::sqrt` and libm's software sqrt/floor cost ~10× the wasm instruction. The module still
  has an empty import section (tested). Allocation uses std's allocator; `pc_alloc` aligns to 16 bytes.
- **Speed work** (instructions per pixel, wasmi, the interpreter PhotoCraft uses):
  - Tables generated in `build.rs` (f64): sRGB decode/encode, cos/sin in quarter degrees, tanh. Errors < 1e-5.
  - `tables::PowFixed`: `x^p` for a fixed `p` from a 2-factor table (relative error < 3e-6), used by vignette,
    levels, brightness (constant field) and tonality protection.
  - B&W conversion: separate loops for plain luminance / colour filter / sensitivity (the combined loop paid for
    the sensitivity maths even when it was off), and the sensitivity sum tabulated by hue (quarter degrees).
  - Grain convolution without bounds checks.
  - Result: neutral 3439 → 530, mean of all 64 looks 2066, slowest (014 Push Process N+2) 4226.
- **Times in PhotoCraft** (26 MP, 12 cores): 000 Neutral 3 s, 027 14 s, 018 16 s, 038 20 s, 013/014 26–33 s.
  PhotoCraft stops a plug-in after 60 s, so on slower machines or much bigger images the grainy looks can fail
  with "plug-in exceeded its time budget"; the desktop editor has no such limit. Grain is the main remaining cost
  (a true Gaussian over `3σ`, kept for tile-exact results).
- **Tests:** `plugins/silverazo-filter/tests/wasm_module.rs` builds the module, checks the empty import section and
  the ABI exports, reads the manifest from the module, renders 1300×600 in PhotoCraft-sized tiles in wasmi and
  compares with `lite::render_tile` on the whole image (looks 027, 018, 014: max difference 0/255), checks the
  instruction budget and a 6,000 per pixel speed guard. `profile_cost` (ignored) prints the cost of every look.
## Phase 10 — Packaging (2026-12-11)

- **Windows MSI, per user** (user's choice): `%LOCALAPPDATA%\Programs\Silverazo`, no administrator prompt. Start
  menu: Silverazo, PhotoCraft (Silverazo linked), Silverazo User Guide. Built with **WiX 3 directly** (candle/light in
  `scripts/package-windows.ps1`) instead of `cargo-wix`: cargo-wix only wraps the same two tools, and the
  per-user layout, the extra files and the custom "Open with" keys need a hand-written `.wxs` anyway.
- **File types: "Open with" only** (user's choice): ProgID `Silverazo.Image` listed under `OpenWithProgids` of
  .jpg/.jpeg/.png/.tif/.tiff, plus `Applications\silverazo.exe\SupportedTypes`. The types' defaults are never touched.
- **PhotoCraft plug-in:** installed to `<install dir>\plugins`. The installer does not change PhotoCraft's settings;
  the user guide explains the Additional Plug-ins Folder (PhotoCraft's own Install Plug-in lasts one session).
- **Icons** are generated from the tray icon drawing (`tray::icon_rgba`) by the test
  `packaging_icons_are_current` (`SILVERAZO_WRITE_ICONS=1` rewrites `packaging/icons`).
- **macOS / Linux** packages are built only on GitHub's runners (user's choice); nobody has run them.
  macOS: unsigned `Silverazo.app` (Gatekeeper will warn). Linux: tar.gz with `install.sh` into `~/.local`.
- **User guide:** `docs/user-guide.src.html` + `docs/guide-img/` → one self-contained `docs/user-guide.html`
  (pictures as data URIs), because the installers ship that single file next to the program.- **Acceptance (2026-12-11, this PC, not a fresh machine — none available):** the MSI from the Package workflow
  (run 48872666864, 7.5 MB) installed per user without a prompt (`msiexec /i … /qb`). Files, the three
  Start-menu shortcuts and the plug-in were in place. "PhotoCraft (Silverazo linked)" started PhotoCraft with
  `--new-instance --control …` and the installed `silverazo.exe --linked`. In PhotoCraft: open keyboard_500px.jpg,
  Ctrl+Alt+A → image in Silverazo; look 002, Ctrl+S (Apply) → layer "Silverazo B&W" above Background; one undo
  removed it. First CI run failed: WiX `ARPNOMODIFY` already set by WixUI_Minimal, winit without x11/wayland on
  Linux (eframe default features off), cargo-bundle has no `osx_minimum_system_version`.
## Phase 11 — AI masks (2026-12-11)

- **User decisions:** AI masks first; GPU pipeline only if the editor feels slow. Models are **downloaded on first use**
  (after a dialog), not shipped: installer stays ~8 MB.
- **Engine:** `candle` (pure Rust, CPU) instead of ONNX Runtime (BUILD_PLAN §11 suggested `ort`). Reason: `ort` needs
  the native ONNX Runtime library per platform (extra DLL/dylib to ship or download, more CI work); candle has both
  models built in and compiles the same everywhere.
- **Models (pinned revision + SHA-256, `silverazo_ai::models`):**
  MobileSAM `mobile_sam-tiny-vitt.safetensors` (40.6 MB, Apache-2.0) for Object and Area Selection;
  Depth Anything V2 Small `depth_anything_v2_vits.safetensors` (99.2 MB, Apache-2.0). Stored in
  `%APPDATA%\silverazo\Silverazo\data\models`.
- **Object vs Area:** same model and clicks. With one click SAM returns three candidates (part / object /
  surroundings): Object keeps the most confident, Area the largest. More clicks: one mask from all of them;
  Alt-click = "not this" point. (The manual PDF could not be read as text; this behaviour is our own design.)
- **Alt:** on the first click it makes a neutral (protecting) adjustment, as for every tool (§7.1); on later clicks
  it removes a part. Depth Mask: Alt is not used.
- **Storage:** masks and the depth map are stored in the settings as 8-bit images, long edge 1024
  (`AI_MASK_LONG_EDGE`), like imported masks, so the engine, Save-and-edit-later and the CLI never run a model.
  An AI selection keeps its clicks (`prompts`) and the clicks its mask was made from (`made_from`); the app
  recomputes while they differ, and writes results into every History step with the same clicks.
- **Depth:** model output normalised per image to 0 (far) .. 1 (near); trapezoid like the luminosity mask, default
  `[0.45, 0.65, 1, 1]` (near half), click = centre ±0.1/±0.2. DINOv2 in candle wants a classifier head the depth
  file lacks; a zero head is added at load (never used).
- **Speed (this PC, CPU):** depth 1.6 s, image encoding 2.6 s once per photo, each click ≈0.2 s; dog photo
  end to end (object + depth) 4.0 s. Feather: σ = Fe · 5 % of the short side, as for polygons.
- **Not done yet:** a manual click-through in the real window (mouse input didn't reach the test window this
  session; the clicks are covered by the headless UI test `ai_tool_clicks_start_and_refine_a_selection` and the
  pipeline by `end_to_end_on_a_photo`, ignored by default as it needs the models).

## Dodge & Burn (shared with Colorazo, 2026-12-18)

The user described the idea; there is no formula in a plan, so every constant here is a first choice
(`azo-core/src/filters/dodge_burn.rs`):

- Surroundings: gaussian of σ = Size % of the short side (default 1 %). Spots much larger than σ count as
  surroundings and are left alone.
- Threshold 100 % = an `L` difference of 0.15; the gate rises over the next 0.03 (smooth step). Default 20 %.
- Strength 100 % multiplies the spot's difference to its surroundings by 3.5 (gain 2.5). Burn and dodge are
  exponential (`L·exp(…)` and `1 − (1 − L)·exp(…)`), so they never clip; the divisor floor 0.05 keeps deep
  shadows and bright highlights calm.
- The first version blurred the change itself (σ/4) for soft edges, which made small dark spots smudgy; now only
  the selection is blurred and the detail inside stays sharp.

## Light Shaping (shared with Colorazo, 2026-12-18)

First choices, tuned by eye on a foggy forest and a woodpile photo (`azo-core/src/filters/light_shaping.rs`):

- Light map σ = Area size % of `S` (default 5 %), wide surroundings 3σ. The difference is softly limited at 0.2
  (`tanh`) so busy tree tops do not turn blotchy.
- Strength 100 % = gain 3; default 60 %. The shift is computed on the light map and added to every pixel, so
  texture keeps its contrast (a first version scaled each pixel and flattened texture by about 30 %).
- Follow edges: guided filter with `L` as guide, r = σ/2, eps 0.01, mixed in by the slider (default 50 %).
- Protect highlights: brightening fades out from `L` 0.7 to 1.0 (default 30 %).
- Exact blurs and guided filter (no downsampling), so tiles match; ~0.2 s for 3 MP, ~0.3 s for 9 MP.
- Tile margin cap raised from 25 % to 100 % of `S`, because the filter reaches 9 × its area size.

## Overall Strength of Dodge & Burn and Light Shaping (2026-12-19)

- Each section has a **Strength** slider (0–100 %, default 100) that fades linearly in tone `L` between the image
  without and with the filter. Colorazo needs none: its stack has Opacity for every filter. The shared filters and
  the PhotoCraft plug-in are unchanged.

## Plug-in: Dodge & Burn slider, no Light Shaping (2026-12-18)

- The PhotoCraft plug-in has a **Dodge & Burn** slider (0–100, default 0 = off). It sets burn = dodge = the slider;
  size and threshold stay at their defaults. Its two blurs (σ, then σ/4) count in the tile-border blur cap, so on
  large photos it only finds much finer spots than the editor and looks weaker. On a 16 MP photo at 70: spots
  under a third of the size, mean change 6.6 levels instead of 9.9. The user chose to leave it so (2026-12-19).
- Cost in the wasm plug-in (512 × 256 test picture): neutral 521 → 1,718 instructions per pixel (B&W works on one channel), well inside the speed guard. A test (`dodge_burn_slider_cost`) keeps the extra cost under 3,000.
- **Light Shaping is left out of the plug-in.** Its reach is 9 × its size (45 % of the short side at the default),
  far beyond PhotoCraft's tile border (at most 256 px, 64 px used); capped to fit, it would be a different,
  much smaller effect.
