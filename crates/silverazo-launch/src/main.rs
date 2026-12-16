//! `silverazo-launch`: the "PhotoCraft (Silverazo linked)" shortcut. All logic lives in
//! `azo_link::launcher`; see there.
#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    // Settings, library and AI models of the old "Argento" versions move to the Silverazo folders once.
    let moved = azo_link::config::migrate_from_old_name();
    azo_link::launcher::main(&azo_link::SILVERAZO, moved);
}
