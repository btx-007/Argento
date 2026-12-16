//! # azo-ui
//!
//! GUI parts shared by the azo apps (Silverazo, Colorazo), built on egui.
//!
//! * [`widgets`]: the slider, section headers, toggle switch, curve editor, hue tracks, histogram, dialog keys.
//! * [`view`]: the image view (zoom, pan, compare modes, navigator, overlays).
//! * [`history`]: undo/redo history and snapshots, generic over the app's settings type.
//! * [`i18n`]: translations: shared strings (`assets/i18n`) plus each app's own string files.
//!
//! Colorazo BUILD_PLAN §2.1 lists more (presets library, local-adjustment UI, render thread, tray, the
//! `EditorApp` trait); they move here when Colorazo's GUI is built (its phase 5), so the trait is shaped
//! by two real apps.

pub mod history;
pub mod i18n;
pub mod view;
pub mod widgets;
