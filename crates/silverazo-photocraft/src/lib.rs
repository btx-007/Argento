//! PhotoCraft link for Silverazo.
//!
//! * [`transport`]: JSON lines over 127.0.0.1.
//! * [`client`]: authenticated client, [`client::fetch_active`] and [`client::send_back`].
//! * [`launch`]: starting PhotoCraft with the control channel.
//! * [`config`]: port, token file, exchange folder (shared by app and launcher).
//! * [`detect`]: finding `photocraft.exe`.
//!
//! Only commands confirmed in `docs/photocraft-api-findings.md` may be used here.

pub mod client;
pub mod config;
pub mod cursor;
pub mod detect;
pub mod launch;
pub mod transport;

pub use client::{fetch_active, result_path, send_back, FetchedImage, LinkError, PcClient};
pub use config::LinkConfig;
