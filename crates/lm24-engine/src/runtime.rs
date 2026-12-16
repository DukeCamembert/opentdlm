//! The runtime: start-up and the per-frame step.
//!
//! In the original, `RaceFrame` (`0x450aa0`) runs once per frame and contains the fixed simulation
//! step (`RaceSimulateCars`, `0x47a5e0`). Likewise, [`Runtime::frame`] takes the elapsed real time
//! and returns how many simulation steps to run (see [`lm24_core::fixed_timestep`]).

use std::path::PathBuf;

use lm24_core::fixed_timestep::FixedStepper;
use lm24_core::game_dir::{self, Track};

/// Start-up state of the engine.
#[derive(Debug)]
pub struct Runtime {
    /// Root of the game installation (read only).
    pub root: PathBuf,
    /// `true` if the installation looks valid (`Bin\lemans.exe` exists).
    pub installed: bool,
    /// The tracks found (`Data\trackNN\trackNN.trk`).
    pub tracks: Vec<Track>,
    /// The fixed-step simulation clock.
    pub clock: FixedStepper,
    /// Frames presented so far.
    pub frame_index: u64,
    /// Simulation steps run in total.
    pub sim_steps: u64,
}

impl Runtime {
    /// Starts the engine: finds the installation, lists the tracks and prepares the clock.
    ///
    /// Does not fail without an installation: returns a runtime with [`Runtime::installed`] set to
    /// `false`.
    pub fn boot() -> Self {
        let root = game_dir::root();
        let installed = game_dir::exists(&root);
        let tracks = game_dir::tracks(&root);
        Self {
            root,
            installed,
            tracks,
            clock: FixedStepper::new(),
            frame_index: 0,
            sim_steps: 0,
        }
    }

    /// One frame: advances the clock and returns how many simulation steps the caller must run now.
    pub fn frame(&mut self, real_dt: f32) -> u32 {
        self.frame_index += 1;
        let steps = self.clock.advance(real_dt);
        self.sim_steps += steps as u64;
        steps
    }

    /// A startup report as text, printed by `lm24-app`.
    pub fn report(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("lm24-engine {}\n", crate::VERSION));
        s.push_str(&format!("installation: {}\n", self.root.display()));
        s.push_str(&format!(
            "found: {}\n",
            if self.installed { "yes" } else { "no" }
        ));
        s.push_str(&format!("tracks: {}\n", self.tracks.len()));
        for t in &self.tracks {
            s.push_str(&format!("  {:>2}  {}\n", t.number, t.dir_name));
        }
        s.push_str(&format!(
            "fixed step: {:.4} s ({} Hz)\n",
            self.clock.step(),
            1.0 / self.clock.step()
        ));
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_never_enters_in_panic_without_install() {
        let rt = Runtime::boot();
        assert!(rt.report().contains("lm24-engine"));
        assert!(rt.report().contains("fixed step"));
    }

    #[test]
    fn frame_steps_add_without_depend_from_rate() {
        let mut a = Runtime::boot();
        let mut b = Runtime::boot();
        let mut pa = 0;
        let mut pb = 0;
        for _ in 0..30 {
            pa += a.frame(1.0 / 30.0);
        }
        for _ in 0..120 {
            pb += b.frame(1.0 / 120.0);
        }
        assert_eq!(pa, 30);
        assert!(
            (pb as i64 - pa as i64).abs() <= 1,
            "at 120 fps got {pb}, at 30 fps got {pa}"
        );
        assert_eq!(a.sim_steps, 30);
    }

    #[test]
    fn frame_count_does_not_play_in_fisica() {
        let mut rt = Runtime::boot();
        for _ in 0..10 {
            assert_eq!(rt.frame(0.0), 0);
        }
        assert_eq!(rt.frame_index, 10);
        assert_eq!(rt.sim_steps, 0);
    }
}
