# BUILD PLAN — "Silverazo": a Silver-Efex-style B&W editor in Rust + PhotoCraft link

Target executor: **OpenCode** (model: DeepSeek, possibly DeepSeek-Flash).
Source of the feature list: *Nik Collection 9 User Guide* (Silver Efex chapter pp. 385–403 and the
"Shared interface and tools" chapter pp. 25–137, plus "Standalone mode" / "Non-destructive workflow" pp. 174–182).
Every feature in those pages is listed here; items we deliberately defer are marked **[DEFERRED]**.

> Naming: this is a clean-room re-implementation. Do **not** use the names "Nik", "DxO", "Silver Efex",
> "U Point", "ClearView" or real film brand names anywhere in the UI, file names or assets. The product is
> called **Silverazo**, the executable `silverazo(.exe)`. Internal code may mention the original only in comments
> that cite the manual page.

---

## 0. Read this first (rules for the coding agent)

1. Work **phase by phase** (section 12). Do not start a phase before the previous phase's acceptance checks pass.
2. After every task: `cargo fmt --all`, `cargo clippy --workspace -- -D warnings`, `cargo test --workspace`. Fix all failures before moving on.
3. Never invent PhotoCraft commands. Phase 0 probes the real API and writes `docs/photocraft-api-findings.md`; later phases must use only what that file confirms.
4. All image math lives in `silverazo-core`. The GUI and the plugin never do their own pixel math.
5. Every numeric parameter has its range and default in **one** place: `silverazo-core/src/settings.rs` (section 4). The GUI reads ranges from there.
6. Keep functions small; each filter is one module with a `pub fn apply(...)` and its own unit tests.
7. When the plan gives a formula, implement exactly that formula first. Tune constants only in a later commit, with a note in `docs/tuning.md`.
8. Commit after each finished task with a message `phase N: <task>`.

---

## 1. The key constraint and the resulting architecture

**A PhotoCraft plug-in cannot start an external program.** PhotoCraft (storytold/photocraft) plug-ins are
WebAssembly modules with *no imports and no WASI*: no files, no processes, no network. They only receive
pixel bands in `pc_filter(...)`. (docs/plugins.md, ABI v1.) "Command" plug-ins were proposed in PR #15647, but that PR was
closed unmerged. Even there, file and process access stayed blocked.

What *does* exist: the running PhotoCraft desktop app can expose an authenticated **JSON-lines control
channel** on `127.0.0.1` when started with:

```
photocraft --control <port> --control-token-file <file> \
           --automation-read-root <dir> --automation-write-root <dir>
```

Commands run through `engine.execute` (the same command ids as the menus). File access is limited to the read and write roots.

So the system is built from **three deliverables**:

| # | Deliverable | What it does |
|---|---|---|
| A | `silverazo.exe` (desktop app, Rust + egui) | The full Silver-Efex-style editor. Works standalone (open/save TIFF/JPEG/PNG) **and** linked to PhotoCraft. |
| B | PhotoCraft link (inside `silverazo.exe` + launcher) | Starts PhotoCraft with the control channel on, pulls the active document/layer into Silverazo and places the result back as a new layer. Global hotkey `Ctrl+Alt+A` = "edit current PhotoCraft image in Silverazo". |
| C | `silverazo_filter.wasm` (PhotoCraft filter plug-in) | Appears under **Filter › Plug-ins › Silverazo B&W**. It applies any of the 64 built-in looks with a few sliders **inside** PhotoCraft, using the same `silverazo-core` engine compiled to wasm. It cannot open the app. |

User-visible flow ("the plugin calls the exe"):
1. User starts **"PhotoCraft (Silverazo linked)"** shortcut (created by the installer = launcher `silverazo-launch`), or presses *PhotoCraft › Start linked PhotoCraft* in Silverazo.
2. In PhotoCraft, user presses **Ctrl+Alt+A** (global hotkey owned by Silverazo, running in the tray) → Silverazo fetches the active document and opens it.
3. User edits with live preview → clicks **Apply** → result placed into PhotoCraft as a new layer "Silverazo B&W" above the active layer; Silverazo window hides back to tray.
4. **Cancel** → nothing changes in PhotoCraft.

Fallbacks if Phase 0 shows a command is missing in the user's PhotoCraft 0.24.3:
- *Fetch fallback:* user does Select All + Copy in PhotoCraft; Silverazo button **"Paste from clipboard"** (crate `arboard`).
- *Return fallback:* Silverazo copies the result to the clipboard (`Apply` → "Copied – press Ctrl+V in PhotoCraft"), or opens it as a new document via `app.open`.

---

## 2. Workspace layout

```
silverazo/
├─ Cargo.toml                 # [workspace], resolver = "2"
├─ AGENTS.md                  # short rules (copy of section 0)
├─ BUILD_PLAN.md              # this file
├─ docs/
│  ├─ photocraft-api-findings.md   # written in phase 0
│  └─ tuning.md
├─ crates/
│  ├─ silverazo-core/           # no_std + alloc capable; feature "std" (default) adds rayon
│  │  └─ src/{lib.rs, image.rs, color.rs, settings.rs, pipeline.rs, blur.rs, noise.rs,
│  │          filters/{bw.rs, film.rs, curves.rs, basic.rs, selective_tones.rs, haze.rs,
│  │                   grain.rs, toning.rs, vignette.rs, burn_edges.rs, borders.rs,
│  │                   colorize.rs},
│  │          local/{mod.rs, point.rs, line.rs, polygon.rs, lum_mask.rs, color_mask.rs, field.rs},
│  │          presets/{mod.rs, builtin.rs, films.rs, tonings.rs, vignettes.rs, burns.rs, borders.rs}}
│  ├─ silverazo-io/             # TIFF 8/16 (+LZW), JPEG, PNG, EXIF read, ICC passthrough, sidecar/embedded settings
│  ├─ silverazo-photocraft/     # control-channel client, launcher logic, path detection
│  ├─ silverazo-app/            # eframe/egui GUI → binary "silverazo"
│  ├─ silverazo-cli/            # binary "silverazo-cli": headless apply for tests & batch
│  └─ silverazo-launch/         # tiny binary: start PhotoCraft linked + start silverazo in tray
└─ plugins/
   └─ silverazo-filter/         # cdylib, target wasm32-unknown-unknown, no imports
```

### Dependencies (pin latest stable versions at time of build)
- core: `libm` (no_std math), `serde` (+derive, `alloc` feature), `serde_json` (alloc), `rayon` (feature std only).
- io: `image` (jpeg, png), `tiff` (16-bit + LZW read/write), `kamadak-exif`.
- app: `eframe`/`egui` (wgpu or glow backend), `egui_extras`, `rfd` (file dialogs), `arboard` (clipboard),
  `global-hotkey`, `tray-icon`, `directories`, `serde_json`, `chrono`, `log` + `env_logger`, `crossbeam-channel`.
- photocraft: std `TcpStream`, `serde_json`, `hmac` + `sha2` (challenge login), `hex`, `rand`.
- Rust toolchain: stable; `rustup target add wasm32-unknown-unknown`.

---

## 3. Image model and colour handling (silverazo-core)

- `ImageF32 { w: u32, h: u32, data: Vec<[f32; 3]> }` linear-light sRGB/ Rec.709 primaries, 0..1.
- `GrayF32 { w, h, data: Vec<f32> }` perceptual luminance **L in 0..1, gamma-encoded (sRGB transfer)**; all tone tools work on L.
- Decode: 8/16-bit sRGB → linear with exact sRGB EOTF. Encode with inverse. 16-bit stays 16-bit through the whole chain.
- Helpers: `srgb_to_linear`, `linear_to_srgb`, `rgb_to_hsv`, `rgb_to_lab` (D65), `luma709(lin) = 0.2126R+0.7152G+0.0722B`.
- Blur: `gaussian_blur(gray, sigma)` = 3 passes of box blur (O(n), sizes from sigma per Kovesi), rows/cols parallel with rayon.
  `min_filter(gray, r)` (van Herk/Gil-Werman). `guided_filter(I, p, r, eps)` (He et al.), used for edge-aware base layers.
- Radii scale with image size: `S = min(w, h)`; a "radius in %" `r%` → pixels `r% * S / 100`. This keeps preview (proxy) and full-res renders consistent.
- Noise: hash-based value noise / gradient noise seeded by **absolute pixel coords + seed** (so tiles/bands and proxy vs full-res stay consistent).

---

## 4. Settings model (single source of truth)

`Settings` is `serde` (de)serializable to JSON, used for presets, history, snapshots, last edits and the embedded "edit later" data.
Each filter section has `enabled: bool` (header switch) and `present: bool` (section shown; "X" closes = present=false).

| Section / param | Range | Default | Manual ref |
|---|---|---|---|
| **Film Types** (always present) `film_id` | list (§6.2) | `neutral` | p.391 |
| Sensitivity: red, yellow, green, cyan, blue, violet | −100..100 % | 0 | p.390 screenshot |
| Levels & Curves: curve points (x,y) 0..1 | ≥2 points | (0,0),(1,1) (45°) | p.391, 129 |
| Levels: shadows / midtones / highlights | 0..100 | 0 / 50 / 100 | p.391 |
| Curve channel mode | RGB, R, G, B | RGB | p.129 |
| Original grain: grain_per_pixel | 0..500 | 500 (= no grain) | p.391 |
| Original grain: hardness | 0..100 | 0 | p.391 |
| **Film Grain (branded)** film_grain_id | list (§6.7) | none | p.396 |
| intensity | 0..200 % | 100 | p.396 |
| grain size | 0.25..4.0 | 1.0 | p.396 |
| **Color Filter** preset | Neutral, Red, Orange, Yellow, Green, Blue | Neutral | p.395–396 |
| hue | 0..360° | 0 | |
| strength | 0..200 % | 0 | |
| **Basic Adjustments** brightness, highlights, midtones, shadows, dynamic_brightness | −100..100 % | 0 | p.397 |
| contrast, soft_contrast | −100..100 % | 0 | |
| amplify_whites, amplify_blacks | 0..100 % | 0 | |
| structure, structure_highlights, structure_midtones, structure_shadows, fine_structure | −100..100 % | 0 | p.398 |
| tonality_protection shadows / highlights | 0..100 % | 0 | p.398 |
| `hide_global` (eye icon) | bool | false | p.391–392 |
| **Selective Tones** highlights, midtones, shadows, blacks | −100..100 % | 0 | p.398 |
| **Haze removal** ("ClearView") intensity | 0..100 | 0 | p.398 |
| **Toning** toning_id | list (§6.9) | `neutral` | p.399 |
| strength | 0..100 % | 0 | |
| silver_hue / paper_hue | 0..360° | 30 / 50 | |
| silver_toning / paper_toning | 0..100 % | 0 | |
| balance | −100..100 % | 0 | |
| **Vignette** vignette_id | list (§6.10) | `off` | p.399 |
| amount | −100..100 (left = darker) | 0 | |
| shape | 0 (circle)..100 (rectangle) | 0 | |
| size | 0..100 | 50 | |
| center | (x,y) 0..1 | (0.5,0.5) | |
| **Burn Edges** burn_id | off + 4 presets | `off` | p.400 |
| per edge (top,right,bottom,left): strength, size, transition | 0..100 | 0, 25, 50 | |
| selected_edge (UI only) | top/right/bottom/left | top | |
| **Image Borders** border_id | off + 15 types | `off` | p.400 |
| size | 0..100 | 20 | |
| spread | 0..100 | 25 | |
| style (clean→rough) | 0..100 | 50 | |
| vary_style seed | u32 | 0 | |
| **Local adjustments** | list of `LocalAdj` (§7) | empty | p.401–403 |
| reference_image (compare) | Original / NeutralBW | Original | p.386 |

`Settings::default()` = **000 Neutral**: all of the above at defaults, Film Types present & enabled, every other section `present=false`.

Validation: `Settings::clamp()` clamps every value into range; deserialization of unknown keys is ignored, missing keys take defaults (so old presets keep loading).

---

## 5. Processing pipeline (fixed order)

`fn render(src: &ImageF32, s: &Settings, ctx: &RenderCtx) -> ImageF32`  (`RenderCtx` = canvas size, tile offset, scale factor for proxy, seed)

1. **Haze removal** on linear RGB (if present & enabled). (§6.6)
2. **B&W conversion** → `L` (gamma-encoded gray): film sensitivity + color filter. (§6.1, 6.2)
3. **Basic Adjustments** – brightness group → contrast group → structure group → tonality protection. (§6.3)
4. **Selective Tones**. (§6.4)
5. **Film type tone curve**, then **Levels & Curves** (RGB mode applies to L here). (§6.5)
6. **Grain**: film grain (branded) then original grain. (§6.7)
7. **Toning** → RGB (gray → tinted RGB). (§6.9)
8. **Selective colorization** from local adjustments (blend original colour back in). (§7.6)
9. **Vignette**, then **Burn Edges**. (§6.10, 6.11)
10. **Image Borders**. (§6.12)
11. **Channel curves** (only if the user edited R, G or B curves). (§6.5)
12. Clamp 0..1, return linear RGB.

Local adjustments do **not** form a separate step: for every slider that has a local equivalent, the filter receives a
**parameter field** `Field { global: f32, delta: Option<GrayF32> }` = per-pixel value `global + delta(x,y)` (§7.5).
Every filter in steps 3–5 and 8 must accept fields instead of scalars.

"Hide global adjustments" eye (Basic Adjustments, Selective Tones): when on, render those sections with `global = 0` but keep the local deltas.

---

## 6. Filters — exact algorithms

Notation: `L` gray 0..1; `smooth(a,b,x)` = smoothstep; `clamp01`; sliders `v` in % → `t = v/100`.
Tone weights (used everywhere): `wS(L) = 1 − smooth(0.0, 0.5, L)`, `wH(L) = smooth(0.5, 1.0, L)`, `wM(L) = 1 − (2L − 1)²`.

### 6.1 B&W conversion with Color Filter (p.396)
1. Per pixel, from linear RGB compute HSV hue `H` (deg), saturation `Sat`, and `Y = luma709(lin)`.
2. Color filter: `g_cf = 1 + k_cf · strength · Sat · cos(H − hue)`, with `k_cf = 0.8`, `strength` 0..2.
   Same hue as the filter → brighter, complementary → darker (manual definition).
   Preset hues: Red 0°, Orange 30°, Yellow 60°, Green 120°, Blue 225°; each preset sets strength = 100 %. Neutral = strength 0, hue editable.
3. Sensitivity (six sliders): centres Red 0°, Yellow 60°, Green 120°, Cyan 180°, Blue 240°, Violet 285°.
   Weight `w_i(H) = max(0, cos((H − c_i) · 1.5))` (≈ ±60° lobes), normalised so Σw = 1 when any w>0.
   `g_sens = 1 + 0.9 · Sat · Σ w_i · t_i`.
4. `Y' = Y · max(0.05, g_cf) · max(0.05, g_sens)`; `L = linear_to_srgb(clamp01(Y'))`.
5. Acceptance: all at 0 → `L == srgb(luma709)` exactly (unit test, tolerance 1e-6).

### 6.2 Film types (p.391)
A film = `{ sensitivity: [f32; 6], curve: Vec<(f32,f32)>, grain_per_pixel: f32, hardness: f32 }`. Selecting a film writes its values into the
Sensitivity sliders, the curve and Original grain (user can then edit). Generic film list (`films.rs`):

| id | name (UI) | R Y G C B V | curve character | gpp / hard |
|---|---|---|---|---|
| neutral | Neutral | 0 0 0 0 0 0 | linear | 500/0 |
| pan50 | Fine Pan 50 | 10 5 0 −5 −10 −10 | mild S | 450/10 |
| pan100 | Classic Pan 100 | 5 5 5 0 −5 −5 | mild S | 400/15 |
| pan125 | Portrait Pan 125 | 15 10 −5 −5 0 0 | soft shoulder | 380/10 |
| pan400 | Classic Pan 400 | 0 10 10 0 −10 −15 | medium S | 260/30 |
| tgrain400 | Modern T-Grain 400 | 5 5 5 0 −5 −5 | crisp S | 320/20 |
| pan1600 | Push 1600 | 0 5 5 0 −5 −10 | strong S, crushed blacks | 120/55 |
| pan3200 | Push 3200 | 0 0 0 0 0 0 | strong S | 80/70 |
| ortho | Ortho | −60 −10 20 30 40 30 | medium S | 350/25 |
| infrared | Infrared | 40 30 80 −20 −60 −40 | lifted greens glow | 300/40 |
| redsens | Red Sensitive | 60 30 −20 −30 −40 −30 | medium S | 300/30 |
| lowcon | Low Contrast | 0 0 0 0 0 0 | flat (0,0.08)-(1,0.92) | 400/10 |
| highcon | High Contrast Lith | 10 10 0 0 −10 −10 | very strong S | 200/60 |
| paper | Paper Negative | −40 0 20 30 20 10 | strong S | 150/50 |
| xray | Medical Film | 0 0 0 0 0 0 | inverted-ish toe | 220/40 |
| cinema | Cinema Pan | 5 10 5 −5 −5 −5 | medium S, soft shoulder | 280/25 |

Curves: "mild S" = points (0,0),(0.25,0.22),(0.75,0.79),(1,1); "medium S" (0.25,0.19),(0.75,0.82); "crisp S" (0.2,0.15),(0.8,0.86);
"strong S" (0.25,0.14),(0.75,0.88); "very strong S" (0.3,0.08),(0.7,0.93); "soft shoulder" (0.25,0.22),(0.75,0.78),(0.9,0.88).
These are starting points; tuning notes go in `docs/tuning.md`.

### 6.3 Basic Adjustments (p.397–398)
Brightness group:
- `brightness`: `L = L^(2^(−0.9·t))`.
- `highlights / midtones / shadows`: `L += 0.25 · t · w(L) · (t>0 ? (1−L) : L)` with the matching weight wH/wM/wS.
- `dynamic_brightness`: base `B = guided_filter(L, L, r = 2 % S, eps = 0.01)`; detail `D = L − B`; `B' = B^(2^(−0.9·t))`; `L = B' + D`.
  (Changes brightness per area while keeping local detail → matches "retains detail in highlights/shadows".)

Contrast group (pivot `p` = mean of L, computed on the proxy and reused at full res):
- `contrast`: `L = p + (L − p)·(1 + t)` then soft clip: `L = sigmoid_clip(L)` where `sigmoid_clip(x) = 0.5 + tanh(2(x−0.5))/ (2·tanh(1))`. Only apply the soft clip to values outside 0.05..0.95, blended (avoid flattening midtones).
- `amplify_whites`: local mean `μ = gaussian(L, σ = 3 % S)`; `L += 1.2 · t · max(0, L − μ) · wH(L)` (adaptive per area).
- `amplify_blacks`: `L −= 1.2 · t · max(0, μ − L) · wS(L)`.
- `soft_contrast`: base `B = gaussian(L, σ = 4 % S)`; `B' = p + (B − p)(1 + 0.8t)`; `L = L + (B' − B)` (diffuse, gentle).

Structure group (detail layers):
- `D_mid = L − gaussian(L, σ = 0.6 % S)`, `D_fine = L − gaussian(L, σ = 1.2 px · scale)`.
- `s(L) = t_structure + t_hi·wH(L) + t_mid·wM(L) + t_sh·wS(L)`.
- `L += 1.5 · s(L) · D_mid` (negative values soften); `L += 2.0 · t_fine · D_fine`.
- Halo guard: clamp each detail add to ±0.25.

Tonality protection:
- shadows `ps`: for `L < 0.2`: `L = L + ps · (0.2·(L/0.2)^0.6 − L)` (lifts and opens dense blacks).
- highlights `ph`: mirror: for `L > 0.8`: `L = L − ph · (L − (1 − 0.2·((1−L)/0.2)^0.6))`.

### 6.4 Selective Tones (p.398)
- highlights: `L += 0.3 t · wH'(L)` where `wH' = smooth(0.6, 1.0, L)`; negative t recovers near-clipped highlights.
- midtones: `L += 0.3 t · wM(L)`.
- shadows: `L += 0.3 t · smooth(0.0, 0.25, L)·(1 − smooth(0.25, 0.5, L))` (peak around 0.25).
- blacks: `bp = 0.12·t`; if t>0: `L = bp + L(1 − bp)` (raises black point, avoids clipping); if t<0: `L = clamp01((L + bp)/(1 + bp))` (denser blacks).

### 6.5 Levels & Curves (p.129–130, p.391)
- Levels: `x = clamp01((L − s)/(h − s))`, `gamma = 2^((m − 50)/25)` (m=50 → 1), `L = x^(1/gamma)`; s,h from 0..100 → 0..1.
- Curve: monotone cubic (Fritsch–Carlson) through sorted points; precompute a 4096-entry LUT. Add point by click; double-click removes; removing the last user point resets to 45°.
- RGB mode affects L in step 5. R/G/B curves are applied to the final RGB in step 11 (affects toned output).
- Histogram in the curve widget shows the current channel.

### 6.6 Haze removal ("ClearView", p.398)
On linear RGB, `t` = intensity/100:
- dark channel `dc = min_filter(min(R,G,B), r = 0.7 % S)`, smoothed with guided filter (r = 2 % S).
- atmospheric light `A` = mean of brightest 0.1 % of dc pixels.
- transmission `T = 1 − 0.9 · t · dc/A`, clamp ≥ 0.25.
- `J = (I − A)/T + A`, then a mild local-contrast boost `J += 0.3t·(J − gaussian(J, 1 % S))`.

### 6.7 Grain (p.391, p.396)
Grain is added to L, strongest in midtones: `amp(L) = 0.25 + 0.75·(4L(1−L))`.
- **Original grain**: if `gpp ≥ 500` → off. Otherwise grain size `σg = clamp(500/gpp · 0.35, 0.35, 4.0)` px (at 1:1; times proxy scale),
  amplitude `a = 0.06 · (1 − gpp/500)^0.5`. Noise `N` = gaussian-blurred white noise (σg) normalised to unit std.
  Hardness h: `N = lerp(N, tanh(2.5N)/tanh(2.5), h)` (harder, more contrasty grains). `L += a · amp(L) · N`.
- **Film Grain (branded)**: a grain profile = `{ size_px, amplitude, hardness, clumping }`. `clumping` mixes two octaves
  (σ and 2.2σ). Intensity scales amplitude (100 % = profile), size multiplies σ. 12 generic profiles: Fine 50, Fine 100,
  Classic 125, Classic 400, T-Grain 100, T-Grain 400, Push 800, Push 1600, Push 3200, Ortho 25, Infrared 400, Cinema 250.
- Determinism: noise is a function of (absolute pixel x, y, seed). At proxy scale, generate noise at full-res coordinates sampled (keeps the look consistent when zooming to 1:1).

### 6.8 Shared tone helpers
Put `wS, wM, wH`, `sigmoid_clip`, LUT builder in `filters/mod.rs`, unit-tested.

### 6.9 Toning (p.399)
Inputs: strength `k`, silver hue `hs`, silver toning `ts`, paper hue `hp`, paper toning `tp`, balance `b` (−1..1).
- Weights: `pivot = 0.5 + 0.35 b`; `w_silver = (1 − smooth(0, 2·pivot, L))`, `w_paper = smooth(2·pivot − 1, 1, L)` (clamped 0..1).
- Tint colours: `C_s = hsl(hs, 1, 0.5)`, `C_p = hsl(hp, 1, 0.5)` in linear RGB.
- `chroma = k · (ts·w_silver·(C_s − luma(C_s)) + tp·w_paper·(C_p − luma(C_p)))`.
- `RGB = linear(L) + 0.35 · chroma`, then re-normalise so `luma709(RGB) = linear(L)` (luminance preserved), clamp.
- Toning presets (`tonings.rs`, generic names), each = (k, hs, ts, hp, tp, b):
  Neutral(0,…); Sepia 1 (60, 30, 60, 40, 30, 0); Sepia 2 (80, 25, 80, 35, 50, 0.2); Warm Paper (40, 35, 10, 45, 60, 0.5); Selenium 1 (50, 300, 40, 30, 10, −0.3); Selenium 2 (70, 280, 60, 40, 20, −0.2);
  Cyanotype (80, 205, 80, 200, 60, 0); Gold (50, 220, 50, 45, 30, −0.2); Copper (70, 15, 70, 30, 40, 0); Platinum (40, 35, 30, 50, 20, 0.1);
  Coffee (70, 25, 70, 30, 70, 0); Split Cool/Warm (70, 215, 60, 40, 50, 0); Split Warm/Cool (70, 30, 60, 210, 40, 0); Antique (60, 40, 50, 50, 50, 0.3);
  Tea (50, 45, 50, 50, 40, 0.1); Blue Steel (50, 220, 40, 220, 20, −0.2); Rose (40, 340, 40, 20, 30, 0); Olive (40, 70, 40, 60, 30, 0).
- UI: dropdown with **hover live preview**; Strength, Silver Hue, Silver Toning, Balance, Paper Hue, Paper Toning sliders; hue sliders draw a hue gradient track.

### 6.10 Vignette (p.399)
- Coordinates `u = (x/W − cx)·2`, `v = (y/H − cy)·2·(H/W)` (aspect-corrected). Superellipse exponent `n = 2 + 0.1·shape` (circle→rectangle at shape=100 ⇒ n=12).
- `d = (|u|^n + |v|^n)^(1/n)`; inner radius `r0 = 0.2 + 0.8·size/100`; mask `m = smooth(r0, r0 + 0.6, d)`.
- amount a (−1..1): a<0: `L ← L · (1 + a·m)`; a>0: `L ← L + (1 − L)·a·m`. Apply on RGB luminance-preserving (multiply RGB by ratio).
- **Place center** button: next click on the image sets (cx, cy); clicking the button again re-enters placement.
- Presets: Off; Lens Darken Soft (−30, 0, 60); Lens Darken Strong (−60, 0, 45); Lens Lighten (40, 0, 55); Square Darken (−40, 80, 55); Spotlight (−80, 20, 25); High-Key White (70, 50, 40).

### 6.11 Burn Edges (p.400)
Per edge e ∈ {top, right, bottom, left} with distance `de` (0 at that edge, in fraction of the perpendicular image size):
- band width `bw = 0.5 · size/100`; soft width `tw = bw · (0.1 + 0.9·transition/100)`.
- `m_e = 1 − smooth(bw − tw, bw, de)`; darken: `L ← L · (1 − 0.9 · strength/100 · m_e)`; all four multiply, so combinable with the vignette.
- Presets: Off; Burn 1 (all edges 40/25/70); Burn 2 (top+bottom 60/30/60); Burn 3 (all 80/35/40); Burn 4 (left+right 60/25/60).
- UI: edge selector (4 buttons around a small square), sliders act on the selected edge; dropdown with hover preview.

### 6.12 Image Borders (p.400)
- A border type = `{ color: black|white, octaves, base_freq, corner_radius, inner_line: bool, edge_texture }`, 15 types `Type 1..15`.
- Border thickness `T = 0.005 + 0.06·size/100` (fraction of S). Perturbation `P(s) = fbm(s · base_freq, seed) · style/100 · T`, `s` = position along the perimeter. Spread extends the noise inward: noise amplitude multiplier `1 + 3·spread/100` and a second faint layer at depth `T·(1+spread/100)`.
- Inside = distance-to-edge > T + P; border pixels get the border colour with an anti-aliased 1.5 px edge.
- **Vary Style** button: `seed = random u32`, shown as a number next to the button; typing a number reproduces the border (manual: note the number to recreate it).
- Dropdown with hover preview.

### 6.13 Performance targets
- Proxy (preview) render ≤ 60 ms for a 1600 px long-edge proxy on 4 cores; full-res 24 MP ≤ 3 s.
- Cache intermediate buffers keyed by the settings of steps 1–2 (conversion), so dragging a tone slider does not redo the conversion.

---

## 7. Local adjustments (p.74–128, p.401–403)

### 7.1 Tools (Add Local Adjustment dropdown order)
| Group | Tool | Implement |
|---|---|---|
| Automated Selection | Object Selection AI, Area Selection AI | **[DEFERRED]** phase 11 (needs ONNX segmentation model) |
| U-Point-style | Control Point, Control Line, Control Polygon | yes |
| Range | Luminosity Mask, Color Mask | yes |
| Range | Depth Mask AI | **[DEFERRED]** phase 11 (needs depth model) |
| — | Import Masks… | from an 8/16-bit grayscale PNG/TIFF file (replaces "from other plug-in / Photoshop") |

U-Point-style tools allow placing several instances without re-clicking the menu; Range tools place one instance per menu click.

### 7.2 Control point
State: centre `c`, radius `R` (size slider and drag on circle), ellipse `(rx_scale, ry_scale, angle)` via 4 handles (opposite handles act together; near a handle = rotate cursor), colour picker position `pk` (defaults to c, can be moved anywhere, no click), sliders.
Mask:
- reference colour `ref = Lab(blur3x3(src at pk))`.
- spatial `ws = 1 − smooth(R·(1 − 0.9·df), R, d_ell)` where `d_ell` = elliptical distance, `df` = Diffusion 0..1 (default 1.0 → fully soft).
- similarity `wc = exp(−(ΔL/σL)²) · exp(−(Δab/σC)²)`, `σL = 4 + 56·Lm`, `σC = 4 + 56·Chr` (Lm, Chr default 0.5).
- `w = opacity · ws · wc`.

### 7.3 Control line
Dot `c` with dotted line through it (full effect) and second line with handle (end of gradient, can be outside the image; dragging handle stretches/rotates). Signed distance `s` along the arrow direction: `ws = 1` behind the dotted line, `1 − smooth(0, 1, s/len)` towards the second line, 0 beyond. Same `wc` (Lm, Chr) and opacity. No diffusion slider.

### 7.4 Control polygon, luminosity mask, colour mask
- Polygon: click to add vertices, close by clicking the first handle; drag handles; reject self-intersection (draw offending segments red). `ws` = inside(1)/outside(0) rasterised with AA, then feathered: gaussian blur σ = `Fe · 5 % S` (Fe default 0). Times `wc`, opacity.
- Luminosity mask: trapezoid on L (0..1): `[a, b, c, d]` (lower-left, upper-left, upper-right, lower-right). Zone tiles 0..10 (click; Shift-click extends) set b..c to the zone range ±0.05. Chain button (default on): moving one upper handle mirrors the other; same for lower handles. Only an **Opacity** slider; no Lm/Chr/Df, no colour picker. Click in the image picks the L under the cursor as centre.
- Colour mask: same trapezoid on hue 0..360 with 8 channel buttons (Red 0, Orange 30, Yellow 60, Green 120, Cyan 180, Blue 240, Magenta 300, Pink 330) and the active channel marked by a white dot; weight × `smooth(0.05, 0.2, Sat)` so greys are excluded. Opacity slider. Chain button as above.
- Neutral variant of any tool: Alt-click (cursor shows "−"): all sliders 0, it only competes in normalisation (protects).

### 7.5 Combining masks into parameter fields
For every local slider k, per pixel: `delta_k(x) = Σ_i w_i(x)·v_{i,k} / max(1, Σ_i w_i(x))`, where the sum runs over enabled adjustments
(neutral ones have v = 0, so overlapping them dilutes others = protection). Invert = use `1 − w` (spatial and colour part combined).
Linked adjustments (Ctrl-click or rubber-band from an empty area) share slider values; each keeps its own size. Click elsewhere to unlink.

Local sliders (Silver): **Color selectivity:** Lm, Chr, Df (points) / Fe (polygon). **Standard:** Br, Ct, Str, AW, AB, FSt, **StC** (selective colorization).
**Selective Tones:** ST Hl, ST Md, ST Sh, ST Bl. They map 1:1 to the global sliders of §6.3/6.4 (StC has no global; see 7.6).
Black slider handles/labels = common tools (Size, Lm, Chr, Df, Fe), white = filter tools. Full names show on hover.

### 7.6 Selective colorization (p.403)
`colour = srgb(original pixel)`, `bw = current toned RGB`; `out = lerp(bw, colour_scaled, clamp01(delta_StC))`, where `colour_scaled` keeps the
current luminance: `colour · (luma(bw)/luma(colour))` (guard /0).

### 7.7 Management UI (right panel "Local Adjustments" section)
- Add Local Adjustment button → dropdown; after the first one, an **Add** button.
- Master checkbox (show/hide effect of all), per-row checkbox.
- List rows: icon + name ("Control Point 1"…), active = yellow icon/white name. Double-click to rename (only when inactive); Enter confirms, Esc cancels; no reordering.
- Mask options area for the selected tool (selectivity sliders, trapezoids, opacity, Df/Fe).
- Buttons: Reset, Invert, Duplicate (also Alt-drag a dot), Delete (trash). Delete key removes selected (with confirm dialog + "Don't show again").
- Mask overlay dropdown: Mask Overlay (colour, default red; "Overlay Settings…" = colour + opacity picker), No Mask, B&W Mask. **M** cycles. Overlay shows on hover for a new adjustment and for the selected one while the cursor is over the image; B&W mode shows all enabled adjustments of the filter.
- Show/hide on-image sliders toggle. On-image slider panels auto-flip to stay inside the view (above when near the bottom edge, left/right near the sides). On-image and panel sliders stay in sync.
- Colour picker icon (orange dot when active); not available for luminosity mask or when several tools are linked; moving it back onto the dot restores the dot's own measurement.
- Right-click menu: Copy, Paste, Duplicate, Invert, Reset (selectivity/feather/opacity), Delete, Select All. Shortcuts Ctrl+C / Ctrl+V.
- Section reset (round arrow) deletes local adjustments too; **Alt+click** reset keeps them.

---

## 8. Presets, categories, history (p.45–74, p.392–393)

### 8.1 Built-in presets
64 presets numbered **000–063**, plus 9 always-available filters (Film Grain, Color Filter, Basic Adjustments, Selective Tones,
Haze removal, Toning, Vignette, Burn Edges, Image Borders). Categories (a preset may be in several; the counts are from the manual):
Classic 16 · Landscape 5 · Modern 16 · Portrait 11 · Street 7 · Tinted 10 · Trending 6 · Vintage 18. "All Built-in" lists all 64.
Classic Portrait and Street presets are numbered 054–063.

Preset JSON (also the export/import format, a few KB):
```json
{ "format": "silverazo-preset", "version": 1, "id": "u-1a2b", "name": "My Look",
  "categories": ["custom"], "include_local": true, "settings": { ...Settings... } }
```
Built-ins are compiled in (`presets/builtin.rs`) from a compact table. Abbreviations: br brightness, ct contrast, sc soft contrast,
db dynamic brightness, aw/ab amplify, st structure, fs fine structure, hi/mi/sh basic tone sliders, cf colour filter (name:strength),
film, fg film grain (profile:intensity), tone (id:strength), vig (preset), burn (preset), bd (border type:size), cv haze, stb selective-tone blacks.

| # | Name | Categories | Recipe |
|---|---|---|---|
| 000 | Neutral | all | defaults |
| 001 | High Contrast Smooth | Classic, Modern | ct 40, sc 20, st −10 |
| 002 | High Contrast Harsh | Classic, Street | ct 60, st 40, aw 30, ab 30 |
| 003 | High Structure Smooth | Modern | st 50, fs 20, sc 10 |
| 004 | High Structure Harsh | Modern, Street | st 80, fs 50, ct 20 |
| 005 | Low Contrast | Classic | ct −30, stb 20 |
| 006 | Low Key 1 | Classic, Modern | br −40, ab 40, vig Lens Darken Soft |
| 007 | Low Key 2 | Modern | br −55, ct 30, ab 60, burn Burn 1 |
| 008 | High Key 1 | Classic, Portrait | br 40, aw 30, sh 20, st −20 |
| 009 | High Key 2 | Modern | br 55, aw 50, ct −10 |
| 010 | Full Dynamic Smooth | Landscape, Modern | db 30, st 30, cv 30 |
| 011 | Full Dynamic Harsh | Landscape, Modern | db 50, st 70, fs 30, cv 50 |
| 012 | Full Spectrum | Classic | film pan100, ct 10 |
| 013 | Push Process (N+1) | Classic, Street | film pan1600, ct 30, fg Push 1600:100 |
| 014 | Push Process (N+2) | Street, Vintage | film pan3200, ct 50, ab 30, fg Push 3200:120 |
| 015 | Pull Process (N−1) | Classic, Vintage | ct −25, stb 15, fg Classic 125:60 |
| 016 | Pull Process (N−2) | Vintage | ct −45, stb 25, sh 20 |
| 017 | Fine Art Process | Classic, Tinted | film pan100, tone Platinum:40, vig Lens Darken Soft |
| 018 | Antique Plate 1 | Vintage, Tinted | film ortho, tone Antique:60, vig Lens Darken Strong, bd Type 3:30 |
| 019 | Antique Plate 2 | Vintage | film ortho, ct 30, tone Sepia 2:50, burn Burn 3 |
| 020 | Wet Rocks | Landscape | st 60, ab 30, cf Red:60 |
| 021 | Dark Sky | Landscape, Classic | cf Red:100, ct 20 |
| 022 | Blue Sky Drama | Landscape, Modern | cf Orange:100, st 40, cv 30 |
| 023 | Green Foliage | Landscape | cf Green:80, st 30 |
| 024 | Underexpose EV−1 | Classic | br −35 |
| 025 | Overexpose EV+1 | Classic | br 35 |
| 026 | Soft Portrait | Portrait | st −30, sc 20, cf Orange:40 |
| 027 | Glowing Skin | Portrait, Modern | sc 30, aw 20, cf Red:40, st −20 |
| 028 | Male Portrait | Portrait | st 50, ct 25, cf Yellow:40 |
| 029 | Female Portrait | Portrait | st −20, br 15, cf Orange:60 |
| 030 | Child Portrait | Portrait | br 10, sc 15, st −15 |
| 031 | Portrait Low Key | Portrait | br −30, ab 40, vig Spotlight |
| 032 | Portrait High Key | Portrait | br 45, aw 40, st −25 |
| 033 | Film Noir 1 | Classic, Street, Vintage | ct 50, ab 50, vig Lens Darken Strong, fg Push 800:80 |
| 034 | Film Noir 2 | Street, Vintage | ct 70, ab 60, burn Burn 3, fg Push 1600:100 |
| 035 | Film Noir 3 | Vintage | ct 40, tone Blue Steel:30, vig Spotlight |
| 036 | Holga | Vintage | ct 40, vig Lens Darken Strong, fg Classic 400:120, bd Type 7:40 |
| 037 | Pinhole | Vintage | sc 30, st −30, vig Lens Darken Strong, fg Classic 400:100 |
| 038 | Wet Plate | Vintage, Tinted | film ortho, tone Antique:40, bd Type 11:50, burn Burn 2 |
| 039 | Daguerreotype | Vintage, Tinted | tone Gold:50, ct −10, vig Lens Darken Soft, bd Type 4:30 |
| 040 | Cyanotype | Tinted, Vintage | tone Cyanotype:90 |
| 041 | Sepia Classic | Tinted, Vintage | tone Sepia 1:60 |
| 042 | Selenium | Tinted, Classic | tone Selenium 1:50, ct 15 |
| 043 | Coffee | Tinted | tone Coffee:70 |
| 044 | Copper Plate | Tinted, Vintage | tone Copper:70, ct 20 |
| 045 | Split Tone Cool/Warm | Tinted, Modern | tone Split Cool/Warm:60 |
| 046 | Platinum Print | Tinted, Classic | tone Platinum:60, sc 20 |
| 047 | Infrared Glow | Modern, Vintage | film infrared, sc 30, aw 30 |
| 048 | Lith Print | Modern, Vintage | film highcon, tone Warm Paper:50, ab 40 |
| 049 | Grainy Street | Street | fg Push 3200:150, ct 40, st 30 |
| 050 | Gritty Urban | Modern, Street | st 90, fs 60, ct 30, ab 40 |
| 051 | Silky Long Exposure | Modern | sc 40, st −20, cv 20 |
| 052 | Matte Fade | Modern, Vintage | stb 30, ct −15, curve fade (0,0.1)-(1,0.95) |
| 053 | Vintage Postcard | Vintage | tone Tea:40, bd Type 2:30, fg Classic 125:70 |
| 054 | Classic Portrait 1 | Classic, Portrait | film pan125, cf Orange:50, sc 15 |
| 055 | Classic Portrait 2 | Classic, Portrait | film pan400, cf Red:40, vig Lens Darken Soft |
| 056 | Classic Portrait 3 | Classic, Portrait | film tgrain400, st −10, br 10 |
| 057 | Classic Portrait 4 | Classic, Vintage | film pan125, tone Platinum:30 |
| 058 | Classic Portrait 5 | Classic, Vintage | film pan400, burn Burn 1, fg Classic 400:80 |
| 059 | Street 1 | Street, Classic | film pan400, ct 30, fg Classic 400:100 |
| 060 | Street 2 | Street, Vintage | film pan1600, ct 45, ab 30 |
| 061 | Street 3 | Street, Vintage | film tgrain400, st 40, vig Lens Darken Soft |
| 062 | Street 4 | Vintage | film pan3200, ct 60, burn Burn 4 |
| 063 | Street 5 | Vintage | film cinema, ct 25, fg Cinema 250:100 |
| T1 | Trending: Cinematic Matte | Trending | film cinema, stb 25, ct 20 |
| T2 | Trending: Clean Minimal | Trending | br 20, aw 30, st −10 |
| T3 | Trending: Deep Shadows | Trending | ab 60, br −15, st 30 |
| T4 | Trending: Analog Fade | Trending | stb 30, fg Classic 400:80, tone Warm Paper:20 |
| T5 | Trending: Punchy Mono | Trending | ct 45, st 50, aw 20, ab 20 |
| T6 | Trending: Soft Glow | Trending | sc 35, aw 25, st −25 |

Agent task: fix category memberships so the per-category counts are exactly **Classic 16, Landscape 5, Modern 16, Portrait 11,
Street 7, Tinted 10, Trending 6, Vintage 18**, and so the total of unique presets is 64. To do this, fold T1–T6 into
the numbering by replacing six of 047–053 with them. Add a unit test asserting the counts. The category lists in the table are starting suggestions; change them as needed to hit the counts.

### 8.2 Left panel (p.45–74)
Top → bottom: **Search** (prefix match, case-insensitive, matches highlighted yellow, X to clear) · **Categories** (2-column tiles; switch to grey out the section; filter buttons Built-in / Personal (one at a time, yellow when active); favourites-star filter; scrollbar; current category name with prev/next arrows; each tile: name, star, ⋯ menu: *Make a copy to…* (search or Create), *Hide*, *Rename* / *Delete* (personal only); "+" button: *Create category* (dialog: name, "Mark as favorite") and *Manage your workspace*) · **Presets** list of thumbnails (rendered from a 160 px proxy of the current image, cached; star to favourite; Favorites / Recently used filter buttons combine with OR) · **Filters** (9 filters; a filter with "looks" — Color Filter, Toning, Vignette, Burn Edges, Borders, Film Grain — has a chevron to unfold look thumbnails) · **Last Edits** (last 15 applied settings with date+time, persisted across sessions, hover → trash icon) · **History** · **Original Image** thumbnail at the very bottom.

Each section: chevron collapse, item count, "≡" menu (Save preset, Import preset, Export all custom presets, Export all imported presets).
**Hover preview**: hovering any preset/filter look/last edit thumbnail renders it in the main view (proxy) without committing; leaving restores.

Personal categories: **Custom** (new presets go here by default), **Imported**, plus user categories. Built-in categories have a padlock: they can't be renamed, deleted or edited (only hidden or copied).

Custom preset management: rename (click name), favourite, export (hover button → save dialog), update (curved arrow, overwrite with current settings), delete (trash, confirm + "Don't show again"), Add to category (⋯ → submenu, Create on the fly, search field). Imported presets: same except Update.
Save Preset dialog: name field focused; "Include local adjustments" checked by default; typing an existing custom name shows a **yellow** "update existing?" warning; typing a built-in name shows a **red** "built-in presets can't be modified" warning and disables Save. Saved into Custom.
Import: from the "≡" menu in Custom/All/Personal → multi-file dialog → land in Imported → toast confirming; on failure toast asking to check the Imported category.

### 8.3 History, Undo/Redo, Snapshots, Last Edits (p.42–48)
- History: every committed change (slider release, preset click, local adjustment edit) is a step `(label, Settings)`. List from oldest (top) to newest. Click a step → display that state (selected yellow, earlier white, later grey); a new edit discards the grey steps. In split/side compare, a yellow History selector on the left edge chooses the step shown on the "before" side.
- Undo/Redo (Ctrl+Z / Ctrl+Shift+Z or Ctrl+Y) walk the same list.
- Snapshots (toolbar button or **S**): "Snapshot 01, 02…" newest on top, no dialog. Arrow next to button opens the list; hover previews; click applies **as a new step** under a "Snapshot" group in History (undoable). Tooltip icons: rename (Enter/Esc), update with current edits (confirm), delete (confirm). Esc or clicking outside closes the list. Snapshots live only until the image is closed.
- Apply Last Edit (Edit menu): applies the most recent Last Edit to the current image.

---

## 9. GUI layout and behaviour (egui)

```
┌ menu bar ────────────────────────────────────────────────────────────────────────────┐
├ toolbar: [Quick compare][Split][Side ⇄]  [Ref: Original ▾]  [Fit][Fill][1:1][zoom ▾]  [Snapshot ▾] ┤
├ left panel │            image view (bg colour from prefs)              │ right panel ┤
│ (L key)    │   navigator (top-right, when zoomed) · filename + EXIF    │  (R key)    │
├────────────┴────────────────────────────────────────────────────────────┴────────────┤
└ bottom bar: source (Standalone | PhotoCraft)            [Save and edit later ☐] [Cancel] [Apply] ┘
```

- Tab toggles both side panels. Panels have fixed width (left 300 px, right 340 px); click their border to hide.
- **Menu (standalone):** App/File: Open, Open Recent, Save, Save As, Export as (JPEG/TIFF), Save All, Preferences, Quit · Edit: Undo, Redo, Apply Last Edit · PhotoCraft: Start linked PhotoCraft, Fetch current image (Ctrl+Alt+A), Paste from clipboard, Link settings… · Help: User guide (opens local `docs/user-guide.html`), About.
- **Menu (linked mode):** same minus Open/Save (Save = Apply); Export as stays available.
- **Compare:** Quick compare = press-and-hold shows the reference. Split = draggable divider, centre arrow toggles vertical/horizontal; left/top = before. Side = before/after in two panes, button between them toggles top-bottom vs left-right. Zoom/pan synchronised. **Reference** dropdown: Original or Neutral B&W (also in prefs, with a link to prefs in the dropdown). If the image came from PhotoCraft, "Original" is the image as received.
- **Zoom:** Fit, Fill, 1:1, menu 10 %–1600 % plus typed value; mouse wheel/trackpad zoom at cursor; floating navigator (fixed top-right; drag the frame or click to move); Space = hand tool.
- **Display:** below the image: filename + extension + EXIF summary (camera, lens, focal, ISO, shutter, aperture). With several open images, a floating thumbnail scroller to switch. Empty standalone view = drop zone (single file replaces; multiple files = batch).
- **Right panel (top → bottom):** Export as [TIFF ▾] button (chevron: TIFF/JPEG/Preferences…) · Loupe & Histogram block with **pin** (when pinned it stays fixed while tools scroll) · Film Types section (film dropdown, Sensitivity 6 sliders with colour swatches, Levels & Curves widget, Original grain 2 sliders) · added filter sections · Local Adjustments · **Save Preset** button.
- **Section header:** on/off switch · title · (eye icon for Basic Adjustments & Selective Tones) · reset arrow (Alt = keep local) · X close · chevron collapse (also click header). Sub-groups (Brightness, Contrast, Structure, Tonality Protection) collapse individually.
- **Sliders (all):** label left, value % right, centre-zero for bipolar ranges; double-click resets to default; click value to type; Up/Down ±1, Shift ±10, PageUp/PageDown = max/min; slider drag commits one history step on release (coalesced).
- **Loupe:** 1:1 crop under the cursor, split by a vertical yellow line (left before, right after). Pin icon locks it to a clicked spot (tilted = inactive, upright = active).
- **Histogram:** buttons RGB/R/G/B/L (L default for this B&W app); clipping indicators top-left (shadows) and top-right (highlights) toggle coloured clipping overlays in the view; click in histogram toggles both. **Zone system** row: 11 squares Zone 0–10 above the histogram; hovering a zone hatches the pixels in that zone's L range `[z/11, (z+1)/11)` in the view; clicking pins the overlay.
- **Bottom bar:** source, "Save and edit later" (enabled for TIFF only), Cancel, Apply (or "Apply all" with several images).
- **Background rendering:** a render thread owns the pipeline; UI sends `(generation, Settings, view)`; stale generations are dropped; proxy first, then a 1:1 tile render of the visible region when zoomed ≥ 100 %. Preview Quality pref: Adaptive (proxy while dragging, full on idle 250 ms), Full Resolution, Lower Resolution.
- **Toasts:** bottom-right of the view, 3 s (export done, preset imported, link errors).
- **i18n:** all strings in `assets/i18n/{en,es,de}.json`, key lookup; default English. Language change applies on next launch.

### 9.1 Preferences window (p.25–33)
- **General:** Background colour (Use last, White, Gray, Dark gray, Black); Preview mode (Use last, Single, Split, Side-by-side); Default zoom (Use last, Fit … 16x); Reference image (Original / Neutral B&W); TIFF compression (None / LZW); JPEG quality (default 80); Language; **Reset preferences**. Note under file options: "does not apply to Quick Export".
- **Export (Quick Export):** Format TIFF 8/16-bit + None/LZW, or JPEG quality 0–100 (80); Destination: original image folder / custom folder (Browse). Files named `<name>_SLZ.<ext>` (number suffix if exists).
- **Workspace:** category library list with filter All/Built-in/Personal, eye (show/hide), star, ⋯ menu (hide, copy into personal, rename personal), padlock on built-ins. Changes apply immediately.
- **Performance:** GPU acceleration checkbox (reserved, phase 11), Preview quality (Adaptive/Full/Lower). Applies at next launch.
- **PhotoCraft link:** PhotoCraft executable path (auto-detected), control port (default 47878), exchange folder (default `<data dir>/Silverazo/exchange`), hotkey, "keep Silverazo in tray".
- Save/Cancel buttons; stored as JSON in the OS config dir (`directories::ProjectDirs("org","silverazo","Silverazo")`).

### 9.2 Keyboard shortcuts
| Key | Action |
|---|---|
| Ctrl+O / Ctrl+S / Ctrl+Shift+S / Ctrl+E | Open / Save / Save As / Quick export |
| Ctrl+Z / Ctrl+Shift+Z (Ctrl+Y) | Undo / Redo |
| S | New snapshot |
| L / R / Tab | Toggle left / right / both panels |
| Space (hold) | Hand tool |
| Ctrl+0 / Ctrl+1 / Ctrl+± / wheel | Fit / 100 % / zoom |
| P (hold) | Quick compare |
| M | Cycle mask overlay (colour → B&W → none) |
| Delete / Backspace | Delete selected local adjustment(s) |
| Ctrl+C / Ctrl+V | Copy / paste local adjustment |
| Ctrl+click dot / drag on empty area | Link local adjustments |
| Alt+click with a tool | Neutral local adjustment |
| Alt+drag a dot | Duplicate local adjustment |
| Esc | Close open list / cancel placement |
| Double-click slider | Reset slider |
| Ctrl+Alt+A (global) | Fetch current PhotoCraft image |

---

## 10. Files, standalone mode, non-destructive workflow (p.174–182)

- Open: TIFF (8/16-bit RGB, LZW/none), JPEG, PNG. Grayscale input is promoted to RGB. Reject CMYK/Lab/32-bit with a clear message. Affinity `.af` = **[DEFERRED/out of scope]** (proprietary).
- Launch with a file path argument (`silverazo image.tif`) = "Open with…" from Explorer/Finder; register the file associations in the installer.
- Save: overwrite in the same format (JPEG→JPEG, TIFF→TIFF), then close the image. Save As: TIFF/JPEG/PNG, choose name/location. Save All. Keep EXIF and ICC profile (copy through; if no ICC, tag sRGB).
- Quick Export: as §9.1, keeps the editor open; toast with the file name.
- **Save and edit later** (TIFF only): write the processed image as the main IFD, plus a second IFD with the original pixels and a private TIFF tag (65000, ASCII) holding the `Settings` JSON. On open, if the tag exists: ask "Continue editing?" → restore original + settings. JPEG input: offer to save as TIFF to use this.
- Linked mode: no file dialogs; Apply sends back to PhotoCraft (§11).

---

## 11. PhotoCraft integration

### 11.1 Phase 0 probe (must be done first, on the user's machine, PhotoCraft 0.24.3)
Write `crates/silverazo-photocraft/examples/probe.rs`, which:
1. Launches PhotoCraft with `--control 47878 --control-token-file <tmp>/pc.token --automation-read-root <ex> --automation-write-root <ex>`.
2. Connects, authenticates (try `auth.challenge` + HMAC proof first; fall back to plain `auth {token}`).
3. Calls and logs results of: `ui.inspect`, `engine.execute {command:"document.inspect"}`, `engine.execute {command:"layer.list"}`, and lists available commands (MCP has `command_list`; over control try `engine.execute {command:"command.list"}` or the documented equivalent).
4. Tests, **one by one**, on a test document: `app.exportLayer`, `app.save {path}` (check whether it changes the document's file path/dirty flag), `app.place {path}`, `app.open {path}`, `app.replaceContents`.
5. Writes `docs/photocraft-api-findings.md`: exact command names, params, replies, errors, and which fetch/return route works.
Also check `photocraft --help` and `photocraft-cli --help` output and record the version.

### 11.2 Client (`silverazo-photocraft`)
- `PcClient::connect(port, token_file) -> Result<PcClient>`; JSON-lines over `TcpStream`, request ids increment; 30 s read timeout; 60 s reply deadline; reply `"timeout: not run"` → safe to resend once; `"timeout: no reply in 60s"` → re-inspect the document before retrying.
- Line limit 1 MiB per request (so pixels always travel as **files** in the exchange folder, never inline).
- `fetch_active() -> Result<FetchedImage { path, doc_id, layer_id, width, height, depth }>` using the route confirmed in phase 0. Export 16-bit TIFF when the document is 16-bit.
- `send_back(path, mode)`: mode = NewLayer (default, name "Silverazo B&W", above the active layer) | NewDocument. One undo step in PhotoCraft.
- Clean up exchange files after a successful send (keep the last one for debugging, configurable).
- Errors map to user messages: PhotoCraft not running linked → button "Start linked PhotoCraft"; auth failed → "token mismatch, restart via the Silverazo shortcut"; command refused → show the PhotoCraft error text.

### 11.3 Launcher (`silverazo-launch`) and tray
- Detect PhotoCraft: Windows `C:\Program Files\PhotoCraft\photocraft.exe` (also `%LOCALAPPDATA%\Programs\PhotoCraft\`), macOS `/Applications/PhotoCraft.app/Contents/MacOS/photocraft`, Linux `/usr/bin/photocraft`; else ask once and store.
- Create token file in the config dir with restrictive permissions (Unix 0600, PhotoCraft refuses group/other-readable token files); create exchange dir.
- Start PhotoCraft with the flags above; start `silverazo --tray` if not running (single-instance via a lock file + local socket; second launch forwards its args).
- If the port is busy (PhotoCraft exits with code 2), retry with port+1..+10 and store the chosen port.
- Installer creates the shortcut **"PhotoCraft (Silverazo linked)"** that runs `silverazo-launch`.
- Tray icon menu: Fetch from PhotoCraft, Open Silverazo, Preferences, Quit. Global hotkey from prefs (default Ctrl+Alt+A).

### 11.4 WASM filter plug-in (`plugins/silverazo-filter`)
- `#![no_std]`, `extern crate alloc`, own bump/linked-list global allocator over a static arena; `panic = "abort"`; **no imports** (check with `wasm-objdump -x` or `wasmparser` in a test: import section must be empty).
- `silverazo-core` compiled with `default-features = false` (no rayon, `libm` math).
- Exports: `memory`, `pc_abi_version() -> 1`, `pc_manifest() -> i64` ((len<<32)|ptr to JSON ≤ 64 KiB), `pc_alloc(size) -> ptr`, `pc_filter(buf, buf_len, width, height, channels, format, params, params_len) -> i32`.
- Manifest: `id "org.silverazo.bw"`, `name "Silverazo B&W"`, `kind "filter"`, `overlap 64`, `area "content"`, params:
  `look` (choice, the 64 preset names, default "000 Neutral"), `strength` (number 0..100, 100), `brightness` (number −100..100, 0), `contrast` (−100..100, 0), `structure` (−100..100, 0), `color_filter` (choice Neutral/Red/Orange/Yellow/Green/Blue), `grain` (bool, false), `toning` (choice of toning presets), `vignette` (number −100..100, 0).
- Pixels: interleaved little-endian f32 0..1, channels 1–4, `format = depth | alpha<<8 | mode<<16`; only process mode 3 (RGB) and 1 (Grayscale); preserve alpha; other modes → return error code 2.
- Band processing: use `_image` (x, y, width, height, overlap, canvasWidth, canvasHeight) from the params JSON so vignette/burn/borders/grain use **canvas** coordinates; cap blur radii so `3σ ≤ overlap`; global stats (contrast pivot) use the fixed pivot 0.5 inside the plug-in (bands can't see the whole image).
- Budget: host limit ≈ 50 M instructions per call + 4,000 per sample, 512 MiB memory, 60 s. Keep the "lite" pipeline under ~2,000 instructions/sample (skip haze removal and dynamic brightness in the plug-in; note this in the plug-in description).
- Build: `cargo build -p silverazo-filter --release --target wasm32-unknown-unknown`, then copy to the PhotoCraft plug-ins folder (Edit › Preferences › Plug-ins › Additional Plug-ins Folder) or install via `plugin.install {path}`.
- Note for the user: the generated dialog's live preview is PhotoCraft's responsibility; earlier tests showed it may only update after Apply in 0.24.3, which is why the full editor is the exe.

---

## 12. Phases, tasks and acceptance checks

**Phase 0 — Setup & PhotoCraft probe**
- Create workspace, crates, CI script `scripts/check.sh|ps1` (fmt, clippy, test). Write AGENTS.md (= section 0).
- Run the probe (§11.1) and write `docs/photocraft-api-findings.md`.
- ✅ `cargo test` passes on empty crates; findings file lists working fetch + return routes (or states that the clipboard fallback is needed).

**Phase 1 — Core basics + CLI**
- Image types, sRGB, HSV/Lab, blur, min-filter, guided filter, noise; `silverazo-io` TIFF/JPEG/PNG read/write with 16-bit, EXIF, ICC passthrough.
- B&W conversion, colour filter, sensitivity, films, levels & curves (+ LUT).
- `silverazo-cli apply --in a.tif --out b.tif [--preset "021 Dark Sky"] [--settings s.json]`.
- ✅ Neutral = exact luma test; colour filter Red makes a pure red patch brighter and a cyan patch darker; 16-bit round trip loses < 1 LSB; curve with points (0,0),(1,1) is identity.

**Phase 2 — Tone tools**
- Basic Adjustments (all 4 groups), Selective Tones, Haze removal.
- ✅ Each slider at 0 → bit-identical output; sign tests (positive brightness raises mean L, contrast raises std-dev, amplify whites raises 95th percentile only); no NaN for 0/1 images; 24 MP full render benchmark recorded.

**Phase 3 — Finishing tools**
- Both grains, toning, selective-colorization hook, vignette (+centre), burn edges, borders (+seed).
- ✅ Grain deterministic per seed and identical between a full render and 4 tiled renders; toning preserves luminance (|Δluma| < 1e-3); vignette at amount 0 is identity; border seed reproduces identical output.

**Phase 4 — GUI shell + live preview**
- Window layout §9, menus, toolbar, zoom/pan/navigator, compare modes, reference dropdown, loupe, histogram + clipping + zone system, right-panel sections bound to Settings, slider behaviours, render thread, toasts, preferences window, i18n scaffolding.
- ✅ Dragging any slider updates the preview continuously (≥ 15 fps on a 24 MP image via proxy); compare modes and synchronised zoom work; double-click resets.

**Phase 5 — Presets, categories, history**
- 64 built-in presets with balanced categories (count test), left panel completely (§8.2), hover previews, thumbnails cache, custom/imported presets with JSON export/import, Save Preset dialog with warnings, History, Undo/Redo, Snapshots, Last Edits (persisted), Apply Last Edit, workspace tab.
- ✅ Count test passes; export→import round-trip gives identical Settings; undo after 20 edits restores the original exactly.

**Phase 6 — Local adjustments**
- Parameter fields in all affected filters; control point, line, polygon, luminosity mask, colour mask, neutral variants, invert, duplicate, link, rename, copy/paste, overlay modes, on-image sliders, colour picker, import mask from file, selective colorization.
- ✅ A neutral point fully overlapping a point halves its effect (normalisation test); inverted mask = 1 − mask; on-image and panel sliders stay in sync; presets with `include_local` restore adjustments.

**Phase 7 — Files & standalone workflow**
- Open/Open Recent/Save/Save As/Save All/Quick Export, drag & drop, multi-image scroller, EXIF line, Save and edit later (TIFF), file-argument launch, single-instance forwarding.
- ✅ "Edit later" TIFF reopens with original + settings; Save keeps format; Quick Export names `_SLZ` with numbering.

**Phase 8 — PhotoCraft link**
- `silverazo-photocraft` client, launcher, tray, global hotkey, linked-mode UI (Apply/Cancel), clipboard fallback.
- ✅ With PhotoCraft 0.24.3: hotkey → image appears in Silverazo ≤ 3 s for 24 MP; Apply → new layer "Silverazo B&W" above the active layer, one undo step; Cancel changes nothing; mock-server integration tests in CI.

**Phase 9 — WASM filter plug-in**
- Build no-import module, manifest, lite pipeline, band/canvas coordinates.
- ✅ Import section empty (test); loads via `plugin.install`; output of plug-in == `silverazo-cli` lite pipeline within 1/255 on an 8-bit test image; tiled vs whole identical.

**Phase 10 — Packaging**
- Windows: `cargo-wix` MSI (silverazo.exe, silverazo-launch.exe, silverazo-cli.exe, plug-in .wasm copied to a plug-ins folder, shortcuts, file associations). macOS: `.app` bundle via `cargo-bundle`. Linux: tar.gz + .desktop.
- User guide `docs/user-guide.html` (short, with screenshots) opened from Help.
- ✅ Fresh-machine install → shortcut starts linked PhotoCraft → full round trip works.

**Phase 11 — [DEFERRED] extras**
- AI masks (Object Selection, Area Selection, Depth Mask) via `ort` (ONNX Runtime) with a segmentation model (e.g. a SAM-family model) and a monocular depth model; Alt for neutral; opacity + feathering; depth trapezoid with chain button.
- GPU pipeline (wgpu compute shaders) behind the Performance-tab checkbox.
- Affinity `.af` files: out of scope.

---

## 13. Manual features → plan coverage checklist

| Manual item | Plan § |
|---|---|
| Opens with preset 000 Neutral, all sliders 0, no film effect | 4, 8.1 |
| Reference image: Original vs Neutral B&W (dropdown + prefs) | 9, 9.1 |
| Original image thumbnail at bottom of left panel | 8.2 |
| Right panel: loupe, histogram + zone system, Film Types (films, Sensitivity, Levels & Curves, Original grain), Save Preset | 6.2, 6.5, 6.7, 9 |
| Hide-global-adjustments eye | 5, 9 |
| 64 presets, 8 categories with counts, All view, personal categories, 054–063 numbering | 8.1, 8.2 |
| 9 filters incl. looks (Color Filter CF01–CF06 etc.) | 6, 8.2 |
| Film Grain (menu, intensity 100 %, size 1) | 6.7 |
| Color Filter (presets, hue, strength) | 6.1 |
| Basic Adjustments 4 groups / all sliders | 6.3 |
| Selective Tones 4 sliders | 6.4 |
| ClearView intensity 0–100 | 6.6 |
| Toning (menu with hover preview, strength, silver/paper hue & toning, balance) | 6.9 |
| Vignette (menu, amount, shape, size, place centre) | 6.10 |
| Burn Edges (menu 4 effects, edge selector, strength, size, transition) | 6.11 |
| Image Borders (menu, size, spread, style, vary style number) | 6.12 |
| Local adjustments: tools, sliders (Lm, Chr, Df, Br, Ct, Str, AW, AB, FSt, StC, ST ×4), selective colorization | 7 |
| Local adjustment management (list, invert, duplicate, link, rename, overlays, neutral, copy/paste, import) | 7.7 |
| Preferences tabs General/Export/Workspace/Performance | 9.1 |
| Menu bar plugin vs standalone, Help links | 9 |
| Compare modes, zoom modes, easy zoom, navigator | 9 |
| Image display area info, multi-image scroller, drag & drop | 9, 10 |
| Preview on hover | 8.2 |
| Snapshots (create, apply, rename, update, delete) | 8.3 |
| Left panel sections, Last Edits (15), History, favourites, recently used | 8.2, 8.3 |
| Right panel common items, pin, section header controls (switch, reset/Alt, X, chevron) | 9 |
| Lower bar Cancel/Apply/Apply all | 9 |
| Categories, presets management, import/export JSON | 8.2 |
| Levels & Curves (RGB/R/G/B, anchors, levels sliders, reset) | 6.5 |
| Quick Export, Switch-to-another-plugin (→ not applicable; single app) | 9.1 / n.a. |
| Standalone mode, Save/Save As/Save All, formats | 10 |
| Non-destructive "Save and edit later" | 10 |
| Shortcuts | 9.2 |
| Blending modes (Analog/Color Efex only, not Silver) | n.a. |
| AI masks, Depth mask, Affinity files, GPU | 11 [DEFERRED] |
