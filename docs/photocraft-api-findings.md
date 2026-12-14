# PhotoCraft control-channel findings (Phase 0 probe)

Probed on 2026-12-10 on the user's Windows 11 machine.

- Installed at `C:\Program Files\ArtCraft\PhotoCraft\photocraft.exe` (note the **ArtCraft** folder; not in BUILD_PLAN §11.3's list).
- Version at start of the probe: **0.24.4**. PhotoCraft **auto-updated itself to 0.24.5 during the probe** and closed the running
  probe instance to do so. All results below are from **0.24.5**. (BUILD_PLAN/CLAUDE.md say 0.24.3.)
- `photocraft-cli.exe` lives next to it. `photocraft-cli commands [--json] [ID]` prints every engine command with its parameters
  (no window needed). `photocraft-cli serve` is a separate headless server with `doc.*` methods; it is **not** the GUI's channel.

## Launching

```
photocraft.exe --new-instance --control <PORT> --control-token-file <FILE>
               --automation-read-root <DIR> --automation-write-root <DIR>
```
- `--new-instance` is needed when a normal PhotoCraft is already running (otherwise the files/flags go to that instance).
- The token file is **created by PhotoCraft** when missing (64 hex digits). The port listens within ~2–8 s.
- Env equivalents exist: `PHOTOCRAFT_CONTROL_PORT`, `PHOTOCRAFT_CONTROL_TOKEN(_FILE)`, `PHOTOCRAFT_AUTOMATION_READ_ROOT/WRITE_ROOT`.
- Not yet tested: what happens when the port is busy (plan says exit code 2).

## Protocol

JSON lines on `127.0.0.1:<PORT>`. Request `{"id", "method", "params"}`; reply `{"id","ok":true,"result":…}` or `{"id","ok":false,"error":"text"}`.

### Authentication — confirmed
- First message: `{"method":"auth","params":{"token":"<64 hex>"}}` → `{"ok":true,"result":{"authenticated":true}}`.
- Anything before auth → `"authentication required"`. Wrong token → `"authentication required"`. Second auth → `"already authenticated"`.
- `auth.challenge` exists in the binary but, sent as the first message, it was answered with `"authentication required"`; plain `auth` is what works.

### Methods confirmed on the GUI channel
| Method | Params | Result / notes |
|---|---|---|
| `auth` | `{token}` | see above |
| `ui.inspect` | `{}` | big UI state; `result.rects["canvas.<n>"] = [x0,y0,x1,y1]` = canvas area in window points; `result.window = {width,height,pixelsPerPoint}` |
| `engine.execute` | `{command, params?}` | runs an engine command (ids from `photocraft-cli commands`) |
| `app.open` | `{path}` | opens a file as a new tab → `{name, path, warnings}` |
| `app.save` | `{path}` | **writes a flattened copy** of the active document to `path` (format from extension) → `{path, warnings}`. Does **not** change the document's own path or dirty flag. Without `path` it refuses unless the doc is a PSD/PSB/.pcraft/OpenRaster. Path must be inside the write root, else `"automation path rejected: … must be inside the automation root"`. Runs as a job; the reply comes after the file is written (8-bit doc → 8-bit TIFF verified). |
| `ui.drop` | `{paths:[…], x?, y?, coordinates?: "screen"\|"document", hover_only?, …}` | simulates dragging files onto the window (async job; check `jobs.list`). No modifiers allowed. See "Return route". |
| `jobs.list` | `{}` | jobs with `command`, `state` ("running"/"done"), `result` |

Engine commands confirmed via `engine.execute`: `document.inspect` (size, `depth`, `mode`, `layers`, `activeLayer`, `history`, `canUndo`, `path`),
`layer.list`, `session.inspect` (open documents, `active` index), `layer.renameLayer {name}`, `history.undo`, `file.close {document, save:"discard"}`.

**Blocked for automation** (`"uses ambient filesystem paths and is disabled; use capability-scoped document methods"`):
`file.placeEmbedded`, and surprisingly `image.mode.bits16`. Do not use them.

**Do not exist** in 0.24.5: `app.exportLayer`, `app.place`, `app.replaceContents` (PR #4733 names), `methods`, `help`.

## Fetch route — WORKS
1. `engine.execute {command:"document.inspect"}` → remember `name`, `path`, `width`, `height`, `depth`, `revision`; no document → tell the user.
2. `app.save {path: "<exchange>/silverazo_in_<n>.tif"}` → flattened composite of the active document.
3. Silverazo opens that TIFF.

## Return route — WORKS (via simulated drag and drop)
1. Write the result as `"<exchange>/Silverazo B&W.tif"` (the **file name becomes the layer name**, so no rename step is needed).
2. Check the target document is still active (`session.inspect` / `document.inspect` name + size match).
3. `ui.inspect` → canvas rect `rects["canvas.<n>"]`; centre `(cx, cy)`.
4. `ui.drop {paths:[file], x:cx, y:cy, hover_only:true}` (simulates dragging over the canvas), then
   `ui.drop {paths:[file], x:cx, y:cy}` (the drop).
5. Poll `jobs.list` until the `file.placeEmbedded` job is `done`.

Result: a new **Smart Object** layer named "Silverazo B&W" directly above the active layer, pixel-identical to the file
(sampled pixels matched exactly), **one** history step ("Place Embedded"); one `history.undo` removes it.

Important: **without the hover step the drop opened the file as a new tab** instead of placing it (5 of 6 tries).

Pilot GUI test (0.24.5, 2026-12-10), extra conditions the route needs:
- **The real mouse pointer must be over PhotoCraft's canvas** at the moment of the drop. With the pointer over Silverazo's
  window, every drop opened a new tab, whatever the hover delay (300 ms, 1.5 s) and even after `ui.move {x,y}`.
  (The Phase 0 probe passed because the pointer happened to be over PhotoCraft.) The client therefore moves the pointer
  onto the canvas (Win32 `SetCursorPos`, only while PhotoCraft is the foreground window) for the drop and puts it back.
- **A minimised PhotoCraft has no canvas** (`ui.inspect` → `rects: {}`, window 157×25). `ui.focus {}` restores
  and raises the window; then poll `ui.inspect` until the canvas rect appears.
- Other `ui.*` methods discovered: `ui.focus {}`, `ui.move {x,y,…}`, `ui.pointer {events,tool,button,…}`, `ui.window.open`.
- With these steps: fetch → Apply placed "Silverazo B&W" at 3023×4031, position 0,0 (correct scale; PhotoCraft enters its
  place/transform mode, and the user presses Done or Enter); one Ctrl+Z removed it.
The client must therefore verify the result (`layer.list` gained a layer named "Silverazo B&W"); if instead a new document
appeared, close it (`file.close {save:"discard"}`) and fall back to the clipboard route.

Not yet verified: 16-bit documents (couldn't switch a test doc to 16-bit via automation), very large images (timing), multiple monitors / HiDPI scaling other than 2.0.

## Clipboard fallback
Not needed for the main flow. Kept as a manual fallback in the GUI ("Paste from clipboard" / Apply copies to clipboard).

## Phase 8 re-check on 0.24.6 (2026-12-11)

PhotoCraft had updated itself to **0.24.6**. `cargo run --release -p silverazo-photocraft --example link_check` against a
linked `--new-instance` copy, with 6000×4000 test images:

| | 8-bit | 16-bit |
|---|---|---|
| fetch (export + load + 1600 px proxy) | 0.76 s | 0.99 s |
| apply (write not included; focus, drop, wait) | 2.4 s | 3.0 s |
| layers after apply | "Silverazo B&W" above "Background" | same |
| history | +1 ("Place Embedded") | +1 |
| one `history.undo` | layer gone | layer gone |
| document depth after apply | 8 | 16 |

So **16-bit documents work**: `document.inspect.depth` = 16, `app.save` writes a 16-bit TIFF, and a 16-bit result is placed.

New findings:
- **Screen scaling:** at 200 % a program that is not DPI-aware gets halved coordinates from `ClientToScreen` /
  `SetCursorPos`, so the pointer landed beside the canvas and every drop opened a tab. `cursor.rs` now switches the
  thread to per-monitor DPI awareness for those calls (Silverazo itself was already DPI-aware).
- **Foreground:** `ui.focus` cannot always raise PhotoCraft (Windows refuses when the caller is a background program).
  `cursor::raise_photocraft(doc_name)` finds the window titled `<document> — PhotoCraft` (this also picks the
  linked copy when the user's own PhotoCraft is open) and brings it to the front.
- **Child process output:** PhotoCraft started with inherited stdout kept the caller's output pipe open; the launcher
  now gives it null stdio.
- `app.version` does not exist (not used).
- After the drop PhotoCraft is in its place/transform mode ("Done"/"Cancel" bar), as in 0.24.5.

Full app run (launcher → linked PhotoCraft + `silverazo --linked`): Ctrl+Alt+A brought a 6230×4153 photo into Silverazo
in under 4 s (screenshot wait); Apply placed "Silverazo B&W" at full size, position 0,0; Cancel changed nothing.
With "Keep running in the notification area" on, closing hid the window and Ctrl+Alt+A brought it back.
## Filter plug-ins (Phase 9, PhotoCraft 0.24.6, 2026-12-11)

Found in the `photocraft-cli.exe` binary and confirmed with small probe plug-ins run headless
(`photocraft-cli run <file> --cmd plugin.reload --params {"path":<folder>} --cmd plugin.run --params {"id":..,"params":{..}} --out <file>`).

- **ABI 1.** Exports `memory`, `pc_abi_version() -> 1`, `pc_manifest() -> i64` (`len << 32 | ptr`), `pc_alloc(size) -> ptr`,
  `pc_filter(buf, buf_len_bytes, width, height, channels, format, params_ptr, params_len) -> i32` (0 = success).
  **Any import is refused.**
- **Manifest** (JSON, ≤ 64 KiB): `id` (1–64 of `A-Za-z0-9._-`), `name` (1–64 printable), `version`, `kind "filter"`,
  `description`, `author`, `params`, `overlap` (**max 256**), `area` (`"content"` or `"canvas"`). `params` is an
  object whose order is kept; each entry is tagged by `"type"`: `number {min, max, default, unit}`, `int`, `bool`,
  `choice {options (1–64 strings, no `"` or newline), default}`.
- **Pixels:** always **4 channels RGBA, f32** in the buffer, whatever the document. `format = depth | alpha << 8 | mode << 16`
  (modes: 0 bitmap, 1 grayscale, 2 indexed, 3 RGB, 4 CMYK, 5 Lab …). Values are the **stored encoded values at every
  depth**, 32-bit included (#808040 arrives as 0.50196).
- **Tiles:** 1024 × 256 interior plus `overlap` on every side, also past the canvas edge (x = −16 at the left edge
  with overlap 16). Tiles seem to run in parallel (all cores busy).
- **Params JSON:** every user parameter (numbers arrive as floats, e.g. `30.0`) plus
  `_image {x, y, width, height, overlap, canvasWidth, canvasHeight, channels, depth, mode, alpha}`.
- **A fresh module instance for every tile** (each run: 2 allocations, 1 filter call).
- **Limits:** an instruction budget per call and ~60 s for the whole run; errors read "plug-in exceeded its
  instruction budget", "plug-in exceeded its time budget", "plug-in trapped".
- `plugin.reload {path}` loads plug-ins from a folder for that headless run only; the user's
  `%APPDATA%\Photocraft\config.toml` was unchanged afterwards. `plugin.install {path | data, replace}` (also the GUI's
  Filter › Plug-ins › Install Plug-in…) loads the plug-in **for the running session only** on 0.24.6: after a restart
  it is gone, and nothing is written to `config.toml` or elsewhere (checked 2026-12-11). The plug-in then appears as
  Filter › Plug-ins › Silverazo B&W… with the generated dialog. A permanent install needs Preferences › Plug-ins ›
  Additional Plug-ins Folder (`[plugIns] additionalPluginsFolder` + `useAdditionalPluginsFolder = true`), which holds
  one folder only.
## Opening photos in the linked window (2026-12-12, PhotoCraft 0.24.5)

- A plain `photocraft.exe <file>` launch (what LightCraft's "Edit in PhotoCraft" does) is **not** forwarded to a
  PhotoCraft that was started with `--control`, even without `--new-instance`: a second, unlinked window opens.
- `app.open {path}` refuses paths outside the automation read roots
  (`"automation path rejected: absolute paths must be inside an automation read root"`).
- `--automation-read-root` **may be given several times**; `C:\` works as a root. With the exchange folder plus
  every drive root, `app.open` opens any photo as a new tab (`{name, path, warnings}`). The write root stays the
  exchange folder.
- So `silverazo-launch <files>` opens the files in the linked window via `app.open` (starting it first if needed),
  and LightCraft is pointed at `silverazo-launch.exe` (Settings › General › External Editing, `photocraftPath`
  in `%APPDATA%\LightCraft\ui.json`).- A large PSD (513 MB, LightCraft's edit copy) opened with `app.open` keeps its path (Save writes back); opened as a
  start argument, the open is **held** behind the colour-profile question (embedded Adobe RGB vs working sRGB).
- **Document recovery:** a PhotoCraft that was killed with unsaved work restores those documents at the next start
  (`file.recover` job, `firstDocument: true`). A recovered document has **no path** and is dirty, so File › Save asks
  for a location. It can end up as the active tab next to the photo that was just opened, so `open_files` waits for
  running jobs and then `document.activate {document: <tab index>}`s the opened photo.
## Why opened photos lose their file (2026-12-12, PhotoCraft 0.24.3)

Measured with `session.inspect` a few seconds after `app.open` (test instances, copies of the user's files):

| read roots | write root | photo lies in | `path` kept? |
|---|---|---|---|
| `C:\` | other folder `W` | `W` | no |
| `C:\Users` | test folder `T` | `T` | no |
| exchange, `a\`, `b\` | exchange | `a\`, `b\sub\` | no |
| test folder `T` | `T` | `T` | yes (JPEG, 8- and 16-bit PSD) |
| `b\` | `b\` | `b\sub\` | yes |
| `C:\` | `C:\` | anywhere on C: | yes |

- A photo keeps its file (so File > Save writes back, and LightCraft gets the result) **only when it lies inside the
  write root**, also when the write root is a folder above it. Outside, the tab has `path: null` and Save asks where to save.
- `app.open`'s own reply always shows the path; only `session.inspect` (and Save) show that it was dropped.
- `--automation-write-root` given **twice** makes PhotoCraft exit at start (no window, no port). Only one write root.
- File format, bit depth and size make no difference.
