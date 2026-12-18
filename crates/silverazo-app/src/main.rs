//! Silverazo desktop editor.
//!
//! `silverazo [--linked] [image…]`
//!   --linked   started by silverazo-launch: PhotoCraft is linked, Apply sends results back.
//!   --tray     start minimised (the launcher starts the other azo apps this way).
#![cfg_attr(windows, windows_subsystem = "windows")]

mod ai;
mod app;
mod history;
mod i18n;
mod left;
mod library;
mod local_ui;
mod panel;
mod prefs;
mod render;
mod tasks;
mod tray;
// Shared GUI parts (the azo apps use the same ones).
use azo_ui::{view, widgets};

use std::path::PathBuf;

fn main() -> eframe::Result {
    let mut linked = false;
    let mut background = false;
    let mut files: Vec<PathBuf> = Vec::new();
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "--linked" => linked = true,
            "--tray" => background = true,
            // Options of newer azo versions are not files.
            s if s.starts_with("--") => {}
            _ => files.push(PathBuf::from(a)),
        }
    }

    // Only one Silverazo: a second start hands its files to the running one, which comes to the front.
    let (tx, rx) = crossbeam_channel::unbounded();
    let ctx_slot: std::sync::Arc<std::sync::OnceLock<egui::Context>> = Default::default();
    let wake = {
        let slot = ctx_slot.clone();
        move || {
            if let Some(c) = slot.get() {
                c.request_repaint();
            }
        }
    };
    if !tasks::single_instance(tx.clone(), wake, &files) {
        return Ok(());
    }
    // Settings, library and AI models of the old "Argento" versions move to the Silverazo folders once.
    azo_link::config::migrate_from_old_name();
    // The PhotoCraft link moves to the folder shared by all azo apps once.
    azo_link::config::migrate_to_shared(&azo_link::SILVERAZO);

    let prefs = prefs::Prefs::load();
    i18n::init(&prefs.language);

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Silverazo")
            .with_inner_size([1400.0, 900.0])
            .with_min_inner_size([900.0, 600.0])
            // Started by the launcher next to PhotoCraft: use the whole screen (the saved size of
            // an earlier session can be small, e.g. after the window was minimised on Apply).
            .with_maximized(linked && !background)
            .with_icon(egui::IconData {
                rgba: tray::icon_rgba(64),
                width: 64,
                height: 64,
            })
            .with_drag_and_drop(true),
        // Don't remember the window size and place: one saved on a screen with other scaling
        // reopened the window at 77 x 100 pixels (and that also overrode with_maximized).
        // eframe restores a saved size even with persist_window off, so its state also moves to a
        // new file (`ui-state.ron`) that never gets a window entry; the old `app.ron` is ignored.
        persist_window: false,
        persistence_path: eframe::storage_dir("Silverazo").map(|d| d.join("ui-state.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "Silverazo",
        options,
        Box::new(move |cc| {
            let _ = ctx_slot.set(cc.egui_ctx.clone());
            add_symbol_font(&cc.egui_ctx);
            // SILVERAZO_DEBUG_UI=1 (debug builds) outlines the widgets under the pointer.
            #[cfg(debug_assertions)]
            if std::env::var_os("SILVERAZO_DEBUG_UI").is_some() {
                cc.egui_ctx.global_style_mut(|s| {
                    s.debug.show_widget_hits = true;
                    s.debug.show_interactive_widgets = true;
                });
            }
            Ok(Box::new(app::SilverazoApp::new(
                cc,
                prefs,
                linked,
                background,
                files,
                (tx, rx),
            )))
        }),
    )
}

/// The built-in fonts lack some icons (pin, reset arrow, dropdown arrow). Use the system's symbol font
/// as a fallback when it exists (Windows: Segoe UI Symbol); without it those icons show as boxes.
fn add_symbol_font(ctx: &egui::Context) {
    let candidates = [
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Apple Symbols.ttf",
    ];
    let Some(bytes) = candidates.iter().find_map(|p| std::fs::read(p).ok()) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "symbols".into(),
        std::sync::Arc::new(egui::FontData::from_owned(bytes)),
    );
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("symbols".into());
    }
    ctx.set_fonts(fonts);
}
