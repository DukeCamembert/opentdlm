//! `lm24-engine`: the engine of the *Le Mans 24 Hours* rewrite.
//!
//! Holds the runtime, the simulation, the world, the scene description, the audio and the frontend.
//! It is pure Rust (no Bevy, no GPU): the window and the presentation live in `lm24-app`, so the
//! whole engine can be tested without opening anything.

pub mod attract_24h;
pub mod audio;
pub mod pits;
pub mod car_setup_7;
pub mod car;
pub mod car_codes;
pub mod input;
pub mod sparks;
pub mod frontend;
pub mod grid;
pub mod ai;
pub mod modes;
pub mod cd_music;
pub mod particles;
pub mod track;
pub mod render;
pub mod runtime;
pub mod select_track_demo;
pub mod sim;
pub mod ground;
pub mod car_shadow;
pub mod telemetry;
pub mod traffic;
pub mod trophies;
pub mod video;
pub mod world;

/// Engine version, shown in the startup report.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
