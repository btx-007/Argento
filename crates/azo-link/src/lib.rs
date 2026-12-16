//! PhotoCraft link shared by the azo apps (Silverazo, Colorazo).
//!
//! * [`app`]: which app uses the link ([`LinkApp`]: names, exchange file, layer name, hotkey, port).
//! * [`transport`]: JSON lines over 127.0.0.1.
//! * [`client`]: authenticated client, [`client::fetch_active`] and [`client::send_back`].
//! * [`lock`]: the lock file that keeps two apps from talking to PhotoCraft at the same time.
//! * [`launch`]: starting PhotoCraft with the control channel.
//! * [`launcher`]: the whole "linked PhotoCraft" shortcut program (`silverazo-launch`, `colorazo-launch`).
//! * [`config`]: port, token file, exchange folder in the folder shared by all azo apps.
//! * [`detect`]: finding `photocraft.exe`.
//!
//! Only commands confirmed in `Silverazo/docs/photocraft-api-findings.md` may be used here.

pub mod app;
pub mod client;
pub mod config;
pub mod cursor;
pub mod detect;
pub mod launch;
pub mod launcher;
pub mod lock;
pub mod transport;

pub use app::{LinkApp, APPS, COLORAZO, SILVERAZO};
pub use client::{fetch_active, result_path, send_back, FetchedImage, LinkError, PcClient};
pub use config::LinkConfig;
