# Silverazo

A black-and-white photo editor written in Rust, with a live preview and a link to the
[PhotoCraft](https://github.com/storytold/photocraft) image editor.

Silverazo turns colour photos into black-and-white images with film-style looks, colour filters, tone
controls, toning, grain, borders and local adjustments (control points, lines, polygons and range masks).
It runs on its own as a desktop app, or next to PhotoCraft: press **Ctrl+Alt+A** in PhotoCraft to edit the
current image, then **Apply** to get the result back as a new layer.

Up to version 0.1.6 the project was called **Argento**; Silverazo 0.2.0 replaces an installed Argento and moves its
settings, presets and AI models on the first start.

> **Status:** phases 0–10 of [`BUILD_PLAN.md`](BUILD_PLAN.md) are done: engine, editor, PhotoCraft link,
> PhotoCraft filter plug-in and installers. Tested on Windows 11 with PhotoCraft 0.24.6; the macOS and Linux
> packages are built automatically but have not been tried yet. Phase 11 (in progress): AI masks (Object / Area
> Selection, Depth Mask) are in; a GPU pipeline may follow.

## Download

Get the latest version from the **[Releases page](https://github.com/btx-007/Silverazo/releases/latest)**:

- **Windows:** download `Silverazo-<version>-x64.msi` and double-click it. It installs for your user only (no
  administrator rights) into `%LOCALAPPDATA%\Programs\Silverazo` and adds Start menu entries for Silverazo and
  "PhotoCraft (Silverazo linked)". A newer MSI replaces the older version; uninstall in Settings › Apps.
  The installer is not signed, so Windows may say the publisher is unknown: choose **More info › Run anyway**.
- **macOS / Linux:** `Silverazo-<version>-macos.zip` and `silverazo-<version>-linux-x64.tar.gz` are built
  automatically but have not been tried yet.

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
| `silverazo` | The editor. `silverazo photo.jpg` opens a file; a second launch passes its files to the running copy. |
| `silverazo-launch` | Starts PhotoCraft with its control channel switched on, plus Silverazo in linked mode. |
| `silverazo-cli` | Renders images from the command line with a preset or a settings file; `silverazo-cli lite` renders exactly what the filter plug-in would. |

### Installers

| System | Command | Result |
|---|---|---|
| Windows | `scripts/package-windows.ps1` (needs WiX Toolset 3) | `dist/Silverazo-<version>-x64.msi`, installs for the current user |
| macOS | `scripts/package-macos.sh` (needs `cargo-bundle`) | `dist/Silverazo-<version>-macos.zip` with an unsigned `Silverazo.app` |
| Linux | `scripts/package-linux.sh` | `dist/silverazo-<version>-linux-x64.tar.gz` with `install.sh` |

GitHub Actions (`.github/workflows/package.yml`) builds all three on every push to `main`. The user guide
(`docs/user-guide.html`, also under Help › User guide) is built from `docs/user-guide.src.html` by
`scripts/make-user-guide.ps1`.

Checks (formatting, lint, tests, and the engine's `no_std` WebAssembly build):

```
rustup target add wasm32-unknown-unknown
pwsh scripts/check.ps1      # or: sh scripts/check.sh
```

## Using it with PhotoCraft

1. Start `silverazo-launch` instead of PhotoCraft. It opens a linked PhotoCraft window and Silverazo.
2. In that PhotoCraft, open a photo and press **Ctrl+Alt+A**. The image appears in Silverazo.
3. Adjust it, then press **Apply**. A new layer "Silverazo B&W" appears above the active layer.
   Press **Done** (or Enter) in PhotoCraft. One undo removes the layer; **Cancel** in Silverazo changes nothing.

The link uses PhotoCraft's local, token-protected control channel (127.0.0.1 only). What was verified about
it is written down in [`docs/photocraft-api-findings.md`](docs/photocraft-api-findings.md).

### Filter plug-in

`plugins/silverazo-filter` is a small WebAssembly filter, **Silverazo B&W**, that runs inside PhotoCraft with no
Silverazo window: pick one of the 64 looks, then adjust strength, colour filter, brightness, contrast, structure,
grain, toning and vignette. It is a lighter version of the editor: no haze removal, dynamic brightness or local
adjustments, and on very large images the widest blurs are reduced so that PhotoCraft's tiles fit together
seamlessly.

```
cargo build -p silverazo-filter --release --target wasm32-unknown-unknown
```

Then add `target/wasm32-unknown-unknown/release/silverazo_filter.wasm` to PhotoCraft's plug-ins (Preferences ›
Plug-ins). PhotoCraft stops a filter after 60 seconds; on a 26 MP photo the slowest looks take about 30 seconds
on a 12-core PC.

## Project layout

| Path | Contents |
|---|---|
| `crates/silverazo-core` | All pixel math. Also builds as `no_std + alloc` for WebAssembly. |
| `crates/silverazo-io` | Reading and writing JPEG, PNG and TIFF. |
| `crates/silverazo-app` | The egui desktop editor. |
| `crates/silverazo-cli` | Command-line renderer. |
| `crates/silverazo-photocraft` | PhotoCraft control-channel client (with tests against a mock server). |
| `crates/silverazo-launch` | The linked launcher. |
| `crates/silverazo-ai` | AI masks (MobileSAM, Depth Anything V2 Small) run with `candle` on the CPU; model download with checksum. |
| `plugins/silverazo-filter` | The PhotoCraft filter plug-in (WebAssembly, no imports). |
| `assets/i18n` | Translations. |
| `docs/` | User guide, findings, design decisions and tuning notes. |
| `packaging/` | Installer definitions (WiX), icons, Linux desktop files. |
| `samples/` | Sample renders made from one photo (`samples/photo/milestone.jpg`); see `samples/README.md`. |

## License

[Apache License 2.0](LICENSE).

Silverazo is an independent project. It is not affiliated with any maker of photo-editing software, and the
film types and presets use generic names.
