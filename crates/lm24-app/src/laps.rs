//! The laps (the `CHECKPOINT` gates of the `.ls`) and the start.
//!
//! The laps are modelled in the data crate: `lm24_data::car_race` (`CarTrackProgress` `0x47ce60` +
//! `CarCrossGate`/`CarGateHit`). This module connects that model to the car of the app: it gives it
//! the gates, the node of the car and the timers of the lap. Before the start signal the grid is
//! locked and nothing moves.
//!
//! `LM24_LAPS=<seconds>` runs the race without a window with the autopilot and prints the gates
//! crossed.

use lm24_core::fixed_timestep::{SIM_HZ, SIM_STEP};
use lm24_core::game_dir;

use lm24_data::car_race::{self, Gates, ProgressCar, ProgressConfig};
use lm24_data::car_sim::CarState;
use lm24_data::ls::LevelScript;

use lm24_engine::ai::No;
use lm24_engine::world::World;

use crate::start::{MountingData, FrameInput, FrameState};
use crate::race::{self, Race};
use crate::drawing_bevy::FrameDrawing;
use crate::engine_screens::ScreenState;
use crate::drawing_binding::{TrackData, LOD_OMISSO};
use crate::frame_binding::{run_frame, AppEffects, PendingDoors};
use crate::branch_binding::BranchesInRace;
use crate::simulation::pos_world_position;
use lm24_engine::render::Scene;


/// The phase of the race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RacePhase {
    /// The grid locked: nothing moves before the signal.
    Counting,
    /// The race running.
    Running,
    /// The finish: the laps of the race are done (`lap > race_laps`).
    Meta,
}

impl RacePhase {
    /// The name for the HUD and the logs.
    pub fn name(self) -> &'static str {
        match self {
            RacePhase::Counting => "counting",
            RacePhase::Running => "running",
            RacePhase::Meta => "a meta",
        }
    }
}


/// The fraction of the lap where each gate falls: the bridge between the game nodes and the
/// measured path, for the tracks without a node table.
pub fn gate_fractions(ls_nodes: &[i32], splits: &[f32]) -> Vec<f32> {
    let n3 = ls_nodes.get(3).copied().unwrap_or(0) as f32;
    let n4 = ls_nodes.get(4).copied().unwrap_or(0) as f32;
    let node_total = (n3 + n4).max(1.0);
    let mut fractions = Vec::with_capacity(ls_nodes.len());
    for (i, &node) in ls_nodes.iter().enumerate() {
        let f = match i {
            0 => 0.0,
            1 | 2 => splits
                .get(i - 1)
                .copied()
                .filter(|f| (0.0..1.0).contains(f))
                .unwrap_or(node as f32 / node_total),
            _ => node as f32 / node_total,
        };
        fractions.push(f.rem_euclid(1.0));
    }
    fractions
}

/// The gates of a track, already translated to the app's path.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackGates {
    /// The game's node indices, in `.ls` order (for the report and the HUD).
    pub from_ls: Vec<i32>,
    /// The lap fractions of each gate ([`gate_fractions`]).
    pub fractions: Vec<f32>,
    /// The table that the engine uses ([`Gates`]): the nodes in the app's path.
    pub gates: Gates,
    /// The number of nodes of the path (the `node_count` of `CarTrackProgress`).
    pub node_count: i32,
    /// `true` = the nodes are those of the game (the `.trk` table): the `CHECKPOINT`s are literal
    /// node indices.
    pub from_trk: bool,
}

impl TrackGates {
    /// No gates (the synthetic state of the tests and `LM24_SMOKE`): the lap stays at the 1st.
    pub fn empty() -> Self {
        TrackGates {
            from_ls: Vec::new(),
            fractions: Vec::new(),
            gates: Gates::default(),
            node_count: 0,
            from_trk: false,
        }
    }

    /// Translates the `CHECKPOINT`s of the `.ls` to the nodes of the path (of `nodes` nodes).
    pub fn from_ls(ls_nodes: Vec<i32>, splits: &[f32], nodes: usize) -> Self {
        let fractions = gate_fractions(&ls_nodes, splits);
        let n = nodes.max(1) as i32;
        let gates = Gates::new(
            fractions
                .iter()
                .map(|f| ((f * n as f32).round() as i32).rem_euclid(n))
                .collect(),
        );
        TrackGates {
            from_ls: ls_nodes,
            fractions,
            gates,
            node_count: n,
            from_trk: false,
        }
    }

    /// The gates with the GAME nodes (the `.trk` table): the `CHECKPOINT`s are literal indices.
    pub fn from_game_nodes(ls_nodes: Vec<i32>, nodes: usize) -> Self {
        let n = nodes.max(1) as i32;
        let gates = Gates::new(
            ls_nodes
                .iter()
                .map(|g| g.rem_euclid(n))
                .collect::<Vec<i32>>(),
        );
        // The fraction of each gate on the path (for the HUD): the game node ÷ the total.
        let fractions = ls_nodes
            .iter()
            .map(|g| g.rem_euclid(n) as f32 / n as f32)
            .collect();
        TrackGates {
            from_ls: ls_nodes,
            fractions,
            gates,
            node_count: n,
            from_trk: true,
        }
    }

    /// Are there no gates?
    pub fn is_empty(&self) -> bool {
        self.from_ls.is_empty()
    }

    /// The index of the gate the car has already passed being at fraction `f` of the lap: the last
    /// one in lap order.
    pub fn gate_in(&self, f: f32) -> Option<usize> {
        self.lap_order()
            .into_iter()
            .rev()
            .find(|&i| self.fractions[i] <= f + 1e-4)
    }

    /// The next gate after fraction `f`: what the HUD shows as the target.
    pub fn next_gate_in(&self, f: f32) -> Option<usize> {
        self.lap_order()
            .into_iter()
            .find(|&i| self.fractions[i] > f + 1e-4)
            .or_else(|| self.lap_order().first().copied())
    }

    /// The gates in lap order (growing fractions); on `track02`: `[0, 4, 1, 2, 3]`.
    pub fn lap_order(&self) -> Vec<usize> {
        let mut idx: Vec<usize> = (0..self.fractions.len()).collect();
        idx.sort_by(|&a, &b| self.fractions[a].total_cmp(&self.fractions[b]));
        idx
    }
}

/// The sequence of the gates that count the lap, in lap order and starting after gate 0 (the line).
/// The pit gates are left out.
pub fn lap_sequence(p: &TrackGates) -> Vec<usize> {
    let mut idx: Vec<usize> = p
        .lap_order()
        .into_iter()
        .filter(|&i| i < car_race::REGION_REQUIRED_FROM_GATE)
        .collect();
    if let Some(pos) = idx
        .iter()
        .position(|&i| i == car_race::START_FINISH_GATE)
    {
        idx.rotate_left(pos + 1);
    }
    idx
}

/// The `LM24_LAPS` criterion: the sequence that counts the lap ([`lap_sequence`]) appears
/// contiguous in the crossings.
pub fn crossed_lap(gates: &TrackGates, crossings: &[(usize, i32)]) -> bool {
    let expected = lap_sequence(gates);
    if expected.is_empty() {
        return false;
    }
    let crossed: Vec<usize> = crossings
        .iter()
        .filter(|(g, d)| *d > 0 && *g < car_race::REGION_REQUIRED_FROM_GATE)
        .map(|(g, _)| *g)
        .collect();
    crossed
        .windows(expected.len())
        .any(|w| w == expected.as_slice())
}

/// The best lap (`None` without a finished lap) and its times at gates 1 and 2.
pub type BestAndPartial = (Option<u32>, [u32; 2]);


/// The track progress of a car: the engine model ([`ProgressCar`]) plus the bridge of the node.
#[derive(Debug, Clone, PartialEq)]
pub struct Laps {
    /// The `car_sim` car of the model (`lap`/`node` are those of `CarTrackProgress`).
    pub progress: ProgressCar,
    /// The constants of the progress (the finish/the best time).
    pub cfg: ProgressConfig,
    /// The gates (empty in the synthetic state).
    pub gates: TrackGates,
    /// The measured path (the nodes, in `raw`: the unit of `CarState::pos`).
    pub nodes: Vec<No>,
    /// The arc of the path where the start is (the `0` of the lap).
    pub start_arc: f32,
    /// The length of the lap (in `E`).
    pub length: f32,
    /// The fraction of the lap where the car is now (0 = the line).
    pub fraction: f32,
    /// How many laps the engine has counted (gate 0 forward).
    pub counted_laps: u32,
    /// The best lap time (engine steps, 30/s): `+0x1e88` of `CarGateHit`.
    pub best_lap: Option<u32>,
    /// `+0x1e8c`/`+0x1e90`: the times at gates 1 and 2 of the best lap.
    pub best_partial: [u32; 2],
    /// Steps since the construction/restart (the base of the lap time).
    pub counted_steps: u64,
    /// The track in game nodes (only with `from_trk`): the regions and the alignment.
    pub node_track: Option<lm24_engine::track::NodeTrack>,
    /// The crossings of this step: `(gate, +1/−1)`.
    pub step_crossings: Vec<(usize, i32)>,
    /// Sectors 1/2 marked since the last reading by `Race` (the Time Attack bonus).
    pub marked_sectors: u32,
    /// `+0x253c` went up since the last reading by `Race` (see [`Self::marked_sectors`]).
    pub began_lap: bool,
    /// All the crossings since the start: `(gate, +1/−1)`.
    pub crossings: Vec<(usize, i32)>,
    /// Gate 3 with Pits On asked for sound `0x2d` (`CarGateHit` `0x47cbbd`); whoever plays it
    /// clears it.
    pub pit_gate_sound: bool,
    /// Gate 3 with Pits On told the player to stop (`0x47cc2d`): whoever opens the menu clears it.
    pub requested_stop: bool,
    /// `car+0x2540`: the race clock of this car ([`Self::clock_count_2540`]).
    pub clock_2540: i32,
    /// `DAT_009fe438[car+0x14·3]` / `DAT_009fe43c[..]`: the sector the car is in and the `+0x2540`
    /// of the last one marked.
    pub sector_9fe438: crate::simulation_step::CarSector,
    /// `+0x253c` went up in this step (the branch of `CarGateHit` `0x47c501..`).
    pub began_lap_in_step: bool,
    /// The counter of the lap closed in this step (`ProgressReport::closed_lap_2544`).
    pub closed_lap_in_step: Option<i32>,
}

impl Laps {
    /// Without gates (the synthetic state of the tests and `LM24_SMOKE`): nothing counts.
    pub fn without_gates(car: &CarState) -> Self {
        let progress = ProgressCar::new(car.clone());
        Laps {
            progress,
            cfg: ProgressConfig {
                race_laps: i32::MAX,
                ..ProgressConfig::default()
            },
            gates: TrackGates::empty(),
            nodes: Vec::new(),
            start_arc: 0.0,
            length: 0.0,
            fraction: 0.0,
            counted_laps: 0,
            best_lap: None,
            best_partial: [0; 2],
            counted_steps: 0,
            node_track: None,
            step_crossings: Vec::new(),
            marked_sectors: 0,
            began_lap: false,
            crossings: Vec::new(),
            pit_gate_sound: false,
            requested_stop: false,
            clock_2540: 0,
            sector_9fe438: Default::default(),
            began_lap_in_step: false,
            closed_lap_in_step: None,
        }
    }

    /// With the gates of the `.ls` and the measured path. Returns the model at rest.
    #[cfg(test)]
    pub fn from_ls(
        nodes: Vec<No>,
        ls: &LevelScript,
        start: [f32; 3],
        race_laps: i32,
    ) -> Option<Self> {
        Self::from_ls_with_nodes(nodes, ls, start, race_laps, false)
    }

    /// Like [`Laps::from_ls`], but `from_trk = true` when the nodes are those of the game
    /// (`NodeTrack`).
    #[cfg(test)]
    pub fn from_ls_with_nodes(
        nodes: Vec<No>,
        ls: &LevelScript,
        start: [f32; 3],
        race_laps: i32,
        from_trk: bool,
    ) -> Option<Self> {
        Self::from_ls_with_track(nodes, ls, start, race_laps, from_trk, None)
    }

    /// Like [`Laps::from_ls_with_nodes`], but with the track in nodes (the regions), which
    /// `CarCrossGate` needs.
    pub fn from_ls_with_track(
        nodes: Vec<No>,
        ls: &LevelScript,
        start: [f32; 3],
        race_laps: i32,
        from_trk: bool,
        node_track: Option<lm24_engine::track::NodeTrack>,
    ) -> Option<Self> {
        if nodes.len() < 3 {
            return None;
        }
        let gates = Gates::from_level_script(ls);
        if gates.is_empty() {
            return None;
        }
        let splits: Vec<f32> = ls
            .with("SPLITS")
            .next()
            .map(|c| {
                c.args
                    .iter()
                    .filter_map(|a| a.parse::<f32>().ok())
                    .collect()
            })
            .unwrap_or_default();
        let gate_list = if from_trk {
            TrackGates::from_game_nodes(gates.nodes, nodes.len())
        } else {
            TrackGates::from_ls(gates.nodes, &splits, nodes.len())
        };
        let arcs = race::node_arcs(&nodes);
        let length = *arcs.last().unwrap_or(&0.0);
        let start_arc = race::projection_in_path(&nodes, start).0;
        let mut progress = ProgressCar::new(CarState::at_rest());
        // `+0x2534` on the grid is 0: the 1st pass over the line takes it from 0 to 1 (the start of
        // the 1st lap).
        progress.sim.lap = 0;
        Some(Laps {
            progress,
            cfg: ProgressConfig {
                race_laps,
                // The `DAT_006c1aa8` of the `.trk` (`FUN_004248d0`) with the track in nodes;
                // without it, the length of the measured path.
                track_length: node_track
                    .as_ref()
                    .map_or(nodes.len() as i32, |p| p.length_1aa8),
                update_lap_started: true,
                is_player: true,
                ..ProgressConfig::default()
            },
            gates: gate_list,
            nodes,
            start_arc,
            length,
            fraction: 0.0,
            counted_laps: 0,
            best_lap: None,
            best_partial: [0; 2],
            counted_steps: 0,
            node_track,
            step_crossings: Vec::new(),
            marked_sectors: 0,
            began_lap: false,
            crossings: Vec::new(),
            pit_gate_sound: false,
            requested_stop: false,
            clock_2540: 0,
            sector_9fe438: Default::default(),
            began_lap_in_step: false,
            closed_lap_in_step: None,
        })
    }

    /// The same lap, for another car: the gates and the path are the same and the progress starts
    /// from zero.
    pub fn to(&self, car: &CarState) -> Self {
        let mut v = self.clone();
        v.restart(car);
        v
    }

    /// Restarts the progress: the car on the grid (lap 0) at the node of its place.
    pub fn restart(&mut self, car: &CarState) {
        // `+0x24f0` is not reset: `FUN_00420fa0`/`FUN_00421470` do not touch it.
        let best_24f0 = self.progress.best_lap;
        let last_207c = self.progress.last_lap;
        let progress = ProgressCar::new(car.clone());
        self.progress = progress;
        self.progress.best_lap = best_24f0;
        self.progress.last_lap = last_207c;
        self.counted_laps = 0;
        self.best_lap = None;
        self.best_partial = [0; 2];
        self.counted_steps = 0;
        self.step_crossings.clear();
        self.crossings.clear();
        self.fraction = 0.0;
        self.clock_2540 = 0;
        self.sector_9fe438 = Default::default();
        if self.gates.node_count > 0 && self.nodes.len() >= 3 {
            let pos = pos_world_position(car.pos);
            let (arc, _) = race::projection_in_path(&self.nodes, pos);
            let total = self.length.max(1e-3);
            self.fraction = (arc - self.start_arc).rem_euclid(total) / total;
            self.progress.sim.node = self.car_node(pos);
        }
    }

    /// The sector gate (`RaceSimulateCars` `0x47ac43..0x47acaf`, in the loop before
    /// `CarTrackProgress`).
    pub fn step_sector_gate(&mut self) {
        let g = &self.gates.gates.nodes;
        if g.len() < crate::simulation_step::SECTOR_GATES {
            return;
        }
        crate::simulation_step::sector_gate(
            &mut self.sector_9fe438,
            (self.progress.sim.node, self.progress.prev_node),
            self.clock_2540,
            [g[0], g[1], g[2]],
            self.gates.node_count,
        );
    }

    /// The lap counters (`+0x2544/+0x2548/+0x254c`): a single field in the original, two copies
    /// here; the car's one is copied to the model.
    pub fn dynamics_counters(&mut self, car: &CarState) {
        self.progress.sector_time = car.gear_lap_counters;
    }

    /// `+0x1e88` and `+0x1e8c`/`+0x1e90`, which go together to the record (`0x4bc618/61c/620`).
    pub fn best_and_partial(&self) -> BestAndPartial {
        (self.best_lap, self.best_partial)
    }

    /// The time of the current lap, the counter `+0x2540 + n·4` of the started lap (what the HUD
    /// reads); 0 before it.
    pub fn time_in_travel(&self) -> u32 {
        match usize::try_from(self.progress.lap_started) {
            Ok(n) if n >= 1 => self.progress.sector_time[n.min(3) - 1].max(0) as u32,
            _ => 0,
        }
    }

    /// After `CarTrackProgress`: the car gets the (rotated) counters and the new `+0x253c`.
    pub fn counters_to_car(&self, car: &mut CarState) {
        car.gear_lap_counters = self.progress.sector_time;
        car.field_253c = self.progress.lap_started;
    }

    /// The car clock (`0x47af0c..0x47af2d`, right after `CarTrackProgress`).
    pub fn clock_count_2540(&mut self, count_6c1a74: i32, finished_25e5: bool) {
        if count_6c1a74 <= 0 && self.progress.lap_started <= self.cfg.race_laps && !finished_25e5 {
            self.clock_2540 += 1;
        }
    }

    /// One step of the progress at position `pos` (world, `E`) without the wheels: the node is the
    /// bridge ([`Self::car_node`]).
    #[cfg(test)]
    pub fn run_step(&mut self, pos: [f32; 3]) {
        self.step_with_wheels(pos, None, false);
    }

    /// One step of the progress (`CarTrackProgress` `0x47ce60`). With the `wheels` the node comes
    /// from the wheel contacts, as in the original.
    pub fn step_with_wheels(
        &mut self,
        pos: [f32; 3],
        wheels: Option<[Option<crate::simulation_step::WheelInTrack>; 4]>,
        skip_25e4: bool,
    ) {
        self.step_crossings.clear();
        self.began_lap_in_step = false;
        self.closed_lap_in_step = None;
        self.counted_steps += 1;
        if self.gates.node_count <= 0 || self.nodes.len() < 3 {
            return;
        }
        let (arc, _) = race::projection_in_path(&self.nodes, pos);
        let total = self.length.max(1e-3);
        self.fraction = (arc - self.start_arc).rem_euclid(total) / total;
        let n = self.gates.node_count;
        // The node of the car (0..n-1): the nearest one when the nodes are those of the game (the
        // `.trk` table); else by the lap fraction.
        let in_region = self.in_gate_region(pos);
        let track = self.node_track.as_ref().filter(|_| self.gates.from_trk);
        let rel = match (wheels, track) {
            (Some(wheels), Some(p)) => crate::simulation_step::progress_without_guard(
                &mut self.progress,
                &self.gates.gates,
                in_region,
                &p.in_from_lap,
                wheels,
                skip_25e4,
                &self.cfg,
            ),
            _ => {
                let new = self.car_node(pos);
                car_race::track_progress(
                    &mut self.progress,
                    &self.gates.gates,
                    n,
                    new,
                    in_region,
                    &self.cfg,
                )
            }
        };
        self.counted_laps += rel.laps_counted.max(0) as u32;
        // `CarGateHit` `0x47c809..0x47c83e` (`+0x1e88..1e90`), with the `+0x2078` of the finished
        // lap.
        if rel.lap_started_now && self.progress.lap_started > 1 {
            let p = &self.progress;
            let t = p.lap_time.max(0) as u32;
            if self.best_lap.is_none_or(|m| t < m) {
                self.best_lap = Some(t);
                self.best_partial = [p.sector_best[1], p.sector_best[2]].map(|v| v.max(0) as u32);
            }
        }
        self.marked_sectors += rel.sectors_marked;
        self.began_lap |= rel.lap_started_now;
        self.began_lap_in_step = rel.lap_started_now;
        self.closed_lap_in_step = rel.closed_lap_2544;
        self.step_crossings = rel.crossings.clone();
        self.crossings.extend(rel.crossings);
        self.pit_gate_sound |= rel.pit_gate_sound;
        self.requested_stop |= rel.pit_stop;
    }

    /// The node of the car on the path: the nearest one when the nodes are those of the game
    /// (`from_trk`), else by the lap fraction.
    fn car_node(&self, pos: [f32; 3]) -> i32 {
        let n = self.gates.node_count.max(1);
        if self.gates.from_trk {
            let raw = [
                (pos[0] * (64.0 * 4096.0)) as i32,
                (pos[1] * (64.0 * 4096.0)) as i32,
                (pos[2] * (64.0 * 4096.0)) as i32,
            ];
            lm24_engine::ai::nearest_node(&self.nodes, raw) as i32
        } else {
            ((self.fraction * n as f32) as i32).rem_euclid(n)
        }
    }

    /// Region 16 of `CarCrossGate` (`FUN_0047c210(0x10, car)`): with the track in game nodes the
    /// position is tested against the regions.
    pub fn region_16(&self, pos: [f32; 3]) -> Option<bool> {
        self.node_track.as_ref().map(|p| {
            p.in_gate_region([
                (pos[0] * (64.0 * 4096.0)) as i32,
                (pos[1] * (64.0 * 4096.0)) as i32,
                (pos[2] * (64.0 * 4096.0)) as i32,
            ])
        })
    }

    fn in_gate_region(&self, pos: [f32; 3]) -> bool {
        if std::env::var_os("LM24_REGION16").is_some_and(|v| v.to_string_lossy() == "0") {
            return true;
        }
        match &self.node_track {
            Some(p) => {
                let raw = [
                    (pos[0] * (64.0 * 4096.0)) as i32,
                    (pos[1] * (64.0 * 4096.0)) as i32,
                    (pos[2] * (64.0 * 4096.0)) as i32,
                ];
                p.in_gate_region(raw)
            }
            None => true,
        }
    }

    /// The engine lap (`+0x2534`); the 1st is that of the start.
    pub fn lap(&self) -> i32 {
        self.progress.sim.lap.max(1)
    }

    /// Is the race over (the laps done)?
    pub fn finished(&self) -> bool {
        self.counted_laps > 0 && self.lap() > self.cfg.race_laps
    }

    /// The gate where the car is (the last one passed): `(index, node of the .ls)`.
    pub fn gate(&self) -> Option<(usize, i32)> {
        self.gates
            .gate_in(self.fraction)
            .map(|i| (i, self.gates.from_ls.get(i).copied().unwrap_or(-1)))
    }

    /// The next gate: `(index, node of the .ls)`.
    pub fn next_gate(&self) -> Option<(usize, i32)> {
        self.gates
            .next_gate_in(self.fraction)
            .map(|i| (i, self.gates.from_ls.get(i).copied().unwrap_or(-1)))
    }
}


/// The default `LM24_LAPS_COUNT` (the laps of the race): 1.
pub const RACE_LAPS: i32 = 1;

/// The default wait on the grid (seconds) without a window: `2`. It is a test parameter
/// (`LM24_START_WAIT`).
pub const GRID_WAIT_PER_DEFAULT: f32 = 2.0;

/// `LM24_LAPS=<seconds>`: runs the race without a window with the autopilot and prints, per second
/// and per gate, where the car is.
pub fn run_headless(seconds: f32) -> i32 {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        println!("[skip] no game installation in {}", root.display());
        return 0;
    }
    let race_laps: i32 = std::env::var("LM24_LAPS_COUNT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(RACE_LAPS)
        .max(1);
    let wait: f32 = std::env::var("LM24_START_WAIT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(GRID_WAIT_PER_DEFAULT)
        .max(0.0);
    let number: Option<u32> = std::env::var("LM24_TRACK")
        .ok()
        .and_then(|v| v.trim().parse().ok());
    let car_name = std::env::var("LM24_CAR").unwrap_or_else(|_| "LMCAR02".to_string());
    let world = match number.or_else(|| game_dir::tracks(&root).first().map(|t| t.number)) {
        Some(n) => match World::from_install(&root, n) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("[error] could not build the world of track {n}: {e}");
                return 1;
            }
        },
        None => {
            println!("[skip] no track installed");
            return 0;
        }
    };
    // The race: the player alone (the opponents do not change the gates).
    let mut race = Race::from_world(
        &world,
        &root,
        &car_name,
        1,
        lm24_engine::frontend::RaceDuration::WithoutLimit,
    );
    race.ai_drives_player = true;
    race.player.laps.cfg.race_laps = race_laps;
    // Full throttle through the default key of action 1 (`A`).
    race.player.input.device = lm24_engine::input::Device::new();
    race
        .player
        .input
        .device
        .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);

    println!("== LM24_LAPS ==");
    println!("installation: {}", root.display());
    println!("track: {} ({:?})", world.track.name, world.track.dims);
    println!(
        "{}",
        crate::simulation::session_line(
            &world.track.name,
            world.track.dims,
            world.track.this_step,
            1,
            &car_name
        )
    );
    let gates = &race.player.laps.gates;
    println!(
        "gates (CHECKPOINT of the .ls): {:?} | in lap order: {:?}",
        gates.from_ls,
        gates
            .lap_order()
            .iter()
            .map(|&i| gates.from_ls.get(i).copied().unwrap_or(-1))
            .collect::<Vec<_>>()
    );
    println!(
        "fractions of the gates in the lap: {:?}",
        gates
            .fractions
            .iter()
            .map(|f| (f * 1000.0).round() / 1000.0)
            .collect::<Vec<_>>()
    );
    println!(
        "length of the lap: {:.3} E",
        race.player.laps.length
    );
    println!(
        "start: grid LOCKED for {wait:.1} s (LM24_START_WAIT: a test parameter, not a countdown of the game)"
    );
    println!("laps of the race (the finish): {race_laps} (LM24_LAPS_COUNT)");
    println!("seconds requested: {seconds}");

    // The resources of a frame without a window (like `LM24_SMOKE`).
    let mut drawing = FrameDrawing::with_data(
        Scene {
            sky: None,
            clear: None,
            fog: None,
            darkness: 0,
            drawables: Vec::new(),
            cell_colors: Vec::new(),
        },
        TrackData::from_track(&world.track, LOD_OMISSO),
    );
    // The window camera (the initial `View`: 949 u, 0.218 rad).
    drawing.frame_link.cfg.distance_e = 0.2317;
    drawing.frame_link.cfg.elevation = 0.218;
    let mut branches = BranchesInRace::new();
    let mut screen = ScreenState::default();
    let mut doors = PendingDoors::default();
    let mut state = FrameState::from_mounting(MountingData {
        session_kind: 0,
        hour: 0,
        n_cars: 1 + race.ai.len() as i32,
        door: false,
    });
    let input = FrameInput::default();
    let target = (seconds.max(0.0) * SIM_HZ as f32).round() as u64;
    let wait_in_steps = (wait * SIM_HZ as f32).round() as u64;
    let mut guards = 0u64;
    let mut next = SIM_HZ as u64;
    let mut grid_next = SIM_HZ as u64;
    let mut last_crossing = race.player.laps.crossings.len();
    println!(
        "  t= 0.00 s | phase {} | gate {} | lap {} | pos ({:.2}, {:.2}) E | steps 0",
        race.phase().name(),
        gate_name(race.player.laps.gate()),
        race.player.laps.lap(),
        race.world_position()[0],
        race.world_position()[2],
    );
    while race.steps < target && guards < target * 4 + 1000 {
        // The grid: nothing moves until the signal (the wait is the test parameter).
        if !race.released_start() {
            if race.grid_steps >= grid_next {
                grid_next += SIM_HZ as u64;
                let p = race.world_position();
                println!(
                    "  t= 0.00 s | GRID (phase {}) | waiting {:.2} s | pos ({:.2}, {:.2}) E (stopped) | physics steps {} | grid steps {}",
                    race.phase().name(),
                    race.grid_steps as f32 * SIM_STEP,
                    p[0],
                    p[2],
                    race.steps,
                    race.grid_steps,
                );
            }
            if race.grid_steps >= wait_in_steps {
                race.release_start();
                println!(
                    "  t= 0.00 s | SIGNAL: the grid is released (phase {}) — the physics starts",
                    race.phase().name()
                );
            }
        }
        // One `RaceFrame` of the original per iteration (`frame()` + `execute_frame`).
        {
            let mut fx = AppEffects::new(
                &mut race,
                &mut drawing,
                &mut branches,
                None,
                &mut screen,
                &mut doors,
                SIM_STEP,
            );
            run_frame(&mut state, &input, &mut fx);
        }
        if std::env::var_os("LM24_LOG_CAMERA").is_some() {
            if let Some(cam) = drawing.camera {
                crate::frame_binding::log_frame_camera(&race, &cam);
            }
        }
        guards += 1;
        // The crossings of this step (the line of the criterion).
        while last_crossing < race.player.laps.crossings.len() {
            let (gate, dir) = race.player.laps.crossings[last_crossing];
            last_crossing += 1;
            let p = race.world_position();
            println!(
                "  CROSSED t={:>6.2} s | gate {} ({}) | node {} of the .ls | lap {} | pos ({:.2}, {:.2}) E | phase {}",
                race.steps as f32 * SIM_STEP,
                gate,
                if dir > 0 {
                    "forward"
                } else {
                    "backward"
                },
                race
                    .player
                    .laps
                    .gates
                    .from_ls
                    .get(gate)
                    .copied()
                    .unwrap_or(-1),
                race.player.laps.lap(),
                p[0],
                p[2],
                race.phase().name(),
            );
        }
        if race.steps >= next {
            next += SIM_HZ as u64;
            let p = race.world_position();
            let v = &race.player.laps;
            println!(
                "  t={:>6.2} s | phase {} | gate {} | next {} | lap {} ({} lap(s) counted) | pos ({:.2}, {:.2}) E | {:.0} km/h | steps {} | node {} | 2550 {} | 264c {}",
                race.steps as f32 * SIM_STEP,
                race.phase().name(),
                gate_name(v.gate()),
                gate_name(v.next_gate()),
                v.lap(),
                v.counted_laps,
                p[0],
                p[2],
                race.hud().speed_km_h,
                race.steps,
                v.progress.sim.node,
                v.progress.sim.lap_distance,
                v.progress.sim.total_distance,
            );
        }
        if race.phase() == RacePhase::Meta {
            println!(
                "  t={:>6.2} s | FINISH: the race ended (lap {})",
                race.steps as f32 * SIM_STEP,
                race.player.laps.lap()
            );
            break;
        }
    }

    // --- the criterion ---
    let v = &race.player.laps;
    // The gates that count the lap (`CarGateHit`): 0 and sectors 1/2. Gates 3/4 belong to the pit.
    let expected = lap_sequence(&v.gates);
    let crossed: Vec<usize> = v
        .crossings
        .iter()
        .filter(|(g, d)| *d > 0 && *g < car_race::REGION_REQUIRED_FROM_GATE)
        .map(|(g, _)| *g)
        .collect();
    let crossed_in_order = crossed_lap(&v.gates, &v.crossings);
    let from_pit: Vec<(usize, i32)> = v
        .crossings
        .iter()
        .filter(|(g, _)| *g >= car_race::REGION_REQUIRED_FROM_GATE)
        .copied()
        .collect();
    let went_up = v.counted_laps > 0 && v.lap() > 1;
    println!("\n== result ==");
    println!("crossings (gate, +1/-1): {:?}", v.crossings);
    println!("lap gates: {expected:?} | crossed (forward): {crossed:?}");
    println!("pit gates (they do not count the lap): {from_pit:?}");
    println!(
        "gates in order: {crossed_in_order} | the lap went up: {went_up} (lap {}, {} counted) | phase {} | final pos ({:.3}, {:.3}, {:.3}) E",
        v.lap(),
        v.counted_laps,
        race.phase().name(),
        race.world_position()[0],
        race.world_position()[1],
        race.world_position()[2],
    );
    if crossed_in_order && went_up {
        println!("result: OK");
        0
    } else {
        println!("result: FAILED");
        1
    }
}

/// The text of a gate for the logs: `4 (node 8)`.
fn gate_name(p: Option<(usize, i32)>) -> String {
    match p {
        Some((i, node)) => format!("{i} (no {node})"),
        None => "—".to_string(),
    }
}


#[cfg(test)]
mod counter_tests {
    use super::*;

    #[test]
    fn dynamics_counters_pass_to_progress_and_return_to_car() {
        let mut car = CarState::at_rest();
        let mut v = Laps::without_gates(&car);
        car.gear_lap_counters = [57, 0, 0];
        v.dynamics_counters(&car);
        assert_eq!(v.progress.sector_time, [57, 0, 0]);
        v.progress.lap_started = 2;
        v.progress.sector_time = [0, 3, 0];
        v.counters_to_car(&mut car);
        assert_eq!((car.gear_lap_counters, car.field_253c), ([0, 3, 0], 2));
    }

    #[test]
    fn clock_2540_only_count_with_given_start_is_before_end() {
        let car = CarState::at_rest();
        let mut v = Laps::without_gates(&car);
        v.cfg.race_laps = 3;
        v.progress.lap_started = 1;
        v.clock_count_2540(1, false);
        v.clock_count_2540(0, false);
        v.clock_count_2540(-4, true);
        v.progress.lap_started = 4;
        v.clock_count_2540(-5, false);
        assert_eq!(v.clock_2540, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::ai::NODE_WITHOUT_LIMIT;


    use crate::simulation::WORLD_UNITS_PER_POS;
    fn track02_ls() -> LevelScript {
        LevelScript::parse(
            "CHECKPOINT 0\nCHECKPOINT 86\nCHECKPOINT 221\nCHECKPOINT 328\nCHECKPOINT 8\n\
             SPLITS 0.310 0.704\n",
        )
    }

    fn ring(radius: f32, how_many: usize) -> Vec<No> {
        let u = WORLD_UNITS_PER_POS;
        let point = |i: usize| {
            let a = 2.0 * std::f32::consts::PI * i as f32 / how_many as f32;
            [radius * a.cos(), 0.0, radius * a.sin()]
        };
        (0..how_many)
            .map(|i| {
                let p = point(i);
                let q = point((i + 1) % how_many);
                let ang =
                    lm24_engine::ai::heading(((q[0] - p[0]) * u) as i32, ((q[2] - p[2]) * u) as i32);
                No::simple(
                    [(p[0] * u) as i32, 0, (p[2] * u) as i32],
                    ang,
                    NODE_WITHOUT_LIMIT,
                )
            })
            .collect()
    }

    fn in_ring(radius: f32, a: f32) -> [f32; 3] {
        [radius * a.cos(), 0.0, radius * a.sin()]
    }

    #[test]
    fn ls_gates_stay_in_lap_order() {
        let gates = TrackGates::from_ls(vec![0, 86, 221, 328, 8], &[0.310, 0.704], 1000);
        assert_eq!(gates.lap_order(), vec![0, 4, 1, 2, 3]);
        assert!(
            (gates.fractions[1] - 0.310).abs() < 1e-6,
            "{:?}",
            gates.fractions
        );
        assert!((gates.fractions[2] - 0.704).abs() < 1e-6);
        assert!((gates.fractions[4] - 8.0 / 336.0).abs() < 1e-6);
        assert!((gates.fractions[3] - 328.0 / 336.0).abs() < 1e-6);
        assert_eq!(gates.gates.nodes, vec![0, 310, 704, 976, 24]);
    }

    #[test]
    fn lap_goes_up_when_car_crosses_gate_zero() {
        let nodes = ring(12.0, 48);
        let start = in_ring(12.0, 0.0);
        let mut v = Laps::from_ls(nodes, &track02_ls(), start, 1).expect("the gates");
        assert_eq!(v.gates.node_count, 48);
        assert_eq!(v.lap(), 1, "the 1st lap is that of the start");
        for k in 0..=360 {
            let a = 2.0 * std::f32::consts::PI * k as f32 / 360.0;
            v.run_step(in_ring(12.0, a));
        }
        let to_front: Vec<usize> = v
            .crossings
            .iter()
            .filter(|(_, d)| *d > 0)
            .map(|(g, _)| *g)
            .collect();
        assert_eq!(
            &to_front[..5],
            &[4, 1, 2, 3, 0],
            "crossings: {to_front:?}"
        );
        assert_eq!(v.counted_laps, 1);
        assert_eq!(
            v.lap(),
            1,
            "the 1st pass over the line is the start of the 1st lap"
        );
        assert!(
            !v.finished(),
            "with race_laps = 1 the full lap is still missing"
        );
        for k in 0..=360 {
            let a = 2.0 * std::f32::consts::PI * k as f32 / 360.0;
            v.run_step(in_ring(12.0, a));
        }
        assert_eq!(
            v.lap(),
            2,
            "the full lap went up at the 2nd crossing of gate 0"
        );
        assert!(
            v.finished(),
            "with race_laps = 1 the race ends at the 2nd pass"
        );
    }

    #[test]
    fn best_lap_its_partial_guard() {
        let start = in_ring(12.0, 0.0);
        let mut v = Laps::from_ls(ring(12.0, 48), &track02_ls(), start, 5).expect("the gates");
        let mut car = CarState::at_rest();
        let mut best = Vec::new();
        for steps in [360, 360, 180, 360] {
            v.marked_sectors = 0;
            for k in 1..=steps {
                if let Some(i) = usize::try_from(car.field_253c - 1).ok() {
                    car.gear_lap_counters[i.min(2)] += 1;
                }
                v.dynamics_counters(&car);
                v.run_step(in_ring(12.0, 2.0 * std::f32::consts::PI * k as f32 / steps as f32));
                v.counters_to_car(&mut car);
            }
            best.push((v.best_and_partial(), v.marked_sectors));
        }
        println!("{best:?}");
        assert_eq!(best[0], ((None, [0; 2]), 0), "the grid lap does not count");
        let ((t1, p1), n1) = best[1];
        let ((t2, p2), n2) = best[2];
        assert_eq!((n1, n2, best[3].1), (2, 2, 2), "both gates in each lap");
        assert!(0 < p1[0] && p1[0] < p1[1] && p1[1] < t1.unwrap());
        assert!(t2 < t1 && 0 < p2[0] && p2[0] < p1[0] && p2[1] < p1[1]);
        assert_eq!(best[3].0, best[2].0, "the slow lap changes nothing");
    }

    #[test]
    fn lap_does_not_require_pit_gates() {
        let gates = TrackGates::from_game_nodes(vec![0, 86, 221, 328, 8], 341);
        assert_eq!(lap_sequence(&gates), vec![1, 2, 0]);
        assert!(crossed_lap(
            &gates,
            &[(4, 1), (1, 1), (2, 1), (3, 1), (0, 1)]
        ));
        assert!(crossed_lap(&gates, &[(1, 1), (2, 1), (0, 1)]));
        assert!(!crossed_lap(&gates, &[(2, 1), (0, 1)]));
        assert!(!crossed_lap(&gates, &[(2, 1), (1, 1), (0, 1)]));
        assert!(crossed_lap(&gates, &[(0, 1), (1, 1), (2, 1), (0, 1)]));
    }

    #[test]
    fn grid_does_not_move_before_sign() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            2,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        c.brake_grid();
        let p0 = c.world_position();
        for _ in 0..(2 * SIM_HZ as u64) {
            c.one_step();
        }
        assert_eq!(c.steps, 0, "no physics step before the signal");
        assert_eq!(c.grid_steps, 2 * SIM_HZ as u64);
        assert_eq!(
            c.world_position(),
            p0,
            "the car cannot move before the signal"
        );
        assert_eq!(c.player.steps, 0);
        assert_eq!(c.phase(), RacePhase::Counting);
        c.release_start();
        for _ in 0..5 * SIM_HZ as u64 {
            c.one_step();
        }
        assert_eq!(c.steps, 5 * SIM_HZ as u64);
        assert!(
            c.player.walked_distance() > 0.0,
            "after the signal the car moves"
        );
        assert_eq!(c.phase(), RacePhase::Running);
    }
}
