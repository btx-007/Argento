# Samples

All sample images are made from one photo, `photo/milestone.jpg` (a road milestone, 2400 × 1802). It is the
project owner's own photo, used here with the owner's permission. Its strong blue cap, green grass,
white stone and fine texture show the colour filters, film types, structure and grain clearly.

| Folder | What it shows | Made with |
|---|---|---|
| `photo/` | The source photo. | — |
| `presets/tone_and_structure.jpg` | Original + 8 contrast and structure presets. | `silverazo-cli presets --presets 000,002,004,011,012,017,020,023 --tile 600` |
| `presets/looks.jpg` | Original + 8 looks (dark sky, film noir, toy camera, wet plate, infrared…). | `silverazo-cli presets --presets 021,024,033,036,038,047,048,052 --tile 600` |
| `presets/toning.jpg` | Original + 8 toned presets. | `silverazo-cli presets --presets 040,041,042,043,044,045,046,051 --tile 600` |
| `presets/grain_1to1.jpg` | 600-pixel crops at 1:1 to judge grain. | `silverazo-cli presets --presets 000,014,036,059 --crop 600` |
| `films/films.jpg` | Original + every film type. | `silverazo-cli films --tile 500` |
| `filters/colour_filters.jpg` | Original + the six colour filters at contrast 40 (watch the blue cap). | `silverazo-cli sheet --contrast 40 --tile 700` |
| `plugin/plugin_042_selenium.jpg` | Look 042 as the PhotoCraft plug-in renders it. | `silverazo-cli lite --look 042` |
| `ai/object_whole_stone.jpg`, `ai/object_cap_only.jpg` | Object Selection AI from one click on the stone and one on the cap (red = not selected). | `cargo run --release -p azo-ai --example ai_probe -- <models> photo/milestone.jpg <prefix> 0.64,0.55 0.64,0.15` |
| `ai/depth_map.jpg` | Depth Mask AI (light = near). | same command |
| `light_shaping/bw_light_shaping.jpg` | Neutral B&W with Light Shaping (defaults). A close-up, so the effect is mild; it is meant for landscapes. | `silverazo-cli apply --settings <file>` with a `light_shaping` section |
| `dodge_burn/compare.jpg`, `dodge_burn/bw_dodge_burn.jpg` | Neutral B&W, before and after Dodge & Burn (burn 70, dodge 70, size 1, threshold 15). | `silverazo-cli apply --settings <file>` with a `dodge_burn` section |

Every command takes `--in photo/milestone.jpg --out <file>` (run from this folder, or adjust the paths).
The screenshots in the user guide (`docs/guide-img/`) use the same photo.
