//! The pits: the table `0x4bc82c` and what the AI sensor does with it.
//!
//! - Table (`0x4bc82c + i·4`, `i < 0x4bd964`): `+0` the node (`short`), `+2` the owner (`car+0x5b4`
//!   of the car stopping there), `+3` the reservation. `FUN_004248d0` (loading the `.trk`) sets the
//!   nodes and both bytes to `0xff`.
//! - Start (`FUN_00424350`): resets `+2`/`+3` to `0xff` and, outside mode 8, gives pit 0 to the
//!   player. Runs on load only with Pits On (`0x423874`) and on every restart.
//! - Car: `+0x1ea4` is its pit (`0` for the player, `−2` for the others, `FUN_00421470`).
//! - Stop: the `CarSpinOut` script (`0x42bfe0`).

use crate::ai::No;
use lm24_data::cos::CosFile;

/// Byte of a free pit (`+2`/`+3` at `0xff`).
pub const FREE: u8 = 0xff;
/// `+0x1ea0` bit `0x10`: the car is near its pit (`FUN_00435cc0`).
pub const NEAR_BOX: u32 = 0x10;
/// `+0x1ea0` bit `0x20`: the car is stopping in the pit (the `CarSpinOut` script).
pub const IN_BOX: u32 = 0x20;
/// `+0x1ea0` bit `0x80`: the car is leaving (set by `CarSpinOut` at step `0x5a`).
pub const EXITING: u32 = 0x80;
/// `+0x1ea0` bit `0x200`: gate 3 without a stop (Pits Off, last lap).
pub const WITHOUT_STOP: u32 = 0x200;
/// The session mode (`DAT_006ea98c`) in which the start does not give pit 0 to the player.
pub const MODE_WITHOUT_PLAYER_BOX: i32 = 8;
/// The player's pit (`+0x1ea4`, `FUN_00421470` and `FUN_00424350`).
pub const PLAYER_BOX: i32 = 0;
/// The pit of the other cars at creation (`+0x1ea4 = −2`, `FUN_00421470`).
pub const WITHOUT_BOX: i32 = -2;

/// The pit table (`0x4bc82c`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PitsTable {
    /// `+0`: the node of each pit, in node order (`0x4bd964` is the size).
    pub nodes: Vec<i32>,
    /// `+2`: the owner (`car+0x5b4` of the car stopped there), or [`FREE`].
    pub owner: Vec<u8>,
    /// `+3`: the reservation, or [`FREE`].
    pub reserve: Vec<u8>,
}

impl PitsTable {
    /// The table as loaded from the `.trk` (`FUN_004248d0`): the pit nodes, with `+2`/`+3` at
    /// `0xff`.
    pub fn from_nodes(nodes: &[usize]) -> Self {
        PitsTable {
            nodes: nodes.iter().map(|&n| n as i32).collect(),
            owner: vec![FREE; nodes.len()],
            reserve: vec![FREE; nodes.len()],
        }
    }

    /// The start (`FUN_00424350`): clears owners and reservations and, outside mode 8, reserves pit
    /// 0 for the player (`0x4bc82f = car+0x5b4`). Returns the player's pit, or `None` if it does
    /// not change.
    pub fn start(&mut self, mode_6ea98c: i32, player_number: u8) -> Option<i32> {
        self.owner.iter_mut().for_each(|b| *b = FREE);
        self.reserve.iter_mut().for_each(|b| *b = FREE);
        if mode_6ea98c != MODE_WITHOUT_PLAYER_BOX && !self.nodes.is_empty() {
            self.reserve[0] = player_number;
            return Some(PLAYER_BOX);
        }
        None
    }

    /// The node of pit `i`, if it exists.
    pub fn box_node(&self, i: i32) -> Option<i32> {
        usize::try_from(i)
            .ok()
            .and_then(|i| self.nodes.get(i).copied())
    }

    /// End of the pit lane for an AI car (`0x435e3e..0x435e60`): all reservations with its `+0x5b4`
    /// become [`FREE`].
    pub fn free_reserves(&mut self, number_5b4: u8) {
        for r in self.reserve.iter_mut() {
            if *r == number_5b4 {
                *r = FREE;
            }
        }
    }

    /// Reservation at the pit lane entry (`0x435ee6..0x435f3c`): the first pit with a [`FREE`]
    /// reservation gets the car's `+0x5b4` and is its new `+0x1ea4`; `None` if there is none.
    pub fn first_free_reserve(&mut self, number_5b4: u8) -> i32 {
        match self.reserve.iter().position(|&r| r == FREE) {
            Some(i) => {
                self.reserve[i] = number_5b4;
                i as i32
            }
            None => -1,
        }
    }
}

/// What the sensor of an AI car (`+0x21cc < 0`) reads and writes in the pits. The player neither
/// reserves nor frees: pass `None`.
#[derive(Debug)]
pub struct SensorPits<'a> {
    /// The table `0x4bc82c`.
    pub table: &'a mut PitsTable,
    /// `car+0x5b4`.
    pub number_5b4: u8,
    /// The car's [`go_stop_435af0`] in this step.
    pub go_stop_435af0: bool,
}

/// `DAT_006eadf8` at program start (`0x45087f`). It is `+0x20e44` of the shared structure, written
/// by the frontend.
pub const DAT_6EADF8: i32 = 300_000;

/// What [`go_stop_435af0`] reads.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DecisionInput {
    /// `+0x513`.
    pub c513: bool,
    /// `+0x253c`: the lap in progress.
    pub v253c: i32,
    /// `DAT_004bd96c`: the laps of the race.
    pub laps_4bd96c: i32,
    /// `DAT_006eac28` — Pits On.
    pub pits_6eac28: i32,
    /// `DAT_006ea98c`.
    pub mode_6ea98c: i32,
    /// `+0x1ec0`.
    pub c1ec0: i32,
    /// `[3]` of the 4 tyre blocks: `+0x26f4`, `+0x2714`, `+0x2734`, `+0x2754`.
    pub tire_life: [i32; 4],
    /// `DAT_006fba20`.
    pub d_6fba20: i32,
    /// `+0x2090`: fuel.
    pub c2090: i32,
    /// `DAT_006f57f4`.
    pub d_6f57f4: i32,
    /// `+0x2180`: tyre type (0..3).
    pub tires_2180: i32,
    /// `DAT_00706264`: rain value of the severity (`0..0x1000`).
    pub rain_706264: i32,
    /// `DAT_004bdb20`: race length (−1 = by laps).
    pub d_4bdb20: i32,
    /// `+0x2534`: the lap.
    pub v2534: i32,
    /// `DAT_006eadf8`.
    pub d_6eadf8: i32,
}

/// The AI decision to stop in the pits (`FUN_00435af0`):
/// - `+0x513` → yes; last lap (`+0x253c == 0x4bd96c`) or Pits Off → no;
/// - modes 9/10/11 → by the lap counter `+0x1ec0`;
/// - other modes → by fuel, tyre wear and the wrong tyres for the rain.
pub fn go_stop_435af0(e: &DecisionInput) -> bool {
    if e.c513 {
        return true;
    }
    if e.v253c == e.laps_4bd96c || e.pits_6eac28 == 0 {
        return false;
    }
    let by_1ec0 = e.c1ec0 == 0;
    if matches!(e.mode_6ea98c, 9..=11) {
        return by_1ec0;
    }
    let v = e.tire_life;
    let mut g = v[1];
    if v[0] <= v[1] {
        g = v[0];
    }
    if v[2] < g {
        g = v[2];
    }
    if v[3] < g {
        g = v[3];
    }
    let g = g >> 0xc;
    // `0x42680 / 0x6fba20 + ((0x42680 % 0x6fba20) >> 31)`: the remainder is positive, so it is a
    // plain division.
    if e.d_6fba20 != 0 && g < 0x42680 / e.d_6fba20 {
        return true;
    }
    if e.c2090 >> 0xc < e.d_6f57f4.wrapping_mul(0x280) >> 0xb {
        return true;
    }
    let c = e.rain_706264;
    let mut k = match e.tires_2180 {
        0 => c.wrapping_mul(0x7d) >> 0xc,
        1 => c.wrapping_mul(100) >> 0xc,
        2 => {
            if c < 0x800 {
                c.wrapping_mul(-0x4b).wrapping_add(0x25800) >> 0xb
            } else {
                c.wrapping_mul(0x4b).wrapping_add(-0x25800) >> 0xb
            }
        }
        3 => c.wrapping_mul(-100).wrapping_add(0x64000) >> 0xc,
        _ => return by_1ec0,
    };
    k = (k >> 1) + ((0x1000 - g).wrapping_mul(k) >> 0xd);
    if e.d_4bdb20 == -1 {
        if e.v2534 == e.d_6eadf8 {
            k >>= 3;
        } else if e.d_6eadf8.wrapping_sub(e.v2534).wrapping_mul(0x400).wrapping_add(0x400) < g {
            k >>= 1;
        }
    }
    0x32 < k
}

/// Node `+1` outside the lane and `+2` inside (`0x435e64..0x435edd`), with the wrap.
pub fn enter_in_lane(nodes: &[No], node: i32) -> bool {
    let n = nodes.len() as i32;
    if n == 0 {
        return false;
    }
    let wheel = |i: i32| i.rem_euclid(n) as usize;
    nodes[wheel(node + 1)].pit_lane == 0 && nodes[wheel(node + 2)].pit_lane != 0
}

/// Reservation and decision at the pit lane entry for an AI car (`0x435edd..0x435fb6`), before
/// [`line_swap`]: with [`enter_in_lane`], a car without a pit (`+0x1ea4 == −2`) reserves the first
/// free one, then decides whether to stop.
pub fn input_reserve(
    nodes: &[No],
    node: i32,
    box_1ea4: &mut i32,
    c513: bool,
    b: &mut SensorPits,
) -> bool {
    if !enter_in_lane(nodes, node) {
        return false;
    }
    if *box_1ea4 == WITHOUT_BOX {
        *box_1ea4 = b.table.first_free_reserve(b.number_5b4);
    }
    let go = *box_1ea4 != -1 && b.go_stop_435af0;
    if !go && !c513 && *box_1ea4 != -1 && *box_1ea4 != WITHOUT_BOX {
        if let Some(r) = usize::try_from(*box_1ea4)
            .ok()
            .and_then(|i| b.table.reserve.get_mut(i))
        {
            *r = FREE;
        }
        *box_1ea4 = WITHOUT_BOX;
    }
    go
}

/// Flag `0x10` (`0x435cc0..0x435d8e`): clears it and, without `0x200` and `0x80`, sets it if a node
/// from `node − 1` to `node + 1` (with the wrap) is the node of the car's pit.
pub fn near_box(bits: u32, nodes: &[No], node: i32, line: i32) -> u32 {
    let mut b = bits & !NEAR_BOX;
    if bits & (WITHOUT_STOP | EXITING) != 0 || nodes.is_empty() {
        return b;
    }
    let n = nodes.len() as i32;
    let flag = if line & 1 == 0 { 4 } else { 8 };
    for i in node - 1..=node + 1 {
        let k = if i < 0 {
            n - 1
        } else if i > n - 1 {
            0
        } else {
            i
        };
        if nodes
            .get(k as usize)
            .is_some_and(|nd| nd.flags & flag != 0)
        {
            b |= NEAR_BOX;
        }
    }
    b
}

/// What arriving at the pit writes in the car (`0x42e757..0x42e780`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxArrival {
    /// `+0x1eb4`: the node angle on the car's line (`*(short*)(node + 0x3c + 26b4·2)`).
    pub heading: i32,
}

/// Arrival at the pit (`AiSenseTrack` `0x42e70d..0x42e780`), without `0x20` already set: without
/// `0x80`, with a pit `≥ 0`, `0x10` set, and the car's node flagged `4|8` and equal to the pit's
/// node. Returns the heading of the stop.
pub fn arrive_box(
    bits: u32,
    box_1ea4: i32,
    box_node: Option<i32>,
    nodes: &[No],
    node: i32,
    line: i32,
) -> Option<BoxArrival> {
    if bits & EXITING != 0 || box_1ea4 < 0 || bits & NEAR_BOX == 0 {
        return None;
    }
    let n = nodes.get(usize::try_from(node).ok()?)?;
    if n.flags & (4 | 8) == 0 || box_node != Some(node) {
        return None;
    }
    Some(BoxArrival {
        heading: n.angle(line),
    })
}

/// `+0x1ea0` bit `0x40`: the car is in the pit lane (gate 3).
pub const IN_LANE: u32 = 0x40;
/// `+0x1ea0` bit `0x01`: the pit lane entry is two nodes away (`FUN_00435cc0`: node `+1` is not in
/// the lane and `+2` is).
pub const LANE_INPUT: u32 = 0x01;
/// `+0x1ea0` bit `0x08`: the car will enter the lane (an AI car that decided to stop, or a car with
/// `+0x513`).
pub const GO_TO_LANE: u32 = 0x08;
/// Blend of the change to line 1 (the pit lane; `*param_7 = 0x200`).
pub const DIVE_TO_LANE: i32 = 0x200;
/// Blend of the return to line 2 (`*param_7 = 0x1000`).
pub const LAP_DIVE: i32 = 0x1000;

/// The car's line after [`line_swap`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lines {
    /// `+0x1ea0`.
    pub bits: u32,
    /// `+0x26b4`: the line.
    pub line: i32,
    /// `+0x26b8`: the previous line.
    pub previous: i32,
    /// `+0x26bc`: the blend (Q12).
    pub dive: i32,
}

/// The line change before the lane (`0x435dd0..0x436030`): with node `+1` outside the lane and `+2`
/// inside, sets `0x01`; then whoever goes to the lane (`go_to_lane`, or a car with `+0x513`) moves
/// to line 1 and the others to line 2.
pub fn line_swap(
    bits: u32,
    nodes: &[No],
    node: i32,
    l: Lines,
    go_to_lane: bool,
    car_513: bool,
) -> Lines {
    let mut r = Lines { bits, ..l };
    if nodes.is_empty() {
        return r;
    }
    // The original's wrap is a single add/subtract of `n`; the modulo gives the same on real tracks
    // and is safe on tiny ones.
    if enter_in_lane(nodes, node) {
        r.bits |= LANE_INPUT;
        if go_to_lane || car_513 {
            r.bits |= GO_TO_LANE;
        } else {
            r.bits &= !GO_TO_LANE;
        }
        if r.bits & GO_TO_LANE != 0 && r.line != 1 {
            r.previous = r.line;
            r.line = 1;
            r.dive = DIVE_TO_LANE;
        }
    }
    if r.bits & GO_TO_LANE == 0 && r.bits & LANE_INPUT != 0 && r.line == 1 {
        r.previous = 1;
        r.line = 2;
        r.dive = LAP_DIVE;
    }
    r
}
/// `+0x1ea0 &= 0xffffff4c` at the end of the lane (`FUN_00435cc0`): clears
/// `0x80|0x20|0x10|0x02|0x01`.
pub const LANE_END_MASK: u32 = 0xffff_ff4c;
/// `+0x1ea0 &= 0xffffff3f` with Pits Off (`RaceSimulateCars` `0x47a75a`): clears `0x80|0x40`.
pub const PITS_MASK_OFF: u32 = 0xffff_ff3f;
/// `DAT_006c79b8`: the line in region 16 (its only writer, `0x4393ae`, sets 1).
pub const LINE_IN_REGION_16: i32 = 1;

/// Whether `node` is the last of the lane (the next one, with the wrap, is not in it).
pub fn is_lane_end(nodes: &[No], node: i32) -> bool {
    let n = nodes.len() as i32;
    if n == 0 || node < 0 || node >= n {
        return false;
    }
    let next = if node + 1 >= n { 0 } else { node + 1 };
    nodes[node as usize].pit_lane != 0 && nodes[next as usize].pit_lane == 0
}

/// What the pit loop of `RaceSimulateCars` writes in a car.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PitsLoop {
    /// `+0x1ea0` after the loop.
    pub bits: u32,
    /// `+0x26b4`, when it changes (`Some`).
    pub line: Option<i32>,
    /// `+0x26bc = 0` (in region 16).
    pub dive_to_zero: bool,
}

/// The pit loop (`RaceSimulateCars` `0x47a73c..0x47a7a1`, before the drivers), for each car with
/// `+0x1ec8 == 0`:
/// - Pits Off (`0x6eac28 != 1`): `&= 0xffffff3f` (`0x40` does not reach the drivers);
/// - Pits On, in region 16: the car goes to line `0x6c79b8`, with blend 0.
pub fn pits_loop(
    bits: u32,
    blocked_1ec8: bool,
    pits_on: bool,
    in_region_16: bool,
    is_player: bool,
) -> PitsLoop {
    let mut r = PitsLoop {
        bits,
        line: None,
        dive_to_zero: false,
    };
    if blocked_1ec8 {
        return r;
    }
    if !pits_on {
        r.bits &= PITS_MASK_OFF;
    } else if in_region_16 {
        r.line = Some(LINE_IN_REGION_16);
        r.dive_to_zero = true;
    } else {
        if is_player {
            r.line = Some(0);
        }
        r.bits &= !EXITING;
    }
    r
}
/// `+0x1eb8`: the step in which the car is stopped in the pit (`+0x4ac = 0`, waiting).
pub const STOPPED_STEP: i32 = 0x3c;
/// `+0x1eb8`: the step of setting off (after the wait at `0x3c`).
pub const STEP_STARTS: i32 = 0x3d;
/// `+0x1eb8`: the step in which the car waits for the lane to be clear.
pub const WAIT_STEP_LANE: i32 = 0x59;
/// `+0x1eb8`: the exit step (`|= 0x80`; for the player, the camera cut and `0x4bd980 = −10`).
pub const STEP_EXITS: i32 = 0x5a;
/// `+0x1eb8`: the end of the script (frees the pit and clears `0x20`).
pub const END_STEP: i32 = 0x96;
/// `DAT_004bd980` set by step `0x5a` for the player (`0x42c34e`: `0xfffffff6`).
pub const EXITING_WINDOW: i32 = -10;
/// The `ComPlay` at the end of a short stop (`+0x1eac < 300`, `0x42c7ae`).
pub const LINE_SHORT_STOP: u32 = 0xa1;
/// The `ComPlay` at the end of a long stop (`+0x1eac > 600`, `0x42c7c3`).
pub const LINE_LONG_STOP: u32 = 0xa0;

/// The three `.ls` commands the script reads. `RunLevelScript` only clears them on the top-level
/// read (`0x48a505`), not on `INCLUDE`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LsPits {
    /// `0x4bd984`: `SWAPPIT n` → `n != 0` (`0x48a758`). Changes the side of the yaw: `+16` with it,
    /// `−16` without (`0x42c002`).
    pub swapped: bool,
    /// `0x4bd954`: `NARROWPIT` (`0x48a6fe`), the speed curve of `0x19b2`.
    pub narrow: bool,
    /// `0x4bd955`: `NARROWPIT2` (`0x48a6f2`), the curve of `0x1121` (without `NARROWPIT`).
    pub narrow_2: bool,
}

/// The stop fields of the car.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stop {
    /// `+0x1eb8`: the script step.
    pub this_step: i32,
    /// `+0x1eb4`: the heading (`& 0xfff`).
    pub heading: i32,
    /// `+0x1eac`: steps spent stopped at `0x3c` (cleared at `0x3b`).
    pub stopped: i32,
    /// `+0x1eb0`: the player's stop time (the pit menu adds to it; `0x3c` takes 1).
    pub time: i32,
    /// `+0x1ec4`: the pit menu was closed (the player chose to leave).
    pub closed_menu: bool,
    /// `+0x1ebc`: `RandBelow(0x708) + 0x1518` (`0x3b`), the AI wait in modes 9/10.
    pub long_wait: i32,
    /// `+0x1ea8`: `RandBelow(0xf0) + 0xf0` (`0x3b`), the AI wait in the other modes.
    pub wait: i32,
    /// `+0x1ec0`: `RandBelow(3) + 2` when the AI of modes 9/10 sets off.
    pub c_1ec0: i32,
}

/// Another car, as step `0x59` reads it (`0x42c4e4..0x42c5f0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CarInLane {
    /// `+0x18/1c/20`.
    pub pos: [i32; 3],
    /// `+0x48/4c/50`: position of the previous step.
    pub previous_pos: [i32; 3],
    /// `+0x512`.
    pub far: bool,
    /// `+0x1ea0`.
    pub bits_1ea0: u32,
    /// `+0x1eb8`.
    pub step_1eb8: i32,
}

/// What the script reads from outside the car.
#[derive(Debug, Clone, Copy)]
pub struct StopInput<'a> {
    /// The `.ls` commands.
    pub ls: LsPits,
    /// `DAT_004bd988 == car` (the player's car).
    pub is_player: bool,
    /// `+0x55c == DAT_006c1b20` (the controller is `PlayerDrive`).
    pub with_player_drive: bool,
    /// `+0x21cc < 0` (an AI car).
    pub from_ai: bool,
    /// `DAT_006ea98c`.
    pub mode_6ea98c: i32,
    /// `DAT_006c1a74` (the start countdown: `> 0` ⇒ speed 0).
    pub count_6c1a74: i32,
    /// `+0x513`.
    pub finished_513: bool,
    /// `+0x18/1c/20` of the car.
    pub pos: [i32; 3],
    /// The other cars (without this one).
    pub other: &'a [CarInLane],
    /// The retirement draw at `0x59`.
    pub withdrawal: Withdrawal,
}

/// What the retirement draw of step `0x59` reads (`CarSpinOut` `0x42c5fa..0x42c71a`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Withdrawal {
    /// `+0x55c == DAT_004bc7fc` (the controller is `AiDrive`).
    pub with_ai_drive: bool,
    /// `DAT_004bd960`: retirements already given.
    pub given_4bd960: i32,
    /// `DAT_004bd3ec`: the maximum (`FUN_004235d0`: `RandBelow(3) + 1` in mode 3, `RandBelow(4) +
    /// 1` in 4/5, 0 in the others).
    pub maximum_4bd3ec: i32,
    /// `DAT_004bdb20`: race length (−1 = by laps).
    pub d_4bdb20: i32,
    /// `DAT_004bd96c`: laps of the race.
    pub laps_4bd96c: i32,
    /// `DAT_006c1aa8`: lap length.
    pub lap_6c1aa8: i32,
    /// `+0x264c`: total distance of the car.
    pub distance_264c: i32,
    /// `DAT_004bcf64`: race clock.
    pub clock_4bcf64: i32,
    /// `DAT_006c235c`: cars in the table.
    pub cars_6c235c: i32,
}

/// The argument of the retirement `RandBelow` (`0x42c682..0x42c6dc`): `(0x4bdb20 / 2700)·20` in
/// timed races or `0x4bd96c·20` in races by laps, times `0x6c235c`.
fn withdrawal_argument(d: &Withdrawal) -> i32 {
    let base = if d.d_4bdb20 != -1 {
        let s = d.d_4bdb20 >> 31;
        let u = (d.d_4bdb20 ^ s) as u32;
        let q = (((u as u64 * 0xc22e_4507) >> 32) as u32 >> 0xb) as i32 ^ s;
        q.wrapping_mul(20)
    } else {
        d.laps_4bd96c.wrapping_mul(20)
    };
    base.wrapping_mul(d.cars_6c235c) / d.maximum_4bd3ec
}

/// The distance or time condition shared by the retirement draw (`0x42c64b..`) and the engine
/// failure draw (`0x473f9f..0x473fc7`): more than a quarter of the race done.
fn in_race(d: &Withdrawal) -> bool {
    (d.d_4bdb20 == -1 && d.laps_4bd96c.wrapping_mul(d.lap_6c1aa8) >> 2 < d.distance_264c)
        || (d.d_4bdb20 > -1 && d.d_4bdb20 >> 2 < d.clock_4bcf64)
}

/// `0xe00000`: the `+0x2094` written by the engine failure (`0x474008`) and the ceiling below which
/// the draw runs (`0x473fc9`).
pub const BREAKDOWN_2094: i32 = 0xe0_0000;

/// The engine failure draw of `CarDynamics` (`0x473f65..0x474013`), only for cars driven by
/// `AiDrive` that are not the player's and without `+0x513`.
pub fn breakdown_473f65_draw(
    d: &Withdrawal,
    is_player_4bd988: bool,
    c513: bool,
    c2094: i32,
    draw: &mut crate::ai::Draw,
) -> bool {
    if is_player_4bd988
        || !d.with_ai_drive
        || c513
        || d.maximum_4bd3ec <= 0
        || d.given_4bd960 >= d.maximum_4bd3ec
        || !in_race(d)
        || c2094 >= BREAKDOWN_2094
    {
        return false;
    }
    let base = if d.d_4bdb20 != -1 {
        d.d_4bdb20
    } else {
        d.laps_4bd96c.wrapping_mul(3600)
    };
    let product = base.wrapping_mul(d.cars_6c235c);
    let arg = product / d.maximum_4bd3ec + ((product % d.maximum_4bd3ec) >> 31);
    draw.below(arg) == 0
}

/// What the script writes in a step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StopOutput {
    /// `+0x4ac`: speed along the heading (`≥ 0`).
    pub speed_4ac: i32,
    /// `+0x2524` — `(+0x4ac >> 4) + 1000`.
    pub rpm_2524: i32,
    /// `+0xa4..+0xb4`: the heading matrix (yaw only).
    pub orient: [i16; 9],
    /// `+0x30/34/38`: velocity (matrix front × `+0x4ac`); `+0x8c/90/94` go to 0.
    pub vel: [i32; 3],
    /// `+0x1ea0` after the step (`|= 0x80` on exit, `& ~0x20` at the end).
    pub bits_1ea0: u32,
    /// `0x3b` with `+0x513`: `+0x512 = 1` (the car leaves the race) and the pit is freed.
    pub far_512: bool,
    /// Free the pit owner (`0x4bc82e[pit] = 0xff`).
    pub free_owner: bool,
    /// Free the pit reservation (`0x4bc82f[pit] = 0xff`).
    pub free_reserve: bool,
    /// The car has no pit (`+0x1ea4 = −2`, only the AI at the end).
    pub without_box: bool,
    /// `0x3b`, outside `PlayerDrive`: `(*0x6c15d8)(car, 0)` = `FUN_00435900(car, 0)`.
    pub flame_6c15d8: bool,
    /// `0x59`: the car retired (`+0x512 = 1`, `+0x514 = 1`, pit freed, `0x4bd960 += 1`).
    pub withdraw: bool,
    /// `0x3b`: `+0x2094` becomes [`two_temperature_thirds`] (the caller owns the field).
    pub reduce_2094: bool,
    /// The `ComPlay` at the end of the wait (player, `0x6ea98c != 0`).
    pub line: Option<u32>,
    /// `(*0x6c15d0)()` = `FUN_0040d420` (the player's headlights) at the end of the wait.
    pub headlights_40d420: bool,
    /// Step `0x5a` of the player: `DAT_006fd414 = 1` (camera cut).
    pub cut_6fd414: bool,
    /// Step `0x5a` of the player: `DAT_004bd980 = −10`.
    pub window_4bd980: Option<i32>,
}

/// `x / 60` as the original does it (`× 0x88888889 >> 0x25` in sign-magnitude).
fn over_60(v: i32) -> i32 {
    let s = v >> 31;
    let u = (v ^ s) as u32;
    (((u as u64 * 0x8888_8889) >> 0x25) as i32) ^ s
}

/// `+0x2094` at two thirds (`0x3b`, `0x42c0b1..0x42c0cf`).
pub fn two_temperature_thirds(t: i32) -> i32 {
    let v = t.wrapping_mul(2);
    let s = v >> 31;
    let u = (v ^ s) as u32;
    (((u as u64 * 0x5555_5556) >> 32) as i32) ^ s
}

/// The speed curve (`0x42c0d5..0x42c40d`): the entry `this_step < 0x3c` goes down from `0x2242` to
/// 0, the exit `0x5a ≤ this_step < 0x96` goes up from 0 to `0x2242` (or `0x19b2`/`0x1121` in
/// narrow pits).
fn curve(this_step: i32, ls: LsPits, output: bool) -> i32 {
    let (k, base_e, base_s) = if ls.narrow {
        (0x19b2, 0x605b8, 0x90894)
    } else if ls.narrow_2 {
        (0x1121, 0x403bc, 0x6059a)
    } else {
        (0x2242, 0x80778, 0xc0b34)
    };
    over_60(if output {
        this_step.wrapping_mul(k).wrapping_sub(base_s)
    } else {
        base_e - this_step.wrapping_mul(k)
    })
}

/// The floor of the plan distance.
fn distance(a: [i32; 3], b: [i32; 3]) -> i32 {
    let dx = (a[0] >> 6) - (b[0] >> 6);
    let dz = (a[2] >> 6) - (b[2] >> 6);
    ((dx * dx + dz * dz) as f32).sqrt().floor() as i32
}

/// Step `0x59` (`0x42c4c4..0x42c5f0`): the lane is clear if no other car in it (`0x40`), without
/// `+0x512` and braking or leaving (`+0x1eb8 ≥ 0x5a` or `≤ 0x1e`), is within `6000` u in x and z
/// and coming from behind.
fn free_lane(pos: [i32; 3], other: &[CarInLane]) -> bool {
    let mut free = true;
    for o in other {
        if o.far || o.bits_1ea0 & IN_LANE == 0 || (o.step_1eb8 < 0x5a && o.step_1eb8 > 0x1e) {
            continue;
        }
        let dx = (pos[0] >> 6) - (o.pos[0] >> 6);
        let dz = (pos[2] >> 6) - (o.pos[2] >> 6);
        if !(dx < 6000 && dx > -6000 && dz < 6000 && dz > -6000) {
            continue;
        }
        let now = distance(pos, o.pos);
        let before = distance(pos, o.previous_pos);
        if now < before {
            if now < 0x1720 {
                free = false;
            }
        } else if now < 0x73a {
            free = false;
        }
    }
    free
}

/// One step of the `CarSpinOut` script (`0x42bfe0`). Changes `p` (step, heading, waits) and returns
/// what the car and the session receive. `bits` is `+0x1ea0` on entry.
pub fn stop_step(
    p: &mut Stop,
    bits: u32,
    e: &StopInput,
    draw: &mut crate::ai::Draw,
    trig: &CosFile,
) -> StopOutput {
    let mut s = StopOutput {
        bits_1ea0: bits,
        ..StopOutput::default()
    };
    let d = if e.ls.swapped { 0x10 } else { -0x10 };
    // `0x42c01d..0x42c0d5`: step `0x3b` (the last of the braking).
    if p.this_step == 0x3b {
        p.stopped = 0;
        p.long_wait = draw.below(0x708) + 0x1518;
        p.wait = draw.below(0xf0) + 0xf0;
        s.flame_6c15d8 = !e.with_player_drive;
        s.reduce_2094 = true;
        if e.finished_513 {
            s.far_512 = true;
            s.free_reserve = true;
            s.free_owner = true;
        }
    }
    let i = p.this_step;
    let (heading, v) = if i < 0x1e {
        (p.heading - d, curve(i, e.ls, false))
    } else if i < STOPPED_STEP {
        (p.heading + d, curve(i, e.ls, false))
    } else if i < STEP_EXITS {
        (p.heading, 0)
    } else if i < 0x78 {
        s.bits_1ea0 |= EXITING;
        if i == STEP_EXITS && e.is_player {
            s.cut_6fd414 = true;
            s.window_4bd980 = Some(EXITING_WINDOW);
        }
        (p.heading + d, curve(i, e.ls, true))
    } else if i < END_STEP {
        (p.heading - d, curve(i, e.ls, true))
    } else {
        s.free_owner = true;
        if e.from_ai {
            s.free_reserve = true;
            s.without_box = true;
        }
        s.bits_1ea0 &= !IN_BOX;
        (p.heading, 0x2242)
    };
    let v = if e.count_6c1a74 > 0 { 0 } else { v.max(0) };
    s.speed_4ac = v;
    s.rpm_2524 = (v >> 4) + 1000;
    let u = heading & 0xfff;
    p.heading = u;
    // The progression (`0x42c4aa..0x42c7e2`).
    if i == STOPPED_STEP {
        p.stopped += 1;
        if e.is_player {
            if p.time == 0 && p.closed_menu {
                p.this_step = STEP_STARTS;
                if e.mode_6ea98c != 0 {
                    if p.stopped < 300 {
                        s.line = Some(LINE_SHORT_STOP);
                    } else if p.stopped > 600 {
                        s.line = Some(LINE_LONG_STOP);
                    }
                }
                s.headlights_40d420 = true;
            } else if p.time > 0 {
                p.time -= 1;
            }
        } else if e.mode_6ea98c == 9 || e.mode_6ea98c == 10 {
            if p.long_wait < p.stopped {
                p.this_step = STEP_STARTS;
                p.c_1ec0 = draw.below(3) + 2;
            }
        } else if p.wait == p.stopped {
            p.this_step = STEP_STARTS;
        }
    } else if i == WAIT_STEP_LANE {
        if free_lane(e.pos, e.other) {
            p.this_step += 1;
        }
        let d = &e.withdrawal;
        if d.with_ai_drive
            && !e.finished_513
            && d.given_4bd960 < d.maximum_4bd3ec
            && in_race(d)
            && draw.below(withdrawal_argument(d)) == 0
        {
            s.withdraw = true;
            s.far_512 = true;
            s.free_reserve = true;
            s.free_owner = true;
        }
    } else {
        p.this_step = i + 1;
    }
    // `0x42c7e2..`: the heading matrix and the velocity along the front.
    let sen = trig.sin_q12(u as i32);
    let cos = trig.sin_q12(((u + 0x400) & 0xfff) as i32);
    s.orient = [-sen, 0, -cos, 0, 0x1000, 0, cos, 0, -sen];
    s.vel = [(-(cos as i32)) * v >> 12, 0, (-(sen as i32)) * v >> 12];
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_breakdown_draw() {
        let d = Withdrawal {
            with_ai_drive: true,
            given_4bd960: 0,
            maximum_4bd3ec: 2,
            d_4bdb20: -1,
            laps_4bd96c: 0,
            lap_6c1aa8: 1000,
            distance_264c: 1,
            cars_6c235c: 9,
            clock_4bcf64: 0,
        };
        let mut r = crate::ai::Draw::default();
        assert!(breakdown_473f65_draw(&d, false, false, 0, &mut r));
        assert!(!breakdown_473f65_draw(&d, true, false, 0, &mut r));
        assert!(!breakdown_473f65_draw(&d, false, true, 0, &mut r));
        assert!(!breakdown_473f65_draw(&d, false, false, BREAKDOWN_2094, &mut r));
        assert!(!breakdown_473f65_draw(&Withdrawal { given_4bd960: 2, ..d }, false, false, 0, &mut r));
        assert!(!breakdown_473f65_draw(&Withdrawal { maximum_4bd3ec: 0, ..d }, false, false, 0, &mut r));
        assert!(!breakdown_473f65_draw(&Withdrawal { distance_264c: 0, ..d }, false, false, 0, &mut r));
        let d10 = Withdrawal { laps_4bd96c: 10, distance_264c: 2501, ..d };
        let (mut a, mut b) = (crate::ai::Draw::default(), crate::ai::Draw::default());
        assert_eq!(breakdown_473f65_draw(&d10, false, false, 0, &mut a), b.below(162_000) == 0);
        assert_eq!(a, b, "a single RandBelow");
        let mut c = crate::ai::Draw::default();
        breakdown_473f65_draw(&d10, true, false, 0, &mut c);
        assert_eq!(c, crate::ai::Draw::default());
    }

    fn in_with_lane() -> Vec<No> {
        (0..10)
            .map(|i| {
                let mut n = No::simple([0; 3], 0, 0);
                n.pit_lane = u8::from((5..=7).contains(&i));
                n
            })
            .collect()
    }

    fn decision() -> DecisionInput {
        DecisionInput {
            v253c: 3,
            laps_4bd96c: 10,
            pits_6eac28: 1,
            tire_life: [0x100_0000; 4],
            d_6fba20: 0xfa,
            c2090: 0x100_0000,
            d_6f57f4: 0x800,
            d_4bdb20: -1,
            d_6eadf8: 10,
            v2534: 3,
            ..Default::default()
        }
    }

    #[test]
    fn decision_of_stop_and_from_435af0() {
        let e = decision();
        assert!(!go_stop_435af0(&e), "all new, dry");
        assert!(go_stop_435af0(&DecisionInput { tire_life: [0x100_0000, 0x43f_fff, 0x100_0000, 0x100_0000], ..e }));
        assert!(!go_stop_435af0(&DecisionInput { tire_life: [0x440_000; 4], ..e }));
        assert!(go_stop_435af0(&DecisionInput { c2090: 0x27_ffff, ..e }));
        assert!(!go_stop_435af0(&DecisionInput { c2090: 0x28_0000, ..e }));
        assert!(go_stop_435af0(&DecisionInput { c513: true, pits_6eac28: 0, ..e }));
        assert!(!go_stop_435af0(&DecisionInput { c2090: 0, v253c: 10, ..e }), "last lap");
        assert!(!go_stop_435af0(&DecisionInput { c2090: 0, pits_6eac28: 0, ..e }));
        assert!(go_stop_435af0(&DecisionInput { mode_6ea98c: 9, ..e }));
        assert!(!go_stop_435af0(&DecisionInput { mode_6ea98c: 10, c1ec0: 2, c2090: 0, ..e }));
        assert!(go_stop_435af0(&DecisionInput { rain_706264: 0x1000, ..e }));
        assert!(!go_stop_435af0(&DecisionInput { tires_2180: 3, ..e }));
        assert!(go_stop_435af0(&DecisionInput { tires_2180: 3, tire_life: [0x800_000; 4], ..e }));
    }

    #[test]
    fn lane_ai_first_reserve_free_box_input() {
        let nodes = in_with_lane();
        let mut t = PitsTable::from_nodes(&[5, 6, 7]);
        t.reserve[0] = 2;
        let mut box_ = WITHOUT_BOX;
        let mut b = SensorPits { table: &mut t, number_5b4: 9, go_stop_435af0: true };
        assert!(!input_reserve(&nodes, 2, &mut box_, false, &mut b), "node 4 still outside");
        assert!(input_reserve(&nodes, 3, &mut box_, false, &mut b));
        assert_eq!(box_, 1);
        assert_eq!(t.reserve, vec![2, 9, FREE]);
        let mut b = SensorPits { table: &mut t, number_5b4: 9, go_stop_435af0: false };
        assert!(!input_reserve(&nodes, 3, &mut box_, false, &mut b));
        assert_eq!((box_, t.reserve[1]), (WITHOUT_BOX, FREE));
        let mut full = PitsTable::from_nodes(&[5]);
        full.reserve[0] = 2;
        let mut b = SensorPits { table: &mut full, number_5b4: 9, go_stop_435af0: true };
        assert!(!input_reserve(&nodes, 3, &mut box_, false, &mut b));
        assert_eq!(box_, -1);
        assert!(!input_reserve(&nodes, 3, &mut box_, false, &mut b));
        assert_eq!(box_, -1);
        t.reserve = vec![9, 2, 9];
        t.free_reserves(9);
        assert_eq!(t.reserve, vec![FREE, 2, FREE]);
    }

    #[test]
    fn withdrawal_argument_check() {
        let d = Withdrawal { maximum_4bd3ec: 3, laps_4bd96c: 10, cars_6c235c: 9, d_4bdb20: -1, ..Default::default() };
        assert_eq!(withdrawal_argument(&d), 10 * 20 * 9 / 3);
        let t = Withdrawal { d_4bdb20: 300_000, ..d };
        assert_eq!(withdrawal_argument(&t), (300_000 / 2700) * 20 * 9 / 3);
    }

    fn lines(line: i32) -> Lines {
        Lines { bits: 0, line, previous: 0, dive: 0 }
    }

    #[test]
    fn two_in_from_lane_lights_0x01_and_exits_from_line_1() {
        let nodes = in_with_lane();
        let r = line_swap(GO_TO_LANE, &nodes, 3, lines(1), false, false);
        assert_eq!(r.bits & LANE_INPUT, LANE_INPUT);
        assert_eq!(r.bits & GO_TO_LANE, 0);
        assert_eq!((r.line, r.previous, r.dive), (2, 1, LAP_DIVE));
        let r = line_swap(0, &nodes, 3, lines(0), false, false);
        assert_eq!((r.line, r.dive), (0, 0));
    }

    #[test]
    fn who_goes_lane_passes_line_1_with_dive_0x200() {
        let nodes = in_with_lane();
        let r = line_swap(0, &nodes, 3, lines(2), true, false);
        assert_eq!(r.bits & (LANE_INPUT | GO_TO_LANE), LANE_INPUT | GO_TO_LANE);
        assert_eq!((r.line, r.previous, r.dive), (1, 2, DIVE_TO_LANE));
        let r = line_swap(0, &nodes, 3, lines(0), false, true);
        assert_eq!(r.line, 1);
    }

    #[test]
    fn input_far_only_0x01_already_lit_takes_from_line_1() {
        let nodes = in_with_lane();
        let r = line_swap(0, &nodes, 0, lines(1), false, false);
        assert_eq!((r.bits, r.line), (0, 1));
        let r = line_swap(LANE_INPUT, &nodes, 0, lines(1), false, false);
        assert_eq!((r.line, r.dive), (2, LAP_DIVE));
    }

    fn in_with_flags(b: &[u8]) -> Vec<No> {
        b.iter()
            .enumerate()
            .map(|(i, &f)| {
                let mut n = No::simple([0; 3], 0, 0);
                n.flags = f;
                n.angles = [i as i16 * 10, i as i16 * 10 + 1, 0, 0];
                n
            })
            .collect()
    }

    fn trig() -> CosFile {
        use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, ENTRIES};
        CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        }
    }

    fn player_input(other: &[CarInLane]) -> StopInput<'_> {
        StopInput {
            ls: LsPits::default(),
            is_player: true,
            with_player_drive: true,
            from_ai: false,
            mode_6ea98c: 5,
            count_6c1a74: -200,
            finished_513: false,
            pos: [0; 3],
            other,
            withdrawal: Withdrawal::default(),
        }
    }

    #[test]
    fn race_simulate_car_pits_loop() {
        let b = IN_LANE | EXITING | IN_BOX;
        assert_eq!(
            pits_loop(b, false, false, true, true),
            PitsLoop { bits: IN_BOX, line: None, dive_to_zero: false },
            "Pits Off: & 0xffffff3f"
        );
        assert_eq!(
            pits_loop(b, false, true, true, true),
            PitsLoop { bits: b, line: Some(1), dive_to_zero: true },
            "region 16: +0x26b4 = 0x6c79b8 = 1"
        );
        assert_eq!(
            pits_loop(b, false, true, false, true),
            PitsLoop { bits: IN_LANE | IN_BOX, line: Some(0), dive_to_zero: false }
        );
        assert_eq!(pits_loop(b, false, true, false, false).line, None, "only the player");
        assert_eq!(pits_loop(b, true, false, false, true).bits, b, "+0x1ec8 != 0");
    }

    #[test]
    fn original_60_counts_and_two_thirds() {
        assert_eq!(over_60(0x80778), 0x2242);
        assert_eq!(over_60(0x605b8), 0x19b2);
        assert_eq!(over_60(0x403bc), 0x1121);
        assert_eq!(over_60(-60), -1, "sign-magnitude: ~(59 / 60) = −1");
        assert_eq!(two_temperature_thirds(0x60_0000), 0x40_0000);
        assert_eq!(curve(0, LsPits::default(), false), 0x2242);
        assert_eq!(curve(0x3b, LsPits::default(), false), 0x92);
        assert_eq!(curve(STEP_EXITS, LsPits::default(), true), 0);
        assert_eq!(curve(0x95, LsPits::default(), true), 0x21af);
    }

    #[test]
    fn player_script_brakes_wait_menu_exits_and_frees_box() {
        let t = trig();
        let mut draw = crate::ai::Draw::new(7);
        let mut p = Stop {
            heading: 0x100,
            time: 2,
            ..Stop::default()
        };
        let e = player_input(&[]);
        let mut bits = IN_LANE | IN_BOX;
        let mut s = stop_step(&mut p, bits, &e, &mut draw, &t);
        assert_eq!(s.speed_4ac, 0x2242);
        assert_eq!(s.rpm_2524, (0x2242 >> 4) + 1000);
        assert_eq!(p.heading, 0x110, "+0x1eb4 − (−16) without SWAPPIT");
        assert_eq!(p.this_step, 1);
        let (sen, cos) = (t.sin_q12(0x110), t.sin_q12(0x510));
        assert_eq!(s.orient, [-sen, 0, -cos, 0, 0x1000, 0, cos, 0, -sen]);
        assert_eq!(s.vel, [-(cos as i32) * 0x2242 >> 12, 0, -(sen as i32) * 0x2242 >> 12]);
        while p.this_step < STOPPED_STEP {
            stop_step(&mut p, bits, &e, &mut draw, &t);
        }
        assert_eq!(p.heading, 0x100, "+16 × 30 e −16 × 30");
        assert_eq!(p.stopped, 0, "0x3b sets it to 0");
        for _ in 0..5 {
            s = stop_step(&mut p, bits, &e, &mut draw, &t);
            assert_eq!((s.speed_4ac, p.this_step), (0, STOPPED_STEP));
        }
        assert_eq!((p.time, p.stopped), (0, 5));
        p.closed_menu = true;
        s = stop_step(&mut p, bits, &e, &mut draw, &t);
        assert_eq!(p.this_step, STEP_STARTS);
        assert_eq!(s.line, Some(LINE_SHORT_STOP), "stopped 6 < 300");
        assert!(s.headlights_40d420);
        while p.this_step < WAIT_STEP_LANE {
            stop_step(&mut p, bits, &e, &mut draw, &t);
        }
        let other = CarInLane {
            pos: [0x1000 << 6, 0, 0],
            previous_pos: [0x1100 << 6, 0, 0],
            bits_1ea0: IN_LANE,
            ..CarInLane::default()
        };
        let with_other = player_input(std::slice::from_ref(&other));
        stop_step(&mut p, bits, &with_other, &mut draw, &t);
        assert_eq!(p.this_step, WAIT_STEP_LANE, "the lane is not clear");
        stop_step(&mut p, bits, &e, &mut draw, &t);
        assert_eq!(p.this_step, STEP_EXITS);
        s = stop_step(&mut p, bits, &e, &mut draw, &t);
        assert_eq!(s.bits_1ea0 & EXITING, EXITING);
        assert!(s.cut_6fd414);
        assert_eq!(s.window_4bd980, Some(EXITING_WINDOW));
        bits = s.bits_1ea0;
        while p.this_step < END_STEP {
            s = stop_step(&mut p, bits, &e, &mut draw, &t);
            assert!(s.window_4bd980.is_none());
            bits = s.bits_1ea0;
        }
        assert_eq!(p.heading, 0x100);
        s = stop_step(&mut p, bits, &e, &mut draw, &t);
        assert_eq!(s.bits_1ea0 & IN_BOX, 0);
        assert!(s.free_owner && !s.free_reserve && !s.without_box, "the player keeps the reservation");
        assert_eq!(s.speed_4ac, 0x2242);
    }

    #[test]
    fn swappit_and_narrowpit_change_yaw_and_curve_and_count_to_car() {
        let t = trig();
        let mut draw = crate::ai::Draw::new(7);
        let mut e = player_input(&[]);
        e.ls = LsPits {
            swapped: true,
            narrow: true,
            narrow_2: true,
        };
        let mut p = Stop::default();
        let s = stop_step(&mut p, IN_BOX, &e, &mut draw, &t);
        assert_eq!((p.heading, s.speed_4ac), (0xff0, 0x19b2), "0 − 16 with SWAPPIT");
        e.count_6c1a74 = 1;
        let s = stop_step(&mut p, IN_BOX, &e, &mut draw, &t);
        assert_eq!(s.speed_4ac, 0);
    }

    #[test]
    fn ai_wait_draw_and_in_end_stays_without_box() {
        let t = trig();
        let mut draw = crate::ai::Draw::new(7);
        let mut e = player_input(&[]);
        e.is_player = false;
        e.with_player_drive = false;
        e.from_ai = true;
        let mut p = Stop {
            this_step: 0x3b,
            ..Stop::default()
        };
        let s = stop_step(&mut p, IN_BOX, &e, &mut draw, &t);
        assert!(s.flame_6c15d8 && s.reduce_2094);
        assert!((0xf0..0x1e0).contains(&p.wait));
        assert!((0x1518..0x1518 + 0x708).contains(&p.long_wait));
        let wait = p.wait;
        while p.this_step == STOPPED_STEP {
            stop_step(&mut p, IN_BOX, &e, &mut draw, &t);
        }
        assert_eq!(p.stopped, wait);
        p.this_step = END_STEP;
        let s = stop_step(&mut p, IN_BOX, &e, &mut draw, &t);
        assert!(s.free_owner && s.free_reserve && s.without_box);
    }

    #[test]
    fn start_clears_and_from_box_0_to_player_outside_mode_8() {
        let mut t = PitsTable::from_nodes(&[0, 1, 335]);
        assert_eq!(t.reserve, vec![FREE; 3]);
        t.owner[1] = 7;
        t.reserve[2] = 9;
        assert_eq!(t.start(0, 2), Some(0));
        assert_eq!(t.owner, vec![FREE; 3]);
        assert_eq!(t.reserve, vec![2, FREE, FREE], "0x4bc82f = car+0x5b4");
        assert_eq!(t.start(8, 2), None, "mode 8: only clears");
        assert_eq!(t.reserve, vec![FREE; 3]);
        assert_eq!(
            PitsTable::default().start(0, 2),
            None,
            "0x4bd964 == 0"
        );
    }

    #[test]
    fn flag_0x10_follows_line_and_nodes_to_more_or_minus_1_with_lap() {
        let nodes = in_with_flags(&[0x18, 0, 0, 0, 0x14]);
        assert_eq!(near_box(0, &nodes, 1, 1), NEAR_BOX, "node 0 has the 8");
        assert_eq!(
            near_box(0, &nodes, 1, 0),
            0,
            "line 0 wants the 4; node 0 does not have it"
        );
        assert_eq!(
            near_box(0, &nodes, 0, 0),
            NEAR_BOX,
            "−1 → the last one (0x14)"
        );
        assert_eq!(near_box(0, &nodes, 4, 1), NEAR_BOX, "+1 → o 0");
        assert_eq!(near_box(NEAR_BOX, &nodes, 2, 1), 0, "cleared on entry");
        assert_eq!(
            near_box(WITHOUT_STOP | NEAR_BOX, &nodes, 1, 1),
            WITHOUT_STOP
        );
        assert_eq!(near_box(EXITING, &nodes, 1, 1), EXITING);
    }

    #[test]
    fn arrive_box_only_in_node_of_its_box_with_0x10() {
        let nodes = in_with_flags(&[0x18, 0x18, 0]);
        let ok = arrive_box(NEAR_BOX, 0, Some(1), &nodes, 1, 1);
        assert_eq!(
            ok,
            Some(BoxArrival { heading: 11 }),
            "angle of node 1 on line 1"
        );
        assert_eq!(arrive_box(0, 0, Some(1), &nodes, 1, 1), None, "without 0x10");
        assert_eq!(
            arrive_box(NEAR_BOX, -2, Some(1), &nodes, 1, 1),
            None,
            "without a pit"
        );
        assert_eq!(
            arrive_box(NEAR_BOX, 0, Some(0), &nodes, 1, 1),
            None,
            "another pit"
        );
        assert_eq!(
            arrive_box(NEAR_BOX | EXITING, 0, Some(1), &nodes, 1, 1),
            None
        );
        assert_eq!(
            arrive_box(NEAR_BOX, 0, Some(2), &nodes, 2, 1),
            None,
            "node without 4|8"
        );
    }
}
