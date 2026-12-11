# Tuning notes and measurements

## Performance (pilot)

Measured 2026-12-10 on the user's PC (12 logical cores), release build, `argento-cli bench --megapixels 24 --runs 20`:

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

First visual check (samples/phase1_films_*.jpg): on low-saturation scenes several films (Pan 50/100/125, T-Grain)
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
- **Drag speed, 24 MP image, 12 threads** (`argento-cli bench`):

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
  `ARGENTO_DEBUG_UI=1` outline widgets under the pointer and show the pointer position in the toolbar.

## Phase 5 — Presets, history, snapshots

- **64 built-in presets.** The six extra "trending" looks (T1–T6) are now numbered 048–053 (Cinematic Matte, Clean
  Minimal, Deep Shadows, Analog Fade, Punchy Mono, Soft Glow). To keep exactly 64, six overlapping looks were dropped
  (Lith Print, Grainy Street, Gritty Urban, Silky Long Exposure, Matte Fade, Vintage Postcard).
  Category counts (a preset can be in more than one category): Classic 16, Landscape 5, Modern 16, Portrait 11,
  Street 7, Tinted 10, Trending 6, Vintage 18. Test: `category_counts_match_the_manual`.
- **Preset file** (`argento-core/src/presets/file.rs`): `{format:"argento-preset", version:1, id, name, categories,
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
  TIFF name (only TIFF is offered). Save All writes `<name>.tif` next to it (numbered `_ARG_2…` if taken).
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
- **Second launch:** `argento a.jpg b.tif` while Argento runs sends `open <absolute path>` lines plus `show`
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
- **Mock PhotoCraft tests** (`crates/argento-photocraft/tests/mock_photocraft.rs`) model the 0.24.5/0.24.6 behaviour,
  including the failure where a drop opens a tab. They run in CI (`.github/workflows/ci.yml`, Windows).
- **Real-PhotoCraft check:** `examples/link_check.rs` (not part of CI); results in `docs/photocraft-api-findings.md`.
- Settings carry over from one fetched image to the next (as for files); Cancel does not reset them.