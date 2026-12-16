//! Which azo app uses the link. Everything app-specific in this crate (names, exchange file, layer
//! name, hotkey, single-instance port) comes from a [`LinkApp`].

/// One azo app that can be linked to PhotoCraft.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkApp {
    /// Product name shown to the user, e.g. "Silverazo".
    pub name: &'static str,
    /// Executable name without extension, e.g. "silverazo".
    pub exe: &'static str,
    /// Name of the layer the result becomes in PhotoCraft (PhotoCraft names a placed layer after the
    /// file, so the exchange file carries this name).
    pub layer_name: &'static str,
    /// File the active PhotoCraft image is exported to, inside the exchange folder.
    pub in_file: &'static str,
    /// Default global hotkey, e.g. "Ctrl+Alt+A".
    pub hotkey: &'static str,
    /// Local port the app listens on so only one copy runs; a second launch asks the first to show itself.
    pub instance_port: u16,
    /// Title of the tray icon.
    pub tray_title: &'static str,
}

/// The black-and-white editor.
pub const SILVERAZO: LinkApp = LinkApp {
    name: "Silverazo",
    exe: "silverazo",
    layer_name: "Silverazo B&W",
    in_file: "silverazo_in.tif",
    hotkey: "Ctrl+Alt+A",
    instance_port: 47877,
    tray_title: "Silverazo",
};

/// The colour-effects editor.
pub const COLORAZO: LinkApp = LinkApp {
    name: "Colorazo",
    exe: "colorazo",
    layer_name: "Colorazo",
    in_file: "colorazo_in.tif",
    hotkey: "Ctrl+Alt+C",
    instance_port: 47876,
    tray_title: "Colorazo",
};

/// Every known azo app (the launcher starts each one it finds installed).
pub const APPS: &[LinkApp] = &[SILVERAZO, COLORAZO];

impl LinkApp {
    /// File name of the executable on this platform.
    pub fn exe_file(&self) -> String {
        if cfg!(windows) {
            format!("{}.exe", self.exe)
        } else {
            self.exe.to_string()
        }
    }

    /// The app's own folders (settings, library), e.g. `%APPDATA%\silverazo\Silverazo`.
    pub fn dirs(&self) -> Option<directories::ProjectDirs> {
        directories::ProjectDirs::from("org", self.exe, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps_do_not_clash() {
        for (i, a) in APPS.iter().enumerate() {
            for b in &APPS[i + 1..] {
                assert_ne!(a.instance_port, b.instance_port);
                assert_ne!(a.hotkey, b.hotkey);
                assert_ne!(a.in_file, b.in_file);
                assert_ne!(a.layer_name, b.layer_name);
            }
            assert_ne!(a.instance_port, crate::config::DEFAULT_PORT);
        }
    }
}
