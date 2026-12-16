//! History, Undo/Redo and Snapshots (BUILD_PLAN §8.3) of Silverazo's settings. The logic is shared:
//! `azo_ui::history`.

use silverazo_core::settings::Settings;

/// Undo history of Silverazo settings.
pub type History = azo_ui::history::History<Settings>;
/// Snapshots of Silverazo settings.
pub type Snapshots = azo_ui::history::Snapshots<Settings>;
