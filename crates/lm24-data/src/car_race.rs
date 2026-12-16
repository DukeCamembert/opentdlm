//! Laps and the finish (`CarTrackProgress`, `0x47ce60`), and the body box ([`BodyBox`]).
//!
//! `CarTrackProgress` handles the gates, the lap, the finish and the distances, using
//! `CarCrossGate` (`0x47cd50`, the crossing test) and `CarGateHit` (`0x47c270`, the effect of
//! crossing). The collisions between cars are in [`crate::car_collision`].

use crate::car_sim::{magic_div, CarState};

// 1. The body box

/// The collision box of a car (body `+0x554` → `+0xcc..+0xd6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyBox {
    /// The minimums of the 3 axes (`+0xcc`, `+0xd0`, `+0xd4`).
    pub min: [i32; 3],
    /// The maximums of the 3 axes (`+0xce`, `+0xd2`, `+0xd6`).
    pub max: [i32; 3],
}

impl BodyBox {
    /// A box from the minimums/maximums read from the body.
    pub fn new(min: [i32; 3], max: [i32; 3]) -> Self {
        Self { min, max }
    }
}

// 2. The LAPS and the FINISH (`CarTrackProgress`)

/// The window of nodes around the gate (`+5`/`−5` in `0x47cd5f`/`0x47cd69`).
pub const CROSS_WINDOW: i32 = 5;

/// The gate of the start/finish line: crossed forwards → lap + 1 (`0x47d0a6`); backwards → lap − 1.
pub const START_FINISH_GATE: usize = 0;
/// The finish gate (`+0x1ea0`): crossed forwards clears the state (`0x47ca4a`, `CarGateHit` with
/// `param_2 == 4`), backwards sets it.
pub const META_GATE: usize = 4;
/// The pit gate (`param_2 == 3`: its own sound and the flags `0x40`/`0x240`).
pub const PIT_GATE: usize = 3;
/// The sector gates: only indices `< 3` store times in `CarGateHit` (`param_2 < 3`, `0x47c280`).
pub const SECTOR_GATES: usize = 3;
/// Only gates with index > 2 require the car to be in region 16 (`0x47d02a` → `FUN_0047c210(0x10,
/// car)`).
pub const REGION_REQUIRED_FROM_GATE: usize = 3;

/// `+0x1ea0` bit `0x40`: set when gate 4 is crossed backwards.
pub const META_FLAG: u32 = 0x40;
/// `+0x1ea0` bit `0x80`: leaving the pits. Only `CarSpinOut` sets it, in steps `0x5a..0x96` of the
/// pit stop script.
pub const PIT_EXIT_FLAG: u32 = 0x80;
/// `+0x1ea0`: the bits cleared by crossing gate 4 (`0xffffff36`, `0x47ca4a`).
pub const META_CLEAR_MASK: u32 = 0xffff_ff36;
/// `+0x1ea0` bit `0x200`: gate 3 sets it when there is no stop (Pits Off, or the last lap / the end
/// by time for the player).
pub const PIT_NO_STOP_FLAG: u32 = 0x200;
/// The sound of gate 3 with Pits On (`0x47cbb9`: `PlaySample(0, 0x2d, [0x4b1400], [0x4b1404])`).
pub const PIT_GATE_SOUND: u32 = 0x2d;

/// The step of field `+0x52` of the node record (100 B) used in the distance.
pub const NODE_DIST_UNIT: i32 = 0x5c;
/// The magic constant (`DAT_004a4978`, `0x4a4978`).
pub const DISTANCE_MAGIC: u32 = 0xB216_42C9;
/// The shift that goes with [`DISTANCE_MAGIC`] (`0x26`).
pub const DISTANCE_SHIFT: u32 = 0x26;

/// The gate table: each gate is the index of a track node. Comes from the level script (the command
/// `CHECKPOINT <node>`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Gates {
    /// The node indices, in file order (gate 0 is the 1st `CHECKPOINT`).
    pub nodes: Vec<i32>,
}

impl Gates {
    /// A table from the node indices.
    pub fn new(nodes: Vec<i32>) -> Self {
        Self { nodes }
    }

    /// Reads the gates of an open level script: every `CHECKPOINT <node>`, in order of appearance.
    pub fn from_level_script(ls: &crate::ls::LevelScript) -> Self {
        let mut nodes = Vec::new();
        for cmd in ls.with("CHECKPOINT") {
            if let Some(n) = cmd.arg_i64(0) {
                nodes.push(n as i32);
            }
        }
        Self { nodes }
    }

    /// Are there no gates?
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }
}

/// The test of crossing a gate, `CarCrossGate` (`0x47cd50`): compares the current node (`+0x540`)
/// and the previous one (`+0x53c`) with the gate's node. Returns `+1`, `−1` or 0.
pub fn car_cross_gate(
    node_now: i32,
    node_prev: i32,
    gate_node: i32,
    node_count: i32,
    need_region: bool,
    in_region: bool,
) -> i32 {
    if (need_region && !in_region) || node_count == 0 {
        return 0;
    }
    let mut hi = gate_node + CROSS_WINDOW;
    if node_count <= hi {
        hi -= node_count;
    }
    let mut lo = gate_node - CROSS_WINDOW;
    if lo < 0 {
        lo += node_count;
    }
    let (b_now, b_prev);
    if lo < hi {
        // Normal case: the window does not wrap around.
        if node_now < lo || hi < node_now {
            return 0;
        }
        if node_prev < lo || hi < node_prev {
            return 0;
        }
        b_now = gate_node <= node_now;
        b_prev = gate_node <= node_prev;
    } else {
        // Wrapping case (the gate is near 0 or the end).
        if hi < node_now && node_now < lo {
            return 0;
        }
        if hi < node_prev && node_prev < lo {
            return 0;
        }
        if gate_node < hi {
            b_now = !(node_now < gate_node || hi < node_now);
            b_prev = !(node_prev < gate_node || hi < node_prev);
        } else {
            b_now = !(node_now < gate_node && hi < node_now);
            b_prev = !(node_prev < gate_node && hi < node_prev);
        }
    }
    if b_prev == b_now {
        0
    } else if b_now {
        1
    } else {
        -1
    }
}

/// The progress state of a car on the track: the [`CarState`] (which already has the node and the
/// lap) plus the fields `CarTrackProgress`/`CarGateHit` use.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressCar {
    /// The car of `car_sim` (the node is `node`, the lap is `lap`).
    pub sim: CarState,
    /// `+0x53c`: the node of the previous step.
    pub prev_node: i32,
    /// `+0x2538`: the lap in which the time counters were reset.
    pub lap_base: i32,
    /// `+0x253c`: the lap "started" by the driver.
    pub lap_started: i32,
    /// `+0x2544/+0x2548/+0x254c`: the three time counters.
    pub sector_time: [i32; 3],
    /// `+0x2080` (the player's best) and `+0x2084`/`+0x2088`: `+0x2078` at gates 1 and 2 of this
    /// lap.
    pub sector_best: [i32; 4],
    /// `+0x208c`, `+0x208d`, `+0x208e`: the sector was already recorded in this lap.
    pub sector_done: [bool; 3],
    /// `+0x24f0`: the player's best time (`-1` = none yet).
    pub best_lap: i32,
    /// `+0x207c`: the time of the last lap of each car (`CarGateHit` `0x47c760`). Starts at 0.
    pub last_lap: i32,
    /// `+0x2078`: the time of the current sector/lap.
    pub lap_time: i32,
    /// `+0x1ea0`: the state bits of the finish.
    pub state_bits: u32,
    /// `+0x1ec0`: the counter that goes down each lap.
    pub lap_penalty: i32,
}

impl ProgressCar {
    /// A progress car from the `car_sim` car.
    pub fn new(sim: CarState) -> Self {
        Self {
            sim,
            prev_node: 0,
            lap_base: 1,
            // `FUN_00420fa0`: 0; the 1st crossing of gate 0 sets it to 1.
            lap_started: 0,
            sector_time: [0; 3],
            sector_best: [-1; 4],
            sector_done: [false; 3],
            best_lap: -1,
            last_lap: 0,
            lap_time: 0,
            state_bits: 0,
            lap_penalty: 0,
        }
    }

    /// `+0x2078` from `+0x253c`: counters `1..=3` and then the 3rd (`0x47d050`–`0x47d070`).
    pub fn update_lap_time(&mut self) {
        let i = self.lap_started;
        if i > 0 {
            self.lap_time = if i < 4 {
                self.sector_time[(i - 1) as usize]
            } else {
                self.sector_time[2]
            };
        }
    }

    /// Bit `0x40` of `+0x1ea0`.
    pub fn meta_flag(&self) -> bool {
        self.state_bits & META_FLAG != 0
    }
}

/// The constants of the progress on the track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressConfig {
    /// `DAT_004bd96c`: the race laps.
    pub race_laps: i32,
    /// `DAT_006c1aa8`: the length of a lap (used in the total distance).
    pub track_length: i32,
    /// The test on `DAT_006ea990` that lets `+0x253c` rise at gate 0 (`DAT_006ea990 < 1 || 2 <
    /// DAT_006ea990`).
    pub update_lap_started: bool,
    /// The car is the player's (`DAT_004bd988`): only it updates the best time and gets message
    /// `0x9e` of gate 4 (with the leaving-pits flag).
    pub is_player: bool,
    /// `DAT_006eac28 == 1` (Pits On): gate 3 plays `0x2d` and may make the car stop.
    pub pits_on: bool,
    /// `DAT_004bdb20`: the length of a timed race (`−1` = by laps; 24 h = `300000`).
    pub race_time_limit: i32,
    /// `DAT_004bcf64`: the race frame counter (`RaceFrame` `0x450ec9`).
    pub race_time_elapsed: i32,
}

impl Default for ProgressConfig {
    fn default() -> Self {
        Self {
            race_laps: 1,
            track_length: 0,
            update_lap_started: true,
            is_player: false,
            pits_on: false,
            race_time_limit: -1,
            race_time_elapsed: 0,
        }
    }
}

/// What the progress produced in this step.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ProgressReport {
    /// The crossings of the step: `(gate, +1/−1)`.
    pub crossings: Vec<(usize, i32)>,
    /// The gates 1/2 that marked the sector in this step: for the reference car of Time Attack each
    /// one gives the time bonus.
    pub sectors_marked: u32,
    /// Gate 0 raised `+0x253c` (the new lap branch): for the reference car, the Time Attack bonus.
    pub lap_started_now: bool,
    /// How many laps were counted (gate 0 forwards).
    pub laps_counted: i32,
    /// How many laps were discounted (gate 0 backwards).
    pub laps_uncounted: i32,
    /// The radio messages requested.
    pub radio: Vec<i32>,
    /// The finish was crossed forwards (the state was cleared).
    pub crossed_meta: bool,
    /// Gate 3 with Pits On: sound [`PIT_GATE_SOUND`] at the point of the car
    /// (`0x47cb93..0x47cbbd`).
    pub pit_gate_sound: bool,
    /// Gate 3 with Pits On, for the player, outside the last lap: the branch that opens the pit
    /// menu if it is closed (`0x47cc2d..0x47ccb3`).
    pub pit_stop: bool,
    /// Gate 0 forwards: the counter of the closed lap, `+0x2544 + i·4` with `i = +0x2534 − +0x2538`
    /// before `+0x2534 += 1` and the counter shift.
    pub closed_lap_2544: Option<i32>,
}

/// The progress on the track, `CarTrackProgress` (`0x47ce60`). In order: the previous and new node,
/// the sector time, the gates and the total distance.
pub fn track_progress(
    car: &mut ProgressCar,
    gates: &Gates,
    node_count: i32,
    new_node: i32,
    in_region16: bool,
    cfg: &ProgressConfig,
) -> ProgressReport {
    let mut report = ProgressReport::default();
    if node_count == 0 {
        car.sim.node = 0;
        return report;
    }

    // 1. the previous and the new node.
    car.prev_node = car.sim.node;
    car.sim.node = new_node;

    // 3. the sector time (copied before the gates).
    car.update_lap_time();

    // 4. the gates.
    for (i, &gate_node) in gates.nodes.iter().enumerate() {
        let need_region = i >= REGION_REQUIRED_FROM_GATE;
        let dir = car_cross_gate(
            car.sim.node,
            car.prev_node,
            gate_node,
            node_count,
            need_region,
            in_region16,
        );
        if dir == 0 {
            continue;
        }
        report.crossings.push((i, dir));
        if dir < 0 {
            if i == START_FINISH_GATE {
                car.sim.lap -= 1;
                report.laps_uncounted += 1;
            } else if i == META_GATE {
                car.state_bits |= META_FLAG;
            }
        } else {
            gate_hit(car, i, cfg, &mut report);
        }
    }

    // 5. the total distance.
    car.sim.total_distance = total_distance(car.sim.lap_distance, car.sim.lap, cfg.track_length);

    report
}

/// The effect of crossing a gate forwards, `CarGateHit` (`0x47c270`).
pub fn gate_hit(
    car: &mut ProgressCar,
    gate: usize,
    cfg: &ProgressConfig,
    report: &mut ProgressReport,
) {
    if gate != 0 {
        // Gates 1 and 2 store the sector time, but only if the car is in the lap it started (`lap
        // == +0x253c`, `0x47c280`) and the sector is not recorded yet.
        if gate < SECTOR_GATES
            && car.sim.lap == car.lap_started
            && car.lap_started > 0
            && !car.sector_done[gate]
        {
            car.sector_done[gate] = true;
            car.sector_best[gate] = car.lap_time;
            report.sectors_marked += 1;
        }
    } else {
        // -- gate 0: the lap (`0x47c2ee`–`0x47c330`).
        let i = car.sim.lap - car.lap_base;
        report.closed_lap_2544 = usize::try_from(i).ok().and_then(|i| car.sector_time.get(i).copied());
        car.sim.lap += 1;
        report.laps_counted += 1;
        if car.lap_penalty > 0 {
            car.lap_penalty -= 1;
        }
        // The rise of `+0x253c` is behind the test on `DAT_006ea990` (the session type).
        if cfg.update_lap_started && car.lap_started < car.sim.lap {
            // Gates 1 and 2 count again (`+0x208c..e = 0`, `0x47c541..0x47c551`).
            car.sector_done = [false; 3];
            // The player's best time (`+0x24f0`), `0x47c697..0x47c6c7`: no check on the time (a lap
            // of 0 also counts).
            if cfg.is_player
                && car.sim.lap > 1
                && (car.best_lap == -1 || car.lap_time < car.best_lap)
            {
                car.best_lap = car.lap_time;
                car.sector_best[0] = car.lap_time;
            }
            // `+0x207c` (`0x47c760`): of every car, in the same branch, after the records.
            car.last_lap = car.lap_time;
            car.lap_started = car.sim.lap;
            report.lap_started_now = true;
        }
        // The counter shift (`0x47cb40`): 3 laps after the base, the times move back and the base
        // rises (`2 < lap − +0x2538`).
        if car.sim.lap - car.lap_base > 2 && car.sim.lap - 1 < cfg.race_laps {
            car.sector_time[0] = car.sector_time[1];
            car.sector_time[1] = car.sector_time[2];
            car.sector_time[2] = 0;
            car.lap_base += 1;
        }
    }

    match gate {
        PIT_GATE => pit_gate_hit(car, cfg, report),
        META_GATE => {
            // `CarGateHit` with `param_2 == 4` (`0x47c9d0`): clears the state and, for the player,
            // plays message `0x9e` if flag `0x80` (leaving the pits) was set.
            if cfg.is_player && car.state_bits & PIT_EXIT_FLAG != 0 {
                report.radio.push(0x9e);
            }
            car.state_bits &= META_CLEAR_MASK;
            report.crossed_meta = true;
        }
        _ => {}
    }
}

/// Gate 3 forwards (`CarGateHit` `0x47cb62..0x47ccd4`).
///
/// - Pits Off: `1ea0 = (1ea0 | 0x40) & ~0x80 | 0x200`.
/// - Pits On: sound, and for the player the pit menu, except on the last lap or at the end by time.
fn pit_gate_hit(car: &mut ProgressCar, cfg: &ProgressConfig, report: &mut ProgressReport) {
    let without_stop = (car.state_bits | META_FLAG) & !PIT_EXIT_FLAG | PIT_NO_STOP_FLAG;
    if !cfg.pits_on {
        car.state_bits = without_stop;
        return;
    }
    report.pit_gate_sound = true;
    let last_lap = car.sim.lap == car.lap_started
        && cfg.race_laps == car.lap_started
        && cfg.race_time_limit == -1;
    let finished_time =
        cfg.race_time_limit > -1 && cfg.race_time_limit - cfg.race_time_elapsed <= 0;
    if (last_lap || finished_time) && cfg.is_player {
        car.state_bits = without_stop;
        return;
    }
    car.state_bits = (car.state_bits & !PIT_NO_STOP_FLAG | META_FLAG) & !PIT_EXIT_FLAG;
    if cfg.is_player {
        report.pit_stop = true;
    }
}

/// A node of the list `DAT_006c1ab4`, with what `CarTrackProgress` reads for the distance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LapNode {
    /// The point of each lane, in `u`: the centre `+0x00..+0x08` plus the offset of lane 0
    /// (`+0x24`/`+0x28`) or lane 1 (`+0x2a`/`+0x2e`).
    pub lanes: [[i32; 3]; 2],
    /// `+0x52`: the accumulated distance up to the node (`Σ +0x44` of the previous ones ÷ 92).
    pub base_52: i16,
}

/// The distance within the lap (`+0x2550`): `CarTrackProgress` `0x47d1d0..0x47d3c6`. `node_540` is
/// the node of the car (`+0x540`).
pub fn distance_in_lap(nodes: &[LapNode], node_540: i32, lane: bool, point_u: [i32; 3]) -> Option<i32> {
    let n = i32::try_from(nodes.len()).ok().filter(|&n| n > 0)?;
    let node = usize::try_from(node_540).ok().filter(|&i| i < nodes.len())?;
    let mut ant = node_540 - 1;
    if node_540 < 1 {
        ant += n;
    }
    let ant = usize::try_from(ant).ok().filter(|&i| i < nodes.len())?;
    let v = usize::from(lane);
    let (a, b) = (nodes[ant].lanes[v], nodes[node].lanes[v]);
    let d = crate::car_contacts::normalize_q12([
        b[0].wrapping_sub(a[0]),
        0,
        b[2].wrapping_sub(a[2]),
    ]);
    let proj = point_u[2]
        .wrapping_sub(a[2])
        .wrapping_mul(d[2])
        .wrapping_add(point_u[0].wrapping_sub(a[0]).wrapping_mul(d[0]))
        >> 12;
    Some(proj.max(0).wrapping_add(i32::from(nodes[node].base_52) * NODE_DIST_UNIT))
}

/// The total distance (`+0x264c`): `+0x2550 / 92 + (lap − 1) × DAT_006c1aa8`
/// (`0x47d3c6..0x47d3f2`). The division is the compiler's magic multiplication.
pub fn total_distance(lap_distance: i32, lap: i32, track_length: i32) -> i32 {
    magic_div(lap_distance, DISTANCE_MAGIC, DISTANCE_SHIFT)
        .wrapping_add((lap - 1).wrapping_mul(track_length))
}

// Tests

#[cfg(test)]
mod tests {
    use super::*;


    fn gates_track02() -> Gates {
        Gates::new(vec![0, 86, 221, 328, 8])
    }

    fn walk(
        car: &mut ProgressCar,
        g: &Gates,
        cfg: &ProgressConfig,
        nodes: &[i32],
    ) -> Vec<ProgressReport> {
        let mut out = Vec::new();
        for &n in nodes {
            out.push(track_progress(car, g, 400, n, true, cfg));
        }
        out
    }

    #[test]
    fn gate_only_count_inside_five_node_window() {
        assert_eq!(car_cross_gate(105, 96, 100, 400, false, false), 1);
        assert_eq!(car_cross_gate(96, 105, 100, 400, false, false), -1);
        assert_eq!(
            car_cross_gate(106, 105, 100, 400, false, false),
            0,
            "outside the window"
        );
        assert_eq!(
            car_cross_gate(100, 100, 100, 400, false, false),
            0,
            "stopped"
        );
        assert_eq!(car_cross_gate(105, 96, 100, 400, true, false), 0);
        assert_eq!(car_cross_gate(105, 96, 100, 400, true, true), 1);
    }

    #[test]
    fn gate_zero_count_in_two_directions() {
        assert_eq!(car_cross_gate(0, 399, 0, 400, false, false), 1, "front");
        assert_eq!(
            car_cross_gate(399, 2, 0, 400, false, false),
            -1,
            "backwards"
        );
        assert_eq!(
            car_cross_gate(2, 0, 0, 400, false, false),
            0,
            "inside the window"
        );
    }

    #[test]
    fn gates_in_order_count_one_lap() {
        let g = gates_track02();
        let cfg = ProgressConfig {
            race_laps: 10,
            ..Default::default()
        };
        let mut car = ProgressCar::new(CarState::at_rest());
        car.sim.node = 1;
        car.sim.lap = 1;
        car.lap_started = 1;

        let reports = walk(
            &mut car,
            &g,
            &cfg,
            &[82, 90, 220, 225, 325, 330, 5, 12, 394, 399, 0],
        );
        assert_eq!(reports.iter().map(|r| r.sectors_marked).sum::<u32>(), 2);
        let dirs: Vec<(usize, i32)> = reports.iter().flat_map(|r| r.crossings.clone()).collect();
        assert_eq!(
            dirs,
            vec![(1, 1), (2, 1), (3, 1), (4, 1), (0, 1)],
            "the 5 gates, forwards, in file order"
        );
        assert_eq!(car.sim.lap, 2, "gate 0 counted a lap");
        assert_eq!(car.sector_done, [false; 3], "the new lap clears the marks (0x47c541)");
        let r = walk(&mut car, &g, &cfg, &[82, 90, 220, 225]);
        assert_eq!(r.iter().map(|r| r.sectors_marked).sum::<u32>(), 2);
    }

    #[test]
    fn outside_order_not_count_lap() {
        let g = gates_track02();
        let cfg = ProgressConfig::default();
        let mut car = ProgressCar::new(CarState::at_rest());
        car.sim.lap = 3;
        car.sim.node = 2;
        let r = track_progress(&mut car, &g, 400, 399, true, &cfg);
        assert_eq!(car.sim.lap, 2, "the lap is discounted, not counted");
        assert_eq!(r.laps_counted, 0);
        assert_eq!(r.laps_uncounted, 1);
        assert_eq!(r.crossings, vec![(0, -1)]);
    }

    #[test]
    fn meta_to_front_clears_and_to_behind_puts_flag() {
        let g = gates_track02();
        let cfg = ProgressConfig::default();
        let mut car = ProgressCar::new(CarState::at_rest());
        car.state_bits = PIT_EXIT_FLAG; // 0x80
        car.sim.node = 12;

        let r = track_progress(&mut car, &g, 400, 5, true, &cfg);
        assert_eq!(r.crossings, vec![(4, -1)]);
        assert!(car.meta_flag(), "backwards sets flag 0x40");
        assert_eq!(car.state_bits, PIT_EXIT_FLAG | META_FLAG);

        let r = track_progress(&mut car, &g, 400, 12, true, &cfg);
        assert_eq!(r.crossings, vec![(4, 1)]);
        assert!(r.crossed_meta);
        assert_eq!(car.state_bits, 0, "gate 4 clears the bits (mask 0x36)");
    }

    #[test]
    fn meta_warns_player_if_best_time_flag_was_put() {
        let g = gates_track02();
        let cfg = ProgressConfig {
            is_player: true,
            ..Default::default()
        };
        let mut car = ProgressCar::new(CarState::at_rest());
        car.state_bits = PIT_EXIT_FLAG;
        car.sim.node = 5;
        let r = track_progress(&mut car, &g, 400, 12, true, &cfg);
        assert!(r.radio.contains(&0x9e), "message 0x9e when leaving the pits");
        assert_eq!(car.state_bits, 0);
    }

    fn pass_gate_3(state_bits: u32, cfg: &ProgressConfig) -> (u32, ProgressReport) {
        let g = gates_track02();
        let mut car = ProgressCar::new(CarState::at_rest());
        car.state_bits = state_bits;
        car.sim.lap = 1;
        car.lap_started = 1;
        car.sim.node = 326;
        let r = track_progress(&mut car, &g, 400, 330, true, cfg);
        assert_eq!(r.crossings, vec![(PIT_GATE, 1)]);
        (car.state_bits, r)
    }

    #[test]
    fn gate_3_with_pits_off_not_to_nor_plays() {
        let cfg = ProgressConfig {
            is_player: true,
            ..Default::default()
        };
        let (bits, r) = pass_gate_3(PIT_EXIT_FLAG, &cfg);
        assert_eq!(bits, META_FLAG | PIT_NO_STOP_FLAG, "| 0x240, without 0x80 (0x47cb75)");
        assert!(!r.pit_gate_sound && !r.pit_stop);
    }

    #[test]
    fn gate_3_with_pits_on_commands_stop_only_player() {
        let player = ProgressConfig {
            is_player: true,
            pits_on: true,
            race_laps: 10,
            ..Default::default()
        };
        let (bits, r) = pass_gate_3(PIT_EXIT_FLAG | PIT_NO_STOP_FLAG, &player);
        assert_eq!(bits, META_FLAG, "& ~0x280 | 0x40 (0x47cc14)");
        assert!(r.pit_gate_sound && r.pit_stop);

        let ai = ProgressConfig {
            is_player: false,
            ..player
        };
        let (bits, r) = pass_gate_3(PIT_NO_STOP_FLAG, &ai);
        assert_eq!(bits, META_FLAG);
        assert!(r.pit_gate_sound && !r.pit_stop, "the menu only opens for the player");
    }

    #[test]
    fn gate_3_in_last_lap_or_in_time_end_not_to() {
        let last = ProgressConfig {
            is_player: true,
            pits_on: true,
            race_laps: 1,
            ..Default::default()
        };
        let (bits, r) = pass_gate_3(0, &last);
        assert_eq!(bits, META_FLAG | PIT_NO_STOP_FLAG);
        assert!(r.pit_gate_sound && !r.pit_stop);

        let before = ProgressConfig {
            race_time_limit: 300_000,
            race_time_elapsed: 299_999,
            ..last
        };
        assert!(pass_gate_3(0, &before).1.pit_stop);
        let end = ProgressConfig {
            race_time_elapsed: 300_000,
            ..before
        };
        let (bits, r) = pass_gate_3(0, &end);
        assert_eq!(bits, META_FLAG | PIT_NO_STOP_FLAG);
        assert!(!r.pit_stop);
    }

    #[test]
    fn sector_only_guard_time_in_right_lap() {
        let g = gates_track02();
        let cfg = ProgressConfig::default();
        let mut car = ProgressCar::new(CarState::at_rest());
        car.lap_started = 1;
        car.sector_time[0] = 0x1234;

        car.sim.lap = 2;
        car.sim.node = 82;
        let _ = track_progress(&mut car, &g, 400, 90, true, &cfg);
        assert_eq!(car.lap_time, 0x1234, "+0x2078 is the lap counter");
        assert!(!car.sector_done[1], "outside the right lap it stores nothing");

        car.sim.lap = 1;
        car.sim.node = 82;
        let _ = track_progress(&mut car, &g, 400, 90, true, &cfg);
        assert!(car.sector_done[1]);
        assert_eq!(car.sector_best[1], 0x1234);

        car.sector_best[1] = 0x99;
        car.sim.node = 82;
        let _ = track_progress(&mut car, &g, 400, 90, true, &cfg);
        assert_eq!(car.sector_best[1], 0x99, "it was already recorded");
    }

    #[test]
    fn lap_wheel_counters_is_player_best_guard_time() {
        let g = gates_track02();
        let cfg = ProgressConfig {
            race_laps: 10,
            is_player: true,
            ..Default::default()
        };
        let mut car = ProgressCar::new(CarState::at_rest());
        assert_eq!(car.last_lap, 0, "+0x207c starts at 0 (the car comes zeroed from FUN_004965f0)");
        car.sim.lap = 1;
        car.lap_base = 1;
        car.lap_started = 1;
        car.sector_time = [10, 20, 30];
        car.lap_time = 10;

        car.sim.node = 399;
        let _ = track_progress(&mut car, &g, 400, 0, true, &cfg);
        assert_eq!(car.sim.lap, 2);
        assert_eq!(car.lap_started, 2);
        assert_eq!(car.best_lap, 10, "the player's best time");
        assert_eq!(car.last_lap, car.lap_time, "+0x207c is the time of the lap just finished");

        car.sector_time = [11, 22, 33];
        car.sim.node = 399;
        let _ = track_progress(&mut car, &g, 400, 0, true, &cfg);
        assert_eq!(car.sim.lap, 3);
        assert_eq!(car.sector_time, [11, 22, 33]);

        car.sim.node = 399;
        let _ = track_progress(&mut car, &g, 400, 0, true, &cfg);
        assert_eq!(car.sim.lap, 4);
        assert_eq!(car.sector_time, [22, 33, 0]);
        assert_eq!(car.lap_base, 2);
    }

    fn in_in(x: i32, z: i32, base: i16) -> LapNode {
        LapNode {
            lanes: [[x, 0, z], [x, 0, z + 100]],
            base_52: base,
        }
    }

    #[test]
    fn lap_distance_and_projection_in_edge_of_in_previous() {
        let nodes = [in_in(0, 0, 0), in_in(1024, 0, 11), in_in(2048, 0, 22)];
        let dx = crate::car_contacts::normalize_q12([1024, 0, 0])[0];
        let proj = |x: i32| (x * dx) >> 12;
        let d = |node, x| distance_in_lap(&nodes, node, false, [x, 0, 0]).unwrap();
        assert_eq!(d(1, 0), 11 * NODE_DIST_UNIT, "at the previous node: only the base");
        assert_eq!(d(1, 512), proj(512) + 11 * NODE_DIST_UNIT, "halfway");
        assert_eq!(d(1, 2048), proj(2048) + 11 * NODE_DIST_UNIT);
        assert_eq!(d(1, -500), 11 * NODE_DIST_UNIT, "clamped to 0");
        let dx_lap = crate::car_contacts::normalize_q12([-2048, 0, 0])[0];
        assert_eq!(d(0, 1024), (-1024 * dx_lap) >> 12, "from back to front, 1024 u from node 2");
        let v1 = distance_in_lap(&nodes, 1, true, [512, 0, 100]).unwrap();
        assert_eq!(v1, proj(512) + 11 * NODE_DIST_UNIT);
        assert_eq!(distance_in_lap(&[], 0, false, [0; 3]), None);
    }

    #[test]
    fn total_distance_uses_division_per_92_and_laps() {
        assert_eq!(total_distance(0, 1, 5000), 0);
        assert_eq!(total_distance(92, 1, 5000), 1);
        assert_eq!(total_distance(91, 1, 5000), 0, "truncates");
        assert_eq!(total_distance(0, 3, 5000), 10000, "two full laps");
        assert_eq!(total_distance(-920, 2, 5000), 4990, "the sign comes back through ^");
    }
}
