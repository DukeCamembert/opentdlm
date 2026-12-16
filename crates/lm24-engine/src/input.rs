//! Input: the device (keyboard, mouse, wheel, pad) → the game state, and the device side of force
//! feedback (spring, friction, vibration).
//!
//! - `_key_checkAll` (`keydll.dll` `0x10001d20`) reads keyboard → mouse → joystick, in this order.
//! - Axes are worth `±0xFFF`, with a digital threshold of `±0x800` (`0x450e1c`–`0x450e34`).
//! - The 15 actions come from a 200 B record per controller (`ReadControllerInput`, `0x401840`).
//! - `SamplePlayerInput` (`0x401050`) builds the stimulus of each step.
//!
//! Improvements over the original: up to 8 axes, 128 buttons and POVs, a clutch axis, and a pad and
//! a wheel working next to the keyboard. The real device is read by `lm24-input-windows` and
//! `lm24-app`.

use lm24_data::car_sim::{StepInputs, GEAR_SLOTS};
use lm24_data::car_ffb::FfbOutput;
use lm24_data::keydll::{
    self, Profile, ACTIONS, AXIS_HALF, CAR_STEER_ONE, KB_KEYS,
    KEYBOARD_DEFAULTS,
};

//
// Constants
//

/// Pedal ceiling in the game state: `0xF00` = 3840, not `0xFFF` (`0x40156d`/`0x401583`). The same
/// `sim::CAP_PEDAL`.
pub const PEDAL_CAP: i32 = crate::sim::CAP_PEDAL;

/// Axis threshold: `±0x800` = half scale (`0x450e1c`–`0x450e34`).
pub const AXIS_THRESHOLD: i32 = AXIS_HALF;

/// Maximum value of an axis or button: `0xFFF` (`0x401840`).
pub const MAX_AXIS: i32 = lm24_data::keydll::INPUT_MAX;

/// Full steering: `±0x1000` (`0x4011f4`).
pub const MAX_DIRECTION: i32 = CAR_STEER_ONE;

/// How many keys (scancodes) the keyboard has: 256.
pub const KEYS: usize = KB_KEYS;

/// Device axes (improvement): X, Y, Z, Rx, Ry, Rz, slider 0 and slider 1.
pub const MAX_AXES: usize = 8;

/// Device buttons (improvement): up to 128. The original's `DIJOYSTATE` has 32.
pub const MAX_BUTTONS: usize = 128;

/// `0xFFFFFFFF`: POV centred (DirectInput returns `-1`).
pub const CENTERED_POV: i32 = -1;

/// The four POV directions (in hundredths of a degree, as DirectInput).
pub const POV_TOP: i32 = 0;
/// Right (`9000`).
pub const RIGHT_POV: i32 = 9000;
/// Down (`18000`).
pub const LOW_POV: i32 = 18000;
/// Left (`27000`).
pub const LEFT_POV: i32 = 27000;

//
// Axis names (the DirectInput convention)
//

/// `0`, `lX` (the wheel; the steering axis in the original).
pub const AXIS_X: usize = 0;
/// `1`, `lY` (the combined throttle/brake axis in the original).
pub const AXIS_Y: usize = 1;
/// `2`, `lZ` (the throttle on a modern wheel).
pub const AXIS_Z: usize = 2;
/// `3` — `lRx`.
pub const AXIS_RX: usize = 3;
/// `4` — `lRy`.
pub const AXIS_RY: usize = 4;
/// `5`, `lRz` (the brake on a modern wheel).
pub const AXIS_RZ: usize = 5;
/// `6` — o *slider* 0.
pub const AXIS_SLIDER0: usize = 6;

//
// The device (synthetic state)
//

/// State of a controller, filled by the caller; there is no device API here. Axes are in `±0xFFF`,
/// the scale the DLL asks DirectInput for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// 256 positions indexed by scancode (like `DAT_00708464`).
    pub keyboard: [bool; KEYS],
    /// `lX`, `lY`, `lZ` of the mouse (the delta).
    pub delta_mouse: [i32; 3],
    /// Mouse buttons.
    pub button_mouse: [bool; 8],
    /// Up to 8 axes, in `±0xFFF` (X at [`AXIS_X`], Y at [`AXIS_Y`], …).
    pub axes: [i32; MAX_AXES],
    /// Up to 128 buttons (the original has 32).
    pub buttons: [bool; MAX_BUTTONS],
    /// 4 POVs/hats (`-1` = centred; otherwise degrees × 100).
    pub pov: [i32; 4],
    /// `true` for an analog controller (`+0x90` of the record).
    pub analog: bool,
    /// The player turned force feedback on (`+0xb4` of the record).
    pub ffb_on: bool,
}

impl Default for Device {
    fn default() -> Self {
        Device {
            keyboard: [false; KEYS],
            delta_mouse: [0; 3],
            button_mouse: [false; 8],
            axes: [0; MAX_AXES],
            buttons: [false; MAX_BUTTONS],
            pov: [CENTERED_POV; 4],
            analog: false,
            ffb_on: false,
        }
    }
}

impl Device {
    /// A neutral controller (nothing pressed, axes at 0).
    pub fn new() -> Device {
        Device::default()
    }

    /// A controller with only the given keys (scancodes) pressed.
    pub fn with_keys(keys: &[u8]) -> Device {
        let mut d = Device::default();
        for &t in keys {
            d.load_key(t);
        }
        d
    }

    /// Presses a key by scancode (for example `0x1E` = `A`).
    pub fn load_key(&mut self, scancode: u8) -> &mut Device {
        if (scancode as usize) < KEYS {
            self.keyboard[scancode as usize] = true;
        }
        self
    }

    /// Sets an axis (`±0xFFF`).
    pub fn with_axis(mut self, axis: usize, value: i32) -> Device {
        if axis < MAX_AXES {
            self.axes[axis] = value.clamp(-MAX_AXIS, MAX_AXIS);
        }
        self
    }

    /// Presses a controller button.
    pub fn with_button(mut self, button: usize) -> Device {
        if button < MAX_BUTTONS {
            self.buttons[button] = true;
        }
        self
    }

    /// Presses a mouse button.
    pub fn with_mouse_button(mut self, button: usize) -> Device {
        if button < self.button_mouse.len() {
            self.button_mouse[button] = true;
        }
        self
    }

    /// Sets a POV direction (in hundredths of a degree).
    pub fn with_pov(mut self, index: usize, value: i32) -> Device {
        if index < self.pov.len() {
            self.pov[index] = value;
        }
        self
    }

    /// Marks the controller as analog (`+0x90 = 1`).
    pub fn analog(mut self) -> Device {
        self.analog = true;
        self
    }

    /// Value of an axis (`0` if out of range).
    pub fn axis(&self, axis: usize) -> i32 {
        self.axes.get(axis).copied().unwrap_or(0)
    }

    /// Whether a button is pressed (out of range = no).
    pub fn button(&self, button: usize) -> bool {
        self.buttons.get(button).copied().unwrap_or(false)
    }

    /// Whether POV `index` points to `direction` (in hundredths of a degree), within a ±45° cone.
    pub fn pov_in(&self, index: usize, direction: i32) -> bool {
        let v = match self.pov.get(index) {
            Some(&v) if v != CENTERED_POV => v,
            _ => return false,
        };
        let octant = ((v + 4500).div_euclid(9000)).rem_euclid(4);
        octant * 9000 == direction
    }
}

//
// The mapping (configurable): 15 actions
//

/// Side of an axis: `Negative` is the `-0xFFF` side (`Y−` = throttle) and `Positive` the other
/// (`Y+` = brake).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sense {
    /// Negative side of the axis (`0x64`/`0x66`).
    Negative,
    /// Positive side of the axis (`0x65`/`0x67`).
    Positive,
}

impl Sense {
    /// Whether the axis value is on this side.
    pub fn accept(self, v: i32) -> bool {
        match self {
            Sense::Negative => v < 0,
            Sense::Positive => v > 0,
        }
    }
}

/// How an analog axis becomes a value: the original's steering rule (rescales the dead zone,
/// `0x401a9e`–`0x401b3b`), its pedal rule (only cuts the dead zone, `0x401b3b`–`0x401b7c`) and the
/// extra axes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Steering (`0x66`/`0x67`): `(v ∓ dz) × 0x1000 / (0x1000 − dz)`, rescaled.
    Direction,
    /// Pedal (`0x64`/`0x65`): only cuts the dead zone and returns the magnitude.
    Pedal,
    /// Extra axis (improvement): cuts the dead zone and returns the magnitude.
    Generic,
}

/// A binding: where an action is on the controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Binding {
    /// Action without key/button (`0xFF` in the original).
    Nothing,
    /// A keyboard key, by scancode.
    ///
    /// Quirk of the original: a scancode `< 0x20` also responds to the controller button with the
    /// same index (`read_controller_input`).
    Key(u8),
    /// A mouse button.
    Mouse(u8),
    /// A controller button (0..127; the original only has 0..31).
    Button(u8),
    /// An axis (0..7), with its side and rule.
    Axis {
        /// Axis index (from [`AXIS_X`]).
        axis: u8,
        /// The side that counts.
        sense: Sense,
        /// How the analog value is converted.
        rule: Rule,
    },
    /// A POV/hat (improvement): `direction` in hundredths of a degree.
    Pov {
        /// POV index (0..3).
        index: u8,
        /// Direction ([`POV_TOP`]…[`LEFT_POV`]).
        direction: i32,
    },
}

/// The mapping of a controller: the original's 15 actions (named in
/// [`lm24_data::keydll::ACTION_NAMES`]) plus dead zones and sensitivities, the same information as
/// the 200 B record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mapping {
    /// The 15 actions, in record order (`+0xb8..+0xc6`).
    pub bindings: [Binding; ACTIONS],
    /// `+0x90`: `1` = analog controller (scaled axes), `0` = digital (threshold).
    pub analog: bool,
    /// `+0x9c`: dead zone of the steering axis (`dZX`).
    pub dead_zone_x: i32,
    /// `+0xa0`: dead zone of the pedal axis (`dZY`).
    pub dead_zone_y: i32,
    /// `+0xa4`: divisor of the steering axis (`senX`); `0x1000` = factor 1.
    pub sens_x: i32,
    /// `+0xa8`: divisor of the pedal axis (`senY`).
    pub sens_y: i32,
    /// `+0xb4`: `1` = the player turned force feedback on.
    pub ffb_on: bool,
    /// The clutch (improvement; the original has none): index of its axis, `None` = no clutch.
    pub clutch: Option<u8>,
}

impl Default for Mapping {
    fn default() -> Self {
        Mapping {
            bindings: [Binding::Nothing; ACTIONS],
            analog: false,
            dead_zone_x: 0,
            dead_zone_y: 0,
            sens_x: 0,
            sens_y: 0,
            ffb_on: false,
            clutch: None,
        }
    }
}

/// USB vendors of wheels (MOZA `346e`, Fanatec `0eb7`, Thrustmaster `044f`).
const STEERING_WHEELS_VENDORS: [u16; 3] = [0x346e, 0x0eb7, 0x044f];

/// Whether this device is a wheel (and not a pad), by USB vendor or by name.
pub fn is_steering_wheel(vendor: Option<u16>, name: Option<&str>) -> bool {
    if vendor.is_some_and(|v| STEERING_WHEELS_VENDORS.contains(&v)) {
        return true;
    }
    let name = name.unwrap_or("").to_ascii_lowercase();
    ["wheel", "moza", "fanatec", "thrustmaster"]
        .iter()
        .any(|p| name.contains(p))
}

impl Mapping {
    /// The keyboard mapping: the 15 default keys (`0x4016c0`, `frontend.dll` `0x10030d3e` and
    /// `Bin\lemans.ini` `0x98`).
    pub fn keyboard() -> Mapping {
        let mut bindings = [Binding::Nothing; ACTIONS];
        for (i, &t) in KEYBOARD_DEFAULTS.iter().enumerate() {
            bindings[i] = Binding::Key(t);
        }
        Mapping {
            bindings,
            analog: false,
            dead_zone_x: 0,
            dead_zone_y: 0,
            sens_x: 0,
            sens_y: 0,
            ffb_on: false,
            clutch: None,
        }
    }

    /// Converts the game's record (`keydll::Profile`, 200 B per controller) into the configurable
    /// mapping, following `ReadControllerInput` (`0x40188e`–`0x4019a5`).
    pub fn from_record(p: &Profile) -> Mapping {
        let mut bindings = [Binding::Nothing; ACTIONS];
        for (i, &code) in p.keys.iter().enumerate() {
            bindings[i] = if p.analog == 0 {
                if code == keydll::CODE_NONE {
                    Binding::Nothing
                } else {
                    Binding::Key(code)
                }
            } else {
                match code {
                    c if c <= keydll::CODE_BUTTON_MAX => Binding::Button(c),
                    keydll::AXIS_Y_NEG => Binding::Axis {
                        axis: AXIS_Y as u8,
                        sense: Sense::Negative,
                        rule: Rule::Pedal,
                    },
                    keydll::AXIS_Y_POS => Binding::Axis {
                        axis: AXIS_Y as u8,
                        sense: Sense::Positive,
                        rule: Rule::Pedal,
                    },
                    keydll::AXIS_X_NEG => Binding::Axis {
                        axis: AXIS_X as u8,
                        sense: Sense::Negative,
                        rule: Rule::Direction,
                    },
                    keydll::AXIS_X_POS => Binding::Axis {
                        axis: AXIS_X as u8,
                        sense: Sense::Positive,
                        rule: Rule::Direction,
                    },
                    _ => Binding::Nothing,
                }
            };
        }
        Mapping {
            bindings,
            analog: p.analog != 0,
            dead_zone_x: p.deadzone_x & 0x0fff,
            dead_zone_y: p.deadzone_y & 0x0fff,
            sens_x: p.sens_x,
            sens_y: p.sens_y,
            ffb_on: p.ffb_on != 0,
            // The 200 B record has no clutch field.
            clutch: None,
        }
    }

    /// The inverse of [`Mapping::from_record`]. A `Pov` (unknown to the original) becomes `0xFF`.
    pub fn to_record(&self) -> Profile {
        let mut keys = [keydll::CODE_NONE; ACTIONS];
        for (i, l) in self.bindings.iter().enumerate() {
            keys[i] = match *l {
                Binding::Nothing => keydll::CODE_NONE,
                Binding::Key(sc) => sc,
                Binding::Mouse(b) => b,
                Binding::Button(b) => b,
                Binding::Axis { axis, sense, .. } => match (axis as usize, sense) {
                    (0, Sense::Negative) => keydll::AXIS_X_NEG,
                    (0, Sense::Positive) => keydll::AXIS_X_POS,
                    (1, Sense::Negative) => keydll::AXIS_Y_NEG,
                    (1, Sense::Positive) => keydll::AXIS_Y_POS,
                    _ => keydll::CODE_NONE,
                },
                Binding::Pov { .. } => keydll::CODE_NONE,
            };
        }
        Profile {
            analog: if self.analog { 1 } else { 0 },
            num_buttons: 0,
            ffb: if self.ffb_on { 1 } else { 0 },
            deadzone_x: self.dead_zone_x,
            deadzone_y: self.dead_zone_y,
            sens_x: self.sens_x,
            sens_y: self.sens_y,
            ffb_on: if self.ffb_on { 1 } else { 0 },
            keys,
        }
    }

    /// Default mapping of a modern wheel (improvement): the wheel on axis X, the throttle on Z and
    /// the brake on Rz. The original joins both pedals on Y.
    pub fn modern_steering_wheel() -> Mapping {
        let mut m = Mapping {
            analog: true,
            sens_x: MAX_DIRECTION,
            sens_y: MAX_DIRECTION,
            dead_zone_x: 0,
            dead_zone_y: 0,
            ffb_on: true,
            // The clutch: the slider (axis 6). Improvement; the original has none.
            clutch: Some(AXIS_SLIDER0 as u8),
            ..Mapping::default()
        };
        m.bindings[0] = Binding::Axis {
            axis: AXIS_Z as u8,
            sense: Sense::Positive,
            rule: Rule::Pedal,
        };
        m.bindings[1] = Binding::Axis {
            axis: AXIS_RZ as u8,
            sense: Sense::Positive,
            rule: Rule::Pedal,
        };
        m.bindings[2] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Negative,
            rule: Rule::Direction,
        };
        m.bindings[3] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Positive,
            rule: Rule::Direction,
        };
        m.bindings[4] = Binding::Button(4);
        m.bindings[5] = Binding::Button(5);
        m.bindings[6] = Binding::Button(6);
        m.bindings[7] = Binding::Button(7);
        m.bindings[8] = Binding::Button(8);
        m.bindings[9] = Binding::Button(9);
        m.bindings[10] = Binding::Button(10);
        m.bindings[11] = Binding::Pov {
            index: 0,
            direction: POV_TOP,
        };
        m.bindings[12] = Binding::Pov {
            index: 0,
            direction: LOW_POV,
        };
        m.bindings[13] = Binding::Pov {
            index: 0,
            direction: LEFT_POV,
        };
        m.bindings[14] = Binding::Pov {
            index: 0,
            direction: RIGHT_POV,
        };
        m
    }

    /// Default mapping of a pad, as seen on a DualShock 4: pedals on the triggers, steering on the
    /// left stick, gears on ×/□, cameras on the D-pad.
    pub fn controller() -> Mapping {
        let mut m = Mapping {
            analog: true,
            sens_x: MAX_DIRECTION,
            sens_y: MAX_DIRECTION,
            dead_zone_x: 0,
            dead_zone_y: 0,
            ffb_on: false,
            // The pad has no clutch axis.
            clutch: None,
            ..Mapping::default()
        };
        // 1/2: the pedals on the triggers (separate axes, as on a modern wheel).
        m.bindings[0] = Binding::Axis {
            axis: AXIS_RY as u8,
            sense: Sense::Positive,
            rule: Rule::Pedal,
        };
        m.bindings[1] = Binding::Axis {
            axis: AXIS_RX as u8,
            sense: Sense::Positive,
            rule: Rule::Pedal,
        };
        // 3/4: steering on the left stick.
        m.bindings[2] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Negative,
            rule: Rule::Direction,
        };
        m.bindings[3] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Positive,
            rule: Rule::Direction,
        };
        // 5/6: gears on ×/□.
        m.bindings[4] = Binding::Button(1);
        m.bindings[5] = Binding::Button(0);
                                           // 7/8/9: lights, look back and view.
        m.bindings[6] = Binding::Button(10);
        m.bindings[7] = Binding::Button(4);
        m.bindings[8] = Binding::Button(5);
                                           // 10/11: "rev up/down": R3 and Share.
        m.bindings[9] = Binding::Button(11); // R3: revup
        // The touchpad (13) does not reach the game, and Xbox pads do not have it.
        m.bindings[10] = Binding::Button(8); // Share (View no Xbox): revdown
                                             // 12..15: the camera on the D-pad.
        m.bindings[11] = Binding::Pov {
            index: 0,
            direction: POV_TOP,
        };
        m.bindings[12] = Binding::Pov {
            index: 0,
            direction: LOW_POV,
        };
        m.bindings[13] = Binding::Pov {
            index: 0,
            direction: LEFT_POV,
        };
        m.bindings[14] = Binding::Pov {
            index: 0,
            direction: RIGHT_POV,
        };
        m
    }

    /// Whether action `action` (1..15) of a map is pressed (the fallback key or the value): the
    /// criterion of `tight` in [`InputState::run_step`].
    fn tight(&self, action: usize, d: &Device) -> bool {
        self.key_of(action, d) || self.value(action, d) != 0
    }

    /// Whether the binding of action `action` is a key and is pressed.
    fn key_of(&self, action: usize, d: &Device) -> bool {
        match self.bindings.get(action.wrapping_sub(1)) {
            Some(&Binding::Key(sc)) => hurry_key(d, sc),
            _ => false,
        }
    }

    /// Steering of a map (actions 3 and 4; `0x401194`/`0x4011a8`), in `±0x1000`.
    fn direction(&self, d: &Device) -> i32 {
        let left = self.value(3, d);
        let right = self.value(4, d);
        if !self.analog {
            // Digital (`0x4011f4`): left wins; always ±0x1000.
            if left != 0 || self.key_of(3, d) {
                MAX_DIRECTION
            } else if right != 0 || self.key_of(4, d) {
                -MAX_DIRECTION
            } else {
                0
            }
        } else if left != 0 {
            left
        } else if right != 0 {
            -right
        } else if self.key_of(3, d) {
            MAX_DIRECTION
        } else if self.key_of(4, d) {
            -MAX_DIRECTION
        } else {
            0
        }
    }

    /// A pedal of a map (action 1 or 2; `0x401247`/`0x4012af`), masked with `0xF00`.
    fn pedal(&self, action: usize, d: &Device) -> i32 {
        let mut v = self.value(action, d);
        if v == 0 && self.key_of(action, d) {
            v = MAX_AXIS;
        }
        v & PEDAL_CAP
    }

    /// The divisor (`sens`) of a rule.
    fn sens(&self, rule: Rule) -> i32 {
        match rule {
            Rule::Direction => self.sens_x,
            Rule::Pedal | Rule::Generic => self.sens_y,
        }
    }

    /// The dead zone of a rule.
    fn dead_zone(&self, rule: Rule) -> i32 {
        match rule {
            Rule::Direction => self.dead_zone_x,
            Rule::Pedal | Rule::Generic => self.dead_zone_y,
        }
    }

    /// The value (`0..0xFFF`) of an action for a device, as `ReadControllerInput` (`0x401840`)
    /// does, extended to axes 2..7 and POVs.
    pub fn value(&self, action: usize, d: &Device) -> i32 {
        let l = match self.bindings.get(action.wrapping_sub(1)) {
            Some(&l) => l,
            None => return 0,
        };
        match l {
            Binding::Nothing => 0,
            Binding::Key(sc) => {
                if hurry_key(d, sc) {
                    MAX_AXIS
                } else {
                    0
                }
            }
            Binding::Mouse(b) => {
                if d.button_mouse.get(b as usize).copied().unwrap_or(false) {
                    MAX_AXIS
                } else {
                    0
                }
            }
            Binding::Button(b) => {
                if d.button(b as usize) {
                    MAX_AXIS
                } else {
                    0
                }
            }
            Binding::Pov { index, direction } => {
                if d.pov_in(index as usize, direction) {
                    MAX_AXIS
                } else {
                    0
                }
            }
            Binding::Axis {
                axis,
                sense,
                rule,
            } => {
                let raw = d.axis(axis as usize);
                if !self.analog {
                    // The digital path (`0x4018b2`–`0x4019a5`): threshold, no scaling.
                    if sense.accept(raw) && raw.abs() > AXIS_THRESHOLD {
                        raw.abs()
                    } else {
                        0
                    }
                } else {
                    let v = axis_scale(raw, self.sens(rule));
                    match rule {
                        Rule::Direction => {
                            // Clamped to one side: `0x66` at `-0xFFF`, `0x67` at `+0xFFF`.
                            let v = match sense {
                                Sense::Negative => v.max(-MAX_AXIS),
                                Sense::Positive => v.min(MAX_AXIS),
                            };
                            let dz = self.dead_zone(rule) & 0x0fff;
                            let den = MAX_DIRECTION - dz;
                            if den <= 0 {
                                return 0;
                            }
                            match sense {
                                Sense::Negative => {
                                    if v < -dz {
                                        ((-dz - v) * MAX_DIRECTION) / den
                                    } else {
                                        0
                                    }
                                }
                                Sense::Positive => {
                                    if v > dz {
                                        ((v - dz) * MAX_DIRECTION) / den
                                    } else {
                                        0
                                    }
                                }
                            }
                        }
                        Rule::Pedal | Rule::Generic => {
                            let dz = self.dead_zone(rule) & 0x0fff;
                            let v = match sense {
                                Sense::Negative => v.max(-MAX_AXIS),
                                Sense::Positive => v.min(MAX_AXIS),
                            };
                            if sense.accept(v) && v.abs() > dz {
                                v.abs()
                            } else {
                                0
                            }
                        }
                    }
                }
            }
        }
    }

    /// The clutch (improvement): `Some(0..=0x1000)`, with `0` = pedal up and `0x1000` = fully
    /// pressed, from the axis given by [`Mapping::clutch`]. `None` without a clutch.
    pub fn clutch(&self, d: &Device) -> Option<u16> {
        let axis = self.clutch? as usize;
        let v = d.axis(axis) as i64;
        let max = MAX_AXIS as i64;
        Some((((v + max) * 0x1000) / (2 * max)).clamp(0, 0x1000) as u16)
    }
}

/// `0x401aab`: `(0x1000000 / sens) × raw >> 12`, the raw axis in the input scale. With `sens =
/// 0x1000` the factor is 1. With `sens = 0` the original divides by zero; here it returns `0`.
fn axis_scale(raw: i32, sens: i32) -> i32 {
    if sens == 0 {
        return 0;
    }
    ((0x0100_0000i32.wrapping_div(sens)).wrapping_mul(raw)) >> 12
}

/// Whether key `sc` is pressed.
///
/// Quirk of the original: for a code `< 0x20`, `ReadControllerInput` (`0x4018a0`) returns the
/// controller button with the same index.
fn hurry_key(d: &Device, sc: u8) -> bool {
    let in_keyboard = d.keyboard.get(sc as usize).copied().unwrap_or(false);
    let in_button = (sc as usize) <= keydll::CODE_BUTTON_MAX as usize && d.button(sc as usize);
    in_keyboard || in_button
}

//
// The stimulus of a step (SamplePlayerInput)
//

/// What the player asks for in a step, in game units: what `SamplePlayerInput` (`0x401050`) writes
/// in the block `0x6eafc8 + slot*0x14`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerStimulus {
    /// Throttle, `0..0xF00` (`0x40156d`).
    pub throttle: i32,
    /// Brake, `0..0xF00` (`0x401583`).
    pub brake: i32,
    /// Steering, `-0x1000..+0x1000`; positive = left (`0x4011f4`).
    pub direction: i32,
    /// Requested gear (`0..7`; see [`GearBox`]).
    pub gear: i32,
    /// The 6 button bits of the packet (`0x401790`: up, down, lights, dead, +view, −view).
    pub buttons: u32,
    /// The player asked to shift up (action 5).
    pub go_up: bool,
    /// The player asked to shift down (action 6).
    pub go_down: bool,
    /// Lights (action 7).
    pub lights: bool,
    /// Look back (action 8).
    pub step_back: bool,
    /// Change view (action 9).
    pub view: bool,
    /// Action 10 of the record (`revup` of the packet).
    pub revup: bool,
    /// Action 11 (`revdown`).
    pub revdown: bool,
    /// The four camera actions (12..15: up, down, left, right).
    pub camera: [bool; 4],
    /// The clutch (improvement): `0` = pedal up, `0x1000` = fully pressed, from
    /// [`Mapping::clutch`]. Not one of the 15 actions.
    pub clutch: u16,
}

impl PlayerStimulus {
    /// Builds the [`StepInputs`] of the fixed step. The race fields (wet and so on) keep their
    /// defaults: they do not come from the input.
    pub fn to_step_inputs(&self) -> StepInputs {
        StepInputs {
            throttle: self.throttle,
            brake: self.brake,
            steer: self.direction,
            gear: self.gear,
            ..StepInputs::default()
        }
    }
}

/// The player's gearbox: the up/down request, on the edge (a held key does not shift on every
/// step). The automatic of `PlayerDrive` (`0x439410`) is elsewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GearBox {
    /// Current gear (`0..7`, index of `car_sim::GEAR_SLOTS`; `0` = reverse).
    pub gear: i32,
    go_up_before: bool,
    go_down_before: bool,
    /// `car+0x25d0`: the lock after a shift of the automatic: positive (down or `g < 1`) / negative
    /// (up); moves towards 0 by 1 per frame.
    lock: i32,
    /// `car+0x251d`: the "gear changed" flag, which the shift sound (`0x2e`, player only) consumes
    /// (`FUN_0047d270`).
    pub swap_crack: bool,
}

impl Default for GearBox {
    fn default() -> Self {
        GearBox {
            gear: 1,
            go_up_before: false,
            go_down_before: false,
            lock: 0,
            swap_crack: false,
        }
    }
}

impl GearBox {
    /// A gearbox in 1st (index 1).
    pub fn new() -> GearBox {
        GearBox::default()
    }

    /// `car+0x25d0 ≠ 0`: a shift is in progress.
    pub fn in_pass(&self) -> bool {
        self.lock != 0
    }

    /// `car+0x25d0`: the shift timer (−6 going up, +6 otherwise; moves towards 0 by 1 per tick).
    /// The HUD only draws the gear at 0.
    pub fn timer(&self) -> i32 {
        self.lock
    }

    /// Only the rising edges of the keys, without changing the gear: `(go_up, go_down)`. The
    /// original's bytes `DAT_006eafd6/d7` are levels.
    pub fn flanks(&mut self, go_up: bool, go_down: bool) -> (bool, bool) {
        let climbs = go_up && !self.go_up_before;
        let descends = go_down && !self.go_down_before;
        self.go_up_before = go_up;
        self.go_down_before = go_down;
        (climbs, descends)
    }

    /// A gearbox step: shifts only on the rising edge of the button.
    pub fn run_step(&mut self, go_up: bool, go_down: bool) {
        let (climbs, descends) = self.flanks(go_up, go_down);
        let before = self.gear;
        if climbs {
            self.gear = (self.gear + 1).min(GEAR_SLOTS as i32 - 1);
        }
        if descends {
            self.gear = (self.gear - 1).max(0);
        }
        if self.gear != before {
            self.swap_crack = true;
        }
    }
}

//
// The input state (_key_checkAll + SamplePlayerInput)
//

/// The player's state: the device, the two maps (the slot in use and record 0) and the gearbox.
/// Both maps are needed because the original reads actions 1..4 from the record in use and 5..11
/// from record 0.
#[derive(Debug, Clone)]
pub struct InputState {
    /// State of the controller (filled by the caller).
    pub device: Device,
    /// The map of the controller in use (`base + 0x20208 + slot*200`).
    pub slot: Mapping,
    /// The map of record 0 (the keyboard).
    pub record0: Mapping,
    /// The player's gearbox.
    pub box_: GearBox,
    /// The map of the pad connected next to the keyboard (improvement; the original uses one
    /// controller at a time). With `Some`, each action joins the keyboard ([`Self::slot`]) and the
    /// pad.
    pub controller: Option<Mapping>,
    /// The wheel (improvement), next to the keyboard and the pad, with its own device and map,
    /// because its axes are not those of the pad.
    pub steering_wheel: Option<(Device, Mapping)>,
    /// The player is driving with an analog device (pad or wheel), not the keyboard. See
    /// [`Self::update_device_in_usage`] and [`Self::analog`].
    pub analog_in_usage: bool,
    /// The last driving was with the keyboard: the wheel gets no forces and the steering of the
    /// other devices does not count until they are used again.
    pub keyboard_in_usage: bool,
    /// `true` = as the original (actions 5..11 come from record 0).
    pub quirk_record0: bool,
    /// The player chose the automatic gearbox in the menu (`Transmission::Automatic`). Only stored
    /// here: the app passes it to the simulation.
    pub automatic: bool,
}

impl InputState {
    /// A state with a map; record 0 is the keyboard (as in `RaceFrame`, `FUN_00450320`).
    pub fn new(slot: Mapping) -> InputState {
        InputState {
            device: Device::new(),
            slot,
            record0: Mapping::keyboard(),
            box_: GearBox::new(),
            controller: None,
            steering_wheel: None,
            analog_in_usage: false,
            keyboard_in_usage: false,
            quirk_record0: true,
            automatic: false,
        }
    }

    /// The map action `action` (1..15) comes from, applying the record 0 quirk.
    pub fn action_map(&self, action: usize) -> &Mapping {
        if self.quirk_record0 && action >= 5 && action <= 11 {
            &self.record0
        } else {
            &self.slot
        }
    }

    /// Whether action `action` (1..15) is pressed now (key or button/axis), without touching the
    /// gearbox; the same criterion as `tight` in [`Self::run_step`].
    pub fn loaded_action(&self, action: usize) -> bool {
        let d = &self.device;
        self.action_map(action).tight(action, d)
            || self.to_side().any(|(d, m)| m.tight(action, d))
    }

    /// Whether the request comes from an analog controller (`+0x90` of the record in use).
    /// `PlayerDrive` then applies it directly (`0x439b0a`), without the key ramps.
    pub fn analog(&self) -> bool {
        self.slot.analog || self.analog_in_usage
    }

    /// With several devices connected, the last one used for driving counts: a driving key selects
    /// the keyboard; a pedal, or steering past half travel, selects the analog device.
    pub fn update_device_in_usage(&mut self) {
        let keyboard = (1..=4).any(|a| self.slot.tight(a, &self.device));
        let analog = self.to_side().any(|(d, m)| {
            m.analog
                && (m.pedal(1, d) > 0 || m.pedal(2, d) > 0 || m.direction(d).abs() > AXIS_THRESHOLD)
        });
        self.keyboard_in_usage = keyboard || (self.keyboard_in_usage && !analog);
        self.analog_in_usage = if self.to_side().next().is_none() || keyboard {
            false
        } else {
            analog || self.analog_in_usage
        };
    }

    /// The devices next to the keyboard (pad and wheel): device and map of each.
    fn to_side(&self) -> impl Iterator<Item = (&Device, &Mapping)> {
        let controller = self.controller.as_ref().map(|m| (&self.device, m));
        controller.into_iter().chain(self.steering_wheel.as_ref().map(|(d, m)| (d, m)))
    }

    /// An input step: `SamplePlayerInput` (`0x401050`), once per step. Read order: keyboard → mouse
    /// → joystick.
    pub fn run_step(&mut self) -> PlayerStimulus {
        let d = &self.device;

        // Steering (actions 3 and 4; `0x401194`/`0x4011a8`). Keyboard first; the other devices only
        // count when not driving with it, otherwise a wheel left off centre would keep the car from
        // going straight.
        let mut direction = self.slot.direction(d);
        if direction == 0 && !self.keyboard_in_usage {
            direction = self
                .to_side()
                .map(|(d, m)| m.direction(d))
                .max_by_key(|v| v.abs())
                .unwrap_or(0);
        }

        // Pedals (actions 1 and 2; `0x401247`/`0x4012af`).
        let pedal = |action: usize| -> i32 {
            let v = self.slot.pedal(action, d);
            self.to_side().map(|(d, m)| m.pedal(action, d)).fold(v, i32::max)
        };
        let throttle = pedal(1);
        let brake = pedal(2);

        // Buttons (actions 5..11, from record 0).
        let tight = |action: usize| -> bool {
            self.action_map(action).tight(action, d)
                || self.to_side().any(|(d, m)| m.tight(action, d))
        };
        // `SamplePlayerInput`: with up (`4a806a`) and down (`4a8069`) both pressed, both become 0.
        let (go_up, go_down) = match (tight(5), tight(6)) {
            (true, true) => (false, false),
            pair => pair,
        };
        let lights = tight(7);
        let step_back = tight(8);
        let view = tight(9);
        let revup = tight(10);
        let revdown = tight(11);

        // Camera actions (12..15; `0x401424`…).
        let camera = [tight(12), tight(13), tight(14), tight(15)];

        // The 6 bits of the packet (`0x401790`). The 4th bit (`0x4a806b`) is dead.
        let buttons =
            keydll::pack_input(0, 0, 0, go_up, go_down, lights, false, revup, revdown) & 0x3f;

        let clutch = self
            .slot
            .clutch(d)
            .or_else(|| self.to_side().find_map(|(d, m)| m.clutch(d)))
            .unwrap_or(0);

        // The player's gearbox (`PlayerDrive`): requests on the edge. With the automatic
        // (`car+0x2150 != 0`) the manual keys do nothing; the gear comes from the step.
        if !self.automatic {
            self.box_.run_step(go_up, go_down);
        }

        PlayerStimulus {
            throttle,
            brake,
            direction,
            gear: self.box_.gear,
            buttons,
            go_up,
            go_down,
            lights,
            step_back,
            view,
            revup,
            revdown,
            camera,
            clutch,
        }
    }

    /// A step without touching the gearbox (to read the state without consuming it).
    pub fn read(&self) -> PlayerStimulus {
        let mut copy = self.clone();
        copy.run_step()
    }

    /// The `StepInputs` of the fixed step.
    pub fn step_inputs(&self) -> StepInputs {
        self.read().to_step_inputs()
    }
}

/// The three buffers of the DLL from a [`Device`], to compare this module with the model
/// `keydll::sample_player_input`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buffers {
    /// 256 `u32` 0/1 per scancode (`DAT_00708464`).
    pub keyboard: Vec<u32>,
    /// O `DIMOUSESTATE` (0x10 B).
    pub mouse: Vec<u8>,
    /// The `DIJOYSTATE` (0x50 B): the first 2 axes at `+0/+4` and the 32 buttons at `+0x30`.
    pub joy: Vec<u8>,
}

impl Buffers {
    /// Builds the three buffers from the device (only what a `DIJOYSTATE` holds: axes 0/1 and the
    /// first 32 buttons).
    pub fn from_device(d: &Device) -> Buffers {
        let keyboard = d.keyboard.iter().map(|&b| u32::from(b)).collect();
        let mut mouse = vec![0u8; keydll::MOUSE_STATE_SIZE];
        for (i, v) in d.delta_mouse.iter().enumerate() {
            mouse[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        for (i, &b) in d.button_mouse.iter().enumerate().take(4) {
            mouse[0x0c + i] = u8::from(b) * 0x80;
        }
        let mut joy = vec![0u8; keydll::JOY_STATE_SIZE];
        joy[0..4].copy_from_slice(&d.axis(AXIS_X).to_le_bytes());
        joy[4..8].copy_from_slice(&d.axis(AXIS_Y).to_le_bytes());
        for (i, b) in d.buttons.iter().take(keydll::JOY_BUTTONS).enumerate() {
            joy[keydll::JOY_BUTTONS_OFF + i] = u8::from(*b) * 0x80;
        }
        Buffers { keyboard, mouse, joy }
    }
}

//
// Force feedback: the device side (keydll.dll)
//

/// A force feedback event (what the DLL did), for the tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventFf {
    /// `ff_AutoCentreGain` → the two spring coefficients.
    Spring([i32; 2]),
    /// `ff_RoadGrip` → the friction `lPositiveCoefficient`, in DirectInput units (`(int)(v ×
    /// 0.24414062f)`).
    Friction(i32),
    /// The vibration was set up and started (`Start` of `GUID_Square`).
    StartVibration,
    /// `ff_RoughGround` → magnitude and period (µs) of the vibration.
    Vibration(i32, i32),
    /// `ff_DoEffects` → the vibration stopped (more than 2 steps without being fed).
    StopVibration,
}

/// The emulated force feedback device: keeps the effect parameters and records each operation, so
/// it can be tested without hardware. Reproduces `keydll.dll`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SteeringWheel {
    /// Master (`DAT_1000f0c0`): the device was acquired and FF is on.
    pub on: bool,
    /// The spring effect exists (`DAT_1000f170`).
    pub spring_ok: bool,
    /// The friction effect exists (`DAT_1000f12c`).
    pub friction_ok: bool,
    /// The vibration effect exists (`DAT_1000f0e8`).
    pub vibration_ok: bool,
    /// The two spring coefficients (`DAT_1000f1a4 + 4` and `+ 8`).
    pub spring: [i32; 2],
    /// The positive friction coefficient (`DAT_1000f160 + 4`), in DI units.
    pub friction: i32,
    /// Magnitude and period (µs) of the vibration (`*DAT_1000f11c` and `+0xc`).
    pub vibration: [i32; 2],
    /// Whether the vibration is on (`DAT_1000f0e4`).
    pub active_vibration: bool,
    /// Steps since it was last fed (`DAT_1000f0e0`; starts at 3).
    pub without_feeding: i32,
    /// Resubmission counter of `GUID_Square` (`DAT_1000edd0`).
    pub vibration_counter: i32,
    /// How many `SetParameters(dwFlags=0x100)` were made.
    pub resends: u32,
    /// The event log (for the tests).
    pub events: Vec<EventFf>,
}

impl Default for SteeringWheel {
    /// Initial values of `FUN_10001300`: spring `0x1d4c`/`0x1d4c` (7500), friction `1000`,
    /// vibration `{10000, 0, 0, 100000}` and `DAT_1000f0e0 = 3`.
    fn default() -> Self {
        SteeringWheel {
            on: true,
            spring_ok: true,
            friction_ok: true,
            vibration_ok: true,
            spring: [0x1d4c, 0x1d4c],
            friction: 1000,
            vibration: [10000, 100000],
            active_vibration: false,
            without_feeding: 3,
            vibration_counter: 0,
            resends: 0,
            events: Vec::new(),
        }
    }
}

impl SteeringWheel {
    /// A new wheel (`on` = the device is acquired and FF is on).
    pub fn new(on: bool) -> SteeringWheel {
        SteeringWheel {
            on,
            ..SteeringWheel::default()
        }
    }

    /// `ff_AutoCentreGain` (`0x10001a50`): writes `g` to both spring coefficients and resends.
    pub fn auto_centre_gain(&mut self, g: i32) {
        if !(self.spring_ok && self.on) {
            return;
        }
        self.spring = [g, g];
        self.events.push(EventFf::Spring(self.spring));
        self.resends += 1;
    }

    /// `ff_RoadGrip` (`0x10001a00`): sets the friction `lPositiveCoefficient` to `(int)(v ×
    /// 0.24414062f)` and resends, only if the value changed.
    ///
    /// Quirk of the original: it compares the raw argument with the converted value.
    pub fn road_grip(&mut self, v: i32) {
        if !(self.friction_ok && self.on) {
            return;
        }
        if v == self.friction {
            return;
        }
        self.friction = keydll::ff_road_grip_di_units(v);
        self.events.push(EventFf::Friction(self.friction));
        self.resends += 1;
    }

    /// `ff_RoughGround` (`0x10001a90`): magnitude (`+0`) and period in µs (`+0xc`) of the
    /// vibration; if stopped, starts it and clears the counters. Changes while it is running are
    /// resent only at the end of the cycle.
    pub fn rough_ground(&mut self, magnitude: i32, period: i32) {
        if !(self.vibration_ok && self.on) {
            return;
        }
        let change = if self.active_vibration {
            let cycle = 1 + (f64::from(self.vibration[1]) * f64::from(1e-6_f32) * 30.0) as i32;
            self.vibration_counter % cycle.max(1) == 0
        } else {
            self.vibration_counter = 0;
            self.active_vibration = true;
            self.events.push(EventFf::StartVibration);
            true
        };
        if !change {
            // Waiting for the end of the cycle.
        } else if magnitude != self.vibration[0] || period != self.vibration[1] {
            self.vibration = [magnitude, period];
            self.events.push(EventFf::Vibration(magnitude, period));
            self.resends += 1;
        }
        self.without_feeding = 0;
        self.vibration_counter += 1;
    }

    /// `ff_DoEffects` (`0x10001bf0`): counts the steps without being fed and, at three, stops the
    /// vibration (`DAT_1000f0e4 = 0`).
    pub fn do_effects(&mut self) {
        if !(self.on && self.vibration_ok) {
            return;
        }
        if self.active_vibration && self.without_feeding > 2 {
            self.active_vibration = false;
            self.events.push(EventFf::StopVibration);
        } else {
            self.without_feeding += 1;
        }
    }
}

//
// The force feedback BOUNDARY (the host's device)
//

/// The force feedback output: where the commands of [`lm24_data::car_ffb`] (`FUN_00483a40`) go. The
/// engine does not know whether it is a real wheel or the emulated one.
pub trait ForceFeedback {
    /// `ff_AutoCentreGain` (`0x10001a50`): spring stiffness (`0..10000`).
    fn auto_centre_gain(&mut self, g: i32);

    /// `ff_RoadGrip` (`0x10001a00`): friction coefficient (`0..40000`).
    fn road_grip(&mut self, v: i32);

    /// `ff_RoughGround` (`0x10001a90`): magnitude and period (µs).
    fn rough_ground(&mut self, magnitude: i32, period: i32);

    /// `ff_DoEffects` (`0x10001bf0`): counts the steps without being fed and stops the vibration at
    /// 3.
    fn do_effects(&mut self);
}

impl ForceFeedback for SteeringWheel {
    fn auto_centre_gain(&mut self, g: i32) {
        SteeringWheel::auto_centre_gain(self, g);
    }

    fn road_grip(&mut self, v: i32) {
        SteeringWheel::road_grip(self, v);
    }

    fn rough_ground(&mut self, magnitude: i32, period: i32) {
        SteeringWheel::rough_ground(self, magnitude, period);
    }

    fn do_effects(&mut self) {
        SteeringWheel::do_effects(self);
    }
}

/// A force feedback step: the calls of `FUN_00483a40` in its order (friction `0x483eb8`, vibration
/// `0x483fdb` if the period is not 0, spring `0x484033`), then `ff_DoEffects`.
pub fn apply_ffb<S: ForceFeedback + ?Sized>(output: &mut S, f: &FfbOutput) {
    output.road_grip(f.grip);
    if let Some(magnitude) = f.rough {
        output.rough_ground(magnitude, f.rough_grip);
    }
    output.auto_centre_gain(f.centering);
    output.do_effects();
}

//
// Tests
//

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::keydll::{self as kd, InputBuffers, Profile, SampleSource};

    #[test]
    fn vibration_on_only_changes_in_cycle_end() {
        let mut v = SteeringWheel::new(true);
        v.rough_ground(1000, 100_000);
        assert_eq!(v.vibration, [1000, 100_000]);
        for _ in 0..2 {
            v.rough_ground(2000, 100_000);
            assert_eq!(v.vibration[0], 1000);
        }
        v.rough_ground(2000, 100_000);
        assert_eq!(v.vibration[0], 2000);
    }

    fn bufs<'a>(b: &'a Buffers) -> InputBuffers<'a> {
        InputBuffers {
            keyboard: &b.keyboard,
            mouse: &b.mouse,
            joy: &b.joy,
        }
    }

    fn from_model(d: &Device, slot: &Profile, r0: &Profile) -> kd::SampledInput {
        let b = Buffers::from_device(d);
        let ib = bufs(&b);
        kd::sample_player_input(&ib, &SampleSource { slot, record0: r0 })
    }

    #[test]
    fn steering_wheel_drives_to_keyboard_side() {
        let mut e = InputState::new(Mapping::keyboard());
        let stopped = Device::new();
        e.steering_wheel = Some((stopped.clone(), Mapping::modern_steering_wheel()));
        e.update_device_in_usage();
        assert!(!e.analog(), "stopped, the keyboard stays");
        assert!(!e.keyboard_in_usage, "stopped on the grid, the wheel has forces");
        e.steering_wheel.as_mut().unwrap().0 = stopped.clone().with_axis(AXIS_Z, MAX_AXIS).with_axis(AXIS_X, -0x400);
        e.update_device_in_usage();
        let a = e.run_step();
        assert_eq!((a.throttle, a.direction), (PEDAL_CAP, 0x400), "left is positive");
        assert!(e.analog());
        e.steering_wheel.as_mut().unwrap().0 = stopped.with_axis(AXIS_X, 0x200);
        e.update_device_in_usage();
        assert!(e.analog());
        assert_eq!(e.run_step().direction, -0x200);
        e.device.load_key(0xcb);
        e.update_device_in_usage();
        assert!(!e.analog());
        assert_eq!(e.run_step().direction, MAX_DIRECTION);
        e.device = Device::new();
        e.update_device_in_usage();
        assert!(e.keyboard_in_usage);
        assert_eq!(e.run_step().direction, 0, "a wheel left off centre does not steer the car");
        e.steering_wheel.as_mut().unwrap().0 = Device::new().with_axis(AXIS_Z, MAX_AXIS);
        e.update_device_in_usage();
        assert!(!e.keyboard_in_usage && e.analog());
    }

    #[test]
    fn keyboard_accelerates_and_brakes_with_right_cap() {
        let mut e = InputState::new(Mapping::keyboard());
        e.device = Device::with_keys(&[0x1e]);
        let a = e.run_step();
        assert_eq!(a.throttle, PEDAL_CAP);
        assert_eq!(a.throttle, 0xF00, "the ceiling is 0xF00, not 0xFFF");
        assert_eq!(a.brake, 0);

        e.device = Device::with_keys(&[0x2c]);
        assert_eq!(e.run_step().brake, 0xF00);
        assert_eq!(e.run_step().throttle, 0);
    }

    #[test]
    fn keyboard_direction_is_from_half_lap_to_each_side() {
        let mut e = InputState::new(Mapping::keyboard());
        e.device = Device::with_keys(&[0xcb]);
        assert_eq!(e.run_step().direction, MAX_DIRECTION);
        e.device = Device::with_keys(&[0xcd]);
        assert_eq!(e.run_step().direction, -MAX_DIRECTION);
        e.device = Device::with_keys(&[0xcb, 0xcd]);
        assert_eq!(e.run_step().direction, MAX_DIRECTION);
    }

    #[test]
    fn axis_threshold_is_exactly_0x800() {
        let mut d = Mapping::keyboard();
        d.bindings[2] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Negative,
            rule: Rule::Direction,
        };
        d.bindings[3] = Binding::Axis {
            axis: AXIS_X as u8,
            sense: Sense::Positive,
            rule: Rule::Direction,
        };
        let mut e2 = InputState::new(d.clone());
        e2.device = Device::new().with_axis(AXIS_X, -0x800);
        assert_eq!(e2.run_step().direction, 0, "0x800 does not pass the threshold");
        e2.device = Device::new().with_axis(AXIS_X, -0x801);
        assert_eq!(
            e2.run_step().direction,
            MAX_DIRECTION,
            "0x801 passes, on the negative side"
        );
        e2.device = Device::new().with_axis(AXIS_X, 0x801);
        assert_eq!(e2.run_step().direction, -MAX_DIRECTION, "0x801 on the positive side");
        e2.device = Device::new().with_axis(AXIS_X, 0x800);
        assert_eq!(e2.run_step().direction, 0, "the threshold is the same on the positive side");

        let mut d = Mapping::modern_steering_wheel();
        d.dead_zone_x = 0x400;
        let mut e = InputState::new(d);
        e.device = Device::new().analog().with_axis(AXIS_X, 0x400);
        assert_eq!(e.run_step().direction, 0, "inside the dead zone");
        e.device = Device::new().analog().with_axis(AXIS_X, -0x401);
        assert!(
            e.run_step().direction > 0,
            "outside the dead zone (negative X is left)"
        );
        e.device = Device::new().analog().with_axis(AXIS_X, 0x401);
        assert!(e.run_step().direction < 0, "positive X is right");
        e.device = Device::new().analog().with_axis(AXIS_X, -0xfff);
        assert_eq!(e.run_step().direction, 4094);
        assert!(e.run_step().direction < MAX_DIRECTION);
    }

    #[test]
    fn order_is_keyboard_mouse_and_after_joystick() {
        let mut m = Mapping::keyboard();
        m.bindings[0] = Binding::Key(0x1e);
        let mut e = InputState::new(m);
        e.device = Device::new().with_button(0);
        assert_eq!(e.run_step().throttle, 0);
        e.device = Device::with_keys(&[0x1e]).with_button(0);
        assert_eq!(e.run_step().throttle, PEDAL_CAP);
        e.device = Device::new().with_mouse_button(0);
        assert_eq!(e.run_step().throttle, 0);
    }

    #[test]
    fn go_up_and_go_down_joined_cancel_if() {
        let mut e = InputState::new(Mapping::keyboard());
        e.device = Device::with_keys(&[0x1f, 0x2d]);
        let s = e.read();
        assert!(!s.go_up && !s.go_down);
        assert_eq!(s.buttons & 3, 0);
        e.device = Device::with_keys(&[0x1f]);
        assert!(e.read().go_up);
    }

    #[test]
    fn keyboard_matches_right_with_measured_sampler() {
        let slot = Profile::keyboard();
        let r0 = Profile::keyboard();
        let mut e = InputState::new(Mapping::keyboard());
        for keys in [
            vec![],
            vec![0x1e],
            vec![0x2c],
            vec![0xcb],
            vec![0xcd],
            vec![0x1e, 0x2c, 0xcb, 0xcd],
            vec![0x1f, 0x2d],
        ] {
            let d = Device::with_keys(&keys);
            let model = from_model(&d, &slot, &r0);
            e.device = d;
            let mine = e.read();
            assert_eq!(mine.throttle, model.throttle, "keys={keys:?}");
            assert_eq!(mine.brake, model.brake, "keys={keys:?}");
            assert_eq!(mine.direction, model.steer, "keys={keys:?}");
            assert_eq!(mine.buttons, model.buttons, "keys={keys:?}");
        }
    }

    #[test]
    fn joystick_matches_right_with_measured_sampler() {
        let slot = Profile {
            analog: 1,
            num_buttons: 0,
            ffb: 0,
            deadzone_x: 0,
            deadzone_y: 0,
            sens_x: 0x1000,
            sens_y: 0x1000,
            ffb_on: 0,
            keys: kd::JOYSTICK_DEFAULTS,
        };
        let r0 = Profile::keyboard();
        let mut e = InputState::new(Mapping::from_record(&slot));
        for (x, y) in [
            (0, 0),
            (-0xfff, 0),
            (0xfff, 0),
            (0, -0xfff),
            (0, 0xfff),
            (-0x800, -0x800),
            (-0x801, 0x801),
            (0x123, -0x456),
        ] {
            let mut d = Device::new().with_axis(AXIS_X, x).with_axis(AXIS_Y, y);
            d.analog = true;
            let model = from_model(&d, &slot, &r0);
            e.device = d;
            let mine = e.read();
            assert_eq!(mine.throttle, model.throttle, "x={x} y={y}");
            assert_eq!(mine.brake, model.brake, "x={x} y={y}");
            assert_eq!(mine.direction, model.steer, "x={x} y={y}");
            assert_eq!(mine.buttons, model.buttons, "x={x} y={y}");
        }
    }

    #[test]
    fn ida_and_lap_by_measured_record_does_not_lose_nothing() {
        for p in [Profile::keyboard(), {
            Profile {
                analog: 1,
                num_buttons: 20,
                ffb: 1,
                deadzone_x: 40,
                deadzone_y: 0,
                sens_x: 0x1000,
                sens_y: 0x1000,
                ffb_on: 1,
                keys: kd::JOYSTICK_DEFAULTS,
            }
        }] {
            let m = Mapping::from_record(&p);
            let v = m.to_record();
            assert_eq!(v.keys, p.keys);
            assert_eq!(v.analog, p.analog);
            assert_eq!(v.deadzone_x, p.deadzone_x & 0x0fff);
            assert_eq!(v.sens_x, p.sens_x);
            assert_eq!(v.ffb_on, p.ffb_on);
        }
    }

    #[test]
    fn gear_goes_up_in_flank_and_not_safe_repeat() {
        let mut e = InputState::new(Mapping::keyboard());
        assert_eq!(e.box_.gear, 1, "starts in 1st");
        e.device = Device::with_keys(&[0x1f]);
        assert_eq!(e.run_step().gear, 2);
        assert_eq!(e.run_step().gear, 2);
        assert_eq!(e.run_step().gear, 2);
        e.device = Device::new();
        e.run_step();
        e.device = Device::with_keys(&[0x1f]);
        assert_eq!(e.run_step().gear, 3);
        e.device = Device::new();
        e.run_step();
        e.device = Device::with_keys(&[0x2d]);
        assert_eq!(e.run_step().gear, 2);
        for _ in 0..20 {
            e.device = Device::new();
            e.run_step();
            e.device = Device::with_keys(&[0x2d]);
            e.run_step();
        }
        assert_eq!(e.box_.gear, 0);
    }

    #[test]
    fn step_inputs_carries_pedals_with_cap_and_gear() {
        let mut e = InputState::new(Mapping::keyboard());
        e.device = Device::with_keys(&[0x1e]);
        let si = e.step_inputs();
        assert_eq!(si.throttle, 0xF00);
        assert_eq!(si.brake, 0);
        assert_eq!(si.steer, 0);
        assert_eq!(si.gear, 1);
        assert!(si.throttle <= crate::sim::CAP_PEDAL);
    }

    #[test]
    fn modern_steering_wheel_has_pedals_in_separated_axes() {
        let mut e = InputState::new(Mapping::modern_steering_wheel());
        e.device = Device::new().analog().with_axis(AXIS_Z, 0xfff);
        let a = e.run_step();
        assert_eq!(a.throttle, 0xF00);
        assert_eq!(a.brake, 0, "the throttle is on Z; Rz is centred");

        e.device = Device::new().analog().with_axis(AXIS_RZ, 0xfff);
        let a = e.run_step();
        assert_eq!(a.brake, 0xF00);
        assert_eq!(a.throttle, 0);

        e.device = Device::new()
            .analog()
            .with_axis(AXIS_Z, 0x800)
            .with_axis(AXIS_RZ, 0x400);
        let a = e.run_step();
        assert_eq!(a.throttle, 0x800 & 0xF00, "the axis value is masked");
        assert_eq!(a.brake, 0x400 & 0xF00);
    }

    #[test]
    fn controller_has_throttle_in_right_trigger_and_brake_in_left() {
        let mut e = InputState::new(Mapping::controller());
        e.device = Device::new().analog().with_axis(AXIS_RY, 0xfff);
        let a = e.run_step();
        assert_eq!(a.throttle, 0xF00, "R2 (lRy) is the throttle");
        assert_eq!(a.brake, 0, "L2 is released");

        e.device = Device::new().analog().with_axis(AXIS_RX, 0xfff);
        let a = e.run_step();
        assert_eq!(a.brake, 0xF00, "L2 (lRx) is the brake");
        assert_eq!(a.throttle, 0);

        e.device = Device::new().analog();
        let a = e.run_step();
        assert_eq!(
            (a.throttle, a.brake),
            (0, 0),
            "released is not half throttle"
        );
    }

    #[test]
    fn controller_carries_direction_in_left_stick_and_dpad_in_camera() {
        let mut e = InputState::new(Mapping::controller());
        e.device = Device::new().analog().with_axis(AXIS_X, 0xfff);
        assert!(
            e.run_step().direction < 0,
            "the stick to the RIGHT steers right (negative)"
        );
        e.device = Device::new().analog().with_axis(AXIS_X, -0xfff);
        assert!(
            e.run_step().direction > 0,
            "to the LEFT steers left (positive)"
        );

        e.quirk_record0 = false;
        e.device = Device::new().with_button(1);
        assert!(
            e.run_step().go_up,
            "Cross (×) shifts up"
        );
        e.device = Device::new().with_button(0);
        assert!(e.run_step().go_down, "Square (□) shifts down");

        e.device = Device::new().with_button(10);
        assert!(e.run_step().lights, "L3 is the lights");
        e.device = Device::new().with_button(5);
        assert!(e.run_step().view, "R1 changes view");
        e.device = Device::new().with_button(4);
        assert!(e.run_step().step_back, "L1 looks back");

        e.device = Device::new().with_pov(0, POV_TOP);
        let a = e.run_step();
        assert!(a.camera[0] && !a.camera[1]);
        e.device = Device::new().with_pov(0, RIGHT_POV);
        assert!(e.run_step().camera[3]);
    }

    #[test]
    fn controller_carries_pedals_in_triggers() {
        let mut e = InputState::new(Mapping::controller());
        e.quirk_record0 = false;
        e.device = Device::new().analog().with_axis(AXIS_RY, 0xfff);
        assert_eq!(e.run_step().throttle, 0xF00);
        e.device = Device::new().with_button(1);
        assert!(e.run_step().go_up, "× shifts up");
        e.device = Device::new().with_button(7);
        assert!(!e.run_step().go_up, "R2 is NOT the gear in this layout");


    }

    #[test]
    fn controller_does_not_turn_on_force_feedback() {
        let m = Mapping::controller();
        assert!(!m.ffb_on);
        assert_eq!(m.clutch, None, "the DS4 has no clutch axis");
        assert!(m.analog, "the axes scale (it is an analog pad)");
        assert!(Mapping::modern_steering_wheel().ffb_on);
    }

    #[test]
    fn modern_steering_wheel_reads_clutch_in_slider() {
        let m = Mapping::modern_steering_wheel();
        assert_eq!(
            m.clutch,
            Some(AXIS_SLIDER0 as u8),
            "the clutch is the slider"
        );
        for (value, expected) in [(-MAX_AXIS, 0u16), (0, 0x800), (MAX_AXIS, 0x1000)] {
            let d = Device::new()
                .analog()
                .with_axis(AXIS_SLIDER0, value);
            assert_eq!(m.clutch(&d), Some(expected), "slider at {value}");
        }
        assert_eq!(Mapping::keyboard().clutch(&Device::new()), None);
        let d = Device::new()
            .analog()
            .with_axis(AXIS_SLIDER0, MAX_AXIS);
        assert_eq!(m.value(6, &d), 0, "the slider is not action 6 (lights)");
    }

    #[test]
    fn modern_steering_wheel_has_buttons_and_hat_to_more() {
        let mut m = Mapping::modern_steering_wheel();
        m.bindings[4] = Binding::Button(70);
        let mut e = InputState {
            device: Device::new().with_button(70),
            slot: m,
            record0: Mapping::keyboard(),
            box_: GearBox::new(),
            controller: None,
            steering_wheel: None,
            analog_in_usage: false,
            keyboard_in_usage: false,
            quirk_record0: false,
            automatic: false,
        };
        assert!(e.run_step().go_up, "button 70 shifts up");

        e.device = Device::new().with_pov(0, POV_TOP);
        let a = e.run_step();
        assert!(a.camera[0], "the hat up is the first camera action");
        assert!(!a.camera[1]);
        e.device = Device::new().with_pov(0, LEFT_POV);
        assert!(e.run_step().camera[2]);
    }

    #[test]
    fn record0_quirk_takes_keyboard_map_actions_5_11() {
        let mut e = InputState::new(Mapping::modern_steering_wheel());
        e.device = Device::new().with_button(4);
        assert!(
            !e.run_step().go_up,
            "in parity, button 4 is not read for action 5"
        );
        e.quirk_record0 = false;
        assert!(e.run_step().go_up);
    }

    #[test]
    fn direction_goes_raw_to_step() {
        let e = PlayerStimulus {
            direction: 0x800,
            ..PlayerStimulus::default()
        };
        assert_eq!(e.to_step_inputs().steer, 0x800);
    }

    // ------------------------------------------------------ o force feedback
    #[test]
    fn ff_rest_and_measured() {
        // `0x48403c`: `ff_AutoCentreGain(0)`, `ff_RoadGrip(0x88b8 = 35000)`, `ff_RoughGround(0, 0)`.
        let mut v = SteeringWheel::new(true);
        apply_ffb(&mut v, &FfbOutput { grip: 35000, rough: Some(0), rough_grip: 0, centering: 0 });
        assert_eq!(v.spring, [0, 0]);
        // `(int)(35000 × 0.24414062) = 8544`.
        assert_eq!(v.friction, 8544);
        assert_eq!(v.vibration, [0, 0]);
    }

    #[test]
    fn dll_road_grip_and_scaled_measured() {
        // `0x10001a22`: `(int)(v × 0.24414062f)` (o bit pattern `0x3E79FFFF`).
        assert_eq!(kd::K_ROAD_GRIP_SCALE_BITS, 0x3e79_ffff);
        assert_eq!(kd::ff_road_grip_di_units(0), 0);
        assert_eq!(
            kd::ff_road_grip_di_units(0x9c40),
            (0x9c40 as f32 * 0.24414062) as i32
        );
        let mut v = SteeringWheel::new(true);
        v.road_grip(40000);
        assert_eq!(v.friction, 9765);
        assert_eq!(v.events, vec![EventFf::Friction(9765)]);
    }

    #[test]
    fn road_grip_compares_raw_with_scaled_quirk() {
        let mut v = SteeringWheel::new(true);
        v.road_grip(1000);
        assert_eq!(
            v.friction, 1000,
            "the setup value is 1000: the raw one is equal, skip"
        );
        assert!(v.events.is_empty());
        v.road_grip(4000);
        assert_eq!(v.friction, 976);
        let before = v.resends;
        v.road_grip(976);
        assert_eq!(v.resends, before);
        v.road_grip(4000);
        assert_eq!(v.resends, before + 1);
    }

    #[test]
    fn vibration_turns_on_carries_magnitude_and_period_and_finishes_to_three_steps() {
        let mut v = SteeringWheel::new(true);
        v.rough_ground(0x9c4, 0x3e8);
        assert!(v.active_vibration);
        assert_eq!(v.vibration, [0x9c4, 0x3e8]);
        assert_eq!(v.without_feeding, 0);
        assert_eq!(
            v.events,
            vec![EventFf::StartVibration, EventFf::Vibration(0x9c4, 0x3e8)]
        );
        v.do_effects();
        assert!(v.active_vibration && v.without_feeding == 1);
        v.do_effects();
        assert!(v.active_vibration && v.without_feeding == 2);
        v.do_effects();
        assert!(
            v.active_vibration && v.without_feeding == 3,
            "3 is not yet > 2"
        );
        v.do_effects();
        assert!(!v.active_vibration, "stops on the 4th step without being fed");
        assert_eq!(v.events.last(), Some(&EventFf::StopVibration));
    }

    #[derive(Default)]
    struct Annotator {
        calls: Vec<EventFf>,
    }

    impl ForceFeedback for Annotator {
        fn auto_centre_gain(&mut self, g: i32) {
            self.calls.push(EventFf::Spring([g, g]));
        }

        fn road_grip(&mut self, v: i32) {
            self.calls.push(EventFf::Friction(v));
        }

        fn rough_ground(&mut self, magnitude: i32, period: i32) {
            self.calls.push(EventFf::Vibration(magnitude, period));
        }

        fn do_effects(&mut self) {
            self.calls.push(EventFf::StopVibration);
        }
    }

    #[test]
    fn ff_boundary_serves_one_output_that_is_not_steering_wheel() {
        let f = FfbOutput { grip: 900, rough: Some(0x9c4), rough_grip: 1000, centering: 0x222e };
        let mut a = Annotator::default();
        apply_ffb(&mut a, &f);
        let vibrate = EventFf::Vibration(0x9c4, 1000);
        let (friction, spring) = (EventFf::Friction(900), EventFf::Spring([0x222e, 0x222e]));
        assert_eq!(a.calls, [friction, vibrate, spring, EventFf::StopVibration]);
        let mut b = Annotator::default();
        apply_ffb(&mut b, &FfbOutput { rough: None, rough_grip: 0, ..f });
        assert_eq!(b.calls, [friction, spring, EventFf::StopVibration]);
    }

    #[test]
    fn one_steering_wheel_turned_off_does_not_receive_nothing() {
        let mut v = SteeringWheel::new(false);
        v.auto_centre_gain(5000);
        v.road_grip(40000);
        v.rough_ground(999, 500);
        v.do_effects();
        assert!(v.events.is_empty());
        assert_eq!(v.spring, [0x1d4c, 0x1d4c], "the setup values do not change");
    }

    #[test]
    fn device_buffers_put_buttons_in_dijojstate_place() {
        let d = Device::new()
            .with_axis(AXIS_X, -0x123)
            .with_button(0)
            .with_button(31);
        let b = Buffers::from_device(&d);
        assert_eq!(b.joy.len(), kd::JOY_STATE_SIZE);
        assert_eq!(b.keyboard.len(), KEYS);
        assert_eq!(
            i32::from_le_bytes([b.joy[0], b.joy[1], b.joy[2], b.joy[3]]),
            -0x123
        );
        assert_eq!(b.joy[keydll::JOY_BUTTONS_OFF], 0x80);
        assert_eq!(b.joy[keydll::JOY_BUTTONS_OFF + 31], 0x80);
        assert_eq!(b.joy[keydll::JOY_BUTTONS_OFF + 1], 0);
    }
}
