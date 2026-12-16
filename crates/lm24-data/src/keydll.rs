//! The player's input and the force feedback (`keydll.dll`).
//!
//! A model of what `keydll.dll` does, of what `lemans.exe` asks of it and of the player's path
//! inside the engine: key/button → axis value → what the car model reads. Each constant has the
//! address it was read from.
//!
//! - `ReadControllerInput` (`0x401840`): the value of an action for a controller;
//! - `SamplePlayerInput` (`0x401050`): the player's request (throttle, brake, steering, buttons);
//! - `FUN_00483a40`: the force feedback request.

// keydll.dll: addresses

/// `0x1000b11c` — o factor do `ff_RoadGrip`: bit pattern `0x3E79FFFF`.
pub const K_ROAD_GRIP_SCALE_BITS: u32 = 0x3E79_FFFF;
/// The same factor in floating point (≈ `1000/4096`; the stored value is 1 ULP below that).
pub const K_ROAD_GRIP_SCALE: f32 = f32::from_bits(K_ROAD_GRIP_SCALE_BITS);

// lemans.exe: the game structure

/// The step of a controller record: 200 bytes.
pub const PROFILE_STRIDE: usize = 200;

/// How many keys the DLL reads (`GetDeviceState(0x100, …)`, `0x10001c59`).
pub const KB_KEYS: usize = 0x100;
/// `0x10001d0d` — `GetDeviceState(0x50, …)` do joystick (`DIJOYSTATE`).
pub const JOY_STATE_SIZE: usize = 0x50;
/// `+0x30` of `DIJOYSTATE`: the 32 buttons (`DAT_007088b4` of the exe).
pub const JOY_BUTTONS_OFF: usize = 0x30;
/// The buttons of `DIJOYSTATE`.
pub const JOY_BUTTONS: usize = 0x20;
/// A `DIMOUSESTATE` (`0x10` B).
pub const MOUSE_STATE_SIZE: usize = 0x10;
/// `+0x20` of `DIJOYSTATE`: the 4 POVs.
pub const JOY_POV_OFF: usize = 0x20;

// The controller record (the "profile")

/// The 15 default codes of the keyboard (`FUN_004016c0` `0x4016c0` → `DAT_006ea274…0x6ea282`).
pub const KEYBOARD_DEFAULTS: [u8; 15] = [
    0x1e, //  1 accn     A
    0x2c, //  2 brake    Z
    0xcb,
    0xcd,
    0x1f, //  5 upgear   S
    0x2d, //  6 downgear X
    0xc8,
    0xd0,
    0xd2, //  9 view     Insert
    0xc9,
    0xd1, // 11 revdown  Delete
    0x18, // 12 cam up   O
    0x26, // 13 cam down L
    0x17, // 14 cam ?    I
    0x25, // 15 cam ?    K
];

/// The default codes of the joystick (`FUN_10030c20` `0x10030dc4`…): the 4 directions (axes) and
/// then the buttons.
pub const JOYSTICK_DEFAULTS: [u8; 15] = [
    0x64,
    0x65,
    0x66,
    0x67,
    0x00,
    0x01,
    0x02,
    0x03,
    0x04,
    0x05,
    0x06,
    0xff, // 12
    0xff, // 13
    0xff, // 14
    0xff, // 15
];

/// Player actions: 15 codes, one per byte of the record (`+0xb8..+0xc6`).
pub const ACTIONS: usize = 15;
/// The first byte of the codes inside the record (`+0xb8`).
pub const REC_KEYS: usize = 0xb8;
/// `0xFF` = "action without key/button" (`ReadControllerInput` returns 0).
pub const CODE_NONE: u8 = 0xff;
/// The largest code value that is still a joystick button.
pub const CODE_BUTTON_MAX: u8 = 0x1f;
/// `0xED`: the last DirectInput keyboard scan code (`dinput.h`: `DIK_ESCAPE` = `0x01` to
/// `DIK_MEDIASELECT` = `0xED`).
pub const KEY_CODE_MAX: u8 = 0xed;

/// `true` if `c` is a keyboard code acceptable in a record: a DirectInput key
/// (`1..=[`KEY_CODE_MAX`]`) or [`CODE_NONE`].
pub fn valid_keyboard_code(c: u8) -> bool {
    c == CODE_NONE || (1..=KEY_CODE_MAX).contains(&c)
}
/// `0x64`: the negative Y axis (throttle).
pub const AXIS_Y_NEG: u8 = 0x64;
/// `0x65`: the positive Y axis (brake).
pub const AXIS_Y_POS: u8 = 0x65;
/// `0x66`: the negative X axis (left).
pub const AXIS_X_NEG: u8 = 0x66;
/// `0x67`: the positive X axis (right).
pub const AXIS_X_POS: u8 = 0x67;

/// The half-scale value `RaceFrame` uses as a threshold (`0x450e1c`…).
pub const AXIS_HALF: i32 = 0x800;
/// `0x401840`: the largest value `ReadControllerInput` returns.
pub const INPUT_MAX: i32 = 0x0fff;
/// `0x40156d`/`0x401583`: the ceiling of the throttle and brake in the per-controller state.
pub const CAR_THROTTLE_MAX: i32 = 0x0f00;
pub const CAR_BRAKE_MAX: i32 = 0x0f00;
/// `0x4016f5`: the steering in the per-controller state: `-0x1000..+0x1000`.
pub const CAR_STEER_ONE: i32 = 0x1000;

/// The names of the actions (those of `frontend.dll`).
pub const ACTION_NAMES: [&str; ACTIONS] = [
    "accn", "brake", "left", "right", "upgear", "downgear", "lights", "back", "view", "revup",
    "revdown", "cam up", "cam down", "cam ?", "cam ?",
];

/// Field `+0x90`: `1` when `frontend.dll` found a controller there (`FUN_1002b230`, `0x1002b363`);
/// `0` = keyboard.
pub const REC_ANALOG: usize = 0x90;
/// `+0x94`: number of buttons (`GetCapabilities`, `0x1002b426`).
pub const REC_NUM_BUTTONS: usize = 0x94;
/// `+0x98`: 1 = the controller has force feedback (`_key_initDI` requires it, `0x100010f0`).
pub const REC_FFB: usize = 0x98;
/// `+0x9c`: dead zone of the X axis (`dZX`).
pub const REC_DEADZONE_X: usize = 0x9c;
/// `+0xa0`: dead zone of the Y axis (`dZY`).
pub const REC_DEADZONE_Y: usize = 0xa0;
/// `+0xa4`: divisor of the X axis (`senX`; the exe does `0x1000000 / senX`).
pub const REC_SENS_X: usize = 0xa4;
/// `+0xa8`: divisor of the Y axis (`senY`).
pub const REC_SENS_Y: usize = 0xa8;
/// `+0xb4`: `FFB on`, the force feedback switch (`0x47b38d` in the exe and `0x100010f7` in the
/// DLL).
pub const REC_FFB_ON: usize = 0xb4;

/// The 5 values + the 15 codes = 35 bytes: exactly what `lemans.ini` stores per controller.
pub const INI_BLOCK_SIZE: usize = 35;

/// The 200-byte record of a controller (the "profile"). Record 0 is the keyboard; the others are
/// the controllers `frontend.dll` finds.
#[derive(Debug, Clone, PartialEq)]
pub struct Profile {
    /// `+0x90`: 1 = analogue, 0 = keyboard.
    pub analog: i32,
    /// `+0x94`: number of buttons.
    pub num_buttons: i32,
    /// `+0x98`: 1 = the controller has FF.
    pub ffb: i32,
    /// `+0x9c`: dead zone of the X axis.
    pub deadzone_x: i32,
    /// `+0xa0`: dead zone of the Y axis.
    pub deadzone_y: i32,
    /// `+0xa4`: divisor of the X axis.
    pub sens_x: i32,
    /// `+0xa8`: divisor of the Y axis.
    pub sens_y: i32,
    /// `+0xb4`: 1 = the player turned force feedback on.
    pub ffb_on: i32,
    /// `+0xb8..+0xc6`: the 15 codes.
    pub keys: [u8; ACTIONS],
}

impl Profile {
    /// The keyboard record: digital mode, without dead zones or FF and with the default keys.
    pub fn keyboard() -> Profile {
        Profile {
            analog: 0,
            num_buttons: 0,
            ffb: 0,
            deadzone_x: 0,
            deadzone_y: 0,
            sens_x: 0,
            sens_y: 0,
            ffb_on: 0,
            keys: KEYBOARD_DEFAULTS,
        }
    }

    /// Reads a 200-byte record (what `frontend.dll` writes at `base + 0x20208 + k*200`). `None` if
    /// the slice is short.
    pub fn from_record(rec: &[u8]) -> Option<Profile> {
        if rec.len() < PROFILE_STRIDE {
            return None;
        }
        let d =
            |off: usize| i32::from_le_bytes([rec[off], rec[off + 1], rec[off + 2], rec[off + 3]]);
        let mut keys = [0u8; ACTIONS];
        keys.copy_from_slice(&rec[REC_KEYS..REC_KEYS + ACTIONS]);
        Some(Profile {
            analog: d(REC_ANALOG),
            num_buttons: d(REC_NUM_BUTTONS),
            ffb: d(REC_FFB),
            deadzone_x: d(REC_DEADZONE_X),
            deadzone_y: d(REC_DEADZONE_Y),
            sens_x: d(REC_SENS_X),
            sens_y: d(REC_SENS_Y),
            ffb_on: d(REC_FFB_ON),
            keys,
        })
    }

    /// Writes the 35 bytes `lemans.ini` stores per controller, in file order (4 values, the FF
    /// switch, the 15 codes).
    pub fn write_ini_block(&self, out: &mut [u8; INI_BLOCK_SIZE]) {
        out[0..4].copy_from_slice(&self.deadzone_x.to_le_bytes());
        out[4..8].copy_from_slice(&self.deadzone_y.to_le_bytes());
        out[8..12].copy_from_slice(&self.sens_x.to_le_bytes());
        out[12..16].copy_from_slice(&self.sens_y.to_le_bytes());
        out[16..20].copy_from_slice(&self.ffb_on.to_le_bytes());
        out[20..20 + ACTIONS].copy_from_slice(&self.keys);
    }

    /// The inverse of [`Profile::write_ini_block`].
    pub fn from_ini_block(b: &[u8]) -> Option<Profile> {
        if b.len() < INI_BLOCK_SIZE {
            return None;
        }
        let d = |off: usize| i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]);
        let mut keys = [0u8; ACTIONS];
        keys.copy_from_slice(&b[20..20 + ACTIONS]);
        Some(Profile {
            analog: 0,
            num_buttons: 0,
            ffb: 0,
            deadzone_x: d(0),
            deadzone_y: d(4),
            sens_x: d(8),
            sens_y: d(12),
            ffb_on: d(16),
            keys,
        })
    }

    /// The code of action `action` (1..=15).
    pub fn code(&self, action: usize) -> u8 {
        self.keys[action - 1]
    }
}

// The input: the buffers the DLL writes

/// What `_key_checkAll` leaves in the game's three buffers (`DAT_00708464`, `DAT_007088d4` and the
/// `DIJOYSTATE`).
#[derive(Clone, Copy)]
pub struct InputBuffers<'a> {
    /// 256 `u32` 0/1, indexed by the scan code (`DAT_00708464`).
    pub keyboard: &'a [u32],
    /// `DIMOUSESTATE` (0x10 B): `lX`,`lY`,`lZ` + 4 buttons (`DAT_007088d4`).
    pub mouse: &'a [u8],
    /// `DIJOYSTATE` (0x50 B) (`DAT_00708884`).
    pub joy: &'a [u8],
}

impl<'a> InputBuffers<'a> {
    fn i32_at(buf: &[u8], off: usize) -> i32 {
        if off + 4 > buf.len() {
            return 0;
        }
        i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]])
    }

    /// Is key `scancode` pressed? (`key_checkKB`: bit `0x80` of the byte of `GetDeviceState`
    /// becomes `1` in a `u32`, `0x10001c8c`).
    pub fn key_down(&self, scancode: u8) -> bool {
        self.keyboard.get(scancode as usize).copied().unwrap_or(0) == 1
    }

    /// An axis of `DIJOYSTATE` (`0` = `lX`, `1` = `lY`, …), in `±0xFFF`.
    pub fn joy_axis(&self, index: usize) -> i32 {
        Self::i32_at(self.joy, index * 4)
    }
    /// `lX`: the axis `RaceFrame` (`0x450e1c`) and `ReadControllerInput` (`0x4018a1`) read.
    pub fn joy_x(&self) -> i32 {
        self.joy_axis(0)
    }
    /// `lY`.
    pub fn joy_y(&self) -> i32 {
        self.joy_axis(1)
    }
    /// A button of `DIJOYSTATE` (`+0x30` = `DAT_007088b4` of the exe).
    pub fn joy_button(&self, index: usize) -> bool {
        self.joy.get(JOY_BUTTONS_OFF + index).copied().unwrap_or(0) != 0
    }

    /// The 4 analogue directions of `RaceFrame` (`0x450e1c`–`0x450e34`): `(top, low, left, right)`,
    /// with the threshold `±0x800`.
    pub fn joy_directions(&self) -> (bool, bool, bool, bool) {
        let x = self.joy_x();
        let y = self.joy_y();
        (y < -AXIS_HALF, y > AXIS_HALF, x < -AXIS_HALF, x > AXIS_HALF)
    }
}

// ReadControllerInput: code → value (0x401840)

/// `0x1000000 / sens` (`0x401aab`): converts the raw axis to the input scale. With `sens = 0x1000`
/// the factor is 1.
fn scale_axis(raw: i32, sens: i32) -> i32 {
    if sens == 0 {
        // The exe divides by this field (it would crash); here it returns 0.
        return 0;
    }
    ((0x0100_0000i32.wrapping_div(sens)).wrapping_mul(raw)) >> 12
}

/// The digital path (`0x4018b2`–`0x4019a5`): no dead zones, threshold `±0x800`, and on the negative
/// side it returns the absolute value.
fn digital_axis(code: u8, bufs: &InputBuffers) -> i32 {
    let x = bufs.joy_x();
    let y = bufs.joy_y();
    match code {
        AXIS_X_NEG => {
            if x < -AXIS_HALF {
                -x
            } else {
                0
            }
        }
        AXIS_X_POS => {
            if x > AXIS_HALF {
                x
            } else {
                0
            }
        }
        AXIS_Y_NEG => {
            if y < -AXIS_HALF {
                -y
            } else {
                0
            }
        }
        AXIS_Y_POS => {
            if y > AXIS_HALF {
                y
            } else {
                0
            }
        }
        _ => 0,
    }
}

/// The analogue path (`0x401a9e`–`0x401b7c`): scales by `sens` and applies the dead zone (X
/// rescales, Y only cuts).
fn analog_axis(code: u8, bufs: &InputBuffers, p: &Profile) -> i32 {
    // X- (0x66) and X+ (0x67): `(v - dz) * 0x1000 / (0x1000 - dz)`, rescales.
    if code == AXIS_X_NEG || code == AXIS_X_POS {
        let mut v = scale_axis(bufs.joy_x(), p.sens_x);
        if code == AXIS_X_NEG {
            if v < -INPUT_MAX {
                v = -INPUT_MAX;
            }
        } else if v > INPUT_MAX {
            v = INPUT_MAX;
        }
        let dz = p.deadzone_x & 0x0fff;
        let den = CAR_STEER_ONE - dz;
        if code == AXIS_X_NEG {
            if v < -dz {
                ((-dz - v) * CAR_STEER_ONE) / den
            } else {
                0
            }
        } else if v > dz {
            ((v - dz) * CAR_STEER_ONE) / den
        } else {
            0
        }
    } else if code == AXIS_Y_NEG || code == AXIS_Y_POS {
        // Y- (0x64) and Y+ (0x65): only cut in the dead zone, without rescaling.
        let mut v = scale_axis(bufs.joy_y(), p.sens_y);
        if code == AXIS_Y_NEG {
            if v < -INPUT_MAX {
                v = -INPUT_MAX;
            }
        } else if v > INPUT_MAX {
            v = INPUT_MAX;
        }
        let dz = p.deadzone_y & 0x0fff;
        if code == AXIS_Y_NEG {
            if v < -dz {
                -v
            } else {
                0
            }
        } else if v > dz {
            v
        } else {
            0
        }
    } else {
        0
    }
}

/// `ReadControllerInput` (`0x401840`): the value (`0..0xFFF`) of an action, for a controller.
/// Returns `0` for an action without a code.
pub fn read_controller_input(action: usize, bufs: &InputBuffers, profile: &Profile) -> i32 {
    if action == 0 || action > ACTIONS {
        return 0;
    }
    let code = profile.code(action);
    if code < 0x20 {
        return if bufs.joy_button(code as usize) {
            INPUT_MAX
        } else {
            0
        };
    }
    if profile.analog == 0 {
        digital_axis(code, bufs)
    } else {
        analog_axis(code, bufs, profile)
    }
}

// SamplePlayerInput: the player's request

/// What the player is asking for, in game units (the block `0x6eafc8 + slot*0x14`, written in
/// `0x401674`–`0x4016a0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SampledInput {
    /// `+0x00`: throttle, `0..0xF00` (only 16 levels).
    pub throttle: i32,
    /// `+0x04`: brake, `0..0xF00`.
    pub brake: i32,
    /// `+0x08`: steering, `-0x1000..+0x1000` (positive = left).
    pub steer: i32,
    /// `+0x0c`/`+0x10`: the 6 button bits of the packet (`p & 0x3f`), which the exe opens into two
    /// flag words.
    pub buttons: u32,
}

/// `FUN_00401790` (`0x401790`): packs the variables of `SamplePlayerInput` into a single `u32`.
pub fn pack_input(
    throttle: i32,
    brake: i32,
    steer: i32,
    upgear: bool,
    downgear: bool,
    lights: bool,
    spare_4a806b: bool,
    revup: bool,
    revdown: bool,
) -> u32 {
    let mut w: u32 = 0;
    if upgear {
        w |= 1;
    }
    if downgear {
        w |= 2;
    }
    if lights {
        w |= 4;
    }
    if spare_4a806b {
        w |= 8;
    }
    if revup {
        w |= 0x10;
    }
    if revdown {
        w |= 0x20;
    }
    w |= ((((throttle & CAR_THROTTLE_MAX) >> 8) & 0xf) as u32) << 6;
    w |= ((((brake & CAR_BRAKE_MAX) >> 8) & 0xf) as u32) << 10;
    w |= ((((steer + CAR_STEER_ONE) & 0x3fff) as u32) & 0x3fff) << 14;
    w
}

/// `0x401674`–`0x4016a0`: unpacks the `u32` into the per-controller state.
pub fn unpack_input(p: u32) -> SampledInput {
    SampledInput {
        throttle: (((p >> 6) & 0xf) as i32) << 8,
        brake: (((p >> 10) & 0xf) as i32) << 8,
        steer: ((p >> 14) & 0x3fff) as i32 - CAR_STEER_ONE,
        buttons: p & 0x3f,
    }
}

/// The inputs of `SamplePlayerInput` (`0x401050`). Two records are needed because the exe uses
/// both.
#[derive(Debug, Clone, Copy)]
pub struct SampleSource<'a> {
    /// The record of the controller in use (`base + 0x20208 + slot*200`): it owns actions 1..4.
    pub slot: &'a Profile,
    /// Record 0 (the keyboard's): the exe reads actions 5..11 from it by absolute address
    /// (`0x4013b8`…).
    pub record0: &'a Profile,
}

/// The complete `SamplePlayerInput`: a [`SampledInput`] (what `PlayerDrive` reads).
pub fn sample_player_input(bufs: &InputBuffers, src: &SampleSource) -> SampledInput {
    let slot = src.slot;
    let r0 = src.record0;
    let digital = slot.analog == 0;

    // The steering uses the slot's record (0x401194/0x4011a8) and the axis (ReadControllerInput
    // 3/4).
    let left = read_controller_input(3, bufs, slot);
    let right = read_controller_input(4, bufs, slot);
    let key = |p: &Profile, a: usize| bufs.key_down(p.code(a));
    let steer = if digital {
        if key(slot, 3) || left != 0 {
            CAR_STEER_ONE
        } else if key(slot, 4) || right != 0 {
            -CAR_STEER_ONE
        } else {
            0
        }
    } else if left != 0 {
        left
    } else if right != 0 {
        -right
    } else if key(slot, 3) {
        CAR_STEER_ONE
    } else if key(slot, 4) {
        -CAR_STEER_ONE
    } else {
        0
    };

    let pedal = |a: usize| {
        let mut v = read_controller_input(a, bufs, slot);
        if v == 0 && key(slot, a) {
            v = INPUT_MAX;
        }
        v & CAR_THROTTLE_MAX
    };
    let throttle = pedal(1);
    let brake = pedal(2);

    // The buttons: actions 5..11 come from RECORD 0 (a quirk of the original).
    let pressed = |a: usize| {
        let code = r0.code(a);
        code != CODE_NONE && (bufs.key_down(code) || read_controller_input(a, bufs, r0) != 0)
    };
    // Gear up (`4a806a`) and down (`4a8069`) both pressed: both at 0 (`SamplePlayerInput`).
    let (go_up, go_down) = match (pressed(5), pressed(6)) {
        (true, true) => (false, false),
        pair => pair,
    };
    let buttons = pack_input(
        0,
        0,
        0,
        go_up,
        go_down,
        pressed(7),
        false,
        pressed(10),
        pressed(11),
    ) & 0x3f;

    SampledInput {
        throttle,
        brake,
        steer,
        buttons,
    }
}

// Force feedback: the calculation of FUN_00483a40

/// What the DLL does with the value of `ff_RoadGrip` (`0x10001a22`–`0x10001a31`): `(int)((float)v ×
/// 0.24414062f)`.
pub fn ff_road_grip_di_units(v: i32) -> i32 {
    (v as f32 * K_ROAD_GRIP_SCALE) as i32
}

// Tests

#[cfg(test)]
mod tests {
    use super::*;

    struct Bufs {
        keyboard: Vec<u32>,
        mouse: Vec<u8>,
        joy: Vec<u8>,
    }

    impl Bufs {
        fn keys(keys: &[u8]) -> Bufs {
            let mut keyboard = vec![0u32; KB_KEYS];
            for &s in keys {
                keyboard[s as usize] = 1;
            }
            Bufs {
                keyboard,
                mouse: vec![0u8; MOUSE_STATE_SIZE],
                joy: vec![0u8; JOY_STATE_SIZE],
            }
        }
        fn axes(mut self, x: i32, y: i32) -> Bufs {
            self.joy[0..4].copy_from_slice(&x.to_le_bytes());
            self.joy[4..8].copy_from_slice(&y.to_le_bytes());
            self
        }
        fn buttons(mut self, buttons: &[usize]) -> Bufs {
            for &b in buttons {
                self.joy[JOY_BUTTONS_OFF + b] = 0x80;
            }
            self
        }
        fn get(&self) -> InputBuffers<'_> {
            InputBuffers {
                keyboard: &self.keyboard,
                mouse: &self.mouse,
                joy: &self.joy,
            }
        }
    }

    fn analog_profile() -> Profile {
        let mut p = Profile::keyboard();
        p.analog = 1;
        p.sens_x = CAR_STEER_ONE;
        p.sens_y = CAR_STEER_ONE;
        p.keys[0] = AXIS_Y_NEG; // 1 accn
        p.keys[1] = AXIS_Y_POS; // 2 brake
        p.keys[2] = AXIS_X_NEG; // 3 left
        p.keys[3] = AXIS_X_POS; // 4 right
        p.num_buttons = JOY_BUTTONS as i32;
        p
    }

    fn src<'a>(slot: &'a Profile, rec0: &'a Profile) -> SampleSource<'a> {
        SampleSource {
            slot,
            record0: rec0,
        }
    }


    #[test]
    fn check_all_reads_scancode_and_button() {
        let b = Bufs::keys(&[0x1e]).buttons(&[3]);
        let b = b.get();
        assert!(b.key_down(0x1e), "key A should be pressed");
        assert!(!b.key_down(0x1f), "key S was not pressed");
        assert_eq!(b.keyboard.len(), KB_KEYS);
        assert!(b.joy_button(3));
        assert!(!b.joy_button(0));
    }

    #[test]
    fn joystick_directions_use_half_scale_threshold() {
        let aa = |x: i32, y: i32| Bufs::keys(&[]).axes(x, y).get().joy_directions();
        assert_eq!(aa(0, 0), (false, false, false, false));
        assert_eq!(aa(-0x801, 0), (false, false, true, false));
        assert_eq!(aa(0x801, 0), (false, false, false, true));
        assert_eq!(aa(0, -0x801), (true, false, false, false));
        assert_eq!(aa(0, 0x801), (false, true, false, false));
        assert_eq!(aa(0x800, -0x800), (false, false, false, false));
    }


    #[test]
    fn keyboard_defaults_has_15_measured_codes() {
        assert_eq!(KEYBOARD_DEFAULTS.len(), ACTIONS);
        assert_eq!(
            KEYBOARD_DEFAULTS,
            [
                0x1e, 0x2c, 0xcb, 0xcd, 0x1f, 0x2d, 0xc8, 0xd0, 0xd2, 0xc9, 0xd1, 0x18, 0x26, 0x17,
                0x25
            ]
        );
        assert_eq!(KEYBOARD_DEFAULTS[0], 0x1e); // A   -> accn
        assert_eq!(KEYBOARD_DEFAULTS[1], 0x2c); // Z   -> brake
        assert_eq!(KEYBOARD_DEFAULTS[2], 0xcb);
        assert_eq!(KEYBOARD_DEFAULTS[3], 0xcd);
        assert_eq!(KEYBOARD_DEFAULTS[11], 0x18); // O -> the frontend's "cam up"
        assert_eq!(ACTION_NAMES.len(), ACTIONS);
        assert_eq!(ACTION_NAMES[0], "accn");
        assert_eq!(ACTION_NAMES[11], "cam up");
    }

    #[test]
    fn one_valid_keyboard_code_is_one_key_or_nothing() {
        assert!(valid_keyboard_code(0x1e));
        assert!(valid_keyboard_code(KEY_CODE_MAX));
        assert!(valid_keyboard_code(CODE_NONE));
        assert!(!valid_keyboard_code(0));
        assert!(!valid_keyboard_code(0xfe));
        assert!(KEYBOARD_DEFAULTS
            .iter()
            .all(|&c| valid_keyboard_code(c)));
    }

    #[test]
    fn joystick_defaults_are_axes_and_buttons() {
        assert_eq!(JOYSTICK_DEFAULTS[0], AXIS_Y_NEG);
        assert_eq!(JOYSTICK_DEFAULTS[1], AXIS_Y_POS);
        assert_eq!(JOYSTICK_DEFAULTS[2], AXIS_X_NEG);
        assert_eq!(JOYSTICK_DEFAULTS[3], AXIS_X_POS);
        for b in &JOYSTICK_DEFAULTS[4..11] {
            assert!(*b <= CODE_BUTTON_MAX, "{b:#x} should be a button");
        }
        assert!(JOYSTICK_DEFAULTS[11..].iter().all(|&c| c == CODE_NONE));
    }

    #[test]
    fn full_value_keyboard_record_in_key_more_background() {
        let p = Profile::keyboard();
        let b = Bufs::keys(&[0x1e, 0x2c]); // A (accn) e Z (brake)
        let s = sample_player_input(&b.get(), &src(&p, &p));
        assert_eq!(s.throttle, CAR_THROTTLE_MAX);
        assert_eq!(s.brake, CAR_BRAKE_MAX);
        assert_eq!(s.steer, 0);
        assert_eq!(read_controller_input(1, &b.get(), &p), 0);
    }

    #[test]
    fn without_key_no_request_is_neutral() {
        let p = Profile::keyboard();
        let b = Bufs::keys(&[]);
        assert_eq!(
            sample_player_input(&b.get(), &src(&p, &p)),
            SampledInput::default()
        );
    }

    #[test]
    fn keyboard_direction_is_more_minus_0x1000() {
        let p = Profile::keyboard();
        let esq = Bufs::keys(&[0xcb]);
        let dir = Bufs::keys(&[0xcd]);
        let two = Bufs::keys(&[0xcb, 0xcd]);
        assert_eq!(
            sample_player_input(&esq.get(), &src(&p, &p)).steer,
            CAR_STEER_ONE
        );
        assert_eq!(
            sample_player_input(&dir.get(), &src(&p, &p)).steer,
            -CAR_STEER_ONE
        );
        assert_eq!(
            sample_player_input(&two.get(), &src(&p, &p)).steer,
            CAR_STEER_ONE
        );
    }

    #[test]
    fn code_0xff_not_from_nothing() {
        let mut p = Profile::keyboard();
        p.keys[0] = CODE_NONE;
        let b = Bufs::keys(&[0x1e]);
        assert_eq!(read_controller_input(1, &b.get(), &p), 0);
        assert_eq!(sample_player_input(&b.get(), &src(&p, &p)).throttle, 0);
    }

    #[test]
    fn analog_joystick_with_dead_zone_zero_is_one_to_one() {
        let p = analog_profile();
        for v in [-0xfff, -0x800, -1, 0, 1, 0x800, 0xfff] {
            let b = Bufs::keys(&[]).axes(v, v);
            let (a_x, a_y, expected) = if v <= 0 {
                (3, 1, -v) // left (X-) e accn (Y-)
            } else {
                (4, 2, v) // right (X+) e brake (Y+)
            };
            assert_eq!(
                read_controller_input(a_x, &b.get(), &p),
                expected,
                "the X axis {v} should pass straight through"
            );
            assert_eq!(
                read_controller_input(a_y, &b.get(), &p),
                expected,
                "the Y axis {v} should pass straight through"
            );
            let other_x = if v <= 0 { 4 } else { 3 };
            assert_eq!(
                read_controller_input(other_x, &b.get(), &p),
                0,
                "the opposite side of X {v} should give 0"
            );
        }
        let neutral = Bufs::keys(&[]);
        assert_eq!(read_controller_input(3, &neutral.get(), &p), 0);
        assert_eq!(read_controller_input(1, &neutral.get(), &p), 0);
    }

    #[test]
    fn neutral_request_analog_neutral() {
        let p = analog_profile();
        let b = Bufs::keys(&[]);
        assert_eq!(
            sample_player_input(&b.get(), &src(&p, &p)),
            SampledInput::default()
        );
    }

    #[test]
    fn x_dead_zone_rescales_and_from_y_only_cuts() {
        let mut p = analog_profile();
        p.deadzone_x = 0x100;
        p.deadzone_y = 0x100;

        assert_eq!(
            read_controller_input(3, &Bufs::keys(&[]).axes(-0x100, 0).get(), &p),
            0
        );
        let background = read_controller_input(3, &Bufs::keys(&[]).axes(-0xfff, 0).get(), &p);
        assert!(
            (0xff0..=INPUT_MAX).contains(&background),
            "full X should reach the whole scale, gave {background}"
        );
        let middle = read_controller_input(3, &Bufs::keys(&[]).axes(-0x800, 0).get(), &p);
        assert!(
            (0x700..0x800).contains(&middle),
            "half X should be rescaled, gave {middle}"
        );

        assert_eq!(
            read_controller_input(1, &Bufs::keys(&[]).axes(0, -0x100).get(), &p),
            0
        );
        assert_eq!(
            read_controller_input(1, &Bufs::keys(&[]).axes(0, -0x800).get(), &p),
            0x800
        );
        assert_eq!(
            read_controller_input(1, &Bufs::keys(&[]).axes(0, -0xfff).get(), &p),
            0xfff
        );
    }

    #[test]
    fn analog_direction_uses_side_and_never_two() {
        let p = analog_profile();
        let b = Bufs::keys(&[]).axes(-0x800, 0);
        assert_eq!(sample_player_input(&b.get(), &src(&p, &p)).steer, 0x800);
        let b = Bufs::keys(&[]).axes(0x800, 0);
        assert_eq!(sample_player_input(&b.get(), &src(&p, &p)).steer, -0x800);
        let mut both = p.clone();
        both.keys[2] = AXIS_Y_NEG;
        both.keys[3] = AXIS_Y_POS;
        let b = Bufs::keys(&[]).axes(0, -0x400);
        assert_eq!(
            sample_player_input(&b.get(), &src(&both, &both)).steer,
            0x400
        );
    }

    #[test]
    fn one_joystick_button_holds_0xfff() {
        let mut p = analog_profile();
        p.keys[4] = 3;
        let loaded = Bufs::keys(&[]).buttons(&[3]);
        let loose = Bufs::keys(&[]);
        assert_eq!(read_controller_input(5, &loaded.get(), &p), INPUT_MAX);
        assert_eq!(read_controller_input(5, &loose.get(), &p), 0);
    }

    #[test]
    fn actions_5_11_exit_always_from_record_0() {
        let mut slot = analog_profile();
        slot.keys[4] = 7;
        let mut rec0 = Profile::keyboard();
        rec0.keys[4] = 5;
        let only_5 = Bufs::keys(&[]).buttons(&[5]);
        let only_7 = Bufs::keys(&[]).buttons(&[7]);
        assert_ne!(
            sample_player_input(&only_5.get(), &src(&slot, &rec0)).buttons & 1,
            0,
            "record 0 rules the upgear"
        );
        assert_eq!(
            sample_player_input(&only_7.get(), &src(&slot, &rec0)).buttons & 1,
            0
        );
        let b = Bufs::keys(&[]).axes(-0x800, 0);
        assert_eq!(
            sample_player_input(&b.get(), &src(&slot, &rec0)).steer,
            0x800
        );
    }


    #[test]
    fn package_and_unpacking_close_count() {
        let p = pack_input(
            CAR_THROTTLE_MAX,
            CAR_BRAKE_MAX,
            -CAR_STEER_ONE,
            true,
            false,
            false,
            false,
            false,
            false,
        );
        let s = unpack_input(p);
        assert_eq!(s.throttle, CAR_THROTTLE_MAX);
        assert_eq!(s.brake, CAR_BRAKE_MAX);
        assert_eq!(s.steer, -CAR_STEER_ONE);
        assert_eq!(s.buttons & 1, 1);
    }

    #[test]
    fn package_throttle_only_has_16_levels() {
        let mut seen = std::collections::BTreeSet::new();
        for v in (0..=INPUT_MAX).step_by(7) {
            let p = pack_input(v, 0, 0, false, false, false, false, false, false);
            seen.insert(unpack_input(p).throttle);
        }
        for v in &seen {
            assert_eq!(
                v % 0x100,
                0,
                "the throttle should be a multiple of 0x100: {v}"
            );
        }
        assert_eq!(seen.len(), 16, "16 levels (4 bits)");
        assert_eq!(*seen.iter().next_back().unwrap(), CAR_THROTTLE_MAX);
    }

    #[test]
    fn package_direction_goes_of_minus_to_more_0x1000() {
        for s in [-CAR_STEER_ONE, -1, 0, 1, CAR_STEER_ONE] {
            let p = pack_input(0, 0, s, false, false, false, false, false, false);
            assert_eq!(unpack_input(p).steer, s);
        }
    }

    // ---- o force feedback --------------------------------------------------

    #[test]
    fn dll_ff_road_grip_scale_carries_maximum_9765() {
        assert_eq!(ff_road_grip_di_units(0), 0);
        assert_eq!(ff_road_grip_di_units(0x1000), 999);
    }


    #[test]
    fn profile_record_and_from_lemans_ini_speak_same_language() {
        let mut p = Profile::keyboard();
        p.analog = 1;
        p.deadzone_x = 0x28;
        p.deadzone_y = 0x28;
        p.sens_x = CAR_STEER_ONE;
        p.sens_y = CAR_STEER_ONE;
        p.ffb_on = 1;
        let mut block = [0u8; INI_BLOCK_SIZE];
        p.write_ini_block(&mut block);
        let q = Profile::from_ini_block(&block).expect("35 bytes");
        assert_eq!(q.deadzone_x, 0x28);
        assert_eq!(q.deadzone_y, 0x28);
        assert_eq!(q.sens_x, CAR_STEER_ONE);
        assert_eq!(q.ffb_on, 1);
        assert_eq!(q.keys, KEYBOARD_DEFAULTS);
        let mut rec = vec![0u8; PROFILE_STRIDE];
        rec[REC_ANALOG..REC_ANALOG + 4].copy_from_slice(&1i32.to_le_bytes());
        rec[REC_FFB_ON..REC_FFB_ON + 4].copy_from_slice(&1i32.to_le_bytes());
        rec[REC_KEYS..REC_KEYS + ACTIONS].copy_from_slice(&JOYSTICK_DEFAULTS);
        let r = Profile::from_record(&rec).expect("200 bytes");
        assert_eq!(r.analog, 1);
        assert_eq!(r.ffb_on, 1);
        assert_eq!(r.code(1), AXIS_Y_NEG);
        assert_eq!(r.code(15), CODE_NONE);
        assert!(Profile::from_record(&rec[..10]).is_none());
    }
}
