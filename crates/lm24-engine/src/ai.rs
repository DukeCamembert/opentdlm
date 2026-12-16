//! AI: the driver (`AiDrive`, `0x42df50`) and the track sensor (`AiSenseTrack`, `0x42e590`), in the
//! same fixed step as the physics.
//!
//! On each step an AI car senses the track (picks its target, target speed and steering) and
//! decides (throttle, brake, gear, steering); the car body ([`crate::sim`]) applies it.
//!
//! - `AiDrive` (`0x42df50`): the decision.
//! - `AiSenseTrack` (`0x42e590`): the sensor; target speed `+0x26b0`, steering `+0x24f4`.
//! - `FUN_00435cc0`: the node's speed ceiling (curve braking, tyres and slipstream).
//!
//! Traffic is in [`crate::traffic`] and pit stops in [`crate::pits`].

use lm24_data::ai_sense;
use lm24_data::car_sim::{self, CarConfig, CarState, GEAR_SLOTS};

use crate::sim;


/// Lines per node (the sensor follows one; `node+0x24 + 6·line`).
pub const NODE_LINES: usize = 4;
/// Nodes ahead checked for curve braking (`0x42f8xx`).
pub const IN_FRONT: usize = 10;
/// Marker of a node without limit at `+0x5c` (`0x4360a0`): `> 0xab49` = straight.
pub const NODE_WITHOUT_LIMIT: i32 = ai_sense::NODE_SPEED_UNLIMITED;
/// The sensor's ceiling `B`, always `0x1000` (`0x42e5a8`).
pub const CAP_B: i32 = 0x1000;
/// Absolute ceiling of the applied throttle (`AiDrive` `0x42e4a3`).
pub const THROTTLE_CAP: i32 = car_sim::THROTTLE_MAX;
/// Throttle rise per step (`AiDrive` `0x42e48b`, `ADD EAX,0x400`).
pub const THROTTLE_CLIMB: i32 = car_sim::THROTTLE_RAMP;
/// Minimum throttle ceiling (`AiDrive` `0x42e47c`, `MOV EAX,0x200`).
pub const MINIMUM_CAP: i32 = car_sim::THROTTLE_MIN;
/// Gear change timer (`AiDrive` `0x42e066`/`0x42e10b`: `+0x25d0 = 6`).
pub const GEAR_TIME: i32 = 6;
/// Idle rpm (`0x2ee` = 750).
pub const IDLE: i32 = 0x2ee;
/// Rpm step of the "rising" branch (`AiDrive`: `+0x200`).
pub const REGIME_STEP: i32 = 0x200;
/// Hard brake applied at low speed (`+0x2500 = 0xed8`).
pub const STRONG_BRAKE: i32 = 0xed8;
/// Medium brake of the "far above target" branch (`+0x2500 = 1000`).
pub const MEAN_BRAKE: i32 = 1000;
/// Target margin for proportional throttle (`AiDrive`: `< 0x446`).
pub const GAP_1094: i32 = 0x446;
/// Scale of "far above target" in the negative target branch (`0x2ad1`).
pub const SCALE_2AD1: i32 = ai_sense::SPEED_CAP_NORMAL;
/// Divisor of the proportional throttle: the magic constant `0x49c654 = 0x3be7a9e3` (division by
/// 1097).
pub const DIVIDER_1097: i32 = 1097;
/// Throttle bonus (`AiDrive`: `+0x28`) when `+0x2154` is neither 0 nor 2 and a probe of slots 2/3
/// (`+0x2790`, `+0x2788`) has no cached tile ([`EnvironmentAi::probe_2790`]).
pub const BONUS_PIT: i32 = 0x28;
/// `_DAT_006c9520`: time term of the base throttle (`0x18`, set in `FUN_004392e0`).
pub const THROTTLE_TIME: i32 = 0x18;
/// Overtaking attack timer (`+0x20c8 = 0xb4` = 180 steps).
pub const ATTACK_TIME: i32 = 0xb4;
/// Overtaking defence timer (`+0x20c4 = 7`).
pub const DEFENSE_TIME: i32 = 7;
/// Time gap threshold to attack (`< 0x32`).
pub const ATTACK_INTERVAL: i32 = 0x32;
/// Time gap threshold to defend (`< 0x3c`).
pub const DEFENSE_INTERVAL: i32 = 0x3c;
/// "Class" window by car number (`+0x5b4` in `0x1e..0x3d` = 30..61).
pub const CLASS_WINDOW: (i32, i32) = (0x1e, 0x3d);
/// `& 0x1f` of the frame counter that drives the defence (`0x42e6xx`).
pub const DEFENSE_SHAKE: i32 = 0x1f;
/// Gate on the steps since the stop, for the target sign (`+0x26d4 < 0x33`).
pub const STEPS_TO_SIGN: i32 = 0x33;
/// Short gate on the steps since the stop (`+0x26d4 < 0x14`).
pub const STEPS_TO_SHORT_SIGN: i32 = 0x14;
/// Gate of the "upset" counter (`+0x4b0 < 0x1a`).
pub const NUISANCE_LIMIT: i32 = 0x1a;
/// Factor of the recovery mode (`+0x26cc × 0xcd7 >> 12`, about 0.8 × the recovery speed;
/// `0x4303cb`).
pub const RESOURCE_FACTOR: i32 = 0xcd7;
/// Line counter threshold: at `+0x2678 >= 0x1f` the car is lost (`0x42e590`).
pub const HIGH_LAYOUT: i32 = 0x1f;
/// Lower end of the line counter (`+0x2678 < -0x13` to return).
pub const BACKGROUND_LAYOUT: i32 = -0x13;


/// A track node: the 100-byte record of `DAT_006c1ab4`, with the fields the sensor uses, in the
/// unit of `CarState::pos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct No {
    /// `+0x00/04/08`: node centre (used in recovery mode).
    pub center: [i32; 3],
    /// `+0x0c` and `+0x18`: track edges (points 0 and 1 of the `.trk` node; the centre is their
    /// mean), in `raw`.
    pub edges: [[i32; 3]; 2],
    /// `+0x12` and `+0x1e`: the other pair of edges (points 2 and 3 of the `.trk` node), in `raw`.
    /// `AiSenseTrack` uses it in the lost car branch with an odd line.
    pub odd_edges: [[i32; 3]; 2],
    /// `+0x24 + 6·line`: the point of each line.
    pub lines: [[i32; 3]; NODE_LINES],
    /// `+0x3c + 2·line`: the angle of each line (Q12, `0..0xfff`).
    pub angles: [i16; NODE_LINES],
    /// `+0x4c`: node flags (bits 4/8 = pit entry).
    pub flags: u8,
    /// `+0x4d`: pit lane node.
    pub pit_lane: u8,
    /// `+0x50`: alignment tolerance of the node.
    pub tolerance: u16,
    /// `+0x5c`: recommended speed (`0xab4a` = no limit).
    pub speed: i32,
    /// `+0x54/56/58/5a`: lateral offset of each line (`FUN_004243f0`, at load;
    /// [`crate::traffic::lateral_4243f0`]), compared with the car's by `CarTrackSurfaceFlags`.
    pub lateral: [i16; NODE_LINES],
}

impl No {
    /// A node with a single line and equal angles: the minimal case for tests.
    pub fn simple(center: [i32; 3], angle: i32, speed: i32) -> Self {
        let a = angle as i16;
        No {
            center,
            edges: [[0; 3]; 2],
            odd_edges: [[0; 3]; 2],
            lines: [center; NODE_LINES],
            angles: [a; NODE_LINES],
            flags: 0,
            pit_lane: 0,
            tolerance: 0,
            speed,
            lateral: [0; NODE_LINES],
        }
    }

    /// The point of line `i` (clamped to the existing lines).
    #[inline]
    pub fn line(&self, i: i32) -> [i32; 3] {
        self.lines[i.clamp(0, NODE_LINES as i32 - 1) as usize]
    }

    /// The angle of line `i` (signed `i16` → `i32`).
    #[inline]
    pub fn angle(&self, i: i32) -> i32 {
        self.angles[i.clamp(0, NODE_LINES as i32 - 1) as usize] as i32
    }

    /// Whether the node has the no-limit marker (`+0x5c > 0xab49`).
    #[inline]
    pub fn without_limit(&self) -> bool {
        self.speed > NODE_WITHOUT_LIMIT - 1
    }
}

/// AI state of a car: the fields written by the sensor and by `AiDrive`, with the original offsets.
/// What already lives in [`CarState`] is copied there.
#[derive(Debug, Clone, PartialEq)]
pub struct StateAi {
    /// `+0x26b0`: target speed (compared with `+0x262c` by `AiDrive`).
    pub target: i32,
    /// `+0x24f4`: steering = own heading − target heading.
    pub direction: i32,
    /// `+0x267c`: 1 = on the recovery/pit line (widens the steering to `±0x100`).
    pub resource_mode: bool,
    /// `+0x26b4`: the line the car follows (0..3).
    pub line: i32,
    /// `+0x26b8`: the previous line (while diving).
    pub previous_line: i32,
    /// `+0x1ea0 & 0x40`: the car is in the pit lane (copied from `CarTrackProgress` each step): the
    /// ceiling becomes `0x2242` (`FUN_00435cc0` `0x435cf1`).
    pub pits_lane: bool,
    /// `+0x1ea0`: status bits read and written by the sensor (`0x10` near the box, `0x20` the stop;
    /// [`crate::pits`]). The caller copies them in before the step and back after it.
    pub bits_1ea0: u32,
    /// `+0x1ea4`: the car's box (`0` for the player, `−2` for the others: `FUN_00421470`).
    pub box_1ea4: i32,
    /// Node of box `+0x1ea4` (`*(short*)(0x4bc82c + box·4)`).
    pub box_node: Option<i32>,
    /// Fields of the box stop (`+0x1eb4` heading, `+0x1eb8` script step, …): reaching the box
    /// (`0x42e778`/`0x42e780`) clears them; the `CarSpinOut` script ([`crate::pits::stop_step`])
    /// does the rest.
    pub stop: crate::pits::Stop,
    /// `+0x26bc`: the dive (fraction of the line change, Q12).
    pub dive: i32,
    /// `+0x26cc`: recovery mode speed.
    pub resource_speed: i32,
    /// `+0x26d4`: steps since the last stop/gear change.
    pub steps_since_stop: i32,
    /// `+0x26d8`: the pace ramp (0..1), written only by `FUN_00435cc0`: rises with the car behind
    /// the player and falls with it ahead. Not reset on restart.
    pub ramp_tassel: f32,
    /// `+0x20c8`: attack timer (180 steps).
    pub attack_timer: i32,
    /// `+0x20c4`: defence timer (7 steps).
    pub defense_timer: i32,
    /// `+0x2678`: signed line counter.
    pub layout_counter: i32,
    /// `+0x2670`: "line lost".
    pub lost_line: bool,
    /// `+0x2671`: "target computed in this step".
    pub computed_target: bool,
    /// `+0x2672`: "on the line" (1 at the start; 0 when lost; 1 on return).
    pub returned_line: bool,
    /// `+0x2674`: misalignment counter (0..0x19).
    pub misalignment: i32,

    /// `+0x24f8`: applied throttle.
    pub throttle: i32,
    /// `+0x2500`: brake.
    pub brake: i32,
    /// `+0x2520`: gear.
    pub gear: i32,
    /// `+0x2524` — the engine speed (rpm).
    pub regime: i32,
    /// `+0x25d0`: gear change timer (`> 0` cuts the throttle).
    pub gear_timer: i32,
    /// `+0x2518`: start flag.
    pub start: bool,
    /// `+0x251a`: braking flag.
    pub braking: bool,
    /// `+0x251b`: coasting flag.
    pub rodalivre: bool,
    /// `+0x2519`: third flag of full braking.
    pub flag: bool,
    /// `+0x1e9f`: the rpm oscillator.
    pub oscillator: bool,
    /// In this step the sensor parked the damaged car at the edge and gave up (`AiSenseTrack`
    /// `0x42fdaa..0x42fdc9`). The race turns this into the `com_Play` of types 3/4
    /// (`0x42fdcf..0x42fe05`).
    pub touched_in_step: bool,
}

impl Default for StateAi {
    /// Starting state: all zero, idle rpm, line 0.
    fn default() -> Self {
        StateAi {
            target: 0,
            direction: 0,
            resource_mode: false,
            line: 0,
            previous_line: 0,
            pits_lane: false,
            bits_1ea0: 0,
            box_1ea4: crate::pits::WITHOUT_BOX,
            box_node: None,
            stop: crate::pits::Stop::default(),
            dive: 0,
            resource_speed: 0,
            steps_since_stop: 0,
            ramp_tassel: 0.0,
            attack_timer: 0,
            defense_timer: 0,
            layout_counter: 0,
            lost_line: false,
            computed_target: false,
            // `+0x2672 = 1` at the start (`FUN_00421470` `0x4229ed`): the car starts on the line.
            returned_line: true,
            misalignment: 0,
            throttle: 0,
            brake: 0,
            gear: 0,
            regime: IDLE,
            gear_timer: 0,
            start: false,
            braking: false,
            rodalivre: false,
            flag: false,
            oscillator: false,
            touched_in_step: false,
        }
    }
}

/// AI parameters that come from the car and the start-up (`FUN_004392e0` and the `.car` fields).
/// The defaults are placeholders; the caller sets the real ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigAi {
    /// `+0x20d4`: base throttle, `(field13 >> 12) + (2 − field06)·2` (`0x486534`; fields
    /// `ACCELERATION` and `FRONT WING DOWNFORCE`).
    pub base_throttle: i32,
    /// `+0x20b4`: the "extra", always 0 in this build.
    pub extra: i32,
    /// `+0x2184`: `AI SPEED` of the `.car` (field 26; `0x1000` = 1.0).
    pub speed_scale: i32,
    /// `+0x5a0`: the car's speed ceiling, `0x8d51` at creation (`FUN_00489240` `0x489cd0`), then
    /// `MAXSPEED` from the `CAR` block of `lmcars.ls`.
    pub speed_cap: i32,
    /// `+0x20e0`: top of the red zone (rpm; field 22).
    pub red_zone: i32,
    /// `DAT_006f57f4`: engine consumption coefficient.
    pub consumption: i32,
    /// `+0x2190`: lowers the throttle ceiling (`× −4`, with a floor of `0x200`). Its meaning is not
    /// known.
    pub bump: i32,
    /// `+0x2154`: at 0 or 2 there is no [`BONUS_PIT`]. `FUN_00489240` sets it to 2 (`0x489aaf`) and
    /// then `FUN_00486360` sets it to 1 (`0x4866a7`).
    pub field_2154: i32,
    /// The 4 grip values per wheel (`+0x26e8/0x2708/0x2728/0x2748`) used by
    /// [`ai_sense::tyre_speed_scale`].
    pub tires: [i32; 4],
    /// `DAT_006c1ad8`: grip reference.
    pub reference_tire: i32,
    /// `DAT_006c79f0`: smoothing (`550`, set at `0x43936a`).
    pub smoothing_tire: i32,
    /// `DAT_006c79e8`: radius at which the target is "near" (`4000`, `0x43937d`).
    pub proximity_radius: i32,
}

impl Default for ConfigAi {
    fn default() -> Self {
        ConfigAi {
            base_throttle: 0x1000,
            extra: 0,
            speed_scale: 0x1000,
            speed_cap: 0x8d51,
            red_zone: 8600,
            consumption: 0x100,
            bump: 0,
            field_2154: 0,
            tires: [0x1000; 4],
            reference_tire: 0x1000,
            smoothing_tire: 550,
            proximity_radius: 4000,
        }
    }
}

/// Opponent pace factors chosen in the menu and copied by `FUN_004235d0` (`0x42383d..0x423860`) at
/// each session setup.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AiFactors {
    /// `DAT_006c15e0` = `+0x20e0c` (`slowdown_f`): opponent ahead of the player.
    pub c15e0: f32,
    /// `DAT_006c15e4` = `+0x20e10` (`slowdown2_f`): the same, on nodes without limit.
    pub c15e4: f32,
    /// `DAT_006c1a6c` = `+0x20e14` (`speedup_f`): opponent behind the player.
    pub c1a6c: f32,
}

impl Default for AiFactors {
    /// Program start values (`FUN_00450320` `0x450812..0x450827`).
    fn default() -> Self {
        Self { c15e0: 1.0, c15e4: 1.0, c1a6c: 1.0 }
    }
}

/// `DAT_006c1a68`: step of the `+0x26d8` ramp (`0x3bda740e`, 1/150).
const RAMP_STEP: f32 = f32::from_bits(0x3bda_740e);

/// What the end of `FUN_00435cc0` reads from the standings (`FUN_00479780`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Pace {
    pub factors: AiFactors,
    /// `DAT_004bd988+0x2558`: the player's position.
    pub player_place: i32,
    /// `+0x264c` of the first minus that of the second (`0x4bd99c`, `0x4bd9a0`).
    pub first_gap: Option<i32>,
    /// `+0x264c` of the player minus that of the next car.
    pub player_gap: Option<i32>,
    /// `+0x2558` of this car.
    pub place: i32,
    /// `+0x21cc >= 0`: the player's car driven by the AI.
    pub reference: bool,
}

/// The pace (`FUN_00435cc0` `0x4360e1..0x4364df`): the node speed times a factor.
///
/// - Ahead of the player the ramp falls and the car uses factor `c15e0` (`c15e4` on nodes without
///   limit).
/// - Behind the player the ramp rises towards `c1a6c`.
fn with_pace(
    v: i32,
    without_limit: bool,
    session: i32,
    r: &Pace,
    finished_513: bool,
    withdrew_514: bool,
    ramp: &mut f32,
) -> i32 {
    let f = r.factors;
    let (mut l24, mut l28, mut l2c) = (f.c15e0, f.c15e4, f.c1a6c);
    let behind = r.player_place < r.place;
    if matches!(session, 1..=3) && !r.reference {
        let far = |d: Option<i32>| {
            d.map(|d| f64::from(d) * 92.0 / 185.0).filter(|&x| x > 300.0).map(|x| f64::from(x as f32))
        };
        if r.place == 1 && !finished_513 {
            if let Some(x) = far(r.first_gap) {
                let k = ((1.0 - (x - 300.0) / 900.0) as f32).clamp(f32::from_bits(0x3f2a_c083), 1.0);
                l24 = k * f.c15e0;
                l28 = k * f.c15e4;
            }
        }
        if behind && !withdrew_514 {
            if let Some(x) = far(r.player_gap) {
                let k = (((x - 300.0) / 1200.0 + 1.0) as f32).clamp(1.0, 1.25);
                l2c = (k * f.c1a6c).min(1.0);
            }
        }
    }
    let local_30 = if session == 8 || r.reference {
        1.0
    } else {
        let this_step = if behind { RAMP_STEP } else { -RAMP_STEP };
        *ramp = (*ramp + this_step).clamp(0.0, 1.0);
        let (from, until) = if without_limit { (l28, 1.0) } else { (l24, l2c) };
        let k = ((f64::from(until) - f64::from(from)) * f64::from(*ramp) + f64::from(from)) as f32;
        // Nodes without limit have no ceiling (`0x4363db` skips `0x4364a3`).
        if without_limit { k } else { k.min(1.0) }
    };
    floor_494cd0(f64::from(v) * f64::from(local_30)).unwrap_or(v)
}

/// The environment: globals the AI reads, and the standings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EnvironmentAi {
    /// Opponent pace (the difficulty).
    pub pace: Pace,
    /// `DAT_006eac28`: Pits On.
    pub active_race: bool,
    /// `DAT_006f57f4`: fuel consumption coefficient (`FUN_00455320`: `0x4000 / n`; `0x800` in races
    /// without limit).
    pub d_6f57f4: i32,
    /// `DAT_006c1a74`: race step counter. Negative = the race is running.
    pub step_counter: i32,
    /// `DAT_004bc828`: frame counter (the defence only arms every 32).
    pub frame: i32,
    /// `DAT_006ea98c`: session type (5 = the 24 Hours, which enables overtaking timers).
    pub race_session: i32,
    /// `DAT_004bc718[idx−1]`: time gap to the car ahead.
    pub interval_front: i32,
    /// `DAT_004bc718[idx+1]`: time gap to the car behind.
    pub interval_behind: i32,
    /// `+0x5b4`: number of this car.
    pub own_number: i32,
    /// `+0x5b4`: number of the car ahead.
    pub number_front: i32,
    /// `+0x5b4`: number of the car behind.
    pub number_behind: i32,
    /// `+0x253c`: laps of this car.
    pub own_laps: i32,
    /// `+0x253c`: laps of the car ahead.
    pub laps_front: i32,
    /// `+0x20c4`: defence timer of the car ahead.
    pub defense_of_front: i32,
    /// `+0x4ac`: radius of this car.
    pub own_radius: i32,
    /// `+0x4ac`: radius of the car behind.
    pub radius_behind: i32,
    /// `+0x4b0`: upset counter of this car.
    pub own_nuisance: i32,
    /// `DAT_006c1aac`: last byte of the `.trk` node table (`Table::byte_1aac != 0`); swaps the
    /// edges in the sensor's lost car branch.
    pub swapped_edges: bool,
    /// `DAT_006c79f4`: width of the car model, `(i16)(W+0xca − W+0xc8)` of mesh `*(car+0x554)+8`.
    /// The tyre branch compares it with the distance to the edge.
    pub car_width: i32,
    /// `DAT_006c15c4`: the formation lap of the 24 Hours.
    pub formation_lap: bool,
    /// `DAT_004bd3f4`: `MISSEDPITSEGMENT n` of the `.ls`: past this node, a car heading for the
    /// pits that is not in the lane gives up.
    pub failed_lane_4bd3f4: i32,
    /// `+0x2790 != 0`: the probe of wheel slot 2 has a cached tile. Only written by the probes of
    /// `CarUpdateBodyAi`/`CarUpdateBodyPlayer` (`0x430b45`, `0x43aa1d`).
    pub probe_2790: bool,
    /// `+0x2788 != 0`: the probe of slot 3 (`0x430bed`, `0x43aab5`; read at `0x42e056`).
    pub probe_2788: bool,
}

impl Default for EnvironmentAi {
    fn default() -> Self {
        EnvironmentAi {
            pace: Pace::default(),
            active_race: true,
            d_6f57f4: 0x800,
            step_counter: -1,
            frame: 0,
            race_session: 0,
            interval_front: i32::MAX,
            interval_behind: i32::MAX,
            own_number: 0,
            number_front: 0,
            number_behind: 0,
            own_laps: 0,
            laps_front: 0,
            defense_of_front: 0,
            own_radius: 0,
            radius_behind: 0,
            own_nuisance: 0,
            swapped_edges: false,
            car_width: 0,
            formation_lap: false,
            failed_lane_4bd3f4: 0,
            probe_2790: false,
            probe_2788: false,
        }
    }
}

/// The game's `RandBelow(n)` (`0x452eb0`): Park–Miller with Schrage's method (`a = 16807`, `q =
/// 127773`, `r = 2836`, `m = 0x7fffffff`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draw {
    state: i32,
}

impl Draw {
    /// A generator with the given seed (reduced to `1..m-1`).
    pub fn new(seed: u32) -> Self {
        let s = seed % 0x7fff_ffff;
        Draw {
            state: if s == 0 { 1 } else { s as i32 },
        }
    }

    /// A generator on a raw `0x6f23a0` state.
    pub fn from_state(state: i32) -> Self {
        Draw { state }
    }

    /// The state (`DAT_006f23a0`).
    pub fn state(&self) -> i32 {
        self.state
    }

    /// `RandBelow(n)`: `s' mod n` if `n > 0`; otherwise returns `n` without touching the state
    /// (`0x452ebf`).
    pub fn below(&mut self, n: i32) -> i32 {
        if n <= 0 {
            return n;
        }
        let s = self.state;
        let mut t = 16807 * (s % 127773) - 2836 * (s / 127773);
        if t <= 0 {
            t += 0x7fff_ffff;
        }
        self.state = t;
        t % n
    }
}

impl Default for Draw {
    fn default() -> Self {
        let mut s = Draw::new(314159);
        for _ in 0..401 {
            s.below(1);
        }
        s
    }
}


/// Heading of a vector on the plane, `FUN_004532b0`, in angle units (`0x1000` = one turn): `0xc00 −
/// atan2(x, z)` (mod `0x1000`).
pub fn heading(x: i32, z: i32) -> i32 {
    let v = lm24_data::car_contacts::normalize_q12([x, 0, z]);
    crate::traffic::angle_4532b0(v[0], v[2]) & (ai_sense::ANGLE_FULL - 1)
}

/// The gear ratio, table `+0x2120 + gear×4` (`AiDrive` `0x42e0a8`), the same as in the `.car`
/// (`CarConfig::gear_ratios`). Gear `0` is reverse.
#[inline]
pub fn relation(cfg: &CarConfig, gear: i32) -> i32 {
    let i = gear.clamp(0, GEAR_SLOTS as i32 - 1);
    cfg.gear_ratios[i as usize]
}

/// Whether the car number is in the class window (`0x1e..0x3d`).
#[inline]
pub fn in_window(number: i32) -> bool {
    (CLASS_WINDOW.0..=CLASS_WINDOW.1).contains(&number)
}

/// The car's nose in world space (Q12): column 2 of the orientation matrix (`w = M·l`), projected
/// on the `x-z` plane.
#[inline]
pub fn nose(orient: &[i16; 9]) -> [i32; 3] {
    [orient[2] as i32, orient[5] as i32, orient[8] as i32]
}

/// The game's division: `IDIV`, then `+ (rest >> 31)`. Returns 0 for divisor 0.
#[inline]
fn game_div(x: i32, d: i32) -> i32 {
    if d == 0 {
        return 0;
    }
    x.wrapping_div(d).wrapping_add(x.wrapping_rem(d) >> 31)
}

/// `FUN_00494cd0`: floor of a `double`. Outside `[−2^31, 2^31−1]` the original raises a runtime
/// exception (`0x494eb0` → `0x495260`): `None`.
fn floor_494cd0(x: f64) -> Option<i32> {
    if !(x >= -2_147_483_648.0 && x <= 2_147_483_647.0) {
        return None;
    }
    Some(x.floor() as i32)
}

/// Squared distance in `i64`, without overflow.
#[inline]
fn dist2(a: [i32; 3], b: [i32; 3]) -> i64 {
    let dx = (a[0] as i64) - (b[0] as i64);
    let dz = (a[2] as i64) - (b[2] as i64);
    dx * dx + dz * dz
}



/// Overtaking timers (`AiSenseTrack` `0x42e5fb`–`0x42e6ec`), only in session type 5 (the 24 Hours).
/// Arms the attack and defence timers and counts them down by 1 per step.
pub fn overtaking(ai: &mut StateAi, amb: &EnvironmentAi) {
    let different_classes = in_window(amb.number_front) != in_window(amb.own_number);
    if amb.defense_of_front > 0
        && (different_classes || amb.laps_front > amb.own_laps)
        && amb.interval_front < ATTACK_INTERVAL
    {
        ai.attack_timer = ATTACK_TIME;
    }
    if in_window(amb.number_behind)
        && amb.interval_behind < DEFENSE_INTERVAL
        && (amb.frame & DEFENSE_SHAKE) == 0
        && amb.radius_behind < amb.own_radius
    {
        ai.defense_timer = DEFENSE_TIME;
    }
    if ai.attack_timer > 0 {
        ai.attack_timer -= 1;
    }
    if ai.defense_timer > 0 {
        ai.defense_timer -= 1;
    }
}

// ---------------------------------------------------------------------------
// O sensor (`AiSenseTrack`)
// ---------------------------------------------------------------------------

/// The sensor, `AiSenseTrack` (`0x42e590`): computes the target speed `+0x26b0`, the steering
/// `+0x24f4` and the related state, written to [`StateAi`].
pub fn sense_track(
    car: &mut CarState,
    cfg: &ConfigAi,
    ai: &mut StateAi,
    nodes: &[No],
    amb: &EnvironmentAi,
) -> i32 {
    sense_track_in_traffic(car, cfg, ai, nodes, amb, None, None)
}

/// [`sense_track`] with the other cars ([`crate::traffic`]).
///
/// `pits` is the box table for an AI car (`+0x21cc < 0`): reservation at the lane entry and release
/// at its end.
pub fn sense_track_in_traffic(
    car: &mut CarState,
    cfg: &ConfigAi,
    ai: &mut StateAi,
    nodes: &[No],
    amb: &EnvironmentAi,
    traffic: Option<&crate::traffic::Traffic>,
    mut pits: Option<&mut crate::pits::SensorPits>,
) -> i32 {
    ai.computed_target = false;
    ai.touched_in_step = false;
    // The original tests `if (DAT_006ea98c == 5) overtaking(...)` (`0x42e5ec`). Here the rule lives
    // in the session mode table (`crate::modes`).
    if crate::modes::code_rules(amb.race_session).ai_overtakes {
        overtaking(ai, amb);
    }
    // `0x42e6ff..0x42e780`: while stopping at the box (`0x20`) the sensor returns at once
    // (`0x42e707` → `0x43074f`); otherwise it handles the arrival at the box and goes on.
    if ai.bits_1ea0 & crate::pits::IN_BOX != 0 {
        return 0;
    }
    if let Some(c) = crate::pits::arrive_box(
        ai.bits_1ea0,
        ai.box_1ea4,
        ai.box_node,
        nodes,
        car.node,
        ai.line,
    ) {
        ai.bits_1ea0 |= crate::pits::IN_BOX;
        ai.stop.heading = c.heading;
        ai.stop.this_step = 0;
        // `0x42e760`: the box now belongs to this car (`0x4bc82e[box] = +0x5b4`).
        if let Some(b) = pits.as_deref_mut() {
            if let Some(d) = usize::try_from(ai.box_1ea4)
                .ok()
                .and_then(|i| b.table.owner.get_mut(i))
            {
                *d = b.number_5b4;
            }
        }
    }
    // Without nodes (`DAT_006c1ab4 == 0`) only the steering is set to 0.
    if nodes.is_empty() {
        ai.direction = 0;
        return 0;
    }
    let n = nodes.len() as i32;
    let current = car.node.rem_euclid(n) as usize;
    let node = &nodes[current];
    let line = ai.line.clamp(0, NODE_LINES as i32 - 1);
    // The car heading: `DAT_006c951c = FUN_004532b0(+0xa8, +0xb4)`.
    let f = nose(&car.orient);
    // (the nose normalised by `FUN_0042a660`)
    let nz = lm24_data::car_contacts::normalize_q12([f[0], 0, f[2]]);
    let own_heading = crate::traffic::angle_4532b0(nz[0], nz[2]);

    // Misalignment `+0x2674` (only without `+0x267c`): car heading against the node line angle,
    // with limit `|+0x50| + 0x155` (as `i16`). Rises by 2 up to `0x19`, otherwise falls.
    if !ai.resource_mode {
        let d = ai_sense::wrap_half(own_heading.wrapping_sub(node.angle(line)));
        let t = node.tolerance as i16 as i32;
        let limit = (t.abs() + 0x155) as i16 as i32;
        if limit < d.abs() {
            ai.misalignment = (ai.misalignment + 2).min(0x19);
        } else if ai.misalignment > 0 {
            ai.misalignment -= 1;
        }
    }

    // Lost or on the line. `+0x2670` = lost; `+0x2672` = on the line.
    let mut max_deviation = 0;
    if ai.layout_counter < HIGH_LAYOUT {
        // `+0x1e9d` is `tyre_worn` in `CarState` (`tyre_flat` is `+0x1e9c`).
        if ai.misalignment < 0x19 || ai.resource_mode || car.tyre_worn {
            if (car.field_4b0 as i32) < 0x19 || car.field_4b2 != 0 || car.ai_speed > 0x1567 {
                if !ai.returned_line {
                    ai.lost_line = true;
                } else {
                    max_deviation =
                        in_line(car, cfg, ai, nodes, current, own_heading, amb, traffic, pits);
                }
            } else {
                // Slow and repeatedly touching the wall.
                ai.returned_line = false;
                ai.lost_line = true;
            }
        } else {
            ai.misalignment = 0x19;
            ai.returned_line = false;
            ai.lost_line = true;
        }
    } else {
        ai.steps_since_stop = 0x33;
        car.field_4b0 = 0x1a;
        ai.returned_line = false;
        ai.lost_line = true;
    }

    if !ai.resource_mode || ai.lost_line {
        if !ai.lost_line {
            ai.direction = ai_sense::clamp_steering(ai_sense::wrap_half(ai.direction), false);
        } else {
            lost(car, ai, node, line, own_heading, amb);
        }
    } else {
        ai.direction = ai_sense::clamp_steering(ai_sense::wrap_half(ai.direction), true);
    }
    max_deviation
}

/// The on-line branch of the sensor (`+0x2672 != 0`): `FUN_00435cc0`, the traffic, the speed
/// factors, the dive decay and the target point.
#[allow(clippy::too_many_arguments)]
fn in_line(
    car: &mut CarState,
    cfg: &ConfigAi,
    ai: &mut StateAi,
    nodes: &[No],
    current: usize,
    own_heading: i32,
    amb: &EnvironmentAi,
    traffic: Option<&crate::traffic::Traffic>,
    mut pits: Option<&mut crate::pits::SensorPits>,
) -> i32 {
    use crate::traffic as tr;
    let n = nodes.len() as i32;
    let node = &nodes[current];
    // Parity of the line on entry (`FUN_0048fb40(+0x26b4, 1)`), used by the tyre branch and the
    // planner (`DAT_006c7d04`).
    let initial_parity = ai.line & 1;
    // `DAT_006c951c`: heading of the nose, computed in [`sense_track`].
    let heading_951c = own_heading;
    // `FUN_00435cc0`: bit `0x10`, the end of the lane, the line change and the speed.
    ai.bits_1ea0 = crate::pits::near_box(ai.bits_1ea0, nodes, car.node, ai.line);
    if crate::pits::is_lane_end(nodes, car.node) {
        ai.bits_1ea0 &= crate::pits::LANE_END_MASK;
        if let Some(b) = pits.as_deref_mut() {
            b.table.free_reserves(b.number_5b4);
        }
    }
    // Reservation and decision to stop (AI only), and the line change before the lane.
    let go_to_lane = pits.as_deref_mut().is_some_and(|b| {
        crate::pits::input_reserve(nodes, current as i32, &mut ai.box_1ea4, car.race_done, b)
    });
    let l = crate::pits::line_swap(
        ai.bits_1ea0,
        nodes,
        current as i32,
        crate::pits::Lines {
            bits: ai.bits_1ea0,
            line: ai.line,
            previous: ai.previous_line,
            dive: ai.dive,
        },
        go_to_lane,
        car.race_done,
    );
    ai.bits_1ea0 = l.bits;
    // `local_24/28/2c`; `+0x26b4/b8/bc` are only written at the end.
    let mut l20 = l.line;
    let mut l28 = l.previous;
    let mut l2c = l.dive;
    // `local_30`: o `param_8` do `FUN_00435cc0`.
    let v_435 = if ai.pits_lane {
        ai_sense::speed_435cc0_in_lane(cfg.speed_cap)
    } else if amb.formation_lap {
        use crate::pits::{EXITING, NEAR_BOX, WITHOUT_STOP};
        let b = ai.bits_1ea0;
        ai_sense::speed_435cc0_in_formation(
            cfg.speed_cap,
            b & WITHOUT_STOP == 0 && b & (EXITING | NEAR_BOX) != 0,
        )
    } else {
        ai_sense::speed_435cc0(
            node.speed,
            cfg.speed_scale,
            cfg.speed_cap,
            cfg.tires,
            cfg.reference_tire,
            cfg.smoothing_tire,
        )
    };
    // Only outside the lane and the formation lap (`0x436024`, `0x436038`).
    let v_435 = with_pace(
        v_435,
        !ai.pits_lane && !amb.formation_lap && node.without_limit(),
        amb.race_session,
        &amb.pace,
        car.race_done,
        car.quit,
        &mut ai.ramp_tassel,
    );

    // Traffic. Starting value: on line 1, outside the lane and without bit `0x01`.
    let mut b26 = node.pit_lane == 0 && ai.bits_1ea0 & crate::pits::LANE_INPUT == 0 && l20 == 1;
    let (mut b6, mut b8, mut b9, mut b10) = (false, false, false, false);
    let own = traffic.and_then(|t| t.cars.get(t.own));
    // In region 16 without bit `0x08` → line 1.
    let b7 = own.is_some_and(|e| e.region_16) && ai.bits_1ea0 & crate::pits::GO_TO_LANE == 0;
    // With bit `0x08` and outside region 16: the car is no longer going to the pits. It releases
    // the box and returns to line 0, once past node `DAT_004bd3f4`.
    if own.is_some_and(|e| !e.region_16)
        && ai.bits_1ea0 & crate::pits::GO_TO_LANE != 0
        && amb.failed_lane_4bd3f4 < car.node
    {
        ai.bits_1ea0 &= !crate::pits::GO_TO_LANE;
        if let Some(b) = pits.as_deref_mut() {
            if let Ok(i) = usize::try_from(ai.box_1ea4) {
                for t in [&mut b.table.owner, &mut b.table.reserve] {
                    if let Some(x) = t.get_mut(i) {
                        *x = crate::pits::FREE;
                    }
                }
            }
            ai.box_1ea4 = crate::pits::WITHOUT_BOX;
        }
        l28 = l20;
        l20 = 0;
        l2c = 0;
    }
    let mut local_dc = v_435;
    let mut boxes = tr::Boxes::default();
    if let (Some(t), Some(own)) = (traffic, own) {
        let list = t.list_4bc658;
        let nl = list.len();
        let me = t.index_544;
        if nl > 0 && me < nl {
            let mut ec = t.interval_4bc718.get(me).copied().unwrap_or(0);
            let mut f0 = (me + 1) % nl;
            if f0 != me && ec < 100 {
                let len = own.length();
                let mut f8 = 0u32;
                // `local_e4` is not set when the car is not closing in (the original keeps the
                // previous value).
                let mut e = 0i32;
                loop {
                    if let Some(c) = list.get(f0).and_then(|&ci| t.cars.get(ci)) {
                        if !c.far_512 {
                            let same_region = (own.region_16
                                && c.region_16
                                && (c.step_1eb8 < 0x3b || 0x59 < c.step_1eb8))
                                || (!own.region_16 && !c.region_16);
                            if same_region {
                                let d = |a: [i32; 3], b: [i32; 3]| {
                                    lm24_data::car_sim::vec_length(
                                        a[0].wrapping_sub(b[0]),
                                        a[1].wrapping_sub(b[1]),
                                        a[2].wrapping_sub(b[2]),
                                    )
                                };
                                let i17 = d(own.p668, c.p668);
                                let i21 = d(own.p674, c.p674);
                                let i22 = len + (len >> 1);
                                if amb.step_counter < -0x5a
                                    && ai.bits_1ea0 & crate::pits::IN_LANE == 0
                                    && ec < 0x46
                                    && c.v262c < 0x19b1
                                {
                                    // The planner: adds the box; with the car on my line (`+0x548`
                                    // has the bit of `+0x26b4`), plans a way around.
                                    if !car.tyre_worn || ec < 0x15 {
                                        tr::join_box(&mut boxes, own, c);
                                        if (ai.line as u32) < 0x20
                                            && tr::bit(ai.line) & c.lines_548 != 0
                                        {
                                            b10 = true;
                                        }
                                    }
                                } else if (!ai.resource_mode || c.number_5b4 != 0)
                                    && (i17 <= i22 || i17 < i21)
                                {
                                    // (`+0x2680` is never written: 0.)
                                    let mut b2 = false;
                                    if c.v262c >= 0x19b2 && i17 <= i22 {
                                        let v = lm24_data::car_contacts::normalize_q12([
                                            c.p668[0].wrapping_sub(own.p668[0]),
                                            c.p668[1].wrapping_sub(own.p668[1]),
                                            c.p668[2].wrapping_sub(own.p668[2]),
                                        ]);
                                        let a = tr::angle_4532b0(v[0], v[2]);
                                        if heading_951c.wrapping_sub(a).wrapping_abs() < 0x180 {
                                            b2 = true;
                                            local_dc = 1;
                                        }
                                    }
                                    b9 = false;
                                    b26 = false;
                                    if i17 < i21 {
                                        if tr::overlap_already(own, c) {
                                            // `(v_me − v_other) >> 6` in the car's frame (the
                                            // transpose, `0x42ef12..0x42ef6c`): forward component.
                                            let dv = [0, 1, 2]
                                                .map(|k| own.vel[k].wrapping_sub(c.vel[k]) >> 6);
                                            let s = |k: usize| i32::from(own.orient[k]);
                                            let z = s(2)
                                                .wrapping_mul(dv[0])
                                                .wrapping_add(s(5).wrapping_mul(dv[1]))
                                                .wrapping_add(s(8).wrapping_mul(dv[2]))
                                                >> 12;
                                            if 0 < z {
                                                e = game_div(i17.wrapping_sub(len), z).max(1);
                                            }
                                        } else if c.v262c < 2 {
                                            e = 0;
                                        } else {
                                            let p2 = [0, 1, 2]
                                                .map(|k| (own.vel[k] >> 6).wrapping_add(own.p668[k]));
                                            let q2 = [0, 1, 2]
                                                .map(|k| (c.vel[k] >> 6).wrapping_add(c.p668[k]));
                                            e = match tr::crossing(own.p668, p2, c.p668, q2) {
                                                None => 0,
                                                // `FUN_00494cd0` (floor); out of range the original
                                                // raises a runtime exception (`0x494eb0`): here −1.
                                                Some(ua) => match floor_494cd0(f64::from(ua)) {
                                                    Some(k) if k >= 200 => k,
                                                    Some(k) if k > 0 => (1..=k)
                                                        .find(|&j| tr::overlap_in(own, c, j))
                                                        .unwrap_or(-1),
                                                    _ => -1,
                                                },
                                            };
                                        }
                                    }
                                    if 0 < e && e < 200 {
                                        f8 |= c.lines_548;
                                        if e < 7 {
                                            b2 = true;
                                            local_dc = 0;
                                        } else if e < 100 {
                                            if amb.race_session != 7
                                                && amb.race_session != 8
                                                && c.player
                                            {
                                                b8 = true;
                                            }
                                            b2 = true;
                                            local_dc = 1;
                                        }
                                        b9 = false;
                                        b26 = false;
                                        // `DAT_006c79b4 == −1` (`FUN_004392e0`): always.
                                        if e < 0x96 {
                                            if f8 & 1 == 0 && l20 != 0 {
                                                b26 = true;
                                            } else if f8 & 4 == 0 && l20 != 2 {
                                                b9 = true;
                                            }
                                        }
                                    }
                                    b6 |= b2;
                                }
                            }
                            ec = ec.wrapping_add(t.interval_4bc718.get(f0).copied().unwrap_or(0));
                        }
                    }
                    f0 += 1;
                    if f0 == nl {
                        f0 = 0;
                    }
                    if !(me != f0 && ec < 100) {
                        break;
                    }
                }
            }
        }
    }
    let mut target_26b0 = local_dc;

    // The line.
    let mut i25 = l20;
    if b7 {
        l2c = 0;
        i25 = 1;
        l28 = l20;
    } else if (l2c == 0 || b8)
        && ai.bits_1ea0 & crate::pits::GO_TO_LANE == 0
        && !amb.formation_lap
        && !ai.resource_mode
    {
        if ai.attack_timer < 1 {
            if b26 {
                l2c = 0x1000;
                i25 = 0;
                l28 = l20;
            } else if b9 {
                l2c = 0x1000;
                i25 = 2;
                l28 = l20;
            }
        } else if l20 != 1 {
            if node.pit_lane == 0 && ai.bits_1ea0 & crate::pits::LANE_INPUT == 0 {
                l2c = 0x1000;
                i25 = 1;
                l28 = l20;
            } else if l20 == 0 {
                l2c = 0x1000;
                l28 = 0;
                i25 = 2;
            }
        }
    }

    // The planner.
    if let (true, Some(own)) = (b10, own) {
        let p = initial_parity as usize;
        let i20 = car.node;
        let c = tr::center_u(node);
        let (x0, z0) = (c[0].wrapping_sub(own.p668[0]), c[2].wrapping_sub(own.p668[2]));
        let q = |x: i32, z: i32| x.wrapping_mul(x).wrapping_add(z.wrapping_mul(z));
        let e0 = tr::edge(node, p, 0);
        let e1 = tr::edge(node, p, 1);
        let d0 = q(x0, z0);
        let d1 = q(e0[0] + x0, e0[2] + z0);
        let d2 = q(x0 + e1[0], e1[2] + z0);
        let side = if d0 < d1 && d0 < d2 {
            0
        } else if d1 < d0 && d1 < d2 {
            -1
        } else {
            1
        };
        let u = boxes.node_7d00;
        let target_9514 = if u + 1 < i20 { n + u - i20 } else { u - i20 };
        let mut pl = tr::Planner {
            own,
            boxes: &boxes.v,
            nodes,
            p,
            target_9514,
            best_cost: i32::MAX,
            best_n: 0,
            n: 1,
            calls: 0,
            points: vec![own.p668],
            best: Vec::new(),
        };
        pl.trace(own.p668, i20, 0, side);
        match (pl.best_n >= 2, pl.best.first(), pl.best.get(1)) {
            (true, Some(b0), Some(b1)) => {
                // `node+0x5c` is written and at once replaced by the capped speed.
                target_26b0 = if car.tyre_worn { v_435.min(0x19b1) } else { v_435.min(0x2ad1) };
                let v = lm24_data::car_contacts::normalize_q12([b1[0] - b0[0], 0, b1[2] - b0[2]]);
                ai.direction = heading_951c - tr::angle_4532b0(v[0], v[2]);
                ai.layout_counter = 0;
            }
            _ => {
                target_26b0 = 0;
                ai.layout_counter += 1;
            }
        }
        ai.resource_mode = true;
    } else {
        ai.resource_mode = false;
    }

    // Speed factors.
    let line = i25.clamp(0, NODE_LINES as i32 - 1);
    let previous = l28.clamp(0, NODE_LINES as i32 - 1);
    if !ai.resource_mode {
        if ((!b6 && i25 != 0) || (i25 == 0 && l2c != 0)) && node.speed != NODE_WITHOUT_LIMIT {
            let mut m = 0i32;
            for k in 1..=IN_FRONT {
                let nd = &nodes[(current + k) % nodes.len()];
                m = m.max(ai_sense::wrap_half(heading_951c.wrapping_sub(nd.angle(line))).abs());
            }
            target_26b0 = ai_sense::with_factor(target_26b0, ai_sense::corner_speed_scale(m));
        }
    } else {
        ai.direction = ai_sense::wrap_half(ai.direction);
        target_26b0 = ai_sense::with_factor(target_26b0, ai_sense::steering_speed_scale(ai.direction));
    }

    // The dive decays. Below `0xa3` it goes to 0; otherwise it falls by `dive / (d / 123)` (or `/
    // 30` when `d < 0x7b`), where `d` is the distance between the points of the two lines at the
    // current node.
    if l2c < 0xa3 {
        l2c = 0;
    } else {
        let a = node.line(line);
        let b = node.line(previous);
        let dx = ((a[0] >> 6) - (b[0] >> 6)) as i16 as i32;
        let dz = ((a[2] >> 6) - (b[2] >> 6)) as i16 as i32;
        let d = lm24_data::car_sim::vec_length(dx, 0, dz) as u32;
        let go_down = if !b8 {
            let this_step = if d < 0x7b { 0x1e } else { (d / 0x7b) as i32 };
            game_div(l2c, this_step)
        } else {
            let x = l2c.wrapping_shl(12);
            let s = x >> 31;
            let q = ((u64::from((x ^ s) as u32) * 0x2aaa_aaab) >> 0x2a) as u32 as i32;
            (q ^ s) >> 12
        };
        l2c -= go_down;
        if l2c < 0 {
            l2c = 0;
        }
    }
    ai.line = i25;
    ai.previous_line = l28;
    ai.dive = l2c;
    // The target was computed and the car is not lost.
    ai.lost_line = false;

    // Largest heading change over the next 10 nodes (for `AiDrive` braking).
    let mut max_deviation = 0i32;
    for k in 1..=IN_FRONT {
        let nd = &nodes[(current + k) % nodes.len()];
        let d = ai_sense::wrap_half(own_heading.wrapping_sub(nd.angle(line))).abs();
        if d > max_deviation {
            max_deviation = d;
        }
    }

    // The target point (only without `+0x267c` or with `+0x2678 > 0x1e`).
    ai.target = target_26b0;
    ai.computed_target = true;
    if ai.resource_mode && ai.layout_counter <= 0x1e {
        return max_deviation;
    }
    // Points are relative to `+0x668` (the car centre).
    let cu = match own {
        Some(e) => [e.p668[0], e.p668[2]],
        None => [car.pos[0] >> 6, car.pos[2] >> 6],
    };
    // The node: the current one `+1`, and one more when diving.
    let wheel = |i: i32| i.rem_euclid(n);
    let mut k = wheel(current as i32 + i32::from(ai.dive != 0) + 1);
    // Point of a node line, relative to the car (`u`).
    let relative = |k: i32, l: i32| {
        let p = nodes[k as usize].line(l);
        [(p[0] >> 6) - cu[0], (p[2] >> 6) - cu[1]]
    };
    // Point between `line` and `previous` by the dive at node `k`: dive `0x1000` is entirely the
    // previous line, 0 the current one.
    let between_lines = |k: i32, dive: i32| {
        let nd = &nodes[k as usize];
        let rel = |p: [i32; 3], e: usize| ((p[e] >> 6) - (nd.center[e] >> 6)) as i16 as i32;
        let (a, b) = (nd.line(line), nd.line(previous));
        let axis = |e: usize, c: i32| {
            let d = (rel(b, e) - rel(a, e)) as i16 as i32;
            (d.wrapping_mul(dive) >> 12) + rel(a, e) + (nd.center[e] >> 6) - c
        };
        [axis(0, cu[0]), axis(2, cu[1])]
    };
    // Damaged tyre (`+0x1e9d`, without `+0x267c`): outside the lane the car aims for the edge of
    // the next node and, once against it, stops and gives up.
    let mut tire_target = None;
    let target = if car.tyre_worn && !ai.resource_mode {
        let edge = |nd: &No| {
            if initial_parity == 0 {
                nd.edges[1]
            } else {
                nd.odd_edges[1]
            }
        };
        if node.pit_lane == 0 {
            let next = &nodes[wheel(current as i32 + 1) as usize];
            let b = edge(next);
            let until_to_edge = edge(node);
            let (d, _) = lm24_data::car_sim::normalize([
                (until_to_edge[0] >> 6) - cu[0],
                0,
                (until_to_edge[2] >> 6) - cu[1],
            ]);
            if amb.car_width < d {
                tire_target = Some(TIRE_SPEED);
            } else {
                // Stops, temperature to `0xfff000` (blown engine) and, without `+0x513`, sets
                // `+0x514` (gave up). The commentary of types 3/4 uses `touched_in_step`.
                tire_target = Some(0);
                ai.touched_in_step = true;
                car.engine_temp = 0xfff000;
                if !car.race_done {
                    car.quit = true;
                }
            }
            [(b[0] >> 6) - cu[0], (b[2] >> 6) - cu[1]]
        } else {
            tire_target = Some(TIRE_SPEED);
            between_lines(k, ai.dive)
        }
    } else if ai.dive == 0 {
        if !ai.returned_line {
            k = wheel(k + 1);
        }
        let p1 = relative(k, line);
        let (d1, _) = lm24_data::car_sim::normalize([p1[0], 0, p1[1]]);
        let r = cfg.proximity_radius;
        if d1 < r && ai.returned_line {
            // Near: the next node, or the interpolation between both.
            let p2 = relative(wheel(k + 1), line);
            let (d2, _) = lm24_data::car_sim::normalize([p2[0], 0, p2[1]]);
            if d2 < r || d2 < d1 {
                p2
            } else {
                let den = d2 - d1;
                let x = p1[0]
                    .wrapping_mul(d2 - r)
                    .wrapping_add(p2[0].wrapping_mul(r - d1));
                let z = (d2 - r)
                    .wrapping_mul(p1[1])
                    .wrapping_add((r - d1).wrapping_mul(p2[1]));
                [game_div(x, den), game_div(z, den)]
            }
        } else {
            p1
        }
    } else {
        // When diving: from the current line to the previous one.
        between_lines(k, ai.dive)
    };
    // `FUN_0042a750` (normalise) and `FUN_004532b0`.
    let (_, an) = lm24_data::car_sim::normalize([target[0], 0, target[1]]);
    let target_heading = crate::traffic::angle_4532b0(an[0], an[2]);
    let deviation = ai_sense::wrap_half(own_heading.wrapping_sub(target_heading));
    // The tyre branch overwrites the speed target.
    if let Some(v) = tire_target {
        ai.target = v;
    }
    ai.direction = ai_sense::clamp_steering(deviation, ai.resource_mode);
    max_deviation
}

/// Target of the tyre branch (`0x1942`).
const TIRE_SPEED: i32 = 0x1942;

/// Steering of the lost branch (`±0x80`).
const LOST_DIRECTION: i32 = 0x80;

/// The lost car branch (`+0x2670 != 0`): target `±(+0x26cc × 0xcd7 >> 12)` and steering `±0x80`,
/// from the car's position between the node edges.
fn lost(
    car: &CarState,
    ai: &mut StateAi,
    node: &No,
    line: i32,
    own_heading: i32,
    amb: &EnvironmentAi,
) {
    let sine = |a: i32| lm24_data::cos::sin_exact_q12((a & 0xfff) as usize) as i32;
    // The node line angle and the car heading against it.
    let h = node.angle(line);
    let d4 = ai_sense::wrap_half(own_heading.wrapping_sub(h));
    let s = sine(h);
    let c = -sine(h + 0x400);
    // The edges (`line & 1`); `DAT_006c1aac` swaps them.
    let (a, b) = if line & 1 == 0 {
        (node.edges[0], node.edges[1])
    } else {
        (node.odd_edges[0], node.odd_edges[1])
    };
    let (a, b) = if amb.swapped_edges { (b, a) } else { (a, b) };
    // In `u` (`+0x668/670` = `pos >> 6`; the node here keeps `raw`).
    let u = |p: [i32; 3]| [p[0] >> 6, p[1] >> 6, p[2] >> 6];
    let (cu, au, bu, nu) = (u(car.pos), u(a), u(b), u(node.center));
    // Projection on the perpendicular of the line (`sin`, `−cos`), relative to the car.
    let side = |p: [i32; 3]| {
        (p[2].wrapping_sub(cu[2]))
            .wrapping_mul(c)
            .wrapping_add(p[0].wrapping_sub(cu[0]).wrapping_mul(s))
            >> 12
    };
    let mut l10c = side(au);
    let mut i17 = l10c;
    let l110 = -side(bu);
    let v = ((ai.resource_speed as i64 * RESOURCE_FACTOR as i64) >> 12) as i32;
    if ai.resource_mode {
        ai.layout_counter -= 1;
    }
    if l10c < 0 || l110 < 0 {
        // Outside the strip between the edges: the node centre (or the middle of the odd pair) in
        // the car's frame (`FUN_00448d30` + `FUN_00448ab0`).
        let target_u = if line & 1 == 0 {
            nu
        } else {
            let (r2, r3) = (node.odd_edges[0], node.odd_edges[1]);
            let middle = |k: usize| {
                let a = ((r2[k] - node.center[k]) >> 6) as i16;
                let b = ((r3[k] - node.center[k]) >> 6) as i16;
                (a.wrapping_add(b) as i32 >> 1) + nu[k]
            };
            [middle(0), nu[1], middle(2)]
        };
        let x = target_u[0].wrapping_sub(cu[0]);
        let z = target_u[2].wrapping_sub(cu[2]);
        let o = &car.orient;
        let lx = (o[0] as i32).wrapping_mul(x).wrapping_add((o[6] as i32).wrapping_mul(z)) >> 12;
        let lz = (o[2] as i32).wrapping_mul(x).wrapping_add((o[8] as i32).wrapping_mul(z)) >> 12;
        ai.target = if lz < 0 { -v } else { v };
        ai.direction = if lx < 1 { -LOST_DIRECTION } else { LOST_DIRECTION };
    } else {
        let m = d4.abs();
        // Return to the line: `+0x4ac` is the car's own radius, with the edge ground (`+0x0e` +
        // node `y` − `0x2e4`) below the car.
        let ground = (((au[1] - nu[1]) as i16) as i32) - 0x2e4 + nu[1];
        if m < 0x80
            && car.field_4b2 > 5
            && amb.own_radius >= 0
            && amb.own_radius < 0x2ad1
            && ground <= cu[1]
            && (!ai.resource_mode || ai.layout_counter < BACKGROUND_LAYOUT)
        {
            ai.returned_line = true;
            ai.misalignment = 0;
            ai.layout_counter = 0;
            ai.resource_mode = false;
        }
        if d4 < 0 {
            ai.direction = -LOST_DIRECTION;
            i17 = l110;
        } else {
            ai.direction = LOST_DIRECTION;
            l10c = l110;
        }
        ai.target = if l10c < 0x2e4 || (car.gear > 0 && i17 > 0x2e4) || m < 0x100 {
            v
        } else {
            -v
        };
    }
    // Gates on the sign: gear `0` is reverse.
    let t4b0 = car.field_4b0 as i32;
    if ai.steps_since_stop < STEPS_TO_SIGN || t4b0 < NUISANCE_LIMIT {
        if ai.steps_since_stop < STEPS_TO_SHORT_SIGN
            || (ai.resource_mode && ai.layout_counter > BACKGROUND_LAYOUT)
        {
            if car.gear == 0 {
                if ai.target > 0 {
                    ai.target = -ai.target;
                }
            } else if ai.target < 0 {
                ai.target = -ai.target;
            }
        }
    } else if car.gear == 0 {
        if ai.target < 0 {
            ai.target = -ai.target;
        }
    } else if ai.target > 0 {
        ai.target = -ai.target;
    }
    // `+0x20c0` is only ever written as 0 (`0x422d60`), so only `+0x25a4 < 1` counts (rear wheels
    // stopped or going backwards): the steering changes side.
    if car.wheel_angle_inc[1] < 1 {
        ai.direction = -ai.direction;
    }
}


/// The AI decision, `AiDrive` (`0x42df50`), keeping the original's branch order.
///
/// Reads the target and steering from [`StateAi`] and decides throttle, brake and gear.
pub fn ai_drive(
    car: &mut CarState,
    car_cfg: &CarConfig,
    cfg: &ConfigAi,
    ai: &mut StateAi,
    amb: &EnvironmentAi,
    draw: &mut Draw,
) {
    // Main branch: `if (+0x1e9d == 0 || +0x26b0 != 0 || 999 < +0x262c)`.
    let main = !car.tyre_worn || ai.target != 0 || car.ai_speed > 999;
    if !main {
        // Blown tyres, no target and slow → full braking.
        ai.start = true;
        ai.braking = true;
        ai.flag = true;
        return;
    }

    // Steering limited to ±0x80 outside recovery mode.
    if !ai.resource_mode {
        if ai.direction >= ai_sense::STEER_CLAMP + 1 {
            ai.direction = ai_sense::STEER_CLAMP;
        } else if ai.direction < -ai_sense::STEER_CLAMP {
            ai.direction = -ai_sense::STEER_CLAMP;
        }
    }
    // `+0x25b4 = +0x24f4`
    car.steer = ai.direction;

    ai.start = false;
    ai.braking = false;
    ai.flag = false;
    ai.brake = 0;
    if ai.steps_since_stop < i32::MAX {
        ai.steps_since_stop += 1;
    }

    // Base throttle (`0x42e01d`): `+0x20d4 + (((+0x20d4×0x80 + _DAT_006c9520) >> 7) × +0x20b4 >>
    // 12)`.
    let mut base = cfg.base_throttle.wrapping_add(
        ((((cfg.base_throttle as i64) * 0x80 + THROTTLE_TIME as i64) >> 7)
            * cfg.extra as i64
            >> 12) as i32,
    );
    let bonus_pit = if cfg.field_2154 == 2 || cfg.field_2154 == 0 {
        0
    } else if !amb.probe_2790 {
        BONUS_PIT
    } else if !amb.probe_2788 {
        BONUS_PIT
    } else {
        0
    };
    let target = ai.target;
    let vel = car.ai_speed;
    // The gear change timer as read in this step.
    let read_timer = ai.gear_timer;
    if vel < target {
        base = base.wrapping_add(bonus_pit);
    }
    // The gear change timer cuts the throttle.
    if read_timer != 0 {
        ai.throttle = 0;
        base = 0;
    }
    // The gear ratio (`+0x2120 + gear×4`; negated for gear < 1).
    let rel = relation(car_cfg, ai.gear);
    let rel = if ai.gear < 1 { -rel } else { rel };
    let effort = ((base as i64 * rel as i64) >> 14) as i32;

    // The throttle ceiling `B` starts at 0x1000.
    let mut cap = CAP_B;

    if amb.step_counter < 1 {
        // Race running: the decision tree.
        if target < 0 {
            // Negative target: reverse.
            if ai.gear == 0 {
                if target < vel {
                    let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
                    ai.regime = ai.regime.wrapping_add(d);
                    ai.rodalivre = false;
                } else if vel.wrapping_add(SCALE_2AD1) < target {
                    ai.braking = true;
                    ai.brake = STRONG_BRAKE;
                    ai.rodalivre = true;
                    let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
                    if d < ai.regime {
                        ai.regime -= d;
                    } else {
                        ai.regime = IDLE;
                    }
                    cap = 0;
                } else if vel.wrapping_add(GAP_1094) < target {
                    ai.braking = true;
                    ai.brake = MEAN_BRAKE;
                    ai.rodalivre = false;
                    let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
                    if d < ai.regime {
                        ai.regime -= d;
                    } else {
                        ai.regime = IDLE;
                    }
                } else {
                    ai.rodalivre = true;
                    cap = 0;
                }
            } else {
                if read_timer == 0 {
                    ai.gear = 0;
                    ai.gear_timer = GEAR_TIME;
                }
                ai.steps_since_stop = 0;
                ai.braking = true;
                ai.brake = STRONG_BRAKE;
                ai.rodalivre = false;
            }
        } else if ai.gear == 0 {
            // No gear: engage first.
            ai.steps_since_stop = 0;
            if read_timer == 0 {
                ai.gear = 1;
                ai.gear_timer = GEAR_TIME;
            }
            ai.braking = true;
            ai.brake = STRONG_BRAKE;
            ai.rodalivre = false;
        } else if vel < target && cap > 0 {
            // Traffic ahead: throttle proportional to the margin.
            if target - vel < GAP_1094 {
                let num = ((target - vel) as i64) * 0x1000;
                cap = (num / DIVIDER_1097 as i64) as i32;
            }
            let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
            ai.regime = ai.regime.wrapping_add(d);
            ai.rodalivre = false;
        } else {
            // At or above the target: brake or coast.
            if target < (vel >> 1) {
                ai.braking = true;
                ai.brake = STRONG_BRAKE;
                if target == 0 {
                    ai.start = true;
                }
                ai.rodalivre = true;
                let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
                if d < ai.regime {
                    ai.regime -= d;
                } else {
                    ai.regime = IDLE;
                }
            } else if target < vel.wrapping_sub(GAP_1094) {
                ai.braking = true;
                ai.rodalivre = false;
                let d = (((rel.abs() as i64) * effort as i64) >> 0xd) as i32;
                if d < ai.regime {
                    ai.regime -= d;
                } else {
                    ai.regime = IDLE;
                }
            } else {
                ai.rodalivre = true;
            }
            cap = 0;
        }
    } else if !ai.oscillator {
        // The oscillator, "slow" mode (coasting).
        ai.rodalivre = true;
        if ai.regime < IDLE + 1 {
            ai.regime = IDLE;
        } else {
            ai.regime -= 0x100;
        }
        let r = draw.below(ai.regime);
        if r < IDLE {
            ai.oscillator = true;
        }
        let floor = (cfg.red_zone + IDLE) >> 2;
        if ai.regime < floor {
            ai.regime = floor;
        }
        cap = 0;
    } else {
        // The oscillator, "rising" mode.
        ai.regime = ai.regime.wrapping_add(REGIME_STEP);
        ai.rodalivre = false;
        if cfg.red_zone <= ai.regime {
            if draw.below(10) == 0 {
                ai.oscillator = false;
            }
            ai.regime = cfg.red_zone;
        }
    }
    // `+0x2190` lowers the throttle ceiling.
    if cfg.bump > 0 && cap > MINIMUM_CAP {
        cap -= cfg.bump.wrapping_mul(4);
        if cap < MINIMUM_CAP {
            cap = MINIMUM_CAP;
        }
    }

    // The throttle rises by `0x400` per step up to the ceiling.
    let next = ai.throttle.wrapping_add(THROTTLE_CLIMB);
    if next < cap {
        ai.throttle = next;
        if next > THROTTLE_CAP {
            ai.throttle = THROTTLE_CAP;
        }
    } else {
        ai.throttle = cap;
    }

    // The brakes (`+0x20b0`).
    if !ai.braking {
        car.brake_heat -= 0x40;
    } else {
        car.brake_heat = car.brake_heat.wrapping_add(car.ai_speed >> 6);
    }
    car.brake_heat = car.brake_heat.clamp(0, CAP_B);

    // Fuel (`+0x2090`, `AiDrive` `0x42e4ec..0x42e566`): with `DAT_006eac28 == 0` it is refilled;
    // otherwise it is spent when `+0x1ea0 & 0x40 == 0`, `DAT_006c1a74 < 0` and `+0x513 == 0`.
    let doors = ai.bits_1ea0 & crate::pits::IN_LANE == 0
        && amb.step_counter < 0
        && !car.race_done;
    if !amb.active_race {
        car.fuel = car_sim::FUEL_FULL;
    } else if doors {
        car.fuel = ai_drive_fuel(car.fuel, ai.throttle, amb.d_6f57f4);
    }

    car.throttle = ai.throttle;
    car.brake = ai.brake;
    car.gear = ai.gear;
    // `+0x25d0` is not counted down here: `AiDrive` only reads (`0x42e08a`) and arms it
    // (`0x42e1b5`, `0x42e430`). `CarUpdateBodyAi` counts it down (`0x432426`/`0x432432`).
}

/// Consumption of one `AiDrive` step (`0x42e530..0x42e566`).
pub fn ai_drive_fuel(c2090: i32, throttle_24f8: i32, d_6f57f4: i32) -> i32 {
    if c2090 < 0x2000 {
        if c2090 < 0x12 {
            0
        } else {
            c2090 - 0x12
        }
    } else {
        c2090.wrapping_sub(throttle_24f8.wrapping_add(0x200).wrapping_mul(d_6f57f4) >> 0xe)
    }
}


/// What an AI step made observable.
#[derive(Debug, Clone)]
pub struct ReportAi {
    /// The physics report.
    pub sim: sim::Report,
    /// Target speed `+0x26b0`.
    pub target: i32,
    /// Steering `+0x24f4` (already limited).
    pub direction: i32,
    /// Whether it is in recovery mode (`+0x267c`).
    pub resource_mode: bool,
    /// Largest heading change over the next 10 nodes (Q12).
    pub max_deviation: i32,
    /// Applied throttle `+0x24f8`.
    pub throttle: i32,
    /// Applied brake `+0x2500`.
    pub brake: i32,
    /// Gear `+0x2520`.
    pub gear: i32,
    /// The engine speed `+0x2524`.
    pub regime: i32,
    /// Brake state `+0x20b0`.
    pub brakes: i32,
}


/// Accumulated arc lengths of the nodes (in `raw`): `arcs[0] = 0`, `arcs[i+1] = arcs[i] + |node i →
/// node i+1|`; `arcs[n]` is the path length.
pub fn node_arcs(nodes: &[No]) -> Vec<f64> {
    let n = nodes.len();
    let mut comp = Vec::with_capacity(n + 1);
    comp.push(0.0f64);
    for i in 0..n {
        let a = nodes[i].center;
        let b = nodes[(i + 1) % n].center;
        let d = (((b[0] - a[0]) as f64).powi(2) + ((b[2] - a[2]) as f64).powi(2)).sqrt();
        comp.push(comp[i] + d);
    }
    comp
}

/// The node nearest to the point (global search, on the `x-z` plane).
pub fn nearest_node(nodes: &[No], pos: [i32; 3]) -> usize {
    let mut best = (0usize, i64::MAX);
    for (i, node) in nodes.iter().enumerate() {
        let d = dist2(pos, node.center);
        if d < best.1 {
            best = (i, d);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADING_PLUS_Z: i32 = 0xc00;

    fn cfg_ai() -> ConfigAi {
        ConfigAi {
            base_throttle: 0x1000,
            ..ConfigAi::default()
        }
    }

    fn moving_car(v: i32) -> CarState {
        let mut car = CarState::at_rest();
        car.driver = lm24_data::car_sim::Driver::Ai;
        car.vel = [0, 0, v];
        car.ai_speed = v;
        car.node = 0;
        car
    }

    #[test]
    fn heading_of_one_lap_4096() {
        // `0xc00 − atan2(x, z)` (`FUN_004532b0`).
        assert_eq!(heading(0, 1), 0xc00);
        assert_eq!(heading(1, 0), 0x800);
        assert_eq!(heading(0, -1), 0x400);
        assert_eq!(heading(-1, 0), 0);
        for (x, z) in [(3, 7), (-3, 7), (3, -7), (-3, -7), (100, 1)] {
            let a = heading(x, z);
            assert!((0..ai_sense::ANGLE_FULL).contains(&a), "({x},{z}) → {a}");
        }
    }

    // ------------------------------------------------------- o alvo (o sensor)
    #[test]
    fn in_a_straight_target_and_node_cap() {
        let nodes = vec![
            No::simple([0, 0, 0], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 40_000], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 80_000], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 120_000], HEADING_PLUS_Z, 0x1000),
        ];
        let mut car = moving_car(8_000);
        car.pos = [0, 0, 0];
        let mut ai = StateAi::default();
        let amb = EnvironmentAi::default();
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &amb);
        assert!(!ai.resource_mode, "the straight is not recovery mode");
        assert_eq!(ai.direction, 0, "aligned → steering 0");
        assert_eq!(ai.target, 0x1000, "the target is the node ceiling");
        assert!(ai.computed_target);
    }

    #[test]
    fn marker_without_cap_normal_limit() {
        let nodes = vec![
            No::simple([0, 0, 0], HEADING_PLUS_Z, NODE_WITHOUT_LIMIT),
            No::simple([0, 0, 40_000], HEADING_PLUS_Z, NODE_WITHOUT_LIMIT),
        ];
        let mut car = moving_car(8_000);
        let mut ai = StateAi::default();
        let mut cfg = cfg_ai();
        cfg.tires = [0; 4];
        sense_track(&mut car, &cfg, &mut ai, &nodes, &EnvironmentAi::default());
        assert_eq!(ai.target, cfg.speed_cap);
    }

    #[test]
    fn curve_cuts_target() {
        let straight = vec![
            No::simple([0, 0, 0], HEADING_PLUS_Z, 0x2000),
            No::simple([0, 0, 40_000], HEADING_PLUS_Z, 0x2000),
            No::simple([0, 0, 80_000], HEADING_PLUS_Z, 0x2000),
        ];
        let mut curve = straight.clone();
        curve[1].angles = [((HEADING_PLUS_Z + 0x800) & 0xfff) as i16; NODE_LINES];
        let mut car = moving_car(8_000);
        let mut ai_0 = StateAi::default();
        sense_track(&mut car, &cfg_ai(), &mut ai_0, &curve, &EnvironmentAi::default());
        assert_eq!(ai_0.target, 0x2000, "the curve does not cut on line 0");
        let mut ai_a = StateAi { line: 1, ..StateAi::default() };
        let mut ai_b = StateAi { line: 1, ..StateAi::default() };
        sense_track(&mut car, &cfg_ai(), &mut ai_a, &straight, &EnvironmentAi::default());
        sense_track(&mut car, &cfg_ai(), &mut ai_b, &curve, &EnvironmentAi::default());
        assert_eq!(ai_a.target, 0x2000);
        assert!(
            ai_b.target < ai_a.target,
            "the curve should cut the target: straight {} curve {}",
            ai_a.target,
            ai_b.target
        );
        let expected = (0x2000i64 * ai_sense::corner_speed_scale(0x800) as i64 >> 12) as i32;
        assert_eq!(ai_b.target, expected, "the cut is the curve factor");
    }

    #[test]
    fn target_lap_line_when_point_this_front() {
        let nodes = vec![
            No::simple([0, 0, 0], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 40_000], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 80_000], HEADING_PLUS_Z, 0x1000),
        ];
        let mut car = moving_car(8_000);
        let mut ai = StateAi::default();
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(!ai.lost_line);
        assert!(!ai.resource_mode);
        car.orient = [-one(), 0, 0, 0, one(), 0, 0, 0, -one()];
        car.gear = 0;
        ai.resource_speed = 0x1000;
        for _ in 0..12 {
            sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
            assert!(!ai.lost_line, "not yet: misalignment {}", ai.misalignment);
        }
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.lost_line, "lost with the misalignment at 0x19");
        assert!(!ai.returned_line);
        assert!(ai.target < 0, "reverse: {}", ai.target);
        assert_eq!(ai.direction.abs(), LOST_DIRECTION);
    }

    fn one() -> i16 {
        0x1000
    }

    fn node_with_edges() -> No {
        let mut node = No::simple([0, 0, 0], HEADING_PLUS_Z, 0x1000);
        node.edges = [[-0x1000 << 6, 0, 0], [0x1000 << 6, 0, 0]];
        node
    }

    fn lost_in_middle(gear: i32) -> (CarState, StateAi) {
        let mut car = moving_car(8_000);
        car.pos = [0, 0, 0];
        car.gear = gear;
        car.wheel_angle_inc = [0, 1];
        let mut ai = StateAi::default();
        ai.returned_line = false;
        ai.gear = gear;
        ai.resource_speed = 0x1000;
        (car, ai)
    }

    #[test]
    fn lost_aligned_car_between_edges_lap_line() {
        let nodes = vec![node_with_edges(); 3];
        let (mut car, mut ai) = lost_in_middle(1);
        car.field_4b2 = 6;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.lost_line, "the lost branch still runs in this step");
        assert!(ai.returned_line, "and returns to the line");
        assert_eq!(ai.target, (0x1000 * RESOURCE_FACTOR) >> 12);
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(!ai.lost_line);
    }

    #[test]
    fn without_steps_since_last_touch_lost_car_not_lap() {
        let nodes = vec![node_with_edges(); 3];
        let (mut car, mut ai) = lost_in_middle(1);
        car.field_4b2 = 5;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.lost_line);
        assert!(!ai.returned_line, "`+0x4b2 > 5` is required");
    }

    #[test]
    fn lost_with_gear_0_target_and_gear_behind_is_after_doors_front() {
        let nodes = vec![node_with_edges(); 3];
        let (mut car, mut ai) = lost_in_middle(0);
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.target < 0, "reverse: {}", ai.target);

        let (mut car, mut ai) = lost_in_middle(0);
        ai.steps_since_stop = 0x33;
        car.field_4b0 = 0x1a;
        car.field_4b2 = 1;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.target > 0, "past the gates, gear 0 goes forward: {}", ai.target);

        let (mut car, mut ai) = lost_in_middle(1);
        ai.steps_since_stop = 0x33;
        car.field_4b0 = 0x1a;
        car.field_4b2 = 1;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.target < 0, "gear 1 past the gates: {}", ai.target);
    }

    #[test]
    fn lost_with_wheels_of_behind_stops_direction_swap() {
        let nodes = vec![node_with_edges(); 3];
        let (mut car, mut ai) = lost_in_middle(1);
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        let rotating = ai.direction;
        let (mut car, mut ai) = lost_in_middle(1);
        car.wheel_angle_inc = [0, 0];
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert_eq!(ai.direction, -rotating);
        assert_eq!(rotating.abs(), LOST_DIRECTION);
    }

    #[test]
    fn lost_outside_edges_target_follows_node_center() {
        let nodes = vec![node_with_edges(); 3];
        let (mut car, mut ai) = lost_in_middle(1);
        car.pos = [0x2000 << 6, 0, -(0x1000 << 6)];
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.lost_line);
        assert!(ai.target > 0);
        let (mut car, mut ai) = lost_in_middle(1);
        car.pos = [0x2000 << 6, 0, 0x1000 << 6];
        ai.steps_since_stop = 0x14;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.target < 0, "the centre behind: {}", ai.target);
    }

    #[test]
    fn with_edge_far_tire_points_it_0x1942() {
        let nodes = vec![node_with_edges(); 3];
        let mut car = moving_car(8_000);
        car.pos = [0, 0, 0];
        car.tyre_worn = true;
        let mut ai = StateAi::default();
        let amb = EnvironmentAi { car_width: 0x100, ..EnvironmentAi::default() };
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &amb);
        assert_eq!(ai.target, TIRE_SPEED);
        assert!(!car.quit);
        assert_ne!(ai.direction, 0);
    }

    #[test]
    fn with_touched_tire_to_edge_to_and_withdraws() {
        let nodes = vec![node_with_edges(); 3];
        let mut car = moving_car(8_000);
        car.pos = [0, 0, 0];
        car.tyre_worn = true;
        let mut ai = StateAi::default();
        let amb = EnvironmentAi { car_width: 0x2000, ..EnvironmentAi::default() };
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &amb);
        assert_eq!(ai.target, 0);
        assert_eq!(car.engine_temp, 0xfff000);
        assert!(car.quit);
        assert!(ai.touched_in_step, "the commentary of types 3/4 (0x42fdcf)");
        let mut car = moving_car(8_000);
        car.pos = [0, 0, 0];
        car.tyre_worn = true;
        car.race_done = true;
        let mut ai = StateAi::default();
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &amb);
        assert!(!car.quit);
    }

    #[test]
    fn high_layout_counter_loses_car_and_arms_doors() {
        let nodes = vec![node_with_edges(); 3];
        let mut car = moving_car(8_000);
        let mut ai = StateAi::default();
        ai.layout_counter = HIGH_LAYOUT;
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.lost_line);
        assert!(!ai.returned_line);
        assert_eq!(ai.steps_since_stop, 0x33);
        assert_eq!(car.field_4b0, 0x1a);
    }

    #[test]
    fn empty_track_does_not_enter_in_panic() {
        let mut car = moving_car(8_000);
        let mut ai = StateAi::default();
        ai.direction = 0x40;
        sense_track(&mut car, &cfg_ai(), &mut ai, &[], &EnvironmentAi::default());
        assert_eq!(ai.target, 0);
        assert_eq!(ai.direction, 0, "without nodes the steering stays at 0");
        assert!(!ai.lost_line);
        car.node = 999;
        let nodes = vec![No::simple([0, 0, 0], HEADING_PLUS_Z, 0x1000)];
        sense_track(&mut car, &cfg_ai(), &mut ai, &nodes, &EnvironmentAi::default());
        assert!(ai.target >= 0);
    }

    #[test]
    fn without_gear_ai_puts_first_and_brakes() {
        let mut car = moving_car(0);
        car.ai_speed = 0;
        let car_cfg = CarConfig::default();
        let mut ai = StateAi {
            target: 0x1000,
            gear: 0,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert_eq!(ai.gear, 1, "gear 0 → 1");
        assert_eq!(ai.gear_timer, GEAR_TIME);
        assert_eq!(ai.brake, STRONG_BRAKE);
        assert!(ai.braking);
        assert_eq!(car.gear, 1);
    }

    #[test]
    fn throttle_goes_up_400_per_step_until_to_cap() {
        let mut car = moving_car(8_000);
        let car_cfg = CarConfig::default();
        let mut ai = StateAi {
            target: ai_sense::SPEED_CAP_NORMAL,
            gear: 1,
            ..StateAi::default()
        };
        let amb = EnvironmentAi::default();
        let mut s = Draw::default();
        let mut previous = 0;
        for _ in 0..8 {
            ai_drive(&mut car, &car_cfg, &cfg_ai(), &mut ai, &amb, &mut s);
            assert_eq!(
                ai.throttle,
                (previous + THROTTLE_CLIMB).min(CAP_B),
                "the rise is 0x400 up to the ceiling 0x1000"
            );
            previous = ai.throttle;
        }
        assert_eq!(ai.throttle, CAP_B);
        assert_eq!(car.throttle, CAP_B);
        assert_eq!(ai.rodalivre, false);
    }

    #[test]
    fn free_wheel_cuts_throttle() {
        let mut car = moving_car(30_000);
        let car_cfg = CarConfig::default();
        let mut ai = StateAi {
            target: 100,
            throttle: 0x1000,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert!(ai.rodalivre, "target << speed → coasting");
        assert_eq!(ai.throttle, 0, "a ceiling of 0 cuts the throttle");
    }

    #[test]
    fn very_target_below_brakes_with_strong_brake() {
        let mut car = moving_car(20_000);
        let car_cfg = CarConfig::default();
        let mut ai = StateAi {
            target: 4_000,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert!(ai.braking);
        assert_eq!(ai.brake, STRONG_BRAKE);
        assert!(ai.rodalivre);
        assert_eq!(ai.throttle, 0);
    }

    #[test]
    fn negative_target_with_gear_puts_gear_behind() {
        let mut car = moving_car(0);
        let car_cfg = CarConfig::default();
        let mut ai = StateAi {
            target: -100,
            gear: 3,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert_eq!(ai.gear, 0, "a negative target sets gear 0");
        assert_eq!(ai.gear_timer, GEAR_TIME);
        assert_eq!(ai.brake, STRONG_BRAKE);
    }

    #[test]
    fn with_1e9d_flags_turn_on() {
        let mut car = moving_car(50);
        car.tyre_worn = true;
        let car_cfg = CarConfig::default();
        let mut ai = StateAi::default();
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert!(ai.start && ai.braking && ai.flag);
    }

    #[test]
    fn proportional_throttle_uses_constant_1097() {
        let mut car = moving_car(10_000);
        let car_cfg = CarConfig::default();
        let margin = 0x300;
        let mut ai = StateAi {
            target: 10_000 + margin,
            throttle: CAP_B,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        let expected = ((margin as i64) * 0x1000 / DIVIDER_1097 as i64) as i32;
        assert_eq!(ai.throttle, expected);
        assert!(expected > margin);
    }

    #[test]
    fn brakes_go_up_brake_and_lower_in_free_wheel() {
        let car_cfg = CarConfig::default();
        let mut car = moving_car(20_000);
        car.brake_heat = 100;
        let mut ai = StateAi {
            target: 100,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert_eq!(car.brake_heat, 100 + (20_000 >> 6));
        car.brake_heat = 0x1000;
        let mut ia2 = StateAi {
            target: 30_000,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ia2,
            &EnvironmentAi::default(),
            &mut Draw::default(),
        );
        assert_eq!(car.brake_heat, 0x1000 - 0x40);
    }

    #[test]
    fn engine_spends_more_with_throttle() {
        let mut car_cfg = CarConfig::default();
        car_cfg.engine_consumption_coef = 0x100;
        let amb = EnvironmentAi {
            active_race: true,
            step_counter: -1,
            ..EnvironmentAi::default()
        };
        let mut car = moving_car(20_000);
        car.fuel = 0x100000;
        let mut ai = StateAi {
            target: 30_000,
            throttle: 0x800,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &amb,
            &mut Draw::default(),
        );
        assert!(car.fuel < 0x100000, "spent: {}", car.fuel);
        let mut car2 = moving_car(20_000);
        car2.fuel = 0x100000;
        car2.throttle = 0;
        let mut ia2 = StateAi {
            target: 0,
            rodalivre: true,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car2,
            &car_cfg,
            &cfg_ai(),
            &mut ia2,
            &amb,
            &mut Draw::default(),
        );
        assert!(car.fuel < car2.fuel, "more throttle uses more");
    }

    #[test]
    fn with_race_stop_engine_full_lap() {
        let car_cfg = CarConfig::default();
        let amb = EnvironmentAi {
            active_race: false,
            ..EnvironmentAi::default()
        };
        let mut car = moving_car(20_000);
        car.fuel = 0x100;
        let mut ai = StateAi {
            target: 30_000,
            gear: 1,
            ..StateAi::default()
        };
        ai_drive(
            &mut car,
            &car_cfg,
            &cfg_ai(),
            &mut ai,
            &amb,
            &mut Draw::default(),
        );
        assert_eq!(car.fuel, car_sim::FUEL_FULL);
    }

    #[test]
    fn overtaking_arms_two_timers() {
        let mut ai = StateAi::default();
        let amb = EnvironmentAi {
            race_session: 5,
            own_number: 40,
            number_front: 10,
            interval_front: 0x20,
            defense_of_front: 1,
            number_behind: 50,
            interval_behind: 0x30,
            frame: 32,
            radius_behind: 50,
            own_radius: 60,
            ..EnvironmentAi::default()
        };
        overtaking(&mut ai, &amb);
        assert_eq!(ai.attack_timer, ATTACK_TIME - 1);
        assert_eq!(ai.defense_timer, DEFENSE_TIME - 1);
        let mut ia2 = StateAi::default();
        let nodes = vec![
            No::simple([0, 0, 0], HEADING_PLUS_Z, 0x1000),
            No::simple([0, 0, 40_000], HEADING_PLUS_Z, 0x1000),
        ];
        let mut car = moving_car(8_000);
        let amb2 = EnvironmentAi {
            race_session: 1,
            ..amb
        };
        sense_track(&mut car, &cfg_ai(), &mut ia2, &nodes, &amb2);
        assert_eq!(
            ia2.attack_timer, 0,
            "type 1 does not arm overtaking"
        );
    }



    #[test]
    fn opponent_pace_follows_menu_factors() {
        let factors = AiFactors { c15e0: 0.7, c15e4: 0.75, c1a6c: 0.8 };
        let front = Pace { factors, player_place: 3, place: 2, ..Pace::default() };
        let behind = Pace { place: 4, ..front };
        let mut k = 0.0f32;
        let mut v = |without, s, r: &Pace, n| {
            let mut x = 0;
            for _ in 0..n {
                x = with_pace(10_000, without, s, r, false, false, &mut k);
            }
            x
        };
        assert_eq!(v(false, 5, &front, 1), (10_000.0 * f64::from(0.7f32)) as i32);
        assert_eq!(v(true, 5, &front, 1), 7500);
        let middle = v(false, 5, &behind, 75);
        assert!((7499..=7501).contains(&middle), "{middle}");
        assert_eq!(v(false, 5, &behind, 80), 8000);
        assert_eq!(v(true, 5, &behind, 1), 10_000, "no limit, behind: 1");
        assert_eq!(v(false, 5, &front, 200), 6999.max((10_000.0 * f64::from(0.7f32)) as i32));
        assert_eq!(v(false, 8, &front, 1), 10_000);
        assert_eq!(v(false, 3, &Pace { reference: true, ..front }, 1), 10_000);
        let far = Pace { place: 1, first_gap: Some(600 * 185 / 92), ..front };
        let x = v(false, 3, &far, 1);
        assert!((4660..=4680).contains(&x), "{x}");
        assert_eq!(v(false, 5, &far, 1), (10_000.0 * f64::from(0.7f32)) as i32, "only in types 1..3");
        let chase = Pace { player_gap: Some(100_000), ..behind };
        assert_eq!(v(false, 2, &chase, 200), 10_000);
    }
}
