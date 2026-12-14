# AGENTS.md — rules for OpenCode in this repo

Project: **Silverazo**, a Rust black-and-white photo editor in the style of a classic B&W plug-in, linked to PhotoCraft.
The full specification is `BUILD_PLAN.md`. Read it before every phase.

1. Work phase by phase (BUILD_PLAN.md §12). Finish a phase's acceptance checks before starting the next one.
2. After every task, run `scripts/check.ps1` (the same checks as CI: `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings`,
   `cargo test --workspace`, and the no_std wasm build of `silverazo-core`). Fix every failure.
3. Never invent PhotoCraft commands. Use only what `docs/photocraft-api-findings.md` (written in phase 0) confirms.
4. All pixel math lives in `crates/silverazo-core`. The GUI, CLI and WASM plug-in call into it and never duplicate it.
5. Parameter ranges and defaults live only in `silverazo-core/src/settings.rs`.
6. Implement formulas exactly as written in BUILD_PLAN.md §6–7 first. Any later tuning goes in `docs/tuning.md`.
7. Do not use the names Nik, DxO, Silver Efex, U Point, ClearView or real film brand names in the UI, assets or file names.
8. `silverazo-core` must build with `--no-default-features` (no_std + alloc, `libm`) for the wasm plug-in.
9. The wasm plug-in must have an empty import section. A test enforces this.
10. Commit after each finished task: `phase N: <task>`.
