//! # Steering wheel through DirectInput
//!
//! Does what the original `keydll.dll` does with the chosen controller, in a 64-bit program:
//!
//! - **opens** the device the same way (`FUN_10001780`): `DirectInputCreateA(0x500)` ->
//!   `CreateDevice` -> `IDirectInputDevice2A` -> cooperative level 9 (exclusive + background) ->
//!   axes in `±0xFFF` -> system centering off;
//! - **builds** the effects like `FUN_10001300`: the spring `{0, 7500, 7500, 0, 0, 0}`, the
//!   friction `{0, 1000, 0, 0, 0, 0}` (both playing) and the square wave `{10000, 0, 0, 100000}`
//!   (stopped), all with `dwFlags = 0x12`, gain 10000 and infinite duration. The two `ff_Crash`
//!   ramps are not built: the game never calls them;
//! - **applies** the game's four operations (`ff_AutoCentreGain`, `ff_RoadGrip`, `ff_RoughGround`,
//!   `ff_DoEffects`). Their arithmetic lives in [`lm24_engine::input::SteeringWheel`], the model of
//!   the DLL; this crate only carries the events it records to the device.
//!
//! ## Differences from the original (our choices)
//!
//! - Reads all 8 axes and 128 buttons (the DLL only sets the range of X and Y, and the game only
//!   reads those two).
//! - Runs in its own thread with a hidden window (DirectInput grants exclusive mode only to a
//!   process with a window): talking to a wheel can be slow and the game must not wait for it. The
//!   wheel can be plugged and unplugged while the game is running.
//! - Takes the motor only while the wheel is driving. The DLL opens the chosen device in exclusive
//!   mode for the whole race; here the wheel is connected alongside other devices, so it is opened
//!   shared (read only), and exclusive mode, with the effects, lasts only as long as the forces.
//! - **Safety:** if the game stops feeding the forces (pause, frozen window), the vibration stops
//!   after [`WITHOUT_GAME`]. In the original it kept playing during the pause.

use lm24_engine::input::{MAX_BUTTONS, MAX_AXES, CENTERED_POV};
use std::time::Duration;

#[cfg(windows)]
mod dinput;
#[cfg(windows)]
mod task;
#[cfg(windows)]
pub use task::SystemSteeringWheel;

/// Without game steps for this long, the vibration stops (our safety measure).
pub const WITHOUT_GAME: Duration = Duration::from_millis(500);

/// One reading of the wheel: the axes in `±0xFFF` (`lX`, `lY`, `lZ`, `lRx`, `lRy`, `lRz` and the
/// two sliders), the hats and the buttons, in DirectInput index order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub axes: [i32; MAX_AXES],
    pub pov: [i32; 4],
    pub buttons: [bool; MAX_BUTTONS],
}

impl Default for Reading {
    fn default() -> Self {
        Reading { axes: [0; MAX_AXES], pov: [CENTERED_POV; 4], buttons: [false; MAX_BUTTONS] }
    }
}

/// What is known about the wheel right now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct State {
    /// The name the system gives it (`None` = no wheel connected).
    pub name: Option<String>,
    /// The last reading.
    pub reading: Option<Reading>,
    /// Does the device have a force feedback motor?
    pub has_force: bool,
}

/// Without Windows there is no DirectInput, so there is never a wheel.
#[cfg(not(windows))]
pub struct SystemSteeringWheel;

#[cfg(not(windows))]
impl SystemSteeringWheel {
    pub fn open() -> Self {
        SystemSteeringWheel
    }
    pub fn state(&self) -> State {
        State::default()
    }
    pub fn forces(&mut self, _on: bool) {}
}

#[cfg(not(windows))]
impl lm24_engine::input::ForceFeedback for SystemSteeringWheel {
    fn auto_centre_gain(&mut self, _g: i32) {}
    fn road_grip(&mut self, _v: i32) {}
    fn rough_ground(&mut self, _magnitude: i32, _period: i32) {}
    fn do_effects(&mut self) {}
}
