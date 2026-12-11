# Argento

A black-and-white photo editor written in Rust, with a live preview and a link to the
[PhotoCraft](https://github.com/storytold/photocraft) image editor.

Argento turns colour photos into black-and-white images with film-style looks, colour filters, tone
controls, toning, grain, borders and local adjustments (control points, lines, polygons and range masks).
It runs on its own as a desktop app, or next to PhotoCraft: press **Ctrl+Alt+A** in PhotoCraft to edit the
current image, then **Apply** to get the result back as a new layer.

> **Status:** work in progress. The editor, the engine and the PhotoCraft link are done (phases 0–8 of
> [`BUILD_PLAN.md`](BUILD_PLAN.md)). Still to come: a filter plug-in that runs inside PhotoCraft (phase 9) and
> installers (phase 10). Tested on Windows 11 with PhotoCraft 0.24.6.

## Features

- **Engine:** colour-sensitive black-and-white conversion, film types (sensitivity, tone curve, grain),
  brightness/contrast/structure with tonality protection, selective tones, colour filters, toning, vignette,
  burn edges, borders and 50+ built-in presets.
- **Local adjustments:** control points, lines and polygons that follow colour and brightness, luminosity
  and colour masks, imported masks, selective colorization.
- **Editor:** live preview, split and side-by-side compare, loupe and histogram with zone view, history and
  snapshots, preset library with your own categories, several open images.
- **Files:** JPEG, PNG and TIFF (8/16-bit) in and out, ICC profiles kept, Quick Export, and
  **Save and edit later**: a TIFF that also keeps the original and all settings, so you can continue editing.
- **PhotoCraft link:** global hotkey Ctrl+Alt+A, Apply as a new layer in one undo step, optional tray icon.
- **Languages:** English, Spanish, German.

## Building

You need a recent stable Rust toolchain.

```
cargo build --release
```

This builds three programs in `target/release/`:

| Program | What it does |
|---|---|
| `argento` | The editor. `argento photo.jpg` opens a file; a second launch passes its files to the running copy. |
| `argento-launch` | Starts PhotoCraft with its control channel switched on, plus Argento in linked mode. |
| `argento-cli` | Renders images from the command line with a preset or a settings file. |

Checks (formatting, lint, tests, and the engine's `no_std` WebAssembly build):

```
rustup target add wasm32-unknown-unknown
pwsh scripts/check.ps1      # or: sh scripts/check.sh
```

## Using it with PhotoCraft

1. Start `argento-launch` instead of PhotoCraft. It opens a linked PhotoCraft window and Argento.
2. In that PhotoCraft, open a photo and press **Ctrl+Alt+A**. The image appears in Argento.
3. Adjust it, then press **Apply**. A new layer "Argento B&W" appears above the active layer.
   Press **Done** (or Enter) in PhotoCraft. One undo removes the layer; **Cancel** in Argento changes nothing.

The link uses PhotoCraft's local, token-protected control channel (127.0.0.1 only). What was verified about
it is written down in [`docs/photocraft-api-findings.md`](docs/photocraft-api-findings.md).

## Project layout

| Path | Contents |
|---|---|
| `crates/argento-core` | All pixel math. Also builds as `no_std + alloc` for WebAssembly. |
| `crates/argento-io` | Reading and writing JPEG, PNG and TIFF. |
| `crates/argento-app` | The egui desktop editor. |
| `crates/argento-cli` | Command-line renderer. |
| `crates/argento-photocraft` | PhotoCraft control-channel client (with tests against a mock server). |
| `crates/argento-launch` | The linked launcher. |
| `assets/i18n` | Translations. |
| `docs/` | Findings, design decisions and tuning notes. |
| `samples/` | Before/after renders from each phase. |

## License

[Apache License 2.0](LICENSE).

Argento is an independent project. It is not affiliated with any maker of photo-editing software, and the
film types and presets use generic names.
