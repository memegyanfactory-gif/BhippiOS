//! Phone mode: use Bhippi from a phone on the same Wi-Fi.
//!
//! Bhippi serves a small web app (a PWA, embedded in the exe) over HTTPS on
//! this PC's private LAN addresses. A phone pairs by scanning a QR code and
//! the PC allowing it once; after that it sees every project and chat live,
//! chats, talks to the Orchestrator, and drives the PC's mouse and keyboard.
//! See `docs/phone-mode-plan.md` for the design and its security choices.
//!
//! - [`lan`]: which addresses may listen and connect (private only).
//! - [`tls`]: the per-install CA and the server certificate.
//! - [`pairing`]: codes, the PC's Allow, hashed device tokens.
//! - [`server`]: HTTPS, the WebSocket and long-poll sessions, the hub.
//! - [`session`]: one phone's messages.
//! - [`host`], [`views`]: what the phone sees, from the core.
//! - [`voice`]: the phone's mic through Bhippi's speech engines.
//! - [`input`]: the trackpad and keyboard, through `SendInput`.
//! - [`qr`]: the QR code's modules for the app to paint.

pub mod assets;
pub mod host;
pub mod http;
pub mod input;
pub mod lan;
pub mod pairing;
pub mod server;
pub mod session;
pub mod tls;
pub mod views;
pub mod voice;

pub use host::{CoreHost, PhoneHost};
pub use input::{InputSink, SystemInput};
pub use pairing::{DEVICES_KEY, Device, Devices, PairRequest};
pub use server::{Bind, Connection, DEFAULT_PORT, PhoneOptions, PhoneServer};
pub use voice::{SystemVoice, VoiceBackend};

/// Setting: phone mode is on ("on"); off by default.
pub const ENABLED_KEY: &str = "phone.enabled";
/// Setting: phones may move the mouse and type ("off" to forbid); on by default.
pub const INPUT_KEY: &str = "phone.input";
/// Setting: the port phones connect to (default [`DEFAULT_PORT`]).
pub const PORT_KEY: &str = "phone.port";

/// What the app is told about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PhoneEvent {
    /// The phones waiting for Allow / Deny changed.
    Pairing,
    /// A phone was paired or removed.
    Devices,
    /// A phone connected or went away.
    Connections,
    /// A phone moved the mouse or typed (at most twice a second).
    Input { device: String },
}

/// What the app feeds the server: the core's updates, and "something else
/// changed" (hub notices: chats or projects made, renamed or removed).
#[derive(Debug, Clone)]
pub enum Tap {
    Update(bhippi_core::CoreUpdate),
    Changed,
}

/// The QR code for `text`: its width and the dark modules, row by row.
pub mod qr {
    pub fn modules(text: &str) -> Option<(usize, Vec<bool>)> {
        let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::M).ok()?;
        let width = code.width();
        let dark = code.to_colors().into_iter().map(|c| c == qrcode::Color::Dark).collect();
        Some((width, dark))
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn urls_make_square_codes() {
            let (w, dark) =
                super::modules("https://192.168.1.23:47820/#pair=ABCDEFGH23&fp=0011223344556677")
                    .unwrap();
            assert_eq!(dark.len(), w * w);
            assert!(w >= 21);
            assert!(dark.iter().any(|d| *d) && dark.iter().any(|d| !*d));
        }
    }
}

#[cfg(test)]
mod tests;
