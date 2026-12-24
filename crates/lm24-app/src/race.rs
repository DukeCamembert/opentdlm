//! The race with N cars: the player and the N−1 AI opponents.
//!
//! At each fixed step every car advances by one state, at the same rate: the player through
//! [`RaceState::one_step`] (input, physics and pose) and each AI car through the sensor
//! (`AiSenseTrack`), the decision (`AiDrive`), `CarDynamics` ([`ai_step`]) and its body
//! (`CarUpdateBodyAi`, [`crate::ai_body`]). The order of the step is the one of `RaceSimulateCars`
//! (`0x47a5e0`).
//!
//! The nodes the AI follows are the ones of the `.trk` (`DAT_006c1ab4`). The starting grid is the
//! original's too ([`SessionGrid`]: from the menu through [`FrontendGrid`], or the test grid of
//! `LM24_AI_CARS`), and each car starts at the place computed for its slot.
//!
//! `LM24_SMOKE_AI=<seconds>` runs the race without a window and prints how each car behaved.

use std::path::Path;

use lm24_core::fixed_timestep::{FixedStepper, SIM_HZ, SIM_STEP};
use lm24_core::game_dir;

use lm24_data::ai_sense;
use lm24_data::car_sim::{CarConfig, CarState, Driver, StepInputs};
use lm24_data::car_traction;
use lm24_data::cos::CosFile;
use lm24_data::ls::LevelScript;
use lm24_data::trk::TrkFile;
use lm24_data::trk_nodes::Table;

use lm24_engine::car::{Car, InWorld, PoseParameters, Pose};
use lm24_engine::grid::{place_in_grid, GridSpacing, PlaceInGrid};
use lm24_engine::ai::{self, EnvironmentAi, StateAi, ConfigAi, No, Draw};
use lm24_engine::particles::{
    self, CarBody, CarEffectState, TimeState, Generator, EffectList, Cloud, Clouds,
    SmokeParameters, SprayParameters, EmissionSummary,
};
use lm24_engine::track::{self, NodeTrack};
use lm24_engine::ground::GroundTriangle;
use lm24_engine::world::{World, Track};

use crate::simulation::{
    self, car_in_rest, pos_world_position, RaceState, Hud,
    WORLD_UNITS_PER_POS,
};
use crate::repositioner;
use crate::laps::{RacePhase, Laps};

/// The reference lap (seconds) used to convert a duration into laps: 80 s.
pub const REFERENCE_S_LAP: f32 = 80.0;

/// How many `raw` (the unit of `CarState::pos`) make 1 unit of the body `bounds`.
pub const RAW_PER_BODY_UNIT: i32 = 64;

/// `car+0x664` (`RaceLoadTrackAndCars` `0x423346..0x423378`): `(W[0xd0] + W[0xd2]) / 2` of the body
/// mesh, the middle of its height.
pub fn mesh_car_664(bounds: [i16; 6], sz: i32) -> i32 {
    let a = (i32::from(bounds[4]) - sz) as i16;
    let b = (i32::from(bounds[5]) - sz) as i16;
    i32::from(a.wrapping_add(b)).div_euclid(2)
}

/// An opponent as the AI traffic reads it; without parts, the player's box `box_j`.
fn opponent_photo(c: &CarAi, box_j: [i16; 6]) -> lm24_engine::traffic::CarInTraffic {
    lm24_engine::traffic::CarInTraffic {
        pos: c.car.pos,
        vel: c.car.vel,
        orient: c.car.orient,
        p668: c.p668,
        p674: c.p674,
        box_: c.pieces.as_ref().map_or(box_j, |p| p.mesh_box),
        v262c: c.car.ai_speed,
        lines_548: c.lines_548,
        far_512: c.car.far,
        region_16: c.laps.region_16(c.world_position()).unwrap_or(false),
        step_1eb8: c.ai.stop.this_step,
        number_5b4: car_sound_id(&c.model) as i32,
        node_540: c.car.node,
        player: false,
    }
}

/// The mesh box in memory (`*(car+0x554)+8 + 0xc8..0xd2`): the `bounds` of `FUN_00453ac0`,
/// recentred.
pub fn mesh_box(b: [i16; 6], sy: i32, sz: i32) -> [i16; 6] {
    [
        b[0],
        b[1],
        (i32::from(b[2]) - sy) as i16,
        (i32::from(b[3]) - sy) as i16,
        (i32::from(b[4]) - sz) as i16,
        (i32::from(b[5]) - sz) as i16,
    ]
}

/// The object's box (`O+0xcc..0xd6`, [`car_shadow_box`], in `u`) as a `BodyBox` in `raw`
/// (×[`RAW_PER_BODY_UNIT`]).
pub fn object_collision_box(box_: [i16; 6]) -> lm24_data::car_race::BodyBox {
    let r = |v: i16| i32::from(v) * RAW_PER_BODY_UNIT;
    lm24_data::car_race::BodyBox::new(
        [r(box_[0]), r(box_[2]), r(box_[4])],
        [r(box_[1]), r(box_[3]), r(box_[5])],
    )
}

/// `car+0x668` (`RaceSimulateCars` `0x47ab5a..0x47ac2d`, every step): the centre of the car in the
/// world, in `u`.
pub fn car_668(pos: [i32; 3], orient: [i16; 9], car_664: i32) -> [i32; 3] {
    std::array::from_fn(|i| (pos[i] >> 6) + ((i32::from(orient[6 + i]) * car_664) >> 12))
}

/// The shadow box (`O+0xcc..0xd6`) as `FUN_00489240` writes it: the mesh `bounds` recentred.
pub fn car_shadow_box(car: &lm24_engine::car::Car, sy: i32, sz: i32) -> [i16; 6] {
    use lm24_engine::car::{Axis, Side};
    let b = car.mesh.bounds;
    let model = [
        b[0],
        b[1],
        (i32::from(b[2]) - sy) as i16,
        (i32::from(b[3]) - sy) as i16,
        (i32::from(b[4]) - sz) as i16,
        (i32::from(b[5]) - sz) as i16,
    ];
    let wheel = |l, e| {
        car
            .wheel(l, e)
            .map_or((0, 0), |r| (r.position_q12[0], r.wheel_138))
    };
    lm24_engine::car_shadow::object_box(
        model,
        [
            wheel(Side::Right, Axis::Front),
            wheel(Side::Left, Axis::Behind),
        ],
    )
}


/// The grid step (length, in `E`): `0.6 E` ≈ 14 m, the distance between rows of two cars. Only used
/// without the nodes of the `.trk`.
pub const STEP_BETWEEN_CARS: f32 = 0.6;

/// The sideways offset of each car of the row (in `E`): `0.25 E` ≈ 6 m. Only used without the nodes
/// of the `.trk`.
pub const LATERAL_DEVIATION: f32 = 0.25;

/// How many cars the race has by default (the player + 3 AI).
pub const CARS_PER_DEFAULT: usize = 4;

/// The `DAT_006eae14` the race starts with: `FUN_00465710` only writes it for sky codes 1..=0x21.
pub fn initial_rain_6eae14(world: &lm24_engine::world::World, e60: Option<i32>) -> Option<i32> {
    world
        .weather
        .color_index
        .and_then(|i| crate::branch_binding::code_weather(i as i32))
        .map(|k| k.v6eae14)
        .or(e60)
}

/// The `DAT_00706268` that `FUN_0048f890(condition)` sets when the time scale is ≠ 0 (`0x48f8ba`):
/// the 1st byte (`rain`) of condition `condition` of `june.ws`. `false` without the file or outside
/// the list.
pub fn initial_condition_rain(root: &Path, condition: i32) -> bool {
    let path = game_dir::data_dir(root).join("Weather").join("june.ws");
    lm24_data::ws::WeatherScript::open(path).is_ok_and(|ws| condition_rain(&ws, condition))
}

/// The `rain` (1st byte) of condition `condition` of `june.ws`, as `FUN_0048f890` copies it to
/// `DAT_00706268`. `false` outside the list.
pub fn condition_rain(ws: &lm24_data::ws::WeatherScript, condition: i32) -> bool {
    usize::try_from(condition)
        .ok()
        .and_then(|i| ws.conditions.get(i))
        .is_some_and(|c| c.rain != 0)
}

/// The grid that the frontend writes for the race: the session kind (`+0x209d8`), the car list, the
/// starting order and the options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontendGrid {
    /// `DAT_006ea98c`.
    pub session_kind: u32,
    /// `DAT_006eac38[0..DAT_006eac34]`.
    pub list: Vec<u32>,
    /// `DAT_006eacf8[..]` (the same entries as the list).
    pub order: Vec<u32>,
    /// `DAT_006eadb8`.
    pub player: u32,
    /// `+0x20e60` = `DAT_006eae14` (the rain class) when the frontend writes it.
    pub rain_20e60: Option<i32>,
    /// `+0x20e48` = `DAT_006eadfc`: the qualifying laps (`Game::qualifying_laps`), the
    /// `DAT_004bd96c` of kinds 9/10/11.
    pub laps_20e48: u32,
    /// `+0x20e44` = `DAT_006eadf8` (`DoorFields::e44`): the race laps in kinds 1..4, the steps of
    /// the 24 Hours in kind 5.
    pub race_20e44: u32,
    /// `+0x20c78` = `DAT_006eac2c` (`DoorFields::c78`): the *Test Car* of screens 14/17. Turns the
    /// telemetry recording on.
    pub test_car_20c78: bool,
    /// `+0x20a0c..+0x20a88` = `DAT_006ea9c0[0..32]` ([`lm24_engine::frontend::Game::targets_20a0c`]).
    pub targets_20a0c: [i32; 32],
    /// `+0x20e50`, `+0x20e54` and `+0x20e58` (`DAT_006eae04`/`08`/`0c`): the base time, the time
    /// scale and the clock condition.
    pub hour_and_scale: [i32; 3],
    /// `+0x20e4c` = `DAT_006eae00` (the same address, shared memory): the *Weather* option left by
    /// the menu.
    pub weather_20e4c: u32,
}

impl FrontendGrid {
    /// The grid of the frontend state (`Game::grid`, 16 positions).
    pub fn from_game(game: &lm24_engine::frontend::Game) -> Self {
        let n = (game.grid.car_number as usize).min(game.grid.cars.len());
        Self {
            session_kind: game.session_kind,
            list: game.grid.cars[..n].to_vec(),
            order: game.grid.start_order[..n].to_vec(),
            player: game.player_car,
            rain_20e60: Some(game.rain_20e60 as i32),
            laps_20e48: game.qualifying_laps,
            race_20e44: game.fields.e44,
            test_car_20c78: game.fields.c78 != 0,
            targets_20a0c: game.targets_20a0c,
            hour_and_scale: [
                game.day_hour as i32,
                game.fields.e54 as i32,
                game.fields.e58 as i32,
            ],
            weather_20e4c: game.weather,
        }
    }
}

/// The grid of the mounted race: how many cars, the slot of each one and the spacing of the
/// session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionGrid {
    /// O `DAT_006c235c`.
    pub n: i32,
    /// The spacing and the setback of the session (`DAT_004bcc38`/`DAT_004bcc34`).
    pub spacing: GridSpacing,
    /// The player's slot; `None` = the single-car place of Practice.
    pub player_slot: Option<i32>,
    /// The opponents, in creation order: the model id (0 = the player's) and the slot.
    pub ai: Vec<(u32, i32)>,
    /// The player's index in the car table (`DAT_004bd3fc`; `DAT_004bd410[i]` is the `i`-th car
    /// created).
    pub player_index: usize,
    /// The session kind of the menu (`DAT_006ea98c`): goes to [`Race::session`]. `0` is Practice.
    pub session_kind: i32,
    /// [`FrontendGrid::rain_20e60`]: the `DAT_006eae14` that stays when the `.coN` does not write
    /// it.
    pub rain_20e60: Option<i32>,
    /// `+0x20e54` and `+0x20e58` ([`FrontendGrid::hour_and_scale`] `[1]`/`[2]`): the time scale and
    /// the initial `june.ws` condition. With a scale ≠ 0, `FUN_00465710` calls
    /// `FUN_0048f890(+0x20e58)`.
    pub scale_and_condition: [i32; 2],
    /// O [`FrontendGrid::laps_20e48`].
    pub laps_20e48: u32,
    /// O [`FrontendGrid::race_20e44`].
    pub race_20e44: i32,
    /// O [`FrontendGrid::test_car_20c78`].
    pub test_car_20c78: bool,
    /// [`FrontendGrid::targets_20a0c`] (the table of the Time Attack clock).
    pub targets_20a0c: [i32; 32],
    /// No player car (kind 8, the demonstration): `FUN_004235d0` sets `DAT_004bd988 = 0` and every
    /// car is driven by the AI.
    pub without_player: bool,
    /// The frontend race options (`DAT_006eac28` Pits, `DAT_006eae10` Pro, …). With them, the load
    /// puts them on the player and runs the mode variant (`FUN_00424350`, `+0x1ec0` and
    /// `FUN_00425da0`) before the settling, as `FUN_004235d0` does. `None` in the tests, which set
    /// them afterwards ([`Race::pits_in_load`]).
    pub race_options: Option<crate::simulation::RaceOptions>,
}

impl SessionGrid {
    /// The test grid (`LM24_AI_CARS`): `how_many` cars of the player's model, with the Practice
    /// spacing.
    pub fn from_test(how_many: usize) -> Self {
        let n = how_many.max(1) as i32;
        Self {
            n,
            spacing: GridSpacing::PRACTICE,
            player_slot: None,
            ai: (1..n).map(|k| (0, n - 1 - k)).collect(),
            // The test grid is not the original's: the player is the first of the table.
            player_index: 0,
            session_kind: 0,
            rain_20e60: None,
            scale_and_condition: [0, 0],
            laps_20e48: 0,
            race_20e44: lm24_engine::pits::DAT_6EADF8,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            without_player: false,
            race_options: None,
        }
    }

    /// The grid of the frontend, as the executable builds it (`grid::race_cars`: `FUN_00453a10` and
    /// the `CAR` commands of `lmcars.ls`). `None` when the list cannot be mounted.
    pub fn from_frontend(g: &FrontendGrid, ls_ids: &[u32]) -> Option<Self> {
        if g.session_kind == 8 {
            return Self::from_demo(g, ls_ids);
        }
        let cars = lm24_engine::grid::race_cars(&g.list, &g.order, ls_ids);
        let n = cars.len();
        let player = lm24_engine::grid::player_car(&g.list, n, g.player)?;
        let kind = u8::try_from(g.session_kind).ok()?;
        let spacing = GridSpacing::from_session(kind, n as i32, 0)?;
        Some(Self {
            n: n as i32,
            spacing,
            player_slot: Some(cars[player].slot),
            ai: cars
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != player)
                .map(|(_, c)| (c.id, c.slot))
                .collect(),
            player_index: player,
            session_kind: g.session_kind as i32,
            rain_20e60: g.rain_20e60,
            scale_and_condition: [g.hour_and_scale[1], g.hour_and_scale[2]],
            laps_20e48: g.laps_20e48,
            race_20e44: g.race_20e44 as i32,
            test_car_20c78: g.test_car_20c78,
            targets_20a0c: g.targets_20a0c,
            without_player: false,
            race_options: None,
        })
    }

    /// The grid of the demonstration (kind 8): the cars created in the order of `lmcars.ls`, each
    /// at the slot given by the order.
    pub fn from_demo(g: &FrontendGrid, ls_ids: &[u32]) -> Option<Self> {
        let cars = lm24_engine::grid::created_cars(&g.list, ls_ids);
        if cars.is_empty() {
            return None;
        }
        Some(Self {
            n: cars.len() as i32,
            spacing: GridSpacing::from_session(8, cars.len() as i32, 0)?,
            player_slot: None,
            ai: cars.iter().map(|c| (c.id, c.slot)).collect(),
            player_index: 0,
            session_kind: 8,
            rain_20e60: g.rain_20e60,
            scale_and_condition: [g.hour_and_scale[1], g.hour_and_scale[2]],
            laps_20e48: g.laps_20e48,
            race_20e44: g.race_20e44 as i32,
            test_car_20c78: g.test_car_20c78,
            targets_20a0c: g.targets_20a0c,
            without_player: true,
            race_options: None,
        })
    }
}

impl SessionGrid {
    /// The spacing of kinds 10/11 (`FUN_004264c0`/`FUN_004267c0` `0x4264d9`), with the track's
    /// `DAT_006c1aa8`.
    pub fn with_lap_length(&self, length_1aa8: i32) -> Self {
        let mut g = self.clone();
        if matches!(self.session_kind, 10 | 11) {
            if let Some(e) = GridSpacing::from_session(self.session_kind as u8, self.n, length_1aa8) {
                g.spacing = e;
            }
        }
        g
    }
}

/// The grid of a choice: with a frontend grid (the menu), the original's
/// ([`SessionGrid::from_frontend`]); otherwise the test one.
pub fn choice_grid(
    root: &Path,
    grid: Option<&FrontendGrid>,
    how_many_from_test: usize,
) -> SessionGrid {
    let Some(g) = grid else {
        return SessionGrid::from_test(how_many_from_test);
    };
    match SessionGrid::from_frontend(g, &ls_car_ids(root)) {
        Some(s) => {
            println!(
                "frontend grid: session {} | {} car(s) | player {} in slot {:?} | ai {:?}",
                g.session_kind, s.n, g.player, s.player_slot, s.ai
            );
            s
        }
        None => {
            println!(
                "WARNING frontend grid: session {} list {:?} order {:?} player {} - cannot be mounted; only the player stays",
                g.session_kind, g.list, g.order, g.player
            );
            SessionGrid {
                session_kind: g.session_kind as i32,
                rain_20e60: g.rain_20e60,
                scale_and_condition: [g.hour_and_scale[1], g.hour_and_scale[2]],
                laps_20e48: g.laps_20e48,
            race_20e44: g.race_20e44 as i32,
                test_car_20c78: g.test_car_20c78,
                targets_20a0c: g.targets_20a0c,
                ..SessionGrid::from_test(1)
            }
        }
    }
}

/// The ids of the `CAR LMCARnn` commands of `lmcars.ls`, in file order (`grid::name_id`).
pub fn ls_car_ids(root: &Path) -> Vec<u32> {
    lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
        .map(|ls| {
            ls.with("CAR")
                .filter_map(|c| c.arg(0).and_then(lm24_engine::grid::name_id))
                .collect()
        })
        .unwrap_or_default()
}

/// The radius (in `E`, in plan view) of the ground an AI car looks at in each step. Performance
/// only.
pub const CAR_GROUND_RADIUS: f32 = 3.0;

// The AI path.

/// The AI nodes (the list that `ai::step_ai` uses) and what was measured while building it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackPath {
    /// The nodes, in path order.
    pub nodes: Vec<No>,
    /// The length of the path (the lap), in `E`.
    pub length_e: f32,
    /// `true` = the nodes are the original's (the `.trk` table, aligned to the road by
    /// [`align_road`]).
    pub from_trk: bool,
    /// The track as original nodes (only when `from_trk`): the regions and the alignment.
    pub node_track: Option<NodeTrack>,
    /// The player's place on the grid (`FUN_00420fa0` + `FUN_00421470`, Practice, 1 car).
    pub grid: Option<PlaceInGrid>,
    /// The node table of the `.trk` (only when `from_trk`): the grid place of each car comes from
    /// it.
    pub table: Option<Table>,
}

impl TrackPath {
    /// A path with these nodes (without path statistics), for the tests.
    #[cfg(test)]
    pub fn from_nodes(nodes: Vec<No>) -> Self {
        TrackPath {
            nodes,
            ..TrackPath::default()
        }
    }
}

/// The path with the original nodes (the list of `DAT_006c1ab4`, from the `.trk`) aligned to the
/// loaded road.
pub fn trk_node_path(trk: &TrkFile, track: &Track, start: [f32; 3]) -> Option<TrackPath> {
    let table = Table::from_trk(trk).ok()?;
    // The track is in the original's frame: the nodes are used as they are.
    let _ = start;
    let al = track::game_alignment(&table, track)?;
    let mut pn = NodeTrack::from_table(&table, al);
    pn.cell_regions = track::CellRegions::from_track(track);
    let nodes = pn.nodes.clone();
    let grid = place_in_grid(&table, 1, 0, GridSpacing::PRACTICE);

    let length_e = (ai::node_arcs(&nodes).last().copied().unwrap_or(0.0)
        / WORLD_UNITS_PER_POS as f64) as f32;
    Some(TrackPath {
        nodes,
        length_e,
        from_trk: true,
        node_track: Some(pn),
        table: Some(table),
        // With 1 car the player is in slot 0 (`FUN_00425ad0`); with N cars the order comes from the
        // frontend.
        grid,
    })
}

/// The game→world translation measured from the position of a loaded cell: `ReadTrackMeshRecords`
/// stores the position of each cell, and the difference to ours is the same for the whole track.
#[cfg(test)]
pub fn measure_cell_translation(trk: &TrkFile, track: &Track) -> Option<[f32; 2]> {
    let u = lm24_engine::track::U_PER_E;
    trk.cell_records().iter().find_map(|rec| {
        let c = track.cell(rec.row, rec.col)?;
        c.column_coordinate?;
        let g = trk.cell_position_in_game(rec)?;
        Some([c.origin[0] - g[0] as f32 / u, c.origin[2] - g[2] as f32 / u])
    })
}

/// The `y` of [`measure_cell_translation`]: our `y` origin minus the `y` position in the game, in
/// `E`.
#[cfg(test)]
pub fn measure_cell_height(trk: &TrkFile, track: &Track) -> Option<f32> {
    let u = lm24_engine::track::U_PER_E;
    trk.cell_records().iter().find_map(|rec| {
        let c = track.cell(rec.row, rec.col)?;
        c.column_coordinate?;
        let g = trk.cell_position_in_game(rec)?;
        Some(c.origin[1] - g[1] as f32 / u)
    })
}

// The path measurements.

/// The largest deviation (in `E`) from the path for an AI car to count as "on the road", in the
/// headless run.
pub const MAXIMUM_DEVIATION_IN_ROAD: f32 = 1.0;

/// The accumulated arc lengths of a closed polyline: `comp[0] = 0`, `comp[i+1] = comp[i] + |segment
/// i|`.
fn polyline_arcs(line: &[[f32; 2]]) -> Vec<f32> {
    let n = line.len();
    let mut comp = Vec::with_capacity(n + 1);
    comp.push(0.0f32);
    for i in 0..n {
        let a = line[i];
        let b = line[(i + 1) % n];
        comp.push(comp[i] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt());
    }
    comp
}

/// The projection of `p` on the closed polyline: the arc length and the point.
fn projection_in_polyline(line: &[[f32; 2]], comp: &[f32], p: [f32; 2]) -> (f32, [f32; 2]) {
    let n = line.len();
    let mut best = (f32::MAX, 0.0f32, p);
    for i in 0..n {
        let a = line[i];
        let b = line[(i + 1) % n];
        let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
        let len2 = vx * vx + vz * vz;
        let t = if len2 <= 1e-9 {
            0.0
        } else {
            (((p[0] - a[0]) * vx + (p[1] - a[1]) * vz) / len2).clamp(0.0, 1.0)
        };
        let c = [a[0] + t * vx, a[1] + t * vz];
        let d2 = (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2);
        if d2 < best.0 {
            best = (d2, comp[i] + t * (comp[i + 1] - comp[i]), c);
        }
    }
    (best.1, best.2)
}

/// The vector `[x, z]` normalised (`[0, 1]` when it is null).
fn normalize2(v: [f32; 2]) -> [f32; 2] {
    let n = (v[0] * v[0] + v[1] * v[1]).sqrt();
    if n < 1e-6 {
        [0.0, 1.0]
    } else {
        [v[0] / n, v[1] / n]
    }
}

/// `DAT_006c1ab8/bc` from the `SPLITS a b` of the track's `.ls` (`FUN_0048a260`).
pub fn ls_splits(ls: &LevelScript) -> Option<[f32; 2]> {
    let c = ls.with("SPLITS").next()?;
    let f = |i: usize| {
        c.arg(i)
            .map(|t| lm24_data::car_contacts::elasticity_q12_text(t) as f32 / 4096.0)
    };
    Some([f(0)?, f(1)?])
}

/// Settles a car on the ground under point `p` (x/z): one vertical probe downwards. Only moves it
/// down; without ground the point stays.
fn ai_place_in_slot(
    path: &TrackPath,
    grid: &SessionGrid,
    slot: i32,
    grid_y: f32,
    height: f32,
) -> Option<([f32; 3], [f32; 2])> {
    Race::slot_start(path, grid, slot).map(|(e, d)| ([e[0], grid_y + height, e[2]], d))
}

fn settle_in_ground(ground: &[GroundTriangle], p: [f32; 3], height: f32) -> [f32; 3] {
    match lm24_engine::ground::wheel_contact(
        ground,
        [p[0], p[1] + 0.3, p[2]],
        [p[0], p[1] - 5.0, p[2]],
    ) {
        Some(c) => [p[0], c.point[1] + height, p[2]],
        None => p,
    }
}

// The starting grid without the nodes of the `.trk`.

/// The position of car `k` (1-based) of the test grid, used only without the nodes of the `.trk`.
/// Not the original's: the player stays at `start` and the others line up behind it, in pairs.
pub fn grid_position(point: [f32; 3], direction: [f32; 2], height: f32, k: usize) -> [f32; 3] {
    let [dx, dz] = normalize2(direction);
    let block = ((k.saturating_sub(1)) / 2 + 1) as f32;
    let side = if k % 2 == 1 { 1.0 } else { -1.0 };
    let behind = STEP_BETWEEN_CARS * block;
    let lat = LATERAL_DEVIATION * side;
    // Backwards = −direction; the side = (−dz, dx).
    [
        point[0] - dx * behind - dz * lat,
        point[1] + height,
        point[2] - dz * behind + dx * lat,
    ]
}

/// The mean spacing between neighbouring nodes (in `E`).
pub fn mean_spacing(nodes: &[No]) -> f32 {
    if nodes.len() < 2 {
        return 0.0;
    }
    let u = WORLD_UNITS_PER_POS;
    let mut sum = 0.0f64;
    for i in 0..nodes.len() {
        let a = nodes[i].center;
        let b = nodes[(i + 1) % nodes.len()].center;
        let dx = (b[0] - a[0]) as f64 / u as f64;
        let dz = (b[2] - a[2]) as f64 / u as f64;
        sum += (dx * dx + dz * dz).sqrt();
    }
    (sum / nodes.len() as f64) as f32
}

/// The distance (in `E`) from a point to the polyline of the nodes (plane `x`/`z`).
pub fn distance_to_path(nodes: &[No], p: [f32; 3]) -> f32 {
    projection_in_path(nodes, p).1
}

/// The projection of `p` on the polyline of the nodes (plane `x`/`z`): the arc length (in `E`, from
/// node 0) and the distance.
pub fn projection_in_path(nodes: &[No], p: [f32; 3]) -> (f32, f32) {
    if nodes.is_empty() {
        return (0.0, f32::INFINITY);
    }
    let u = WORLD_UNITS_PER_POS;
    let q = |v: [i32; 3]| [v[0] as f32 / u, v[2] as f32 / u];
    let (px, pz) = (p[0], p[2]);
    let mut best = f32::MAX;
    let mut best_arc = 0.0f32;
    let mut arc = 0.0f32;
    for i in 0..nodes.len() {
        let a = q(nodes[i].center);
        let b = q(nodes[(i + 1) % nodes.len()].center);
        let (vx, vz) = (b[0] - a[0], b[1] - a[1]);
        let seg = (vx * vx + vz * vz).sqrt();
        let t = if seg <= 1e-6 {
            0.0
        } else {
            (((px - a[0]) * vx + (pz - a[1]) * vz) / (seg * seg)).clamp(0.0, 1.0)
        };
        let (dx, dz) = (px - (a[0] + t * vx), pz - (a[1] + t * vz));
        let d = (dx * dx + dz * dz).sqrt();
        if d < best {
            best = d;
            best_arc = arc + t * seg;
        }
        arc += seg;
    }
    (best_arc, best)
}

/// The node nearest to a `pos` (plane `x`/`z`), used to initialise the node of a grid car.
pub fn nearest_node(nodes: &[No], pos: [i32; 3]) -> usize {
    let mut best = 0usize;
    let mut d = i64::MAX;
    for (i, node) in nodes.iter().enumerate() {
        let dx = node.center[0] as i64 - pos[0] as i64;
        let dz = node.center[2] as i64 - pos[2] as i64;
        let q = dx * dx + dz * dz;
        if q < d {
            d = q;
            best = i;
        }
    }
    best
}

/// The accumulated arc lengths of the nodes (in `E`): `arcs[0] = 0`, `arcs[i+1] = arcs[i] + |node i
/// → node i+1|`.
pub(crate) fn node_arcs(nodes: &[No]) -> Vec<f32> {
    let n = nodes.len();
    let u = WORLD_UNITS_PER_POS;
    let mut comp = Vec::with_capacity(n + 1);
    comp.push(0.0f32);
    for i in 0..n {
        let a = nodes[i].center;
        let b = nodes[(i + 1) % n].center;
        let d = (((b[0] - a[0]) as f64).powi(2) + ((b[2] - a[2]) as f64).powi(2)).sqrt() as f32 / u;
        comp.push(comp[i] + d);
    }
    comp
}

// The AI car.

/// The AI driver: the sensor (`AiSenseTrack`) → the decision (`AiDrive`). `CarDynamics` already ran
/// ([`ai_car_dynamics`]).
fn ai_step(
    car: &mut CarState,
    car_cfg: &CarConfig,
    cfg: &ConfigAi,
    ai: &mut StateAi,
    nodes: &[No],
    amb: &EnvironmentAi,
    draw: &mut Draw,
    sim: lm24_engine::sim::Report,
    traffic: Option<&lm24_engine::traffic::Traffic>,
    pits: Option<&mut lm24_engine::pits::SensorPits>,
) -> ai::ReportAi {
    let max_deviation = ai::sense_track_in_traffic(car, cfg, ai, nodes, amb, traffic, pits);
    // With a lost car (`+0x2670`) the target is the sensor's (`0x42e590`): its sign follows the
    // gear.
    let recovered = ai.lost_line;
    ai::ai_drive(car, car_cfg, cfg, ai, amb, draw);
    ai::ReportAi {
        sim,
        target: ai.target,
        direction: ai.direction,
        // The report shows what the sensor saw.
        resource_mode: recovered,
        max_deviation,
        throttle: car.throttle,
        brake: car.brake,
        gear: car.gear,
        regime: ai.regime,
        brakes: car.brake_heat,
    }
}

/// An AI car: what [`ai::step_ai`] needs and what can be observed.
#[derive(Clone)]
pub struct CarAi {
    /// The state of the car (written by `CarDynamics`).
    pub car: CarState,
    /// The AI block (target, steering, line, timers…).
    pub ai: StateAi,
    /// The AI parameters of the car (`ConfigAi`).
    pub cfg: ConfigAi,
    /// The 4 wheel positions in Q12 (those of `Car`), the source of the pose.
    pub wheels: Vec<[i32; 3]>,
    /// The parameters of the suspension probe.
    pub params: PoseParameters,
    /// The last solved [`Pose`].
    pub pose: Option<Pose>,
    /// The cache of the body probe (`car+0x2798`/`+0x279c`) and its last contact.
    pub body_cache: lm24_engine::ground::ProbeCache,
    pub body_probe: Option<Option<lm24_engine::ground::GroundContact>>,
    /// What `CarBuildPoseAi` used the last time it passed the `+0x550` gate
    /// ([`simulation::redo_pose`]).
    pub shadow_photo: Option<simulation::ShadowPhoto>,
    /// The 4 wheel probe contacts of the last step (those of `ai_body::body_step`), used by
    /// `CarBuildPoseAi`.
    pub wheel_contacts: Option<[Option<lm24_engine::ground::GroundContact>; 4]>,
    /// The starting position of this car (the grid node), in world units.
    pub initial_position: [f32; 3],
    /// The starting direction (for the restart).
    pub initial_direction: [f32; 2],
    /// The progress of this car on the track: the gates of the `.ls` and `CarTrackProgress`.
    pub laps: Laps,
    /// The last AI report.
    pub last: Option<ai::ReportAi>,
    /// The `CarDynamics` report of this step ([`ai_car_dynamics`]), used up by the driver.
    pub dynamics: Option<lm24_engine::sim::Report>,
    /// How many times the node advanced (a lap is `nodes.len()` advances).
    pub node_advances: u64,
    /// How many steps used the brake.
    pub braking_steps: u64,
    /// How many steps in recovery mode (it lost the line).
    pub steps_in_resource: u64,
    /// How many steps had no ground (the pose found no wheel contact).
    pub steps_without_ground: u64,
    /// How many steps had fewer than 4 wheels on the ground where there is road under the car
    /// (`has_ground_in`).
    pub steps_with_wheels_to_minus: u64,
    /// How many steps had no road at all under the car (holes of the `world` mesh).
    pub steps_without_road: u64,
    /// The deviation (in `E`) of the position from the path in the last step.
    pub deviation_to_path: f32,
    /// The largest deviation from the path since the start.
    pub max_deviation_to_path: f32,
    /// The `LMCARnn` name of the model (`nn` is the engine sound key, `car+0x5b4`). Empty until
    /// `from_world` sets it.
    pub model: String,
    /// The model parts of this opponent (the `.car`, the configuration, the engine, the wheel
    /// geometry…). `None` = the player's.
    pub pieces: Option<std::sync::Arc<crate::ai_model::ModelPieces>>,
    /// `Race` already integrated the position of this step (before the collisions between cars);
    /// used up in [`ai_car_dynamics`].
    pub integrated_outside: bool,
    /// `+0x668` (`u`): the centre of the car in this step ([`car_668`], before the driver).
    pub p668: [i32; 3],
    /// `+0x674`: the `+0x668` of the previous step (`RaceSimulateCars` `0x47ab5a`).
    pub p674: [i32; 3],
    /// `+0x548`: the occupied lines (`CarTrackSurfaceFlags`, after the drivers).
    pub lines_548: u32,
    /// `(car+0x2524 rpm, car+0x20e0 reference rpm)` of the AI for the sound. `None` until
    /// `CarUpdateBodyAi` writes them.
    pub sound_engine: Option<(i32, i32)>,
    /// `car+0x4ac` derived from `T` (`T·c20d0 >> 12`). Sound only.
    pub c4ac: i32,
    /// The effects that the body asked for in this step (`CarUpdateBodyAi`), not yet lit in the
    /// smoke list.
    pub step_events: Vec<lm24_data::car_body_effects::Event>,
    /// `car+0x21c4` (off track): written at the start of `RaceSimulateCars` (`0x47a6ca..0x47a71e`).
    pub c_21c4: bool,
    /// `obj+0xd8`: the bits of the same `CarRegionFlags`; the shadow reads them (`CarBuildPoseAi`
    /// `0x436519`).
    pub regions_d8: u32,
    /// The AI body (`CarUpdateBodyAi`), turned on at the start: `None` = without a body.
    pub body: Option<lm24_data::car_body_ai::CarAi>,
    /// The cache of the 4 body probes (`car+0x2778..0x2794`).
    pub cache_probes: [lm24_engine::ground::ProbeCache; 4],
    /// The `+0x20/24/28` of the wheel blocks (`car+0x2768..2774`, by slot) of the last body step.
    pub wheel_blocks: [[i32; 3]; 4],
    /// The state of this car's collision with the track (the same type as the player's):
    /// `FUN_00483600` → `FUN_00474f60`.
    pub collision: crate::track_collision::CollisionStateWithTrack,
    /// This car's `+0x26e4`: `FUN_00421470` (the grid setup, the restart and the repositioner)
    /// puts `DAT_006eae38` (2 only with `0x6c9530 == 1`, which never happens). The other writers
    /// only touch the player's car (`PlayerDrive`, `Cars_InitReplays` `0x42bb12`/`0x42bcb0`,
    /// `FUN_00406f00` `0x407063`) or the camera's car when Arcade time runs out
    /// (`RaceSimulateCars` `0x47b03c`, with a player): an opponent keeps the setup's value.
    /// `FUN_0047d270` reads it when the replay camera follows this car.
    pub view_26e4: u8,
}

impl CarAi {
    /// The AI driver for the player's car (RETIRE / END PRACTICE).
    pub fn from_player(car: CarState, j: &simulation::RaceState) -> Self {
        let gear = car.gear;
        CarAi {
            initial_position: j.world_position(),
            initial_direction: [0.0, 1.0],
            laps: Laps::without_gates(&car),
            car,
            // `FUN_00421470`: the player starts with pit box 0 (`+0x1ea4 = 0`). `+0x2524`,
            // `+0x25d0` and the gear are the car's current ones.
            ai: StateAi {
                box_1ea4: lm24_engine::pits::PLAYER_BOX,
                regime: j.engine.rpm,
                gear_timer: j.car_25d0,
                gear,
                resource_speed: crate::ai_body::player_resource_speed(j),
                ..StateAi::default()
            },
            cfg: ConfigAi::default(),
            wheels: j.wheels.clone(),
            params: j.params,
            pose: j.pose.clone(),
            body_cache: j.body_cache,
            body_probe: j.body_probe,
            shadow_photo: j.shadow_photo.clone(),
            regions_d8: j.regions_d8,
            wheel_contacts: j.wheel_contacts,
            last: None,
            dynamics: None,
            node_advances: 0,
            braking_steps: 0,
            steps_in_resource: 0,
            steps_without_ground: 0,
            steps_with_wheels_to_minus: 0,
            steps_without_road: 0,
            deviation_to_path: 0.0,
            max_deviation_to_path: 0.0,
            model: String::new(),
            pieces: None,
            integrated_outside: false,
            p668: [0; 3],
            p674: [0; 3],
            lines_548: 0,
            sound_engine: None,
            c4ac: 0,
            step_events: Vec::new(),
            c_21c4: false,
            // `CarUpdateBodyAi` on the player's car.
            body: crate::ai_body::player_body(j),
            // `car+0x2778..0x2794`: the probe cache belongs to the car.
            cache_probes: j.cache_probes,
            wheel_blocks: [[0; 3]; 4],
            // The player's track collision keeps running with the player's state
            // (`player_body_by_ai`).
            collision: Default::default(),
            view_26e4: j.view_26e4,
        }
    }
}

impl CarAi {
    /// The position of the car in the world (`E`).
    pub fn world_position(&self) -> [f32; 3] {
        pos_world_position(self.car.pos)
    }

    /// The pose of this car's state ([`InWorld`]): the world position (exact division,
    /// [`pos_world_position`]) and the matrix.
    pub fn in_world(&self) -> InWorld {
        InWorld {
            origin: self.world_position(),
            ..InWorld::from_state(&self.car)
        }
    }

    /// The distance covered since the start (plane `x`/`z`), in `E`.
    pub fn walked_distance(&self) -> f32 {
        let p = self.world_position();
        let dx = p[0] - self.initial_position[0];
        let dz = p[2] - self.initial_position[2];
        (dx * dx + dz * dz).sqrt()
    }

    /// The speed in `E` per step (`|vel|` ÷ `64 × 4096`).
    pub fn speed_per_step(&self) -> f32 {
        let v = &self.car.vel;
        ((v[0] as f64 * v[0] as f64 + v[1] as f64 * v[1] as f64 + v[2] as f64 * v[2] as f64).sqrt())
            as f32
            / WORLD_UNITS_PER_POS
    }

    /// How many wheels found the ground in the last pose.
    pub fn wheels_in_ground(&self) -> u8 {
        self.pose.as_ref().map(|p| p.wheels_in_ground).unwrap_or(0)
    }
}

// The cars to draw.

/// A car to draw: what `lm24-app` needs to build one mesh per car ([`lm24_engine::render`]). The
/// pose comes from the car's state, so the drawing always matches the physics.
#[derive(Debug, Clone, PartialEq)]
pub struct CarToDraw {
    /// The index of the car in the race: 0 is the player and `k` is `ai[k − 1]`.
    pub index: usize,
    /// Is it the player's car?
    pub is_player: bool,
    /// The pose of the state (position in `E` + the local→world matrix).
    pub in_world: InWorld,
    /// The 4 wheel positions in Q12, the source of the contact pose.
    pub wheels: Vec<[i32; 3]>,
}

/// The smoke of the race: the lists of 128 effects (`car+0x680`) of each car and the parameters of
/// the `.ls` (`SETFIRE`, `SETSPRAY` and the clouds of the `SETMATERIAL`).
#[derive(Clone)]
pub struct RaceSmoke {
    /// One list per car: `0` = player, `k` = `ai[k − 1]`.
    pub lists: Vec<EffectList>,
    /// The clouds of the `SETMATERIAL` commands (empty without a `.ls`).
    pub clouds: Clouds,
    /// `SETFIRE` (without it there is no smoke: the base life is 0).
    pub smoke: SmokeParameters,
    /// `SETSPRAY`.
    pub spray: SprayParameters,
    /// The game's `RandModulo` in the race (`0x452e20`, state `0x6f239c`): the particles, the AI
    /// body and the other users share the sequence.
    pub rng: Generator,
    /// The game's `RandBelow` in the race (`0x452eb0`, state `0x6f23a0`): the AI driver and pits,
    /// the radio and the event scheduler share the sequence.
    pub rand_below: Draw,
    /// How many were lit since the start.
    pub accumulated: EmissionSummary,
    /// `DAT_006eae14`: the rain intensity class (`0..=3`), fed by the drawing (current weather) at
    /// the end of each frame.
    pub rain_class: u8,
    /// The `g_dwComPlay` ids (`0x90/0x91/0x92`, rolling sound) requested by the body and not yet
    /// consumed.
    pub with_play_requests: Vec<u32>,
    /// `bounds` of the car mesh; `None` until [`Race::set_body_box`].
    pub mesh_bounds: Option<[i16; 6]>,
    /// `+0x206c/70/74`: the `FIREPOS` of the `CAR` block of the player's model in `lmcars.ls`.
    pub smoke_point: [i32; 3],
    /// The sparks of collisions between cars (`DAT_006c15e8`, 32 entries), lit by `FUN_0047b820` in
    /// each collision.
    pub sparks: lm24_engine::sparks::Sparks,
    /// The fireworks (`0x4ad868`), with the same `RandModulo`.
    pub fireworks: crate::fireworks::Fireworks,
    /// How many sparks were lit since the start.
    pub lit_sparks: u64,
}

impl RaceSmoke {
    /// Empty lists for `cars` cars, without the `.ls` parameters.
    pub fn new(cars: usize) -> Self {
        Self {
            lists: vec![EffectList::new(); cars],
            clouds: Clouds::new(),
            smoke: SmokeParameters::default(),
            spray: SprayParameters::default(),
            rng: Generator::with_state(
                crate::start::seed(crate::start::DEFAULT_STEPS).1,
            ),
            rand_below: Draw::from_state(
                crate::start::seed(crate::start::DEFAULT_STEPS).0,
            ),
            accumulated: EmissionSummary::default(),
            // Initial `DAT_006eae14`: 3 (dry), `FUN_00450320` `0x4508ca`.
            rain_class: 3,
            with_play_requests: Vec::new(),
            mesh_bounds: None,
            smoke_point: [0, 0, 0],
            sparks: lm24_engine::sparks::Sparks::default(),
            fireworks: Default::default(),
            lit_sparks: 0,
        }
    }

    /// Reads `SETFIRE`, `SETSPRAY` and the clouds of the `SETMATERIAL` commands from the `.ls`.
    pub fn read_from_ls(&mut self, ls: &LevelScript) {
        let whole = |c: &lm24_data::ls::LsCommand| -> Vec<i32> {
            c.args
                .iter()
                .filter_map(|t| t.trim().parse::<i32>().ok())
                .collect()
        };
        if let Some(f) = ls
            .with("SETFIRE")
            .next()
            .and_then(|c| SmokeParameters::from_fields(&whole(c)))
        {
            self.smoke = f;
        }
        if let Some(s) = ls
            .with("SETSPRAY")
            .next()
            .and_then(|c| SprayParameters::from_fields(&whole(c)))
        {
            self.spray = s;
        }
        if let Ok(ms) = ls.materials() {
            for m in ms {
                if let (Some(kind), Some(n)) = (
                    lm24_data::ls_actions::material_kind(&m.name),
                    Cloud::from_extra(&m.extra),
                ) {
                    self.clouds.set(kind, n);
                }
            }
        }
    }

    /// How many particles are alive (all cars).
    #[cfg(test)]
    pub fn live(&self) -> usize {
        self.lists.iter().map(|l| l.live()).sum()
    }
}

/// The race with N cars: the player ([`RaceState`], with the input and the HUD) and the N−1 AI cars
/// ([`CarAi`]).
#[derive(Clone)]
pub struct Race {
    /// The player's car and state (the loop of [`crate::simulation`]).
    pub player: RaceState,
    /// The opponents (the AI).
    pub ai: Vec<CarAi>,
    /// The nodes of the path that the AI follows.
    pub path: TrackPath,
    /// The step constants, for both kinds of car.
    pub cfg: CarConfig,
    /// The AI environment (runtime globals: the race running, the frame…).
    pub environment: EnvironmentAi,
    /// The fixed-step clock of the race (the same type as the engine's).
    pub clock: FixedStepper,
    /// How many physics steps ran (all cars together).
    pub steps: u64,
    /// The name of the car (for the report).
    pub car_name: String,
    /// The opening speeches of each model (`SHORTINTRO`/`LONGINTRO`/`LEMANSINTRO` of the `CAR`
    /// block of `lmcars.ls`).
    pub opening_lines: std::collections::BTreeMap<String, [u32; 3]>,
    /// The `com_Play(id)` of opening 1 (`0x40e3b1..0x40e3f6`) not yet played; the commentator
    /// consumes them.
    pub requested_opening_lines: Vec<u32>,
    /// `DAT_004b20ac`: the commentator is speaking. `sound.dll` signals the start and the end of
    /// each speech.
    pub speaking_commentary_4b20ac: bool,
    /// The `com_Stop` of a skipped opening (`0x45130f`), still to be done by the commentator.
    pub stop_commentary: bool,
    /// Where the model is drawn relative to the car position, in local `E` (`x` side, `y` up, `z`
    /// forward).
    pub drawing_e_deviation: [f32; 3],
    /// The player's shadow box (`O+0xcc..0xd6`, `FUN_00489240`): `[cc, ce, d0, d2, d4, d6]` in `u`.
    /// `None` without a mesh.
    pub shadow_box: Option<[i16; 6]>,
    /// The player's `car+0x664` in `u` ([`mesh_car_664`]): the centre of the orbit of the name
    /// screen. `None` without a mesh.
    pub car_664: Option<i32>,
    /// The player's mesh box (`*(car+0x554)+8 + 0xc8..0xd2`, recentred), for the AI traffic.
    pub mesh_box: Option<[i16; 6]>,
    /// The player's `+0x668`/`+0x674`/`+0x548` (for the AI traffic).
    pub player_668: [i32; 3],
    pub player_674: [i32; 3],
    pub player_548: u32,
    /// Turns the AI traffic off (the opponents do not see the other cars). Only for the collision
    /// tests.
    pub without_traffic: bool,
    /// Which opponents ran their driver in this step (the second phase only runs for those).
    with_body: Vec<bool>,
    /// The name of the track (for the report).
    pub track: String,
    /// The AI drives the player (RETIRE / END PRACTICE, `FUN_00472620`: `car+0x55c =
    /// DAT_004bc7fc`).
    pub ai_drives_player: bool,
    /// `DAT_004bc816`: the replay is playing ([`crate::replay`]).
    pub replay_4bc816: bool,
    /// **Debug (`LM24_CAM_CAR=1`, not in the original):** the camera car chosen with Page Up / Page
    /// Down (the index in table `DAT_004bd410`). With it, `DemoCamera` (the TV cameras) follows that
    /// car as in the replay; `None` = the player's camera. The idea is that of the "debug camera" of
    /// `RaceFrame` (`DAT_006ee0dc`, the swap of `DAT_004bc634`), which the original cannot reach.
    pub debug_tv_camera: Option<usize>,
    /// The player finished the race ([`Race::car_race_end`]); the restart clears it.
    pub finished_race: bool,
    /// The AI driver of the player (created on the first step with [`Race::ai_drives_player`]).
    pub player_driver: Option<Box<CarAi>>,
    /// The player is driven by the AI in this step (its car is the one of [`Self::player_driver`]).
    pub by_ai_in_step: bool,
    /// The state of the collisions between cars (`lm24_data::car_collision`), by index of the
    /// drawing list.
    pub collisions: Vec<lm24_data::car_collision::CarInCollision>,
    /// The `DAT_004bc828` of the collisions: goes up 1 per `RaceSimulateCars` step (`0x47b3c5`).
    pub collision_step: i32,
    /// The telemetry of the *Test Car* (`+0x210b4..`, `RaceSimulateCars` `0x47a7a1..0x47a9d2`): it
    /// only records with `DAT_006eac2c` on.
    pub telemetry: lm24_engine::telemetry::TelemetryRecorder,
    /// `car+0x80/84/88` of the player: the speed that the integration of the step (`0x47aa02`)
    /// copies from `+0x30/34/38`.
    pub player_previous_speed: [i32; 3],
    /// How many collisions between cars happened (for the report).
    pub shocks_between_cars: u64,
    /// How many damage calls (`FUN_0047bc20`) ran (for the report).
    pub shock_damage: u64,
    /// The sounds of track impacts (`FUN_0047b980`) requested in the steps of this frame, in order.
    pub impact_sounds: Vec<ImpactSound>,
    /// Table `0x4b0774` of the sound emitters of the track (the `POINTSOUND` commands of the
    /// `.ls`).
    pub emitters_4b0774: Vec<crate::frame::PositionalSample>,
    /// `DAT_009fe41c`: the interval of the radio for touches between cars. The collisions set it to
    /// `0x96` and it counts down.
    pub notice_9fe41c: i32,
    /// `DAT_004a94f0`: the scroll offset of the car list of engine screens 1–5
    /// ([`crate::engine_screens`]).
    pub list_4a94f0_displacement: i32,
    /// The car list computed by the last `FUN_00403990` (for the drawing of `screen_1_5`).
    pub screen_1_5_list: Option<crate::engine_screens::Screen15List>,
    /// `DAT_006fd418/1c/20`: the camera eye in `u`, from the last drawn frame.
    pub camera_6fd418: Option<[i32; 3]>,
    /// The pit table (`0x4bc82c`, [`lm24_engine::pits`]): its nodes come from the `.trk`.
    pub pits: lm24_engine::pits::PitsTable,
    /// `DAT_004bd3ec`: the maximum of AI retirements (`FUN_004235d0` `0x424248..0x424289`).
    pub withdrawals_4bd3ec: i32,
    /// `DAT_004bd960`: the retirements so far (`0x42428e`: 0 on load; `CarSpinOut` `0x42c70c`
    /// raises it).
    pub withdrawals_4bd960: i32,
    /// The `SWAPPIT`/`NARROWPIT`/`NARROWPIT2` commands of the `.ls` (`0x4bd984/54/55`).
    pub ls_pits: lm24_engine::pits::LsPits,
    /// The track cameras of the `.ls` (`0x4a809c`, `CAMERAFOLLOW`/`CAMERAFIXED`).
    pub track_cameras: Vec<crate::demo_camera::TrackCamera>,
    /// `+0x2048..0x2050` (`CAMPOS`) of the player's model.
    pub player_fields: [i32; 3],
    /// `+0x2054..5c` (`CAMPOS2`, view 1) and `+0x2060..68` (`CAMPOS3`, view 1 looking back).
    pub player_fields2: [i32; 3],
    pub player_fields3: [i32; 3],
    /// The `TUNNEL lo hi` of the `.ls` (nodes; `0x4a93ac`/`0x4a93b0`).
    pub ls_tunnels: Vec<[i32; 2]>,
    /// `FUN_00474b90(0)` (`0x47b365`, after the ranking): the order on the track and `+0x544`.
    pub order_in_track: crate::demo_camera::OrderInTrack,
    /// `DAT_004bd98c`: the player is driving the wrong way ([`crate::wrong_way`]).
    pub wrong_way_4bd98c: bool,
    /// The time and the rain with which the AI body was turned on (`ai_body::turn_on`); `None`
    /// without a body.
    pub ai_tire_weather: Option<crate::ai_body::TireWeather>,
    /// `DAT_006eabf8`: the index of the sky and of the `.coN`; `None` without one.
    pub sky_6eabf8: Option<i32>,
    /// `DAT_006c1ab8/bc`: the `SPLITS` of the track's `.ls` as `f32` (`FUN_0048a260`).
    pub splits_6c1ab8: Option<[f32; 2]>,
    /// `DAT_004bc624` and `DAT_004bc628/62c` of the last `FUN_00425da0` (sessions 9/10/11); `None`
    /// until it runs.
    pub qualifying_pole: Option<(i32, Option<[Option<i32>; 2]>)>,
    /// `model+0x114/116/118` of the player's car (the 3 `i16` before the `BODY` mesh,
    /// `ReadTrackMeshRecords`).
    pub model_114: Option<[i16; 3]>,
    /// The laps of the menu's duration (`RaceDuration::laps`); kinds 9/10/11 use the qualifying
    /// laps.
    pub duration_laps: i32,
    /// What the player's pit stop asked of the session in this step (the frame consumes it).
    pub stop_requests: StopRequests,
    /// The steps during which the grid was held.
    pub grid_steps: u64,
    /// Pause (`0x706255 != 0`). While paused, `RaceFrame` skips `INC [0x4bcf64]` and the simulation
    /// loop.
    pub pause: bool,
    /// The starting direction (the heading of the car on the grid, in `E`).
    pub initial_direction: [f32; 2],
    /// The smoke of the N cars (see [`RaceSmoke`]).
    pub smoke: RaceSmoke,
    /// The tyre marks (`FUN_00482ed0`/`FUN_004829b0`/`FUN_00413c10`).
    pub marks: crate::tire_marks::TireMarks,
    /// **The rain trail on the ground** (the ring `0xa13740`: `FUN_00482150`/`Physics_AddSpray`/
    /// `FUN_00414380`).
    pub rain_trail: crate::rain_trail::RainTrail,
    /// The session state of the end block and screen 1 (`6ea98c`, `6c1aa0`, frozen, requested
    /// pauses…).
    pub session: crate::step_session::StepSession,
    /// The `ConfigAi` of the model of the AI cars (the `.car` and `lmcars.ls`;
    /// [`simulation::car_config_ai`]).
    pub cfg_ai: Option<ConfigAi>,
    /// The player's index in the car table (`DAT_004bd3fc`; [`SessionGrid::player_index`]).
    pub player_index_in_table: usize,
    /// The ranking (`FUN_00479780`): the `+0x2558`/`+0x255c` of each car and table `DAT_004bd998`.
    pub standings: Standings,
    /// The finishing order that the engine returns to the frontend ([`Race::fix_arrival`],
    /// [`Race::write_arrival_order`]).
    pub arrival: EngineArrival,
    /// The radio of the positions (`RaceSimulateCars` `0x47b079..0x47b35d`; `0x9fd6f4/f8/fc` and
    /// `0x9fe418`).
    pub radio: crate::simulation_step::RadioState,
    /// The raw `DAT_006ea98c` of the menu ([`SessionGrid::session_kind`]), compared by the radio.
    pub kind_raw_session: i32,
    /// The `car+0x21c8` of each opponent (in `ai` order): `RandModulo(30) + 30`, drawn in the mode
    /// variant ([`crate::ai_body::variant_hysteresis`]). The AI headlights read it.
    pub hysteresis_21c8: Vec<i32>,
    /// The player's `+0x2144` (the grid slot, [`SessionGrid::player_slot`]; `None` = 0).
    pub player_2144_slot: i32,
    /// `DAT_006c15c4`, the formation lap of the 24 Hours: `FUN_00426d20` (the kind 5 variant,
    /// `0x426f85`) turns it on and the end of the lap turns it off.
    pub dat_6c15c4: bool,
    /// The wheel is connected with *Force Feedback On* (`+0xb4` of the device; set by the app).
    pub ffb_on: bool,
    /// The forces that the last step asked of the wheel; the app takes them to the device.
    pub steering_wheel_forces: Option<lm24_data::car_ffb::FfbOutput>,
    /// `DAT_004bcc30`: the "GO" of the end of the formation lap (`FUN_00406d20`), from `0x1e` to 0.
    pub dat_4bcc30: i32,
    /// `DAT_009fe40c` and `DAT_009fe408`: how many steps are left of the track event and its node.
    pub event_9fe40c: i32,
    pub event_9fe408: i32,
    /// The session grid the race was mounted with (the spacing already with `DAT_006c1aa8`).
    pub session_grid: SessionGrid,
    /// The height of the origin of the player's car above the road (used by opponents without a
    /// model).
    pub grid_height: f32,
    /// The starting places where the car meshes were **baked** (the scene build), kept before
    /// [`Race::redo_grid_places`] changes them (the 11->5 switch and the slots of `FUN_00425ad0`).
    /// The meshes are not rebuilt: the drawing undoes this pose, not the current one
    /// ([`Race::mesh_starts`]).
    pub mesh_starts: Option<Vec<[f32; 3]>>,
}

/// The ranking of the race (`FUN_00479780`, `lm24_data::ai_sense::standings_479780`), by table
/// index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standings {
    /// `+0x2558` of each car: the position (1 = first). `FUN_00421470` starts it at `0x7fffffff`.
    pub position_2558: Vec<i32>,
    /// `+0x255c` of each car, the copy that the ranking writes for the cars reclassified by
    /// distance.
    pub position_255c: Vec<i32>,
    /// `DAT_004bd998`: `[place] = car index in the table` (`n + 1` entries, 0 stays empty). Empty
    /// until the first ranking.
    pub table_4bd998: Vec<Option<usize>>,
}

/// How many entries the finishing order list has (`0x6eacf4 + p × 4`, `p` = `1..=0x30`).
pub const ARRIVAL_PLACES: usize = 0x30;

/// What the engine writes for the frontend at the end of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EngineArrival {
    /// `DAT_004a94f4[number]` (number = `car+0x5b4`): the position of each car stored by
    /// [`Race::fix_arrival`].
    pub position_per_number_4a94f4: Vec<i32>,
    /// `[0x6eacf4 + p × 4]` for `p` = `1..=0x30` (index `p − 1`): what
    /// [`Race::write_arrival_order`] leaves.
    pub order_6eacf8: Vec<Option<u32>>,
    /// `DAT_004bda5c[0..0x30]`: the copy of the ranking table `DAT_004bd99c[0..0x30]` (`[place −
    /// 1]`).
    pub frozen_table_4bda5c: Vec<Option<usize>>,
    /// The list `DAT_006eacf8` as the front end left it (the car number of each slot), taken at
    /// the 1st restart, before [`Race::slots_of_425ad0`] changes any slot: it is what stays in the
    /// entries of [`EngineArrival::order_6eacf8`] that the engine did not write.
    pub frontend_order: Option<Vec<Option<u32>>>,
}

impl Default for EngineArrival {
    fn default() -> Self {
        Self {
            position_per_number_4a94f4: vec![0; 256],
            order_6eacf8: vec![None; ARRIVAL_PLACES],
            frozen_table_4bda5c: vec![None; ARRIVAL_PLACES],
            frontend_order: None,
        }
    }
}

impl EngineArrival {
    /// `DAT_006eacf8 = v` (`[0x6eacf4 + 1 × 4]`, the first entry): the −1 of a retirement
    /// (`CarDynamics` `0x4742a0`).
    pub fn write_1a_input(&mut self, v: i32) {
        self.write(1, v as u32);
    }

    /// `[0x6eacf4 + p × 4] = number`. Only the `p` of the list (`1..=0x30`): outside it the
    /// original writes to other memory.
    fn write(&mut self, p: i32, number: u32) {
        if let Some(e) = usize::try_from(p)
            .ok()
            .filter(|&p| p >= 1)
            .and_then(|p| self.order_6eacf8.get_mut(p - 1))
        {
            *e = Some(number);
        }
    }
}

impl Standings {
    /// `+0x2558 = 0x7fffffff` (`FUN_00421470`) for the `n` cars, without a table.
    pub fn new(n: usize) -> Self {
        Self {
            position_2558: vec![0x7fff_ffff; n],
            position_255c: vec![0; n],
            table_4bd998: Vec::new(),
        }
    }
}

impl Race {
    /// The only construction of the race, used by [`Race::from_world`] (the start) and
    /// [`Race::restart`].
    #[allow(clippy::too_many_arguments)]
    #[cfg(test)]
    pub fn from_pieces(
        ground: Vec<GroundTriangle>,
        wheels: Vec<[i32; 3]>,
        params: PoseParameters,
        cfg: CarConfig,
        trig: CosFile,
        path: TrackPath,
        where_player: [f32; 3],
        grid_point: [f32; 3],
        height: f32,
        direction: [f32; 2],
        how_many: usize,
    ) -> Self {
        Self::from_grid_pieces(
            ground,
            wheels,
            params,
            cfg,
            trig,
            path,
            where_player,
            grid_point,
            height,
            direction,
            &SessionGrid::from_test(how_many),
            &[],
        )
    }

    /// [`Race::from_pieces`] with the session grid ([`SessionGrid`]).
    #[allow(clippy::too_many_arguments)]
    pub fn from_grid_pieces(
        ground: Vec<GroundTriangle>,
        wheels: Vec<[i32; 3]>,
        params: PoseParameters,
        cfg: CarConfig,
        trig: CosFile,
        path: TrackPath,
        where_player: [f32; 3],
        grid_point: [f32; 3],
        height: f32,
        direction: [f32; 2],
        grid: &SessionGrid,
        models: &[Option<std::sync::Arc<crate::ai_model::ModelPieces>>],
    ) -> Self {
        let cfg_ai = cfg.clone();
        let player = RaceState::from_pieces(
            ground,
            wheels.clone(),
            params,
            cfg,
            trig,
            where_player,
            direction,
        );
        let how_many = grid.ai.len() + 1;
        let ground = &player.ground;
        let line: Vec<[f32; 2]> = path
            .nodes
            .iter()
            .map(|n| {
                [
                    n.center[0] as f32 / WORLD_UNITS_PER_POS,
                    n.center[2] as f32 / WORLD_UNITS_PER_POS,
                ]
            })
            .collect();
        let comp = polyline_arcs(&line);
        let mut ai = Vec::with_capacity(how_many - 1);
        for (k, &(_id, slot)) in (1..how_many).zip(grid.ai.iter()) {
            // The model of this opponent; without it, the player's.
            let pieces = models.get(k - 1).cloned().flatten();
            let height = pieces.as_ref().map_or(height, |p| p.height);
            // With the nodes of the `.trk`: the place computed as the original does (`FUN_00420fa0`
            // + `FUN_00421470`).
            let from_game = ai_place_in_slot(&path, grid, slot, grid_point[1], height);
            let (point, direction) = match from_game {
                Some(place) => place,
                None => {
                    let mut point = grid_position(grid_point, direction, height, k);
                    if line.len() >= 3 {
                        let (_, q) = projection_in_polyline(&line, &comp, [point[0], point[2]]);
                        point[0] = q[0];
                        point[2] = q[1];
                    }
                    (point, direction)
                }
            };
            let spot = settle_in_ground(ground, point, height);
            let ai_box = pieces
                .as_ref()
                .and_then(|p| p.shadow_box)
                .map(object_collision_box);
            let mut car = car_in_rest(spot, direction);
            car.driver = Driver::Ai;
            car.node = nearest_node(&path.nodes, car.pos) as i32;
            ai.push(CarAi {
                initial_position: spot,
                initial_direction: direction,
                laps: Laps::without_gates(&car),
                car,
                ai: StateAi::default(),
                cfg: ConfigAi::default(),
                wheels: pieces.as_ref().map_or_else(|| wheels.clone(), |p| p.wheels.clone()),
                params: pieces.as_ref().map_or(params, |p| p.params),
                pieces,
                integrated_outside: false,
                p668: [0; 3],
                p674: [0; 3],
                lines_548: 0,
                pose: None,
                body_cache: Default::default(),
                body_probe: None,
                shadow_photo: None,
                wheel_contacts: None,
                last: None,
                dynamics: None,
                node_advances: 0,
                braking_steps: 0,
                steps_in_resource: 0,
                steps_without_ground: 0,
                steps_with_wheels_to_minus: 0,
                steps_without_road: 0,
                deviation_to_path: 0.0,
                max_deviation_to_path: 0.0,
                model: String::new(),
                sound_engine: None,
                c4ac: 0,
                step_events: Vec::new(),
                c_21c4: false,
                regions_d8: 0,
                body: None,
                cache_probes: Default::default(),
                wheel_blocks: [[0; 3]; 4],
                // The object box of the model (the same computation as the player's in
                // `from_world`).
                collision: crate::track_collision::CollisionStateWithTrack {
                    body_box: ai_box,
                    ..Default::default()
                },
                // `FUN_00421470` `0x421495..0x4214a2`: the kept view.
                view_26e4: simulation::KEPT_VIEW_6EAE38.load(std::sync::atomic::Ordering::Relaxed),
            });
        }
        // `FUN_004248d0`: the pit nodes of the `.trk`, owners and reservations at `0xff`.
        let pits = lm24_engine::pits::PitsTable::from_nodes(
            path.node_track.as_ref().map_or(&[][..], |p| &p.pits[..]),
        );
        // `DAT_006c1aac`: the last byte of the node table (the sensor swaps the edges when it is
        // 1).
        let swapped_edges = path.table.as_ref().is_some_and(|t| t.byte_1aac != 0);
        let mut c = Self {
            player,
            ai,
            path,
            pits,
            withdrawals_4bd3ec: 0,
            withdrawals_4bd960: 0,
            ls_pits: lm24_engine::pits::LsPits::default(),
            ai_tire_weather: None,
            sky_6eabf8: None,
            splits_6c1ab8: None,
            qualifying_pole: None,
            model_114: None,
            duration_laps: i32::MAX,
            stop_requests: StopRequests::default(),
            cfg: cfg_ai,
            environment: EnvironmentAi {
                active_race: true,
                // Negative = the race is running (the gate of `AiDrive`: `counter < 1`).
                step_counter: -1,
                swapped_edges,
                ..EnvironmentAi::default()
            },
            clock: FixedStepper::new(),
            steps: 0,
            car_name: String::new(),
            opening_lines: Default::default(),
            requested_opening_lines: Vec::new(),
            speaking_commentary_4b20ac: false,
            stop_commentary: false,
            drawing_e_deviation: [0.0; 3],
            shadow_box: None,
            car_664: None,
            mesh_box: None,
            player_668: [0; 3],
            player_674: [0; 3],
            player_548: 0,
            without_traffic: false,
            with_body: Vec::new(),
            track: String::new(),
            ai_drives_player: false,
            debug_tv_camera: None,
            finished_race: false,
            replay_4bc816: false,
            player_driver: None,
            by_ai_in_step: false,
            collisions: Vec::new(),
            collision_step: 0,
            telemetry: Default::default(),
            player_previous_speed: [0; 3],
            shocks_between_cars: 0,
            shock_damage: 0,
            impact_sounds: Vec::new(),
            emitters_4b0774: Vec::new(),
            track_cameras: Vec::new(),
            player_fields: [0; 3],
            player_fields2: [0; 3],
            player_fields3: [0; 3],
            ls_tunnels: Vec::new(),
            order_in_track: Default::default(),
            wrong_way_4bd98c: false,
            notice_9fe41c: 0,
            list_4a94f0_displacement: 0,
            screen_1_5_list: None,
            camera_6fd418: None,
            grid_steps: 0,
            pause: false,
            initial_direction: direction,
            smoke: RaceSmoke::new(how_many),
            marks: Default::default(),
            rain_trail: Default::default(),
            session: crate::step_session::StepSession::new(
                lm24_engine::modes::SessionMode::Practice,
            ),
            cfg_ai: None,
            player_index_in_table: grid.player_index,
            standings: Standings::new(how_many - usize::from(grid.without_player)),
            arrival: EngineArrival::default(),
            radio: Default::default(),
            kind_raw_session: grid.session_kind,
            hysteresis_21c8: Vec::new(),
            player_2144_slot: grid.player_slot.unwrap_or(0),
            dat_6c15c4: false,
            ffb_on: false,
            steering_wheel_forces: None,
            dat_4bcc30: 0,
            event_9fe40c: 0,
            event_9fe408: 0,
            session_grid: grid.clone(),
            grid_height: height,
            mesh_starts: None,
        };
        c.start_position();
        c.variant_far_512();
        c
    }

    /// The starting position of the player (`FUN_004235d0`, after placing the cars at
    /// `0x4237f2..0x423838`): the variant of each session kind.
    fn qualify_times(&mut self, root: &Path) {
        let track = self.track.clone();
        self.player.laps.progress.best_lap =
            simulation::car_qualify(root, &self.car_name, &track);
        for c in &mut self.ai {
            c.laps.progress.best_lap = simulation::car_qualify(root, &c.model, &track);
        }
    }

    /// The player's `+0x24f0` in variants 9/10/11 (`FUN_00426240`, `FUN_004264c0`, `FUN_004267c0`):
    /// `-1`.
    fn player_without_variant_time(&mut self) {
        if matches!(self.kind_raw_session, 9..=11) {
            self.player.laps.progress.best_lap = -1;
        }
    }

    /// `FUN_00425da0` in variants 9/10/11, after `FUN_00420fa0` of each car: the qualifying times
    /// of the opponents and the pole.
    pub fn qualifying_times(&mut self) {
        if !matches!(self.kind_raw_session, 9..=11) {
            return;
        }
        let rain = self.ai_tire_weather.and_then(|c| c.rain);
        let (Some(rain), Some(sky)) = (rain, self.sky_6eabf8) else {
            println!(
                "qualifying: FUN_00425da0 does not run (rain 0x6eae14 {rain:?}, sky 0x6eabf8 {:?})",
                self.sky_6eabf8
            );
            return;
        };
        let cond = crate::qualifying::QualifyingConditions {
            rain_6eae14: rain,
            sky_6eabf8: sky,
            pits_6eac28: i32::from(self.player.race_options.pits_on),
            pro_6eae10: i32::from(self.player.race_options.pro),
        };
        let mut times = Vec::with_capacity(self.ai.len());
        for i in 0..=self.ai.len() {
            let Some(k) = self.table_car(i).filter(|&k| k > 0) else {
                continue;
            };
            let t0 = self.ai[k - 1].laps.progress.best_lap;
            let t = crate::qualifying::qualifying_time(
                t0,
                &cond,
                &mut self.smoke.rng,
            );
            self.ai[k - 1].laps.progress.best_lap = t;
            times.push(t);
        }
        let r = crate::qualifying::pole_and_partial(&times, self.splits_6c1ab8);
        println!("qualifying: times {times:?}, pole {} splits {:?} ({cond:?})", r.0, r.1);
        self.qualifying_pole = Some(r);
    }

    fn variant_far_512(&mut self) {
        let far = self.kind_raw_session == 9;
        self.player.car.far = false;
        for c in &mut self.ai {
            c.car.far = far;
        }
    }

    fn start_position(&mut self) {
        self.dat_4bcc30 = 0;
        // `FUN_004235d0` `0x423670`, `0x423696`, `0x4236a0`.
        self.collision_step = 0;
        // The start of the mode (`0x423776..0x423838`) clears `DAT_004bc818` in every mode but 6.
        if !matches!(self.session.dat_6ea98c, 6 | 7) {
            self.player.zoom_4bc818 = 0;
        }
        (self.event_9fe40c, self.event_9fe408) = (0, 0);
        self.smoke.fireworks.clear();
        self.dat_6c15c4 = self.kind_raw_session == 5;
        self.ai_drives_player |= self.dat_6c15c4;
        if self.kind_raw_session == 8 {
            return;
        }
        let p = (self.ai.len() as i32 + 1) - self.player_2144_slot;
        if let Some(x) = self.standings.position_2558.get_mut(self.player_index_in_table) {
            *x = p;
        }
        self.radio = crate::simulation_step::RadioState::from_start(p, &self.radio);
    }

    /// The Time Attack bonus (kind 1) at the player's gates, the reference (`CarGateHit`): each
    /// sector adds time to the clock.
    pub fn time_attack_bonus(&mut self) -> u32 {
        // The HUD lowers `9fd6d4` after drawing it (`0x407d01`); here it happens before the bonus
        // of the step.
        if self.session.dat_9fd6d4 > 0 {
            self.session.dat_9fd6d4 -= 1;
        }
        let marked = std::mem::take(&mut self.player.laps.marked_sectors);
        let began = std::mem::take(&mut self.player.laps.began_lap);
        let c25e5 = u8::from(self.player.car.finished);
        let mut n = 0;
        for _ in 0..marked {
            if self.session.crossed_gate(c25e5) {
                self.session.advance_lap();
                self.session.dat_9fd6d4 = 0x60;
                self.player.car_gate_hit_lines.push(0x5d);
                n += 1;
            }
        }
        if began {
            if self.session.dat_9fe410 && self.session.crossed_gate(c25e5) {
                self.session.advance_lap();
                self.session.dat_9fd6d4 = 0x60;
                let v = &self.player.laps;
                if v.progress.lap_started <= v.cfg.race_laps {
                    self.player.car_gate_hit_lines.push(0x5d);
                }
                n += 1;
            }
            self.session.dat_9fe410 = true;
        }
        n
    }

    /// The Arcade clock (`RaceSimulateCars` `0x47aec2..0x47b051`, only with `6ea98c == 1`).
    pub fn arcade_clock(&mut self) -> bool {
        if self.session.dat_6ea98c != 1 {
            return false;
        }
        if self.session.dat_6c1aa0 != 0 {
            // The `6c1a74` from before the `DEC` of `0x47b3cb`: this port lowers it at the start of
            // the step.
            let c1a74 = self
                .player
                .effective_count()
                .saturating_add(i32::from(self.player.released_start));
            if !self.session.frame_end && c1a74 <= 0 {
                self.session.dat_6c1aa0 -= 1;
            }
            return false;
        }
        if self.player.car_4ac_body != 0 || self.session.exhausted_time_9fd6cc {
            return false;
        }
        // `0x47afec`: the line is silent in the replay (`DAT_004bc816`); the rest runs the same.
        if !self.replay_4bc816 {
            self.player.car_gate_hit_lines.push(0x64);
        }
        self.player.car.finished = true;
        self.player.car.tyre_worn = false;
        self.session.exhausted_time_9fd6cc = true;
        self.session.exhausted_time_request = true;
        true
    }

    /// The globals of the end block of `CarDynamics` (`0x4742a0`) in this step.
    pub fn apply_blocks_end(&mut self, by_ai: bool) -> usize {
        use lm24_data::car_rest_dynamics::GlobalEnd;
        let from_player = if by_ai {
            self.player_driver
                .as_ref()
                .and_then(|c| c.last.as_ref())
                .map(|r| r.sim.dynamics.end)
        } else {
            self.player.last.as_ref().map(|r| r.dynamics.end)
        };
        let global: Vec<GlobalEnd> = std::iter::once(from_player)
            .chain(self.ai.iter().map(|c| c.last.as_ref().map(|r| r.sim.dynamics.end)))
            .flatten()
            .filter(|g| *g != GlobalEnd::default())
            .collect();
        for g in &global {
            self.session.apply(g);
            // `DAT_006eacf8` is the frontend's `+0x20d44[0]` (the first entry of the order): the −1
            // of a retirement.
            if let Some(v) = g.dat_6eacf8 {
                self.arrival.write_1a_input(v);
            }
        }
        global.len()
    }

    /// Lights the smoke of all cars (one step) and advances the lists. Per car, the
    /// [`CarEffectState`] comes from its state and its body.
    pub fn light_smoke(&mut self) {
        let time = TimeState {
            effects_on: false,
            frame: self.steps as u32,
            ..TimeState::default()
        };
        let f = &mut self.smoke;
        // With the player's body running, its smoke comes from its `Event`s
        // ([`Race::consume_step_effects`]).
        let player_by_body = self.player.step_body.is_some();
        let cars = std::iter::once((&self.player.car, player_by_body))
            .chain(self.ai.iter().map(|c| (&c.car, c.body.is_some())));
        for (list, (car, by_body)) in f.lists.iter_mut().zip(cars) {
            if !by_body {
                let body = CarBody {
                    position: car.pos,
                    axes: car.orient,
                    smoke_point: f.smoke_point,
                    ..CarBody::default()
                };
                let state = CarEffectState::from_car_state(car);
                let r = particles::light(
                    list, &body, &state, &time, &f.clouds, &f.smoke, &f.spray, &mut f.rng,
                );
                f.accumulated.smoke += r.smoke;
                f.accumulated.smoke_2 += r.smoke_2;
            }
            list.advance(&f.clouds, &mut f.rng);
        }
    }

    /// The drawing feeds the simulation: called at the end of each drawn frame with the rain, the
    /// light and the counters that the original's drawing writes.
    pub fn turn_on_weather_severity(&mut self, class: u8, rain: bool, session_kind: i32) {
        if self.player.severity_on() {
            self.player
                .set_severity_weather(class as u32, rain);
        } else {
            let length = self.length_4bdb20(session_kind);
            // The same `DAT_004bdb20` gives the consumption and the temperature (`FUN_00455320`).
            self.player.race_length = length;
            let ramp =
                crate::race_constants::race_constants(length, false).d_6fb77c;
            self.player.turn_on_severity(class as u32, rain, ramp);
        }
    }

    /// `DAT_004bdb20`: `-1` (`FUN_004235d0` `0x423764`), except in kind 5, which sets it to
    /// `DAT_006eadf8`.
    fn length_4bdb20(&self, kind: i32) -> i32 {
        if kind == 5 { self.session_grid.race_20e44 } else { -1 }
    }

    pub fn feed_from_drawing(&mut self, counter: i32, rain_class: u8) {
        self.player.set_counter_frames(counter);
        self.smoke.rain_class = rain_class;
    }

    /// Consumes the effects of the player's step: `step_events` (smoke, dark smoke, spray, dust) go
    /// to the smoke list and the sounds to the commentator queue.
    pub fn consume_step_effects(&mut self) {
        if let Some(id) = self.player.sound_of_rotate_request.take() {
            self.smoke.with_play_requests.push(id);
        }
        let events = std::mem::take(&mut self.player.step_events);
        let speed = self.player.car.ai_speed;
        self.light_events(0, events, speed);
        for k in 0..self.ai.len() {
            let events = std::mem::take(&mut self.ai[k].step_events);
            let speed = self.ai[k].car.ai_speed;
            self.light_events(k + 1, events, speed);
        }
    }

    /// Lights the `Event`s of a car in list `i` of [`RaceSmoke::lists`] (those the body did not
    /// light already: the steps without a spawner).
    fn light_events(
        &mut self,
        i: usize,
        events: Vec<lm24_data::car_body_effects::Event>,
        speed: i32,
    ) {
        if events.is_empty() {
            return;
        }
        let frame = self.player.counter_fd860 as u32;
        let Some(mut a) = Spawner::from_race(&self.smoke, i, frame) else {
            return;
        };
        let f = &mut self.smoke;
        for e in events {
            a.spawn(e, speed, &mut f.rng);
        }
        a.give_back(f, i);
    }

    /// Runs `f` with the spawner of the player's list (`0`) lent to the player: its body lights
    /// each particle right after its point (`RaceState::spawner`).
    pub fn with_spawner_in_player(&mut self, f: impl FnOnce(&mut Self)) {
        let frame = self.player.counter_fd860 as u32;
        self.player.spawner = Spawner::from_race(&self.smoke, 0, frame);
        f(self);
        if let Some(a) = self.player.spawner.take() {
            a.give_back(&mut self.smoke, 0);
        }
    }

    /// The start of the TRACK: the grid computed by the game ([`lm24_engine::grid`]: `FUN_00420fa0`
    /// + `FUN_00421470`). Returns the point and the direction in world units. The branch without the
    /// `.trk` grid returns the `.ls` point, but it cannot be reached: the 14 tracks have the table.
    fn node_start(
        path: &TrackPath,
        point_ls: [f32; 3],
        direction_ls: [f32; 2],
    ) -> ([f32; 3], [f32; 2]) {
        let (Some(place), Some(pn)) = (path.grid, path.node_track.as_ref()) else {
            return (point_ls, direction_ls);
        };
        let u = place.pos_u();
        let game_e = [
            (u[0] / track::U_PER_E as f64) as f32,
            (u[1] / track::U_PER_E as f64) as f32,
            (u[2] / track::U_PER_E as f64) as f32,
        ];
        // This `y` is the one of the reference pose of the drawing; the physics starts at the
        // height of `FUN_00421470`.
        (pn.alignment.to_world(game_e), place.front())
    }

    /// The place of grid slot `slot` (`FUN_00420fa0`/`FUN_00421470`), in the world, without the
    /// seat height. `None` without nodes.
    fn slot_start(
        path: &TrackPath,
        grid: &SessionGrid,
        slot: i32,
    ) -> Option<([f32; 3], [f32; 2])> {
        let (t, pn) = (path.table.as_ref()?, path.node_track.as_ref()?);
        let l = place_in_grid(t, grid.n, slot, grid.spacing)?;
        let u = l.pos_u();
        let e = [
            (u[0] / track::U_PER_E as f64) as f32,
            (u[1] / track::U_PER_E as f64) as f32,
            (u[2] / track::U_PER_E as f64) as f32,
        ];
        Some((pn.alignment.to_world(e), l.front()))
    }

    /// Mounts the race of an installed track (the world, the track and the car).
    pub fn from_world(
        world: &World,
        root: &Path,
        car_name: &str,
        how_many: usize,
        duration: lm24_engine::frontend::RaceDuration,
    ) -> Self {
        Self::from_grid_world(
            world,
            root,
            car_name,
            &SessionGrid::from_test(how_many),
            duration,
        )
    }

    /// [`Race::from_world`] with the session grid: the player and each opponent at the place of
    /// their slot.
    pub fn from_grid_world(
        world: &World,
        root: &Path,
        car_name: &str,
        grid: &SessionGrid,
        duration: lm24_engine::frontend::RaceDuration,
    ) -> Self {
        let car = Car::from_install(root, car_name).ok();
        let height = car
            .as_ref()
            .map(|c| c.origin_height_above_road())
            .unwrap_or(0.0);
        let wheels = car
            .as_ref()
            .map(|c| c.wheel_positions())
            .unwrap_or_default();
        let params = car
            .as_ref()
            .map(PoseParameters::from_car)
            .unwrap_or_default();
        let ground: Vec<GroundTriangle> = world
            .track
            .cells
            .iter()
            .flat_map(|c| c.triangles.iter().copied())
            .collect();
        let (point_ls, direction_ls) = match world.start {
            Some(p) => (p.point, p.direction),
            None => ([0.0, 0.0, 0.0], [0.0, 1.0]),
        };
        // The original nodes (the `.trk` table, `DAT_006c1ab4`), with their speed limits and gates.
        let path = {
            let name = world.track.name.to_lowercase();
            let trk = game_dir::data_dir(root).join(&name).join(format!("{name}.trk"));
            TrkFile::open(&trk)
                .ok()
                .and_then(|t| trk_node_path(&t, &world.track, point_ls))
                .unwrap_or_default()
        };
        // Kinds 10/11: the spacing with the track's `DAT_006c1aa8`.
        let grid = &match path.node_track.as_ref() {
            Some(p) => grid.with_lap_length(p.length_1aa8),
            None => grid.clone(),
        };
        // The start of the TRACK (the `.trk` node), which wins over the start of the `.ls`.
        let (point, direction) = match grid.player_slot {
            Some(slot) => Self::slot_start(&path, grid, slot)
                .unwrap_or_else(|| Self::node_start(&path, point_ls, direction_ls)),
            None => Self::node_start(&path, point_ls, direction_ls),
        };
        // The reference pose settles on the road under it, like the opponents'.
        let seat_y = simulation::road_height_in_ground(&ground, point[0], point[2])
            .map(|y| y + height)
            .unwrap_or(point[1] + height);
        let where_player = [point[0], seat_y, point[2]];
        if path.from_trk {
            println!(
                "start from the GAME (.trk node): point ({:.3}, {:.3}, {:.3}) E, direction ({:.4}, {:.4}) | the .ls one was ({:.3}, {:.3}, {:.3}) E, ({:.4}, {:.4})",
                point[0],
                point[1],
                point[2],
                direction[0],
                direction[1],
                point_ls[0],
                point_ls[1],
                point_ls[2],
                direction_ls[0],
                direction_ls[1]
            );
        }
        let mut cfg = simulation::car_config(root, car_name);
        // `DAT_006fb758` (the minimum y of the track) that `CarDynamics` uses for the recovery.
        if let Some(y) = simulation::track_min_y(root, &world.track.name) {
            cfg.recovery_base = y;
        }
        // The model of each opponent (`FUN_00489240` per `CAR LMCARnn`), loaded once per model.
        let player_id = lm24_engine::grid::name_id(car_name);
        let mut by_id: std::collections::HashMap<
            u32,
            Option<std::sync::Arc<crate::ai_model::ModelPieces>>,
        > = std::collections::HashMap::new();
        let models: Vec<_> = grid
            .ai
            .iter()
            .map(|&(id, _)| {
                if id == 0 || Some(id) == player_id {
                    return None;
                }
                by_id
                    .entry(id)
                    .or_insert_with(|| {
                        let name = crate::ai_model::name_of_id(id);
                        let p = crate::ai_model::ModelPieces::from_install(
                            root,
                            &name,
                            &world.track.name,
                        );
                        if p.is_none() {
                            println!("AI model: {name} without mesh/.car; keeps the player's");
                        }
                        p.map(std::sync::Arc::new)
                    })
                    .clone()
            })
            .collect();
        let mut c = Self::from_grid_pieces(
            ground,
            wheels,
            params,
            cfg,
            simulation::read_trig(root),
            path,
            where_player,
            point,
            height,
            direction,
            grid,
            &models,
        );
        c.car_name = car_name.to_string();
        c.opening_lines =
            lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
                .map(|ls| crate::commentator::opening_lines_per_model(&ls))
                .unwrap_or_default();
        // The grid meshes: the probes become the original's (the cached face and its contact).
        c.player.resource_meshes = world.track.resource_meshes.clone();
        c.player.car_fields = simulation::car_fields(root, car_name);
        for i in c.ai.iter_mut() {
            let name = i.pieces.as_ref().map_or(car_name, |p| p.name.as_str()).to_string();
            simulation::apply_model_adjustment(&mut i.car, &name);
            i.model = name;
        }
        simulation::apply_model_adjustment(&mut c.player.car, car_name);
        c.track = world.track.name.clone();
        // The `ConfigAi` of the `.car` and of the `CAR` block of `lmcars.ls` (the `AISPEED` of this
        // track).
        if let Some(cfg_ai) = simulation::car_config_ai(root, car_name, &c.track) {
            for i in c.ai.iter_mut() {
                i.cfg = cfg_ai.clone();
            }
            c.cfg_ai = Some(cfg_ai);
        }
        // The opponents with their own model: the `ConfigAi` of that `.car` and its `CAR` block.
        for i in c.ai.iter_mut() {
            if let Some(cfg) = i.pieces.as_ref().and_then(|p| p.ai.clone()) {
                i.cfg = cfg;
            }
        }
        // The player's engine: the tuning of the `.car` + the measured wheel perimeter.
        c.player.engine = simulation::car_engine(
            root,
            car_name,
            car.as_ref().map(|c| c.tire_radius()).unwrap_or(0.0),
        );
        // The drag `+0x534` of the `.car` of each model (`FUN_00486360` `0x486821`).
        for i in c.ai.iter_mut() {
            i.car.drag_wear_coef =
                i.pieces.as_ref().map_or(c.player.engine.wear_drag, |p| p.engine.wear_drag);
        }
        // `+0x08 = field11 >> 6` (the inertia) of each one: the collisions, the walls and `+0x7c`.
        let from_player = c.player.car_fields;
        let inertia = |k: [i32; 27]| lm24_data::car_fields::inertia(k[11]);
        for i in c.ai.iter_mut() {
            if let Some(k) = i.pieces.as_ref().and_then(|p| p.fields).or(from_player) {
                i.car.bias = inertia(k);
            }
        }
        if let Some(k) = from_player {
            c.player.car.bias = inertia(k);
        }
        // The gear ratios that `AiDrive` reads (`+0x2120 + gear·4`, `0x42e0a8`): the ones of
        // `FUN_00486360`.
        c.cfg.gear_ratios[..7].copy_from_slice(&c.player.engine.relations);
        c.cfg.gear_ratios[7] = 0;
        if let Some(car) = car.as_ref() {
            c.set_body_box(&car.mesh);
            c.model_114 = Some(car.header);
            c.marks.width_half = crate::tire_marks::car_width_half(car);
            if let Some((sy, sz)) = simulation::recenter_from_drawing(root, car_name, car) {
                let q = lm24_data::lmcars_body::FIXED_ONE as f32;
                c.drawing_e_deviation = [0.0, -(sy as f32) / q, -(sz as f32) / q];
                let box_ = car_shadow_box(car, sy, sz);
                c.shadow_box = Some(box_);
                // The detection (`FUN_004434f0` with `car+0x554`, called in `FUN_00483600`) and the
                // contact arm.
                c.player
                    .set_body_box(Some(object_collision_box(box_)));
                c.car_664 = Some(mesh_car_664(car.mesh.bounds, sz));
                c.mesh_box = Some(mesh_box(car.mesh.bounds, sy, sz));
                c.player_fields = crate::ai_model::lmcar_fields(
                    root,
                    car_name,
                    car.mesh.bounds,
                    (sy, sz),
                );
                let trio = |k| {
                    crate::ai_model::lmcar_trio(root, car_name, k, car.mesh.bounds, (sy, sz))
                };
                c.player_fields2 = trio("CAMPOS2");
                c.player_fields3 = trio("CAMPOS3");
                c.smoke.smoke_point = trio("FIREPOS");
                c.player.smoke_206c_point = c.smoke.smoke_point;
            }
            // The wheel geometry.
            if let Some((g, aj)) = simulation::geometry_sources(root, car_name, car) {
                c.player.measure_probes =
                    simulation::car_measure_probes(root, car_name, car, &g);
                c.player.wheel_geometry = Some(g);
                c.player.wheels_in_rest();
                c.player.height_adjustment = Some(aj);
            }
        }
        // Opponents without their own parts run the player's model: the same object box.
        for i in c.ai.iter_mut().filter(|i| i.pieces.is_none()) {
            i.collision.body_box = c.player.collision.body_box;
        }

        // The laps of the engine (the `CHECKPOINT` gates of the `.ls`).
        let name = world.track.name.to_lowercase();
        let path_ls = game_dir::data_dir(root)
            .join(&name)
            .join(format!("{name}.ls"));
        c.duration_laps = duration.laps(REFERENCE_S_LAP);
        let race_laps = c.variant_laps();
        c.turn_on_laps(&path_ls, point, race_laps);
        // The `+0x24f0` of each car (`QUALIFY`) and the player's `-1` in 9/10/11.
        c.qualify_times(root);
        c.player_without_variant_time();
        c.sky_6eabf8 = world.weather.color_index.map(|i| i as i32);
        // The AI body (`CarUpdateBodyAi`).
        {
            let rain = initial_rain_6eae14(world, grid.rain_20e60);
            let hour = world.weather.seconds_hour as i32 % lm24_data::race_24h::DAY_SECONDS;
            c.player.dat_7062e0 = hour;
            // `FUN_004235d0` → `FUN_0042c930` (before the race): the rain ramp `DAT_006c1ab0` =
            // `0x1000000` without rain (`DAT_00706268 == 0`), else `(0x6eae14·0x10e + 0xcd6)·0x1000`
            // capped at `0x1000000`. `0x706268`/`0x6eae14` are those of `FUN_00465710`: from the
            // `.coN` code or, with a time scale ≠ 0, the `0x706268` of `FUN_0048f890(+0x20e58)`
            // (the `rain` of the initial `june.ws` condition, `0x48f8ba`) and the frontend's
            // `0x6eae14`.
            {
                use lm24_data::race_24h::{severity_target, SEVERITY_LEVEL_MAX};
                let k = world
                    .weather
                    .color_index
                    .and_then(|i| crate::branch_binding::code_weather(i as i32));
                let [scale, condition] = grid.scale_and_condition;
                let raining = match k {
                    Some(k) => k.v706268 != 0,
                    None if scale != 0 => initial_condition_rain(root, condition),
                    // Outside `1..=0x21` (code 0 of *Practice*) `FUN_00465710` does not write
                    // `0x706268`: the previous race's value stays (`crate::program_weather`).
                    None if world.weather.color_index.is_some() => {
                        crate::program_weather::kept().v706268 != 0
                    }
                    None => false,
                };
                c.player.dat_6c1ab0 = match rain {
                    Some(e14) if raining => severity_target(e14 as u32).min(SEVERITY_LEVEL_MAX),
                    _ => SEVERITY_LEVEL_MAX,
                };
            }
            // The frontend options are already in `DAT_006eac28/eae10` when `FUN_004235d0` runs.
            if let Some(o) = grid.race_options {
                c.player.set_race_options(o);
            }
            crate::ai_body::turn_on(&mut c, hour, rain);
        }
        // The session kind of the menu (`DAT_006ea98c`), set before the settling, which reads it.
        if let Some(mode) = lm24_engine::modes::SessionMode::from_code(grid.session_kind) {
            c.session = crate::step_session::StepSession::new(mode);
        }
        // The Time Attack times (`DAT_006ea9c0`, the frontend's `+0x20a0c`) and the clock of
        // `ResetAllVars`.
        c.session.table_6ea9c0 = grid.targets_20a0c;
        c.session.reset_all_vars();
        // The sound emitters of the track (`RunLevelScript` `0x48c0c0..`, the `POINTSOUND`
        // commands).
        {
            let name = world.track.name.to_lowercase();
            let ls = game_dir::data_dir(root).join(&name).join(format!("{name}.ls"));
            let script = LevelScript::open(&ls).ok();
            c.emitters_4b0774 =
                script.as_ref().map(crate::frame::ls_emitters).unwrap_or_default();
            c.smoke.fireworks.launchers =
                script.as_ref().map(crate::fireworks::ls_launchers).unwrap_or_default();
            println!(
                "race: {} sound emitters (POINTSOUND) from {}",
                c.emitters_4b0774.len(),
                ls.display()
            );
        }
        println!("race: session kind {} (DAT_006ea98c = {})", grid.session_kind, c.session.dat_6ea98c);
        // `FUN_004235d0`: the mode variant (`+0x1ec0` and `FUN_00425da0` of 9/10/11) and the
        // `FUN_00424350` of `0x423874` run before the 61 settling steps and the race tyres
        // (`0x423f61`), so the draws come out in this order.
        if grid.race_options.is_some() {
            c.pits_in_load();
        }
        // The grid is held until the signal (the game's `DAT_006c15dc = 0`).
        c.brake_grid();
        c.start_height();
        c.settle_grid();
        c
    }

    /// Connects the laps of the engine (the `CHECKPOINT` gates of the `.ls`) to the race: the
    /// player and each AI car.
    pub fn turn_on_laps(
        &mut self,
        path_ls: &Path,
        start: [f32; 3],
        race_laps: i32,
    ) -> bool {
        let Some(ls) = LevelScript::open(path_ls).ok() else {
            println!(
                "laps: could not open the .ls ({}) - the lap stays at 1 and is NOT counted",
                path_ls.display()
            );
            return false;
        };
        self.smoke.read_from_ls(&ls);
        self.splits_6c1ab8 = ls_splits(&ls);
        self.marks.skid = crate::tire_marks::TireMarks::with_ls_skid(&ls);
        self.player.elasticities = ls.elasticities();
        // E/BF/MaxBF per `SETMATERIAL` for `resolve_contact`.
        self.player.materials = ls.contact_materials();
        self.player.resistances_q12 = ls.resistances_q12();
        self.player.ffb_materials = ls.ffb_materials();
        // WF/R/NT per kind for the wheel heights of the body.
        self.player.material_fields = ls.material_fields();
        self.player.surface_tables = ls.surface_tables();
        self.player.material_sound = lm24_data::audio_effects::material_sound(&ls);
        self.ls_pits = ls_pits(&ls);
        // `MISSEDPITSEGMENT` (`0x48a7a6`); without it the value stays 0 (`0x48a4fb`).
        self.environment.failed_lane_4bd3f4 =
            ls.with("MISSEDPITSEGMENT").last().and_then(|c| c.arg_i64(0)).unwrap_or(0) as i32;
        println!("ls: MISSEDPITSEGMENT {}", self.environment.failed_lane_4bd3f4);
        self.track_cameras = crate::demo_camera::ls_cameras(&ls);
        self.ls_tunnels = ls
            .with("TUNNEL")
            .filter_map(|c| Some([c.arg_i64(0)? as i32, c.arg_i64(1)? as i32]))
            .collect();
        let Some(model) = Laps::from_ls_with_track(
            self.path.nodes.clone(),
            &ls,
            start,
            race_laps,
            self.path.node_track.clone(),
        ) else {
            println!(
                "laps: the .ls has no CHECKPOINT - the lap stays at 1 and is NOT counted"
            );
            return false;
        };
        self.player.laps = model.to(&self.player.car);
        self.player.laps.cfg.is_player = true;
        for car in &mut self.ai {
            car.laps = model.to(&car.car);
            // Only the player's car stores the best time (`DAT_004bd988`).
            car.laps.cfg.is_player = false;
        }
        true
    }

    /// The data that comes from the raw `bounds` of the `.car` mesh (the smoke and the width
    /// `DAT_006c79f4`).
    pub fn set_body_box(&mut self, mesh: &lm24_data::lmcars_body::BodyMesh) {
        self.smoke.mesh_bounds = Some(mesh.bounds);
        // `DAT_006c79f4` (`AiSenseTrack`): `(i16)(W+0xca − W+0xc8)`, the width of the model.
        self.environment.car_width =
            i32::from(mesh.bounds[1].wrapping_sub(mesh.bounds[0]));
    }

    /// The model parts of car `i` of the drawing list (`0` = the player; `None` = the player's).
    pub fn drawing_pieces(&self, i: usize) -> Option<&crate::ai_model::ModelPieces> {
        if i == 0 {
            return None;
        }
        self.ai.get(i - 1)?.pieces.as_deref()
    }

    /// The offset of the drawn model (`FUN_004551e0`) of car `i` of the drawing list.
    pub fn drawing_deviation_of(&self, i: usize) -> [f32; 3] {
        self.drawing_pieces(i)
            .map_or(self.drawing_e_deviation, |p| p.drawing_e_deviation)
    }

    /// The shadow box of car `i` of the drawing list.
    pub fn shadow_box_of(&self, i: usize) -> Option<[i16; 6]> {
        match self.drawing_pieces(i) {
            Some(p) => p.shadow_box,
            None => self.shadow_box,
        }
    }

    /// The parameters of the pose probe of car `i` of the drawing list.
    pub fn drawing_params(&self, i: usize) -> &PoseParameters {
        match i {
            0 => &self.player.params,
            _ => self.ai.get(i - 1).map_or(&self.player.params, |c| &c.params),
        }
    }

    /// The player's HUD.
    pub fn hud(&self) -> Hud {
        self.player.hud()
    }

    /// The player's position in the world (`E`).
    pub fn world_position(&self) -> [f32; 3] {
        self.player.world_position()
    }

    /// The list of cars to draw, one entry per car: the player (index 0) and the N−1 AI cars.
    pub fn cars_to_draw(&self) -> Vec<CarToDraw> {
        let mut v = Vec::with_capacity(1 + self.ai.len());
        if !self.without_player() {
            v.push(CarToDraw {
                index: 0,
                is_player: true,
                in_world: self.player.in_world(),
                wheels: self.player.wheels.clone(),
            });
        }
        for (k, c) in self.ai.iter().enumerate() {
            v.push(CarToDraw {
                index: k + 1,
                is_player: false,
                in_world: c.in_world(),
                wheels: c.wheels.clone(),
            });
        }
        v
    }

    /// The places where the car meshes were baked: the saved [`Race::mesh_starts`], or the
    /// starting ones while none has changed.
    pub fn mesh_starts(&self) -> Vec<[f32; 3]> {
        self.mesh_starts.clone().unwrap_or_else(|| self.start_positions())
    }

    /// The starting positions of all cars (the player and the AI ones), in `E`.
    pub fn start_positions(&self) -> Vec<[f32; 3]> {
        let mut v = Vec::with_capacity(1 + self.ai.len());
        v.push(self.player.initial_position);
        for c in &self.ai {
            v.push(c.initial_position);
        }
        v
    }

    /// The current positions of all cars (the player and the AI ones), in `E`.
    pub fn current_positions(&self) -> Vec<[f32; 3]> {
        let mut v = Vec::with_capacity(1 + self.ai.len());
        if !self.without_player() {
            v.push(self.player.world_position());
        }
        for c in &self.ai {
            v.push(c.world_position());
        }
        v
    }

    /// The centre of the pack (the player and the N−1 AI cars) in `E`: the centre of the box that
    /// contains them, not the average.
    pub fn pack_center(&self) -> [f32; 3] {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in self.current_positions() {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ]
    }

    /// The radius of the pack (in `E`): the distance from the farthest car to
    /// [`Race::pack_center`].
    pub fn pack_radius(&self) -> f32 {
        let c = self.pack_center();
        let mut r = 0.0f32;
        for p in self.current_positions() {
            let d = (p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + (p[2] - c[2]).powi(2);
            r = r.max(d.sqrt());
        }
        r
    }

    /// The restart (the `R` key): the player returns to the start ([`RaceState::restart`]) and each
    /// AI car to its grid place.
    pub fn restart(&mut self) {
        // The mode variant (`FUN_004235d0` -> `FUN_00426d20` etc.) calls `FUN_00425ad0`: the slots
        // come again from list `6eacf8`, which the end of qualifying rewrote.
        if self.slots_of_425ad0() {
            self.redo_grid_places();
        }
        self.player.restart();
        self.session.reset_all_vars();
        self.ai_drives_player = false;
        self.finished_race = false;
        self.replay_4bc816 = false;
        self.player_driver = None;
        // `FUN_00421470` of each car sets the plane cache to 0 and `+0x2558` to `0x7fffffff`.
        self.collisions.clear();
        self.standings = Standings::new(self.n_in_table());
        self.start_position();
        // `FUN_004235d0` `0x423acb..0x423ad5`: outside mode 8 the interval of the touch radio goes
        // back to 0.
        if self.session.dat_6ea98c != 8 {
            self.notice_9fe41c = 0;
        }
        // `FUN_004235d0` `0x424316`: the offset of the list of screens 1–5.
        self.list_4a94f0_displacement = 0;
        let nodes = self.path.nodes.clone();
        for c in &mut self.ai {
            let mut car = car_in_rest(c.initial_position, c.initial_direction);
            car.driver = Driver::Ai;
            // They belong to the model, not to time (`FUN_00421470` does not touch them).
            car.car_2510 = c.car.car_2510;
            car.car_2514 = c.car.car_2514;
            car.drag_wear_coef = c.car.drag_wear_coef;
            car.bias = c.car.bias;
            car.node = nearest_node(&nodes, car.pos) as i32;
            c.car = car;
            // `+0x26d8` does not go back to 0: only `FUN_00435cc0` writes it.
            c.ai = StateAi { ramp_tassel: c.ai.ramp_tassel, ..StateAi::default() };
            c.pose = None;
            c.body_cache = Default::default();
            c.body_probe = None;
            c.wheel_contacts = None;
            c.last = None;
            c.dynamics = None;
            c.laps.restart(&c.car);
            c.node_advances = 0;
            c.braking_steps = 0;
            c.steps_in_resource = 0;
            c.steps_without_ground = 0;
            c.steps_with_wheels_to_minus = 0;
            c.steps_without_road = 0;
            c.deviation_to_path = 0.0;
            c.max_deviation_to_path = 0.0;
            // Like the player's (`RaceState::restart`): the cached face is dropped.
            c.collision.wall_contact = None;
        }
        // `FUN_00420fa0` of each AI car: the body returns to the grid state.
        self.variant_far_512();
        self.player_without_variant_time();
        crate::ai_body::reconnect(self);
        // `+0x1ec0` of 10/11 (`RandBelow`, a generator apart from `FUN_00425da0`'s).
        self.variant_laps_until_pits();
        // `FUN_00425da0` of 9/10/11 comes after `FUN_00420fa0` and before the settling.
        self.qualifying_times();
        self.clock = FixedStepper::new();
        self.steps = 0;
        self.grid_steps = 0;
        self.smoke.lists = vec![EffectList::new(); 1 + self.ai.len()];
        self.smoke.accumulated = EmissionSummary::default();
        // `FUN_004668a0` → `FUN_00420b70`: the restart clears the tyre marks.
        self.marks.erase();
        // The same `FUN_00420b70` sets the life of the rain trail ring to 0 (`0x420e7f..0x420ebb`).
        self.rain_trail.erase();
        // The restarts (`0x4264a3`, `0x42673d`, `0x426a47`) call `FUN_00424350` unconditionally.
        self.pits_start();
        self.brake_grid();
        self.start_height();
        self.settle_grid();
    }

    /// The `car+0x21c8` of each car for the headlights (index 0 = the player, who neither draws
    /// nor reads it; then the opponents in `ai` order, [`Self::hysteresis_21c8`]).
    pub fn headlight_hysteresis(&self) -> Vec<i32> {
        let mut h = vec![0; 1 + self.ai.len()];
        for (d, &v) in h[1..].iter_mut().zip(&self.hysteresis_21c8) {
            *d = v;
        }
        h
    }

    /// `FUN_0047a3f0` (`0x47a405..0x47a432`) on `+0x550`, for each car of table `DAT_004bd410`.
    pub fn zero_lod_550(&mut self) {
        let zero = |car: &mut CarState| {
            if !car.far {
                car.lod_550 = 0;
            }
        };
        zero(&mut self.player.car);
        if let Some(c) = self.player_driver.as_mut() {
            zero(&mut c.car);
        }
        for c in &mut self.ai {
            zero(&mut c.car);
        }
    }

    /// The pit start (`FUN_00424350`): clears owners and reservations and, outside mode 8, reserves
    /// box 0 for the player.
    pub fn pits_start(&mut self) {
        let number = simulation::model_number(&self.car_name).unwrap_or(0) as u8;
        self.pits.start(self.session.dat_6ea98c, number);
    }

    /// The pits when the race loads (`FUN_004235d0` `0x423874`): `FUN_00424350` only runs with Pits
    /// On.
    pub fn pits_in_load(&mut self) {
        if self.player.race_options.pits_on {
            self.pits_start();
        }
        self.variant_laps_until_pits();
        // 9/10/11: `FUN_00425da0` needs `DAT_006eac28/eae10`, which arrive with the options.
        self.qualifying_times();
    }

    /// **`+0x1ec0` of qualifyings 10 and 11** (`FUN_004264c0` `0x426760..0x4267b0`,
    /// `FUN_004267c0` `0x426a68..0x426ab8`, after `FUN_00424350` and before `FUN_00425da0`):
    /// for each place `u` of the table `DAT_004bd410` (the player included), `u % DAT_0049ad00`
    /// (`= 3`) `== 0` -> 0, otherwise `RandBelow(3) + 2`. `CarGateHit` takes one off each lap
    /// (`0x47c422`) and `FUN_00435af0` sends the car to the pits when it reaches 0. Type 9
    /// (`FUN_00426240`) does not touch it; the variants also run at the restart.
    pub fn variant_laps_until_pits(&mut self) {
        if !matches!(self.kind_raw_session, 10 | 11) {
            return;
        }
        for u in 0..=self.ai.len() {
            let v = if u % 3 == 0 {
                0
            } else {
                self.smoke.rand_below.below(3) + 2
            };
            match self.table_car(u) {
                Some(0) => self.player.laps.progress.lap_penalty = v,
                Some(k) => self.ai[k - 1].laps.progress.lap_penalty = v,
                None => {}
            }
        }
    }

    // The START.

    /// Holds the grid (`RacePhase::Counting`): no physics step runs while the opening runs
    /// (`0x4a92c5 != 0`: `RaceFrame` does not call `RaceSimulateCars`). The end of the opening
    /// releases it (`race_intro`); resuming a recorded race releases it at once.
    pub fn brake_grid(&mut self) {
        self.player.released_start = false;
        // The engine phase: `>= 0` = before the race (`AiDrive` idles).
        self.environment.step_counter = 0;
    }

    /// The signal: releases the grid and sets the engine phase to "race running" (`step_counter <
    /// 0`).
    pub fn release_start(&mut self) {
        self.player.release_start();
        self.environment.step_counter = -1;
    }

    /// `FUN_0047a3c0`: the `AiDrive` of every car, from the last to the first, in each frame of the
    /// opening (the engines rev on the grid).
    pub fn opening_ai_drive(&mut self) {
        let counter = self.environment.step_counter;
        self.environment.step_counter = if self.player.released_start {
            self.player.effective_count()
        } else {
            simulation::SETTLING_COUNT
        };
        self.environment.race_session = self.session.dat_6ea98c;
        self.environment.formation_lap = self.dat_6c15c4;
        let jt = self.player_index_in_table.min(self.ai.len());
        for k in (jt..self.ai.len()).rev() {
            self.opening_ai_drive_of(k);
        }
        if !self.without_player() {
            self.player_opening_ai_drive();
        }
        for k in (0..jt).rev() {
            self.opening_ai_drive_of(k);
        }
        self.with_body.clear();
        self.environment.step_counter = counter;
    }

    fn opening_ai_drive_of(&mut self, k: usize) {
        if self.ai[k].body.is_none() {
            return;
        }
        let before = (self.ai[k].p668, self.ai[k].p674);
        self.ai[k].dynamics = Some(Default::default());
        self.ai_drivers(k..k + 1);
        let c = &mut self.ai[k];
        (c.p668, c.p674) = before;
        (c.dynamics, c.last) = (None, None);
        c.sound_engine = c.body.as_ref().map(|b| (c.ai.regime, b.c_20e0));
    }

    fn player_opening_ai_drive(&mut self) {
        if self.player_driver.is_none() {
            self.player_driver = Some(Box::new(self.player_new_driver()));
        }
        let mut fx = crate::ai_body::EffectSources::from_race(&self.path, &mut self.smoke);
        let Some(c) = self.player_driver.as_mut().filter(|c| c.body.is_some()) else {
            return;
        };
        c.dynamics = Some(Default::default());
        ai_car_driver(c, &self.cfg, &self.path.nodes, &self.environment, &mut fx, None, None);
        if c.ai.touched_in_step {
            let f = stop_line(self.environment.race_session, self.withdrawals_4bd960);
            self.smoke.with_play_requests.extend(f);
        }
        (c.dynamics, c.last) = (None, None);
        self.player.engine.rpm = c.ai.regime;
        // `+0x24f8` is the field that the ramp of `PlayerDrive` starts from.
        self.player.car_24f8 = c.ai.throttle;
    }

    /// One of the 161 blind steps of the 24 Hours (`0x40e110`, `0x451250`, `0x4513f7` and
    /// `0x4515d7`): a `RaceSimulateCars` without drawing.
    pub fn blind_step(&mut self) {
        self.one_step();
        self.collision_step = self.collision_step.wrapping_sub(1);
    }

    /// The starting height of the original (`FUN_00421470` `0x421470`): `car+0x1c` = the `y` of the
    /// nodes × 8 plus the height of the model.
    fn start_height(&mut self) {
        let Some(t) = self.path.table.as_ref() else {
            return;
        };
        let g = &self.session_grid;
        let slot_y = |slot: i32, bounds: Option<[i16; 6]>| {
            let l = place_in_grid(t, g.n, slot, g.spacing)?;
            let b = bounds?;
            Some(l.pos_raw[1].wrapping_add(repositioner::model_height(b[2], b[3])))
        };
        if let Some(y) = slot_y(g.player_slot.unwrap_or(0), self.smoke.mesh_bounds) {
            self.player.car.pos[1] = y;
            self.player.car.prev_pos[1] = y;
        }
        for (c, &(_, slot)) in self.ai.iter_mut().zip(g.ai.iter()) {
            let bounds =
                c.pieces.as_ref().map_or(self.smoke.mesh_bounds, |p| Some(p.car.mesh.bounds));
            if let Some(y) = slot_y(slot, bounds) {
                c.car.pos[1] = y;
                c.car.prev_pos[1] = y;
                if let Some(k) = c.body.as_mut() {
                    k.c_1c = y;
                }
            }
        }
    }

    /// The 61 settling steps of the start (`FUN_004235d0` `0x423b52..0x423bac`): `RaceSimulateCars`
    /// runs with `0x6c1a74 = 0x5a`, so the suspension rests before the first frame.
    pub fn settle_grid(&mut self) {
        let dat_6ea98c = self.session.dat_6ea98c;
        // The cut `0x6fd414 = 1` comes before the settling (`RaceLoadTrackAndCars` `0x422ddb` →
        // `0x42339b`).
        self.player.cut_6fd414 = true;
        for _ in 0..=simulation::LAST_SETTLING_STEPS {
            self.event_scheduler();
            if self.without_player() {
                // Without a player car only the globals; `INC 0x6c1a74` restores the count.
                let (steps, count) = (self.player.steps, self.player.count);
                self.player.step_without_car();
                (self.player.steps, self.player.count) = (steps, count);
            } else {
                self.with_generators_in_player(|j| j.settling_step());
            }
            // `0x6c1a74 = 0x5a` in the AI cars too (`effective_count`).
            self.player.in_settling = true;
            let mut fx = crate::ai_body::EffectSources::from_race(
                &self.path,
                &mut self.smoke,
            );
            for c in self.ai.iter_mut().filter(|c| c.body.is_some()) {
                settle_ai_car(
                    c,
                    &self.cfg,
                    &self.environment,
                    &self.player,
                    dat_6ea98c,
                    &mut fx,
                );
            }
            self.player.in_settling = false;
            // `RaceSimulateCars` always ranks (`0x47b08a`; in kind 8 without the radio), so the
            // positions exist before the first step.
            self.classify_with_radio();
        }
        // After the 61 steps: the probe cache and the race tyres of the AI.
        crate::ai_body::tires_after_settling(self);
        // `FUN_004235d0` `0x4241b8..0x424246`: with Pits Off, the `+0x2094` of every car of table
        // `0x4bd410`.
        if !self.player.race_options.pits_on {
            for c in self.ai.iter_mut() {
                c.car.engine_temp = crate::simulation::PITS_OFF_2094;
            }
        }
        // `0x423d01..0x423d4d`: in qualifying (9, 10 and 11) the tank starts half full.
        if matches!(dat_6ea98c, 9..=11) {
            self.player.c2090 = 0x80_0000;
        }
        // `FUN_004235d0` `0x424248..0x424298` (after the tyres): the maximum of retirements.
        self.withdrawals_4bd3ec = match self.session.dat_6ea98c {
            3 => self.smoke.rand_below.below(3) + 1,
            4 | 5 => self.smoke.rand_below.below(4) + 1,
            _ => 0,
        };
        self.withdrawals_4bd960 = 0;
    }

    /// Was the grid released?
    pub fn released_start(&self) -> bool {
        self.player.released_start
    }

    /// The race phase (counting / running / finished), the player's (for the HUD).
    pub fn phase(&self) -> RacePhase {
        self.player.phase()
    }

    /// One step of every car, the player and the N−1 AI ones, at the same rate.
    pub fn one_step(&mut self) {
        self.internal_step();
    }

    /// The pit loop of `RaceSimulateCars` (`0x47a73c..0x47a7a1`, before the drivers), for the
    /// player.
    fn player_pits_loop(&mut self) {
        let j = &mut self.player;
        // `DAT_006eac28 == 1` (the race options; `laps.cfg` is only synchronised in the step).
        let pits_on = j.race_options.pits_on;
        let in_16 = j.laps.region_16(j.world_position());
        if pits_on && in_16.is_none() {
            return;
        }
        let r = lm24_engine::pits::pits_loop(
            j.laps.progress.state_bits,
            j.car.no_recovery,
            pits_on,
            in_16.unwrap_or(false),
            true,
        );
        if r.bits != j.laps.progress.state_bits {
            println!(
                "pit: loop 0x47a73c -> +0x1ea0 {:#x} -> {:#x} (pits {}, region 16 {:?}, step {})",
                j.laps.progress.state_bits, r.bits, pits_on, in_16, self.steps
            );
        }
        j.laps.progress.state_bits = r.bits;
        if let Some(c) = self.player_driver.as_mut() {
            if let Some(l) = r.line {
                c.ai.line = l;
            }
            if r.dive_to_zero {
                c.ai.dive = 0;
            }
        }
    }

    /// The pit loop (`RaceSimulateCars` `0x47a73c..0x47a7a1`) for the opponents.
    fn ai_pits_loop(&mut self) {
        let pits_on = self.player.race_options.pits_on;
        for c in self.ai.iter_mut() {
            c.ai.bits_1ea0 = c.laps.progress.state_bits;
            let in_16 = c.laps.region_16(c.world_position());
            if pits_on && in_16.is_none() {
                continue;
            }
            let r = lm24_engine::pits::pits_loop(
                c.ai.bits_1ea0,
                c.car.no_recovery,
                pits_on,
                in_16.unwrap_or(false),
                false,
            );
            c.ai.bits_1ea0 = r.bits;
            c.laps.progress.state_bits = r.bits;
            if let Some(l) = r.line {
                c.ai.line = l;
            }
            if r.dive_to_zero {
                c.ai.dive = 0;
            }
        }
    }

    /// The fields of the player's pit stop (`+0x1eb0/1eb4/1eb8/1ec4…`), while the AI drives it.
    pub fn player_stop(&self) -> Option<&lm24_engine::pits::Stop> {
        self.player_driver.as_ref().map(|c| &c.ai.stop)
    }

    /// See [`Race::player_stop`].
    pub fn player_stop_mut(&mut self) -> Option<&mut lm24_engine::pits::Stop> {
        self.player_driver.as_mut().map(|c| &mut c.ai.stop)
    }

    /// The integration and `CarCollisions`: `position += speed` for every car that is not far away,
    /// then the collisions between cars, their damage, sparks and sound.
    fn collisions_between_cars(&mut self, use_driver: bool) {
        use lm24_data::car_collision as cc;
        let n = 1 + self.ai.len();
        if self.collisions.len() != n {
            self.collisions = (0..n)
                .map(|i| cc::CarInCollision::new(self.shadow_box_of(i).unwrap_or([0; 6])))
                .collect();
        }
        let has_box: Vec<bool> = (0..n).map(|i| self.shadow_box_of(i).is_some()).collect();
        // `FUN_0047bc20`: only with Pits On and Pro, or in session kinds 1 and 2.
        let (pits_on, pro) = (self.player.race_options.pits_on, self.player.race_options.pro);
        let damage_on = lm24_data::body_damage::damage_on(pits_on, pro, self.session.dat_6ea98c);
        // The car of each index, with the `+0x4ac` of its body.
        let player_4ac = self.player.car_4ac_body;
        let without_player = self.session_grid.without_player;
        let mut cars: Vec<(&mut CarState, i32, &mut bool)> = Vec::with_capacity(n);
        match self.player_driver.as_mut().filter(|_| use_driver) {
            Some(c) => {
                let k = c.body.as_ref().map_or(0, |k| k.c_4ac);
                cars.push((&mut c.car, k, &mut c.integrated_outside));
            }
            None => cars.push((&mut self.player.car, player_4ac, &mut self.player.integrated_outside)),
        }
        for c in self.ai.iter_mut() {
            let k = c.body.as_ref().map_or(0, |k| k.c_4ac);
            cars.push((&mut c.car, k, &mut c.integrated_outside));
        }
        // 1. The integration (`0x47aa02`).
        for (i, (car, _, integrated)) in cars.iter_mut().enumerate() {
            if without_player && i == 0 {
                continue;
            }
            if !car.far && !car.stopped {
                car.integrate_position();
            }
            **integrated = true;
        }
        // 2. O `CarCollisions` (`0x481d70`).
        for (i, (car, c4ac, _)) in cars.iter().enumerate() {
            let e = &mut self.collisions[i];
            e.pos = car.pos;
            e.prev = car.prev_pos;
            e.vel = car.vel;
            e.ang = car.ang_vel;
            e.m = car.orient;
            e.bias = car.bias;
            e.c4ac = *c4ac;
            e.c4b0 = car.field_4b0;
            e.c4b2 = car.field_4b2;
            // Without a body box the car stays out (like `+0x512`); without a player, index 0 is
            // not a car.
            e.far = car.far || !has_box[i] || (without_player && i == 0);
        }
        self.collision_step = self.collision_step.wrapping_add(1);
        let rel = cc::car_collisions(&mut self.collisions, self.collision_step);
        for (i, (car, _, _)) in cars.iter_mut().enumerate() {
            let e = &self.collisions[i];
            car.pos = e.pos;
            car.vel = e.vel;
            car.ang_vel = e.ang;
            car.field_4b0 = e.c4b0;
            car.field_4b2 = e.c4b2;
        }
        // The damage (`FUN_0047bc20`), in the original's order: the zones `body+0x1fc..` are
        // `CarState::damage_zones`.
        if damage_on {
            for d in &rel.damage {
                let box_ = self.collisions[d.car].box_;
                let car = &mut *cars[d.car].0;
                if let Some(left) = lm24_data::body_damage::apply_damage(
                    &mut car.damage_zones,
                    &mut car.start_pieces,
                    box_,
                    d.point,
                    d.force,
                ) {
                    self.shock_damage += 1;
                    if self.shock_damage <= 20 {
                        println!(
                            "damage: car {} force {} at point {:?} -> zones {:?}",
                            d.car, d.force, d.point, car.damage_zones
                        );
                    }
                    if left {
                        println!(
                            "damage: car {} broke parts {:#x} (zones {:?})",
                            d.car, car.start_pieces, car.damage_zones
                        );
                    }
                }
            }
        }
        for c in &rel.shocks {
            // `FUN_0047b820`: the sparks at the collision point, with the force of the impulse.
            let f = &mut self.smoke;
            f.lit_sparks += f.sparks.light(
                c.spark_point,
                c.spark_speed,
                c.impulse,
                &mut f.rng,
            ) as u64;
            self.shocks_between_cars += 1;
            if self.shocks_between_cars <= 20 {
                println!(
                    "collision between cars: {} against {} (step {}) | impulse {} | damage {} | sparks at {:?}",
                    c.p, c.q, self.steps, c.impulse, c.damage_intensity, c.spark_point
                );
                println!(
                    "  (the damage force must exceed 29 to dent; damage on in this mode: {damage_on})"
                );
            }
            self.touch_sound(c);
        }
    }

    /// The sound and the radio of a touch between cars (`FUN_0047ddd0` `0x481b90..0x481d1c`).
    fn touch_sound(&mut self, c: &lm24_data::car_collision::Shock) {
        use lm24_data::audio_effects as ae;
        let Some(cam) = self.camera_6fd418 else {
            return;
        };
        let pos_u = c.position_p.map(|v| v >> 6);
        let d = lm24_data::car_sim::vec_length(
            pos_u[0].wrapping_sub(cam[0]),
            pos_u[1].wrapping_sub(cam[1]),
            pos_u[2].wrapping_sub(cam[2]),
        );
        if d >= ae::TOUCH_SOUND_RANGE {
            return;
        }
        let (effect, radio) = ae::touch_sound_between_cars(c.relative_speed);
        let dat_4bc816_zero = !self.replay_4bc816;
        if let Some(r) = radio {
            if self.session.dat_6ea98c != 8
                && dat_4bc816_zero
                && (c.p == 0 || c.q == 0)
                && self.notice_9fe41c == 0
            {
                self.smoke.with_play_requests.push(r);
                self.notice_9fe41c = 0x96;
            }
        }
        if let Some(effect) = effect {
            let id_5b4 = match c.p {
                0 => car_sound_id(&self.car_name),
                i => self.ai.get(i - 1).map_or(0, |k| car_sound_id(&k.model)),
            };
            self.impact_sounds.push(ImpactSound {
                id_5b4,
                effect,
                position_u: pos_u,
            });
        }
    }

    /// The impacts of the cars with the track (`FUN_00474f60` `0x478a6c`/`0x478a9f`): each contact
    /// with a response gives damage, sparks and sound.
    ///
    /// In the race step each car handles its own right after its `CarDynamics`
    /// ([`Self::player_impacts`], [`Self::one_opponent_impacts`]); this loop (first the player, then
    /// the opponents in list order) only catches what is left.
    fn impacts_with_track(&mut self) {
        self.player_impacts();
        for i in 0..self.ai.len() {
            self.one_opponent_impacts(i);
        }
    }

    /// The player's impacts with the track ([`Self::impacts_with_track`]), with the camera's car.
    fn player_impacts(&mut self) {
        let o = self.player.race_options;
        let damage_on =
            lm24_data::body_damage::damage_on(o.pits_on, o.pro, self.session.dat_6ea98c);
        let j = &mut self.player;
        let material_sound = j.material_sound;
        let mut sounds = ImpactSounds {
            material_sound: &material_sound,
            id_5b4: car_sound_id(&self.car_name),
            requests: &mut self.impact_sounds,
            from_camera: true,
        };
        impacts_of_one_car(
            &mut j.car,
            &mut j.collision,
            damage_on,
            &mut self.smoke,
            &mut self.shock_damage,
            &mut sounds,
        );
    }

    /// The impacts with the track of opponent `ai[i]` ([`Self::impacts_with_track`]).
    fn one_opponent_impacts(&mut self, i: usize) {
        let o = self.player.race_options;
        let damage_on =
            lm24_data::body_damage::damage_on(o.pits_on, o.pro, self.session.dat_6ea98c);
        let material_sound = self.player.material_sound;
        let Some(c) = self.ai.get_mut(i) else {
            return;
        };
        let mut sounds = ImpactSounds {
            material_sound: &material_sound,
            id_5b4: car_sound_id(&c.model),
            requests: &mut self.impact_sounds,
            from_camera: false,
        };
        impacts_of_one_car(
            &mut c.car,
            &mut c.collision,
            damage_on,
            &mut self.smoke,
            &mut self.shock_damage,
            &mut sounds,
        );
    }

    /// The AI driver for the player's car as it is now (RETIRE, the pit lane and the resumed race).
    pub fn player_new_driver(&self) -> CarAi {
        let j = &self.player;
        let in_lane = j.laps.progress.meta_flag();
        let mut car = j.car.clone();
        car.driver = Driver::Ai;
        car.node = nearest_node(&self.path.nodes, car.pos) as i32;
        let mut c = CarAi::from_player(car, j);
        if let Some(cfg_ai) = self.cfg_ai.as_ref() {
            c.cfg = cfg_ai.clone();
        }
        // With the AI body (`CarUpdateBodyAi`) the tilt follows the track, as in the original.
        if c.body.is_none() {
            let f = lm24_data::car_sim::local_to_world(&c.car.orient, [0, 0, 4096]);
            c.car.orient = simulation::direction_orientation([f[0] as f32, f[2] as f32]);
            c.car.ang_vel = [0, c.car.ang_vel[1], 0];
        }
        println!(
            "AI drives the player: {} (node {}, step {}, AI body {})",
            if in_lane {
                "pit lane, +0x1ea0 & 0x40 -> AiDrive with +0x26b4 = 1"
            } else {
                "car+0x55c = DAT_004bc7fc"
            },
            c.car.node,
            self.steps,
            c.body.is_some()
        );
        c
    }

    /// The menu factors and the ranking of the previous step, for the end of `FUN_00435cc0`.
    fn pace(&self) -> ai::Pace {
        let t = &self.standings.table_4bd998;
        let distance = |place: usize| {
            let i = t.get(place).copied().flatten()?;
            Some(match self.table_car(i)? {
                0 => self.player.laps.progress.sim.total_distance,
                k => self.ai.get(k - 1)?.laps.progress.sim.total_distance,
            })
        };
        let gap = |l: usize| Some(distance(l)?.wrapping_sub(distance(l + 1)?));
        let player_place = self
            .standings
            .position_2558
            .get(self.player_index_in_table)
            .copied()
            .unwrap_or(i32::MAX);
        ai::Pace {
            factors: self.player.race_options.ai_factors,
            player_place,
            first_gap: gap(1),
            player_gap: usize::try_from(player_place)
                .ok()
                .filter(|&l| l < t.len())
                .and_then(gap),
            place: i32::MAX,
            reference: false,
        }
    }

    /// `CarDynamics` of the player driven by the AI, in its turn among the opponents' (creates the
    /// driver when needed).
    fn player_dynamics_by_ai(&mut self) {
        if self.player_driver.is_none() {
            self.player_driver = Some(Box::new(self.player_new_driver()));
        }
        // The integration already done by the collisions on the player's car goes with it to the
        // driver.
        let integrated = std::mem::take(&mut self.player.integrated_outside);
        let driver = self.player_driver.as_mut().expect("created above");
        if integrated {
            driver.integrated_outside = true;
        }
        // `CarDynamics`, with the repositioning of the marked cars at its end (`0x474a02`).
        ai_car_dynamics(
            driver,
            &self.cfg,
            self.environment.active_race,
            &self.player,
            &mut self.smoke.rand_below,
            true,
            None,
            None,
        );
        self.reposition_marked();
    }

    /// The driver of the player driven by the AI, after [`Self::player_dynamics_by_ai`] of the same
    /// step.
    fn player_driver_by_ai(&mut self) -> bool {
        // `+0x21cc >= 0`: for the player's car `local_30` is 1.
        self.environment.pace = ai::Pace { reference: true, ..self.pace() };
        // `0x47b3cb`: `DAT_006c1a74` goes down 1 per `RaceSimulateCars`, whoever drives.
        self.player.grid_fast_advance();
        if self.player.released_start {
            self.player.count = self.player.count.saturating_sub(1);
        }
        // The traffic (`AiSenseTrack`): the player is index `jt` of the table.
        let mut photos: Vec<_> = (0..self.n_in_table()).map(|i| self.car_in_traffic(i)).collect();
        let order = self.order_in_track.clone();
        let jt = self.player_index_in_table.min(self.ai.len());
        let without_traffic = self.without_traffic;
        let j = &self.player;
        let in_lane = j.laps.progress.meta_flag();
        let Some(driver) = self.player_driver.as_mut() else {
            return false;
        };
        // `RaceSimulateCars` `0x47ad55..0x47ad72`: in the pit lane (`+0x1ea0 & 0x40`) the player
        // runs `AiDrive`.
        driver.ai.pits_lane = in_lane;
        if in_lane {
            driver.ai.line = 1;
            driver.ai.previous_line = 0;
        }
        // The sensor reads and writes the car's `+0x1ea0` (`0x10`, `0x20`) and compares the node
        // with the one of box `+0x1ea4`.
        driver.ai.bits_1ea0 = j.laps.progress.state_bits;
        driver.ai.box_node = self.pits.box_node(driver.ai.box_1ea4);
        let wa_in_box = driver.ai.bits_1ea0 & lm24_engine::pits::IN_BOX != 0;
        if let Some(e) = photos.get_mut(jt) {
            e.pos = driver.car.pos;
            e.vel = driver.car.vel;
            e.orient = driver.car.orient;
            e.v262c = driver.car.ai_speed;
            e.node_540 = driver.car.node;
            e.step_1eb8 = driver.ai.stop.this_step;
        }
        let nodes = &self.path.nodes;
        let mut fx = crate::ai_body::EffectSources::from_race(&self.path, &mut self.smoke);
        let t = (!without_traffic && jt < photos.len())
            .then(|| order.index_544.get(jt).copied())
            .flatten()
            .map(|me| lm24_engine::traffic::Traffic {
                cars: &photos,
                list_4bc658: &order.list_4bc658,
                interval_4bc718: &order.interval_4bc718,
                own: jt,
                index_544: me,
            });
        let moved =
            ai_car_driver(driver, &self.cfg, nodes, &self.environment, &mut fx, t.as_ref(), None);
        // The commentator's line for a car pulling over (`0x42fdcf`).
        if driver.ai.touched_in_step {
            let f = stop_line(self.environment.race_session, self.withdrawals_4bd960);
            self.smoke.with_play_requests.extend(f);
        }
        self.player.laps.progress.state_bits = driver.ai.bits_1ea0;
        // `0x42e760`: on reaching the box, the car becomes its owner (`0x4bc82e[box] = +0x5b4`).
        if !wa_in_box && driver.ai.bits_1ea0 & lm24_engine::pits::IN_BOX != 0 {
            if let Some(d) = usize::try_from(driver.ai.box_1ea4)
                .ok()
                .and_then(|b| self.pits.owner.get_mut(b))
            {
                *d = simulation::model_number(&self.car_name).unwrap_or(0) as u8;
            }
            println!(
                "pit: the player reached box {} (node {}, heading {}, step {}) -> +0x1ea0 |= 0x20",
                driver.ai.box_1ea4, driver.car.node, driver.ai.stop.heading, self.steps
            );
        }
        moved
    }

    /// The body of the player driven by the AI: at table place 0, it is the last one.
    fn player_body_by_ai(&mut self, moved: bool) {
        let n_table = self.n_in_table() as i32;
        let Some(driver) = self.player_driver.as_mut() else {
            return;
        };
        let nodes = &self.path.nodes;
        // The player's list (`0`), lit in the body (P3).
        let mut fx = crate::ai_body::EffectSources::from_race_spawning(
            &self.path,
            &mut self.smoke,
            self.player.counter_fd860 as u32,
        );
        if moved {
            ai_car_body(driver, nodes, &self.player, self.session.dat_6ea98c, &mut fx, false);
        }
        // The effects of the body go to the player's list (`0`), like those of
        // `CarUpdateBodyPlayer`.
        self.player.step_events.append(&mut driver.step_events);
        // `CarUpdateBodyAi` `0x430760`: with `0x20` the body is only the script `CarSpinOut`
        // (`0x42bfe0`).
        if driver.ai.bits_1ea0 & lm24_engine::pits::IN_BOX != 0 {
            use lm24_engine::pits as bx;
            let other: Vec<bx::CarInLane> = self
                .ai
                .iter()
                .map(|o| bx::CarInLane {
                    pos: o.car.pos,
                    previous_pos: o.car.prev_pos,
                    far: o.car.far,
                    bits_1ea0: o.ai.bits_1ea0,
                    step_1eb8: o.ai.stop.this_step,
                })
                .collect();
            let e = bx::StopInput {
                ls: self.ls_pits,
                is_player: true,
                // In the lane `+0x55c` is still `PlayerDrive`; after END PRACTICE it is `AiDrive`.
                with_player_drive: !self.ai_drives_player,
                from_ai: false,
                mode_6ea98c: self.session.dat_6ea98c,
                count_6c1a74: self.player.effective_count(),
                finished_513: driver.car.race_done,
                pos: driver.car.pos,
                other: &other,
                // After END PRACTICE the player's `+0x55c` is `AiDrive` and the draw applies.
                withdrawal: bx::Withdrawal {
                    with_ai_drive: self.ai_drives_player,
                    given_4bd960: self.withdrawals_4bd960,
                    maximum_4bd3ec: self.withdrawals_4bd3ec,
                    d_4bdb20: self.player.race_length,
                    laps_4bd96c: self.player.laps.cfg.race_laps,
                    lap_6c1aa8: self.player.laps.cfg.track_length,
                    distance_264c: self.player.car.total_distance,
                    clock_4bcf64: self.player.laps.cfg.race_time_elapsed,
                    cars_6c235c: n_table,
                },
            };
            let before = driver.ai.stop.this_step;
            let s = bx::stop_step(
                &mut driver.ai.stop,
                driver.ai.bits_1ea0,
                &e,
                fx.rand_below,
                &self.player.trig,
            );
            // The script is the body (`0x430771`): what it writes in the AI body reaches the player
            // on return.
            crate::ai_body::stop_script(driver, &s, &self.player.laps.progress);
            driver.ai.bits_1ea0 = s.bits_1ea0;
            if s.far_512 {
                driver.car.far = true;
            }
            if let Ok(b) = usize::try_from(driver.ai.box_1ea4) {
                if s.free_owner {
                    if let Some(d) = self.pits.owner.get_mut(b) {
                        *d = bx::FREE;
                    }
                }
                if s.free_reserve {
                    if let Some(r) = self.pits.reserve.get_mut(b) {
                        *r = bx::FREE;
                    }
                }
            }
            if s.without_box {
                driver.ai.box_1ea4 = bx::WITHOUT_BOX;
            }
            if s.withdraw {
                self.withdrawals_4bd960 += 1;
                driver.car.quit = true;
            }
            if s.reduce_2094 {
                self.player.c2094 = bx::two_temperature_thirds(self.player.c2094);
            }
            // `0x42c06a..0x42c075`: with the player's `+0x55c` outside `PlayerDrive`
            // (`0x6c1b20 = 0x439410`; only when the AI drives it) `CarSpinOut` calls
            // `(*0x6c15d8)(car, 0)`, the pointer's only value (`CarsComp_BEGIN` `0x439363`:
            // `FUN_00435900`), as for the opponents. The player's fuel is `c2090`.
            if s.flame_6c15d8 {
                if let Some(body) = driver.body.as_mut() {
                    body.c_2090 = self.player.c2090;
                    let rng = &mut self.smoke.rng;
                    crate::ai_body::stop_435900(
                        body,
                        || {
                            use lm24_engine::particles::Random;
                            rng.rand_module(100)
                        },
                        self.player.dat_7062e0,
                        self.player.dat_706264,
                        i32::from(self.player.race_options.pits_on),
                        i32::from(self.player.race_options.pro),
                    );
                    self.player.c2090 = body.c_2090;
                }
                // `(*0x6c79c0)(car)` = `FUN_0047b490`: the repair.
                driver.car.damage_zones = [0; 12];
                driver.car.start_pieces = 0;
                driver.car.tyre_wear = 0;
            }
            if let Some(f) = s.line {
                // The player's `ComPlay` queue, played by the commentator.
                self.player.car_gate_hit_lines.push(f);
            }
            let p = &mut self.stop_requests;
            p.headlights_40d420 |= s.headlights_40d420;
            p.cut_6fd414 |= s.cut_6fd414;
            if s.window_4bd980.is_some() {
                p.window_4bd980 = s.window_4bd980;
            }
            // The pose with the new matrix.
            if !driver.wheels.is_empty() {
                let in_world = driver.in_world();
                let near = self.player.ground_near(driver.world_position(), CAR_GROUND_RADIUS);
                driver.pose = Some(self.player.wheel_pose(
                    &driver.wheels,
                    &in_world,
                    &near,
                    &driver.params,
                ));
            }
            if driver.ai.stop.this_step != before
                && matches!(
                    driver.ai.stop.this_step,
                    0x3b | bx::STOPPED_STEP
                        | bx::STEP_STARTS
                        | bx::WAIT_STEP_LANE
                        | bx::STEP_EXITS
                        | bx::END_STEP
                )
                || s.bits_1ea0 & bx::IN_BOX == 0
            {
                println!(
                    "pit: step 0x{:x} -> 0x{:x} (4ac {}, heading {}, 1eb0 {}, 1ec4 {}, 1eac {}, bits {:#x}, step {})",
                    before,
                    driver.ai.stop.this_step,
                    s.speed_4ac,
                    driver.ai.stop.heading,
                    driver.ai.stop.time,
                    driver.ai.stop.closed_menu,
                    driver.ai.stop.stopped,
                    s.bits_1ea0,
                    self.steps
                );
            }
        }
        let j = &mut self.player;
        if let Some(body) = &driver.body {
            crate::ai_body::return_to_player(body, j);
            // The `+0x24` of each wheel: the AI body wrote it on the wheels of the same car.
            j.wheel_block_24 = driver.wheel_blocks.map(|b| b[1]);
        }
        j.laps.progress.state_bits = driver.ai.bits_1ea0;
        j.car = driver.car.clone();
        // The solid faces (`RaceSimulateCars` `0x47ae98..0x47aec0`): `FUN_00483600` →
        // `FUN_00474f60`.
        if !j.car.far && !j.car.stopped {
            j.collide_with_solid();
            driver.car = j.car.clone();
        }
        j.pose = driver.pose.clone();
        // The wheel probes and the body probe ran in the driver's body (`ai_car_body`).
        j.wheel_contacts = driver.wheel_contacts;
        j.body_probe = driver.body_probe;
        j.shadow_photo = driver.shadow_photo.clone();
        j.body_cache = driver.body_cache;
        // `car+0x2778..0x2794` is a single cache: `PlayerDrive` resumes with what the AI left.
        j.cache_probes = driver.cache_probes;
        j.steps += 1;
        j.sync_lap_cfg();
        // The driver is the player's car with the AI body: the wheels are its own.
        let wheels = driver.body.as_ref().map(|_| {
            crate::simulation_step::wheels_in_track(
                &driver.cache_probes,
                &driver.wheel_blocks,
                &j.car.orient,
                j.car.pos,
            )
        });
        if !j.car.far {
            j.laps.step_sector_gate();
        }
        j.laps.dynamics_counters(&j.car);
        j.laps.step_with_wheels(j.world_position(), wheels, j.car.recovery);
        // The driver (the player's car with the AI body) is the one that runs `CarDynamics`.
        j.laps.counters_to_car(&mut j.car);
        j.laps.counters_to_car(&mut driver.car);
        if !j.car.far && !j.car.stopped {
            let c = j.count_before_dec();
            j.laps.clock_count_2540(c, j.car.finished);
        }
        j.car.lap = j.laps.lap();
        j.car.node = j.laps.progress.sim.node;
        j.car.lap_distance = j.laps.progress.sim.lap_distance;
        j.car.total_distance = j.laps.progress.sim.total_distance;
    }

    /// The `+0x2550` (the distance in the lap) of car `i` of the table.
    fn table_lap_2550(&self, i: usize) -> i32 {
        match self.table_car(i) {
            Some(k) if k >= 1 && k <= self.ai.len() => self.ai[k - 1].laps.progress.sim.lap_distance,
            _ => self.player.laps.progress.sim.lap_distance,
        }
    }

    /// What the signal flag reads ([`crate::sign_flag::FlagInput`]), with the player as the
    /// camera's car.
    pub fn flag_input(&self, pause: bool) -> crate::sign_flag::FlagInput {
        use crate::sign_flag::{FlagInput, Neighbor};
        let j = &self.player;
        let cfg = &j.laps.cfg;
        let n = self.n_in_table();
        let nodes = &self.path.nodes;
        let common = FlagInput {
            pause,
            count_6c1a74: j.effective_count(),
            kind_6ea98c: self.session.dat_6ea98c,
            formation_6c15c4: self.dat_6c15c4,
            go_4bcc30: self.dat_4bcc30,
            event_9fe40c: self.event_9fe40c,
            event_9fe408: self.event_9fe408,
            n_nodes: nodes.len() as i32,
            laps_4bd96c: cfg.race_laps,
            limit_4bdb20: cfg.race_time_limit,
            clock_4bcf64: cfg.race_time_elapsed,
            ..Default::default()
        };
        if self.without_player() {
            return common;
        }
        let o = &self.order_in_track;
        let neighbor = |in_track: usize, interval: usize| -> Option<Neighbor> {
            let k = self.table_car(*o.list_4bc658.get(in_track)?)?;
            let c = self.ai.get(k.checked_sub(1)?)?;
            (!c.laps.progress.meta_flag()).then(|| Neighbor {
                far_512: c.car.far,
                interval_4bc718: o.interval_4bc718.get(interval).copied().unwrap_or(1000),
                c4ac: c.body.as_ref().map_or(c.c4ac, |b| b.c_4ac),
                node_limit: usize::try_from(c.car.node)
                    .ok()
                    .and_then(|i| nodes.get(i))
                    .map_or(0, |node| node.speed),
                number_5b4: car_sound_id(&c.model) as i32,
                distance_264c: c.car.total_distance,
            })
        };
        let own = o.index_544.get(self.player_index_in_table.min(self.ai.len())).copied();
        let (front, behind) = match own.filter(|_| n > 1 && common.kind_6ea98c != 9) {
            Some(i) => {
                let before = (i + n - 1) % n;
                (neighbor((i + 1) % n, i), neighbor(before, before))
            }
            None => (None, None),
        };
        FlagInput {
            lap_2534: j.laps.progress.sim.lap,
            node_540: j.car.node,
            c4ac: j.car_4ac_body,
            number_5b4: self.player_nn(),
            distance_264c: j.car.total_distance,
            front,
            behind,
            ..common
        }
    }

    /// The end of the race (`CarGateHit` `0x47c9b9..0x47cb1e`), for each car that started a lap in
    /// this step: the lap limit, or the time limit in kind 5.
    pub fn car_race_end(&mut self) {
        use crate::step_session::{CarInEnd, EndContext};
        let cfg = self.player.laps.cfg;
        let mode = self.session.dat_6ea98c;
        let replay = self.replay_4bc816;
        let context = |reference: bool, v: &crate::laps::Laps| EndContext {
            reference,
            c253c: v.progress.lap_started,
            race_laps: cfg.race_laps,
            dat_4bdb20: cfg.race_time_limit,
            dat_4bcf64: cfg.race_time_elapsed,
            dat_4bc816_zero: !replay,
            dat_4bdb28: false,
            dat_4bdb2a: false,
            mode,
        };
        let car = |c: &CarState| CarInEnd {
            c512: c.far.into(),
            c513: c.race_done.into(),
            c514: c.quit.into(),
            ..Default::default()
        };
        let with_player = !self.without_player();
        for c in &mut self.ai {
            if c.laps.began_lap_in_step {
                let mut f = car(&c.car);
                self.session.race_end(
                    &context(false, &c.laps),
                    &mut f,
                    &mut [],
                );
                c.car.race_done = f.c513 != 0;
            }
        }
        if !with_player || !self.player.laps.began_lap_in_step {
            return;
        }
        let mut f = car(&self.player.car);
        let mut all: Vec<CarInEnd> = self.ai.iter().map(|c| car(&c.car)).collect();
        let frozen = self.session.frozen;
        let r = self.session.race_end(
            &context(true, &self.player.laps),
            &mut f,
            &mut all,
        );
        // This `9fe42c` follows `finished_race`, not the end block of `CarDynamics`.
        self.session.frozen = frozen;
        if !r.acionado {
            return;
        }
        for (c, f) in self.ai.iter_mut().zip(&all) {
            c.car.race_done = f.c513 != 0;
        }
        self.player.car.race_done = true;
        if let Some(c) = self.player_driver.as_mut() {
            c.car.race_done = true;
            c.ai.line = f.c26b4; // `+0x26b4 = 0`
        }
        self.ai_drives_player |= f.arrival_controller;
        self.session.dat_9fd6d4 = 0;
        if !self.finished_race {
            println!(
                "end of the race: kind {mode}, lap {} of {}, time {} of {}, position {}",
                self.player.laps.progress.lap_started,
                cfg.race_laps,
                cfg.race_time_elapsed,
                cfg.race_time_limit,
                self.player_position()
            );
        }
        self.finished_race = true;
    }

    /// The end of the formation lap (`CarGateHit` `0x47c772..0x47c7fe`): on the player's first
    /// started lap the flag drops and the "GO" appears.
    fn formation_lap_end(&mut self) {
        if self.dat_6c15c4 && self.player.laps.began_lap_in_step {
            self.dat_6c15c4 = false;
            self.ai_drives_player = false;
            self.dat_4bcc30 = 0x1e;
            self.smoke.with_play_requests.push(0x65);
            println!("formation lap: ended at step {}", self.steps);
        }
    }

    /// The wrong-way notice (the first part of `FUN_00474b90`, only with a player): flag
    /// `DAT_004bd98c`.
    fn wrong_way_notice(&mut self) {
        let car = &self.player.car;
        let Some(to_opposite) = self.path.node_track.as_ref().and_then(|p| {
            crate::wrong_way::to_opposite(p, car.pos, &car.orient, car.node)
        }) else {
            return;
        };
        if to_opposite && !self.wrong_way_4bd98c {
            self.smoke
                .with_play_requests
                .push(crate::wrong_way::WRONG_WAY_LINE);
        }
        self.wrong_way_4bd98c = to_opposite;
    }

    /// `FUN_00474b90(0)` ([`crate::demo_camera::OrderInTrack::run_step`]), with the
    /// `DAT_006c1a74` from before the `DEC`.
    fn order_step_in_track(&mut self) {
        let n = self.n_in_table();
        let laps: Vec<i32> = (0..n).map(|i| self.table_lap_2550(i)).collect();
        let length = self.path.node_track.as_ref().map_or(0, |p| p.length_1aa8);
        self.order_in_track.run_step(
            self.player.count_before_dec(),
            self.session.dat_6ea98c,
            &self.standings.table_4bd998,
            &laps,
            length,
        );
    }

    /// What the demonstration camera reads from each car of the table (`DAT_004bd410`).
    pub fn camera_cars(&self) -> Vec<crate::demo_camera::CameraCar> {
        (0..self.n_in_table())
            .map(|i| {
                let (car, laps, ai, fields) = match self.table_car(i) {
                    Some(k) if k >= 1 && k <= self.ai.len() => {
                        let c = &self.ai[k - 1];
                        let fields = c.pieces.as_ref().map_or(self.player_fields, |p| p.fields_2048);
                        (&c.car, &c.laps, Some(&c.ai), fields)
                    }
                    _ => (&self.player.car, &self.player.laps, None, self.player_fields),
                };
                crate::demo_camera::CameraCar {
                    pos: car.pos,
                    vel: car.vel,
                    orient: car.orient,
                    ai_speed: car.ai_speed,
                    lap_2534: laps.progress.sim.lap,
                    finished_25e5: car.finished,
                    lost_2670: ai.is_some_and(|e| e.lost_line),
                    fields_2048: fields,
                }
            })
            .collect()
    }

    /// Car `i` of the table in the world (`E`).
    pub fn table_world_position(&self, i: usize) -> [f32; 3] {
        match self.table_car(i) {
            Some(k) if k >= 1 && k <= self.ai.len() => self.ai[k - 1].world_position(),
            _ => self.player.world_position(),
        }
    }

    /// The player's step with the generators of the race: `RandModulo` ([`RaceSmoke::rng`],
    /// `0x6f239c`) and `RandBelow` (`0x6f23a0`).
    pub fn with_generators_in_player(&mut self, f: impl FnOnce(&mut simulation::RaceState)) {
        self.player.rng_6f239c = self.smoke.rng;
        self.player.rng_6f23a0 = Generator::with_state(self.smoke.rand_below.state());
        f(&mut self.player);
        self.smoke.rng = self.player.rng_6f239c;
        self.smoke.rand_below = Draw::from_state(self.player.rng_6f23a0.state);
    }

    /// The force feedback of the step (`0x47b382..0x47b3b9`, after all the physics), when it
    /// applies.
    pub fn ffb_step(&mut self) {
        let c = crate::simulation_step::FfbConditions {
            replay: self.replay_4bc816,
            kind: self.kind_raw_session,
            on: self.ffb_on,
            opening_24h: self.dat_6c15c4,
            end: self.session.frame_end,
        };
        if c.feed() && !self.without_player() {
            let mut f = None;
            self.with_generators_in_player(|j| f = Some(j.steering_wheel_forces()));
            self.steering_wheel_forces = f;
        }
    }

    /// There is no player car (`DAT_004bd988 == 0`, kind 8; [`SessionGrid::without_player`]).
    pub fn without_player(&self) -> bool {
        self.session_grid.without_player
    }

    /// `DemoCamera` owns the view: without a player (the demo), in the replay, or with the car of
    /// the debug camera ([`Self::debug_tv_camera`]).
    pub fn demo_camera_active(&self) -> bool {
        self.without_player() || self.replay_4bc816 || self.debug_tv_camera.is_some()
    }

    /// **Debug:** moves the camera car to the next (`step` = 1) or the previous (−1) of the table;
    /// from the player's camera it starts at the player. Returns the chosen index.
    pub fn switch_camera_car(&mut self, step: i32) -> usize {
        let n = self.n_in_table().max(1) as i32;
        let current = self.debug_tv_camera.unwrap_or(self.player_index_in_table) as i32;
        let new = (current + step).rem_euclid(n) as usize;
        self.debug_tv_camera = Some(new);
        new
    }

    /// How many cars table `DAT_004bd410` has (`DAT_006c235c`): the AI ones and, if any, the
    /// player's.
    pub fn n_in_table(&self) -> usize {
        self.ai.len() + usize::from(!self.without_player())
    }

    /// The car at index `i` of the car table (`DAT_004bd410`): `0` = the player, `k + 1` = opponent
    /// `ai[k]`.
    pub fn table_car(&self, i: usize) -> Option<usize> {
        if self.without_player() {
            return (i < self.ai.len()).then_some(i + 1);
        }
        let j = self.player_index_in_table.min(self.ai.len());
        match i.cmp(&j) {
            std::cmp::Ordering::Less => Some(i + 1),
            std::cmp::Ordering::Equal => Some(0),
            std::cmp::Ordering::Greater => (i <= self.ai.len()).then_some(i),
        }
    }

    /// The `CarState` of car `k` of [`Self::table_car`] (`0` = the player; when driven by the AI,
    /// its driver's).
    fn index_car(&self, k: usize) -> Option<&CarState> {
        if k == 0 {
            match (self.by_ai_in_step, self.player_driver.as_deref()) {
                (true, Some(c)) => Some(&c.car),
                _ => Some(&self.player.car),
            }
        } else {
            self.ai.get(k - 1).map(|c| &c.car)
        }
    }

    fn index_car_mut(&mut self, k: usize) -> Option<&mut CarState> {
        if k == 0 {
            match (self.by_ai_in_step, self.player_driver.as_deref_mut()) {
                (true, Some(c)) => Some(&mut c.car),
                _ => Some(&mut self.player.car),
            }
        } else {
            self.ai.get_mut(k - 1).map(|c| &mut c.car)
        }
    }

    /// The repositioning loop at the end of each car's `CarDynamics` (`0x4749f0..0x474a39`), in
    /// table order.
    pub(crate) fn reposition_marked(&mut self) {
        for i in 0..self.n_in_table() {
            let Some(k) = self.table_car(i) else {
                continue;
            };
            if self.index_car(k).is_some_and(|c| c.recovery) {
                self.reposition(k);
            }
        }
    }

    /// `0x4205c0` on car `k` ([`Self::table_car`]):
    ///
    /// 1. The first time (`+0x25e6 == 0`), with the nodes of the `.trk`, puts the car on a free
    ///   node.
    /// 2. Afterwards it waits until no other car is near and then releases it.
    fn reposition(&mut self, k: usize) {
        let Some(car) = self.index_car(k) else {
            return;
        };
        let (recovery_done, node, c21cc) = (car.recovery_done, car.node, car.c21cc());
        let driver = k == 0 && self.by_ai_in_step && self.player_driver.is_some();
        if !recovery_done {
            if let Some(t) = self.path.table.as_ref().filter(|t| !t.nodes.is_empty()) {
                let n = t.nodes.len() as i32;
                let flags = t.runtime_flags();
                let path_node = repositioner::next_node(node.rem_euclid(n), n, |i| {
                    flags.get(i as usize) == Some(&2)
                });
                // `D = [[car+0x554]+8]`: the `bounds` of the model mesh (`+0xcc`, `+0xce`).
                let bounds = match k {
                    0 => self.smoke.mesh_bounds,
                    _ => self.ai[k - 1].pieces.as_ref().map(|p| p.car.mesh.bounds),
                };
                let height = bounds.map_or(0, |b| repositioner::model_height(b[2], b[3]));
                let mut pos = [0i32; 3];
                let mut angle = 0i16;
                for weights in repositioner::call_weights(c21cc) {
                    if let Some(l) = lm24_engine::grid::place_in_node(t, path_node as usize, weights) {
                        pos = l.pos_raw;
                        pos[1] = pos[1].wrapping_add(height);
                        angle = l.angle;
                    }
                    pos[0] = pos[0].wrapping_add(self.smoke.rand_below.below(0x80));
                    pos[2] = pos[2].wrapping_add(self.smoke.rand_below.below(0x80));
                }
                let orient = repositioner::node_orientation(angle);
                if k == 0 {
                    self.player.restore_by_repositioner(pos, orient);
                    self.player.laps.progress.sim.node = path_node;
                    if driver {
                        let c = self.player_driver.as_deref_mut().expect("checked above");
                        crate::ai_body::restore_by_repositioner(c, pos, orient, true);
                        c.laps.progress.sim.node = path_node;
                    }
                } else {
                    let c = &mut self.ai[k - 1];
                    crate::ai_body::restore_by_repositioner(c, pos, orient, false);
                    c.laps.progress.sim.node = path_node;
                }
                // The plane cache (`+0xf2..`, `+0x2b4..`, `+0x394..`), `+0x508 = 5`, `+0x510 = 0`.
                if let Some(cc) = self.collisions.get_mut(k) {
                    cc.planes = [Default::default(); lm24_data::car_collision::PLANES_PER_CAR];
                    cc.c508 = 5;
                    cc.c510 = false;
                }
                if let Some(car) = self.index_car_mut(k) {
                    car.node = path_node;
                    car.recovery_done = true;
                }
            }
        }
        // `0x420834..0x420931`: `+0x25dc` and the release.
        let Some(car) = self.index_car_mut(k) else {
            return;
        };
        car.resched_timer = car.resched_timer.wrapping_add(1);
        let (counter, pos) = (car.resched_timer, car.pos);
        if counter <= 0x1d {
            return;
        }
        let other: Vec<repositioner::OtherCar> = (0..self.n_in_table())
            .filter_map(|i| self.table_car(i))
            .filter_map(|o| {
                let c = self.index_car(o)?;
                let v253c = match o {
                    0 => self.player.laps.progress.lap_started,
                    _ => self.ai[o - 1].laps.progress.lap_started,
                };
                Some(repositioner::OtherCar {
                    pos: c.pos,
                    free: !c.recovery && !c.finished && !c.far && !c.stopped,
                    v253c,
                })
            })
            .collect();
        let limit = self.session_grid.race_20e44;
        if !repositioner::proximity_test(counter, pos, limit, &other) {
            if let Some(car) = self.index_car_mut(k) {
                car.recovery = false;
            }
        }
    }

    /// The fastest lap of the race among all cars in this step
    /// ([`crate::step_session::StepSession`]).
    fn lap_more_race_fast(&mut self) {
        let n = self.n_in_table();
        for i in (0..n).rev() {
            let v = match self.table_car(i) {
                Some(0) | None => &self.player.laps,
                Some(k) => match self.ai.get(k - 1) {
                    Some(c) => &c.laps,
                    None => continue,
                },
            };
            if v.began_lap_in_step {
                let (t, lap) = (v.progress.last_lap, v.progress.sim.lap);
                self.session.lap_more_fast(t, lap, i as i32);
            }
        }
        // `DAT_004bc81e` (`0x47c964`): the player started lap `4bd96c` of a race with more than
        // one.
        let v = &self.player.laps;
        if !self.without_player()
            && v.began_lap_in_step
            && v.cfg.race_laps > 1
            && v.progress.lap_started == v.cfg.race_laps
        {
            self.session.counter_4bc81e += 1;
        }
        // `DAT_004bcc40` (`CarGateHit`): only the camera's car with the human controller.
        if let (Some(t), false) =
            (self.player.laps.closed_lap_in_step, self.ai_drives_player || self.without_player())
        {
            let m = &mut self.session.player_best_lap;
            *m = Some(m.map_or(t, |a| a.min(t)));
        }
    }

    /// What the 24 Hours overlay (`FUN_0041a510`) reads from each car, by index of table
    /// `DAT_004bd410`.
    pub fn overlay_cars(&self) -> Vec<crate::overlay_24h::OverlayCar> {
        (0..self.n_in_table())
            .map(|i| {
                let (v, car) = match self.table_car(i) {
                    Some(k) if k >= 1 && k <= self.ai.len() => (&self.ai[k - 1].laps, &self.ai[k - 1].car),
                    _ => (&self.player.laps, &self.player.car),
                };
                crate::overlay_24h::OverlayCar {
                    sector_9fe438: v.sector_9fe438.gate as i32,
                    time_9fe43c: v.sector_9fe438.last,
                    lap_2534: v.progress.sim.lap,
                    position_2558: self.standings.position_2558.get(i).copied().unwrap_or(0x7fff_ffff),
                    nn_5b4: self.table_number_5b4(i) as i32,
                    far_512: car.far,
                    race_done_513: car.race_done,
                    quit_514: car.quit,
                    distance_264c: car.total_distance,
                    in_lane_1ea0: v.progress.meta_flag(),
                }
            })
            .collect()
    }

    /// The `+0x2558` of opponent `ai[k]` (its table index skips the player's).
    pub fn opponent_position(&self, k: usize) -> i32 {
        let j = self.player_index_in_table.min(self.ai.len());
        let i = if self.without_player() || k < j { k } else { k + 1 };
        self.standings.position_2558.get(i).copied().unwrap_or(0x7fff_ffff)
    }

    /// `DAT_004bd99c[k]` = `DAT_004bd998[k + 1]`: the car (number in the race, `0` = player, `j +
    /// 1` = `ai[j]`).
    pub fn list_4bd99c_car(&self, k: usize) -> Option<usize> {
        let i = self.standings.table_4bd998.get(k + 1).copied().flatten()?;
        self.table_car(i)
    }

    /// The `+0x2558` and the `+0x5b4` of car `k` of list `0x4bd99c` (the one of the opening).
    pub fn position_is_list_nn(&self, k: usize) -> Option<(i32, i32)> {
        let ci = self.list_4bd99c_car(k)?;
        if ci == 0 {
            return Some((self.player_position(), self.player_nn()));
        }
        let c = self.ai.get(ci - 1)?;
        Some((self.opponent_position(ci - 1), car_sound_id(&c.model) as i32))
    }

    /// The cars of the grid list (`FUN_0040be20`): table `DAT_004bd99c`, with `+0x2558` and
    /// `+0x5b4`.
    pub fn grid_list_cars(&self) -> Vec<Option<crate::screen_9_11::GridCar>> {
        (0..self.n_in_table())
            .map(|k| {
                let (position, nn) = self.position_is_list_nn(k)?;
                let laps = match self.list_4bd99c_car(k)? {
                    0 => &self.player.laps,
                    ci => &self.ai.get(ci - 1)?.laps,
                };
                Some(crate::screen_9_11::GridCar {
                    position,
                    nn,
                    best: laps.progress.best_lap,
                })
            })
            .collect()
    }

    /// The `car+0x5b4` of car `i` of the table (the `nn` of `LMCARnn`, as in [`Race::classify`]).
    pub fn table_number_5b4(&self, i: usize) -> usize {
        match self.table_car(i) {
            Some(k) if k >= 1 && k <= self.ai.len() => car_sound_id(&self.ai[k - 1].model),
            _ => car_sound_id(&self.car_name),
        }
    }

    /// `FUN_0040e920` (called once by `FUN_0041d1e0`, with the caller's `DAT_004a9694`): stores the
    /// finishing position of each car.
    pub fn fix_arrival(&mut self, abandoned: bool) {
        let n = self.n_in_table();
        if matches!(self.session.dat_6ea98c, 9..=11) {
            self.player.car.far = false;
            for c in &mut self.ai {
                c.car.far = false;
            }
            self.classify();
            for k in 0..n {
                let Some(Some(i)) = self.standings.table_4bd998.get(k + 1).copied() else {
                    continue;
                };
                let number = self.table_number_5b4(i) as u32;
                self.arrival.write((n - k) as i32, number);
            }
        } else {
            if abandoned {
                self.player.car.finished = true;
            }
            self.classify();
        }
        // `0x40ea46`: `DAT_004bda5c[k] = DAT_004bd99c[k]`, `k` = `0..0x30`.
        for k in 0..ARRIVAL_PLACES {
            self.arrival.frozen_table_4bda5c[k] =
                self.standings.table_4bd998.get(k + 1).copied().flatten();
        }
        for i in 0..n {
            let number = self.table_number_5b4(i);
            let p = self.standings.position_2558.get(i).copied().unwrap_or(0x7fff_ffff);
            if let Some(e) = self.arrival.position_per_number_4a94f4.get_mut(number) {
                *e = p;
            }
        }
    }

    /// The finishing order that `FUN_004521d0` writes on exit (option 3 of the engine screen, the
    /// end by time…).
    pub fn write_arrival_order(&mut self) {
        for i in 0..self.n_in_table() {
            let number = self.table_number_5b4(i);
            let p = self.arrival.position_per_number_4a94f4.get(number).copied().unwrap_or(0);
            self.arrival.write(p, number as u32);
        }
    }

    /// **`FUN_00425ad0`** (called by every mode variant, `0x425c93`..`0x4277b3`): for each car `i`
    /// of the table, `+0x2144` = the `k` where `DAT_006eacf8[k] == DAT_006eac38[i]` (the car
    /// number); the last matching `k` wins, and with none the slot stays as it was (the `-1` of
    /// `0x472620`/`0x451b63` matches no car). The end of qualifying ([`Race::fix_arrival`], branch
    /// 9/10/11) writes the reversed ranking there, so the race that follows (11->5, 10->4, 9->3)
    /// starts in the order of the times. Returns whether any slot changed.
    pub fn slots_of_425ad0(&mut self) -> bool {
        // With nothing written by the engine the list is the front end's, where the slots already
        // came from; the test grid (no player slot) has no list.
        if self.arrival.order_6eacf8.iter().all(Option::is_none)
            || (self.session_grid.player_slot.is_none() && !self.without_player())
        {
            return false;
        }
        let n = self.n_in_table();
        let numbers: Vec<u32> = (0..n).map(|i| self.table_number_5b4(i) as u32).collect();
        let slot_of = |c: &Self, i: usize| -> Option<i32> {
            match c.table_car(i)? {
                0 => c.session_grid.player_slot,
                k => c.session_grid.ai.get(k - 1).map(|&(_, s)| s),
            }
        };
        if self.arrival.frontend_order.is_none() {
            let mut f = vec![None; n.max(ARRIVAL_PLACES)];
            for (i, &number) in numbers.iter().enumerate() {
                if let Some(e) = slot_of(self, i)
                    .and_then(|s| usize::try_from(s).ok())
                    .and_then(|s| f.get_mut(s))
                {
                    *e = Some(number);
                }
            }
            self.arrival.frontend_order = Some(f);
        }
        let frontend = self.arrival.frontend_order.clone().unwrap_or_default();
        let order: Vec<Option<u32>> = (0..n)
            .map(|k| {
                self.arrival.order_6eacf8.get(k).copied().flatten()
                    .or_else(|| frontend.get(k).copied().flatten())
            })
            .collect();
        let mut changed = false;
        for (i, &number) in numbers.iter().enumerate() {
            let Some(k) = order.iter().rposition(|&e| e == Some(number)) else {
                continue;
            };
            let k = k as i32;
            if slot_of(self, i) == Some(k) {
                continue;
            }
            changed = true;
            match self.table_car(i) {
                Some(0) => {
                    self.session_grid.player_slot = Some(k);
                    self.player_2144_slot = k;
                }
                Some(c) => {
                    if let Some(e) = self.session_grid.ai.get_mut(c - 1) {
                        e.1 = k;
                    }
                }
                None => {}
            }
        }
        if changed {
            println!(
                "grid: FUN_00425ad0 redoes the slots from list 6eacf8 - player in slot {:?} (position {})",
                self.session_grid.player_slot,
                n as i32 - self.player_2144_slot
            );
        }
        changed
    }

    /// The change of session kind (`DAT_006ea98c`): `RaceFrame` on leaving the engine screen
    /// (`0x450d09..`), from qualifying to the race. The restart runs the new kind's variant with
    /// its spacing: the starting places are redone here; the slots are redone by the restart from
    /// list `6eacf8` ([`Race::slots_of_425ad0`]).
    pub fn change_session_kind(&mut self, kind: i32) {
        self.session.dat_6ea98c = kind;
        self.kind_raw_session = kind;
        // The `DAT_004bdb20` of the new kind, with the ramp of `FUN_00455320`.
        self.player.race_length = self.length_4bdb20(kind);
        self.player.set_severity_ramp(
            crate::race_constants::race_constants(self.player.race_length, false)
                .d_6fb77c,
        );
        // The `DAT_004bd96c` of the variant of the new kind.
        let laps = self.variant_laps();
        self.player.laps.cfg.race_laps = laps;
        for c in &mut self.ai {
            c.laps.cfg.race_laps = laps;
        }
        let length = self.path.node_track.as_ref().map_or(0, |p| p.length_1aa8);
        let g = &self.session_grid;
        let Some(e) = u8::try_from(kind)
            .ok()
            .and_then(|t| GridSpacing::from_session(t, g.n, length))
        else {
            return;
        };
        self.session_grid.session_kind = kind;
        self.session_grid.spacing = e;
        self.redo_grid_places();
    }

    /// The `DAT_004bd96c` of the variant: in 9/10/11 (`FUN_00426240/4264c0/4267c0`) it is
    /// `DAT_006eadfc`; in the others, the race laps.
    pub fn variant_laps(&self) -> i32 {
        match self.kind_raw_session {
            9..=11 => self.session_grid.laps_20e48 as i32,
            1..=5 => self.session_grid.race_20e44,
            8 => 999,
            _ => self.duration_laps.min(999),
        }
    }

    /// The starting places (`initial_position`/`initial_direction`) of all cars with
    /// [`Race::session_grid`].
    fn redo_grid_places(&mut self) {
        let g = &self.session_grid;
        let Some((point, direction)) =
            g.player_slot.and_then(|s| Self::slot_start(&self.path, g, s))
        else {
            return;
        };
        if self.mesh_starts.is_none() {
            self.mesh_starts = Some(self.start_positions());
        }
        let height = self.grid_height;
        let ground = &self.player.ground;
        let y = simulation::road_height_in_ground(ground, point[0], point[2])
            .map(|y| y + height)
            .unwrap_or(point[1] + height);
        self.player.initial_position = [point[0], y, point[2]];
        self.player.initial_direction = direction;
        for (c, &(_, slot)) in self.ai.iter_mut().zip(g.ai.iter()) {
            let height = c.pieces.as_ref().map_or(height, |p| p.height);
            if let Some((p, d)) = ai_place_in_slot(&self.path, g, slot, point[1], height) {
                c.initial_position = settle_in_ground(ground, p, height);
                c.initial_direction = d;
            }
        }
    }

    /// The player's `+0x2558` (`DAT_004bd988+0x2558`): the race position, 1 = first.
    pub fn player_position(&self) -> i32 {
        let j = self.player_index_in_table.min(self.ai.len());
        self.standings.position_2558.get(j).copied().unwrap_or(0x7fff_ffff)
    }

    /// The highlighted car of the HUD strip (`FUN_0041bdc0`): `c = DAT_004bd998[J+0x2558]`.
    pub fn car_in_highlight(&self) -> crate::race_hud::CarInHighlight {
        let j = self.player_position();
        let place = usize::try_from(j).ok();
        // `+0x5b4` = the `nn` of `LMCARnn` (the same that the ranking reads, `classify`).
        let nn = |i: usize| match self.table_car(i) {
            Some(k) if k > 0 => self.ai.get(k - 1).map_or(0, |c| car_sound_id(&c.model)),
            _ => car_sound_id(&self.car_name),
        } as i32;
        // `+0x207c` = the last lap time of that car (`CarGateHit` `0x47c760`).
        let last = |i: usize| match self.table_car(i) {
            Some(k) if k > 0 => self.ai.get(k - 1).map_or(0, |c| c.laps.progress.last_lap),
            _ => self.player.laps.progress.last_lap,
        };
        match place.and_then(|l| self.standings.table_4bd998.get(l).copied().flatten()) {
            Some(i) => crate::race_hud::CarInHighlight {
                is_player: self.table_car(i) == Some(0),
                position_2558: self.standings.position_2558.get(i).copied().unwrap_or(j),
                icon_5b4: nn(i),
                time_207c: last(i),
            },
            None => crate::race_hud::CarInHighlight {
                icon_5b4: car_sound_id(&self.car_name) as i32,
                time_207c: self.player.laps.progress.last_lap,
                ..crate::race_hud::CarInHighlight::player(j)
            },
        }
    }

    /// The player's `J+0x5b4`: the `nn` of its `LMCARnn` (the strip icon, `FUN_004133e0`).
    pub fn player_nn(&self) -> i32 {
        car_sound_id(&self.car_name) as i32
    }

    /// The ranking (`FUN_00479780`, called in `RaceSimulateCars` `0x47b08a`, after the cars and the
    /// end block).
    fn classify(&mut self) {
        let n = self.n_in_table();
        if self.standings.position_2558.len() != n {
            self.standings = Standings::new(n);
        }
        let mut cars: Vec<ai_sense::CarInStandings> = (0..n)
            .map(|i| {
                let (car, laps, number) = match self.table_car(i) {
                    Some(0) | None => (
                        &self.player.car,
                        &self.player.laps,
                        car_sound_id(&self.car_name),
                    ),
                    Some(k) => {
                        let c = &self.ai[k - 1];
                        (&c.car, &c.laps, car_sound_id(&c.model))
                    }
                };
                ai_sense::CarInStandings {
                    total_264c: laps.progress.sim.total_distance,
                    lap_2550: laps.progress.sim.lap_distance,
                    number_5b4: number as i32,
                    counter_24f0: laps.progress.best_lap,
                    far_512: car.far,
                    finished_513: car.race_done,
                    c514: car.quit,
                    c25e5: car.finished,
                    position_2558: self.standings.position_2558[i],
                    position_255c: self.standings.position_255c[i],
                }
            })
            .collect();
        let Some(table) =
            ai_sense::standings_479780(&mut cars, self.session.dat_6ea98c, self.path.from_trk)
        else {
            return;
        };
        for (i, c) in cars.iter().enumerate() {
            self.standings.position_2558[i] = c.position_2558;
            self.standings.position_255c[i] = c.position_255c;
        }
        self.standings.table_4bd998 = table;
    }

    /// The player's inputs of the position radio (`DAT_004bd988`).
    fn radio_context(&self) -> crate::simulation_step::RadioContext {
        let j = &self.player;
        crate::simulation_step::RadioContext {
            kind: self.kind_raw_session,
            end_4bc816: self.replay_4bc816,
            in_lane_1ea0: j.laps.progress.meta_flag(),
            dat_6c15c4: self.dat_6c15c4,
            withdrew_514: j.car.quit,
            // The original reads `DAT_006c1a74` before the `DEC` at the end of the step
            // (`0x47b3cb`); this port already lowered it.
            count_6c1a74: j.effective_count().saturating_add(1),
            began_lap_253c: j.laps.progress.lap_started,
            race_4bd96c_laps: j.laps.cfg.race_laps,
        }
    }

    /// The ranking with the position radio (`RaceSimulateCars` `0x47b056..0x47b35d`): stores the
    /// previous `+0x2558` and compares it with the new one.
    fn classify_with_radio(&mut self) {
        // `0x47b056..0x47b068` and `0x47b08f..0x47b0a4`: in kind 8 and in the replay only the
        // ranking (`0x479780`) runs.
        if self.session.dat_6ea98c == 8 || self.replay_4bc816 {
            self.classify();
            return;
        }
        let c = self.radio_context();
        let before = self.player_position();
        crate::simulation_step::before_standings(&mut self.radio, &c, before);
        self.classify();
        let after = self.player_position();
        if let Some(f) = crate::simulation_step::position_radio(&mut self.radio, &c, after) {
            self.player.car_gate_hit_lines.push(f);
        }
    }

    /// The telemetry sample of this `RaceSimulateCars` ([`lm24_engine::telemetry`]), before the
    /// integration.
    fn save_telemetry(&mut self) {
        let car = &self.player.car;
        if self.session_grid.test_car_20c78 {
            let c4ac = match &self.player_driver {
                Some(c) => c.c4ac,
                None => self.player.car_4ac_body,
            };
            let c = lm24_engine::telemetry::CarInTelemetry {
                speed: car.vel,
                previous_speed: self.player_previous_speed,
                c4ac,
                node: car.node,
            };
            self.telemetry.save(&c, self.collision_step);
        }
        if !car.far && !car.stopped {
            self.player_previous_speed = car.vel;
        }
    }

    /// The step without a player car (kind 8): `RaceSimulateCars` with only AI cars in the table.
    fn ai_dynamicses(&mut self, which: std::ops::Range<usize>) {
        let pits_on = self.player.race_options.pits_on;
        self.environment.active_race = pits_on;
        let n = self.n_in_table();
        // The "far" test of `CarDynamics` (`0x474078..0x4740cc`): against car `DAT_004bd988` or, in
        // kind 8, the camera's car.
        let far_target = if self.player.dat_6ea98c == 8 {
            self.camera_6fd418.map(|u| u.map(|v| v << 6))
        } else {
            Some(self.player.car.pos)
        };
        // The engine failure (`0x473f65`): `0x4bd960` goes from car to car.
        let mut breakdown = lm24_engine::pits::Withdrawal {
            with_ai_drive: true,
            given_4bd960: self.withdrawals_4bd960,
            maximum_4bd3ec: self.withdrawals_4bd3ec,
            d_4bdb20: self.player.race_length,
            clock_4bcf64: self.player.laps.cfg.race_time_elapsed,
            cars_6c235c: n as i32,
            ..Default::default()
        };
        for i in which.rev() {
            if self.ai[i].car.far {
                continue;
            }
            let c = &mut self.ai[i];
            breakdown.laps_4bd96c = c.laps.cfg.race_laps;
            breakdown.lap_6c1aa8 = c.laps.cfg.track_length;
            breakdown.distance_264c = c.car.total_distance;
            ai_car_dynamics(
                c,
                &self.cfg,
                pits_on,
                &self.player,
                &mut self.smoke.rand_below,
                false,
                Some(&mut breakdown),
                far_target,
            );
            // This car's impacts with the track (`FUN_00474f60` → `FUN_0047bc20`/`FUN_0047b980`),
            // inside its `CarDynamics`: the sparks draw from `RandModulo` before the next car (P3).
            self.one_opponent_impacts(i);
            // The end of this car's `CarDynamics` (`0x474a02`): the repositioning of the marked
            // cars.
            self.reposition_marked();
        }
        self.withdrawals_4bd960 = breakdown.given_4bd960;
    }

    /// The drivers of the opponents in `RaceSimulateCars`: each one's driver, after its `+0x674 =
    /// +0x668` and the new `+0x668`.
    fn ai_drivers(&mut self, which: std::ops::Range<usize>) {
        use lm24_engine::traffic::Traffic;
        let n = self.n_in_table();
        let mut from_table = vec![None; self.ai.len()];
        for i in 0..n {
            if let Some(ci) = self.table_car(i) {
                if ci >= 1 && ci <= self.ai.len() {
                    from_table[ci - 1] = Some(i);
                }
            }
        }
        let mut photos: Vec<_> = (0..n).map(|i| self.car_in_traffic(i)).collect();
        let order = self.order_in_track.clone();
        let car_664_j = self.car_664.unwrap_or(0);
        let box_j = self.mesh_box.unwrap_or_default();
        // `DAT_006eac28` (the fuel only refills with Pits Off) and `DAT_006f57f4`.
        let pits_on = self.player.race_options.pits_on;
        let k_race = crate::race_constants::race_constants(
            self.player.race_length,
            !pits_on,
        );
        self.environment.active_race = pits_on;
        self.environment.d_6f57f4 = k_race.d_6f57f4;
        let decision = lm24_engine::pits::DecisionInput {
            pits_6eac28: i32::from(pits_on),
            mode_6ea98c: self.session.dat_6ea98c,
            d_6fba20: k_race.d_6fba20,
            d_6f57f4: k_race.d_6f57f4,
            rain_706264: self.player.dat_706264,
            d_4bdb20: self.player.race_length,
            d_6eadf8: self.session_grid.race_20e44,
            ..Default::default()
        };
        self.environment.pace = self.pace();
        let places = self.standings.position_2558.clone();
        {
            let cfg = &self.cfg;
            let nodes = &self.path.nodes;
            let amb = &self.environment;
            let pits = &mut self.pits;
            let mut fx =
                crate::ai_body::EffectSources::from_race(&self.path, &mut self.smoke);
            if self.with_body.len() != self.ai.len() {
                self.with_body = vec![false; self.ai.len()];
            }
            let with_body = &mut self.with_body;
            // The `com_Play` of cars pulling over (`0x42fdcf`), in driver order.
            let mut lines = Vec::new();
            for (k, (c, run)) in self.ai.iter_mut().zip(with_body.iter_mut()).enumerate() {
                if !which.contains(&k) {
                    continue;
                }
                let c664 = c.pieces.as_ref().map_or(car_664_j, |p| p.car_664);
                c.p674 = c.p668;
                c.p668 = car_668(c.car.pos, c.car.orient, c664);
                let ti = from_table[k];
                if let Some(ti) = ti {
                    photos[ti] = opponent_photo(c, box_j);
                }
                // `0x47ac43`: with `+0x512` the car runs neither the gates nor the driver.
                if c.car.far {
                    *run = false;
                    continue;
                }
                let t = ti.filter(|_| !self.without_traffic).and_then(|ti| {
                    order.index_544.get(ti).map(|&me| Traffic {
                        cars: &photos,
                        list_4bc658: &order.list_4bc658,
                        interval_4bc718: &order.interval_4bc718,
                        own: ti,
                        index_544: me,
                    })
                });
                // `FUN_00435cc0` of the sensor: the lane (`0x40`, the ceiling `0x2242`), the box
                // node and the decision to stop.
                c.ai.pits_lane = c.ai.bits_1ea0 & lm24_engine::pits::IN_LANE != 0;
                c.ai.box_node = pits.box_node(c.ai.box_1ea4);
                let go_stop = c.body.as_ref().is_some_and(|k| {
                    lm24_engine::pits::go_stop_435af0(&lm24_engine::pits::DecisionInput {
                        c513: c.car.race_done,
                        v253c: c.laps.progress.lap_started,
                        laps_4bd96c: c.laps.cfg.race_laps,
                        c1ec0: c.laps.progress.lap_penalty,
                        tire_life: k.tires.map(|b| b[3]),
                        c2090: k.c_2090,
                        tires_2180: k.tires[0][7],
                        v2534: c.laps.progress.sim.lap,
                        ..decision
                    })
                });
                let amb = &EnvironmentAi {
                    pace: ai::Pace {
                        place: ti.and_then(|i| places.get(i).copied()).unwrap_or(i32::MAX),
                        ..amb.pace
                    },
                    ..*amb
                };
                let mut bx = lm24_engine::pits::SensorPits {
                    table: &mut *pits,
                    number_5b4: car_sound_id(&c.model) as u8,
                    go_stop_435af0: go_stop,
                };
                *run = ai_car_driver(
                    c,
                    cfg,
                    nodes,
                    amb,
                    &mut fx,
                    t.as_ref(),
                    Some(&mut bx),
                );
                if let Some(ti) = ti {
                    photos[ti] = opponent_photo(c, box_j);
                }
                if c.ai.touched_in_step {
                    lines.extend(stop_line(amb.race_session, self.withdrawals_4bd960));
                }
            }
            self.smoke.with_play_requests.append(&mut lines);
        }
    }

    /// The `CarTrackSurfaceFlags` of all cars (`0x47adc8..0x47ae14`, `+0x548`) and the opponents'
    /// bodies, from the last to the first.
    fn ai_bodies(&mut self) {
        use lm24_engine::traffic::occupied_lines_548;
        let with_body = self.with_body.clone();
        self.ai_stops(&with_body);
        {
            let nodes = &self.path.nodes;
            let player = &self.player;
            let dat_6ea98c = self.session.dat_6ea98c;
            // Each body lights its particles right after their points (P3).
            let mut fx = crate::ai_body::EffectSources::from_race_spawning(
                &self.path,
                &mut self.smoke,
                player.counter_fd860 as u32,
            );
            let with_body = std::mem::take(&mut self.with_body);
            // `CarTrackSurfaceFlags` (`+0x512 == 0` and `+0x538 == 0`): `+0x55c` is `AiDrive`.
            for c in self.ai.iter_mut() {
                if !c.car.far && !c.car.stopped {
                    c.lines_548 = occupied_lines_548(
                        nodes,
                        c.car.node,
                        c.car.pos,
                        c.ai.returned_line.then_some(c.ai.line),
                    );
                }
            }
            for (k, (c, run)) in self.ai.iter_mut().zip(with_body).enumerate().rev() {
                if run {
                    if let Some(a) = fx.spawn.as_mut() {
                        a.list = k + 1;
                    }
                    ai_car_body(c, nodes, player, dat_6ea98c, &mut fx, true);
                }
            }
        }
        if !self.without_player() && !self.player.car.far && !self.player.car.stopped {
            // The player's `+0x55c` is only `AiDrive` with the AI driver (pit lane, end).
            let in_line = self
                .player_driver
                .as_ref()
                .and_then(|c| c.ai.returned_line.then_some(c.ai.line));
            self.player_548 = occupied_lines_548(
                &self.path.nodes,
                self.player.car.node,
                self.player.car.pos,
                in_line,
            );
        }
    }

    /// The opponents' `CarSpinOut` (`0x42bfe0`): with `0x20`, `CarUpdateBodyAi` is only the pit
    /// stop script.
    fn ai_stops(&mut self, with_body: &[bool]) {
        use lm24_engine::pits as bx;
        let pits = i32::from(self.player.race_options.pits_on);
        let pro = i32::from(self.player.race_options.pro);
        let n_table = self.n_in_table() as i32;
        for k in (0..self.ai.len()).rev() {
            if !with_body.get(k).copied().unwrap_or(false)
                || self.ai[k].ai.bits_1ea0 & bx::IN_BOX == 0
            {
                continue;
            }
            // The other cars of the table (`0x42c4e4..`), the player included.
            let mut other = Vec::with_capacity(self.ai.len());
            if !self.without_player() {
                let (car, bits, this_step) = match self.player_driver.as_ref() {
                    Some(c) => (&c.car, c.ai.bits_1ea0, c.ai.stop.this_step),
                    None => (&self.player.car, self.player.laps.progress.state_bits, 0),
                };
                other.push(bx::CarInLane {
                    pos: car.pos,
                    previous_pos: car.prev_pos,
                    far: car.far,
                    bits_1ea0: bits,
                    step_1eb8: this_step,
                });
            }
            for (i, o) in self.ai.iter().enumerate() {
                if i != k {
                    other.push(bx::CarInLane {
                        pos: o.car.pos,
                        previous_pos: o.car.prev_pos,
                        far: o.car.far,
                        bits_1ea0: o.ai.bits_1ea0,
                        step_1eb8: o.ai.stop.this_step,
                    });
                }
            }
            let c = &mut self.ai[k];
            let e = bx::StopInput {
                ls: self.ls_pits,
                is_player: false,
                with_player_drive: false,
                from_ai: true,
                mode_6ea98c: self.session.dat_6ea98c,
                count_6c1a74: self.environment.step_counter,
                finished_513: c.car.race_done,
                pos: c.car.pos,
                other: &other,
                withdrawal: bx::Withdrawal {
                    // The `+0x55c` of an opponent is `AiDrive` (`0x4bc7fc`).
                    with_ai_drive: true,
                    given_4bd960: self.withdrawals_4bd960,
                    maximum_4bd3ec: self.withdrawals_4bd3ec,
                    d_4bdb20: self.player.race_length,
                    laps_4bd96c: c.laps.cfg.race_laps,
                    lap_6c1aa8: c.laps.cfg.track_length,
                    distance_264c: c.car.total_distance,
                    clock_4bcf64: self.player.laps.cfg.race_time_elapsed,
                    cars_6c235c: n_table,
                },
            };
            let before = c.ai.stop.this_step;
            // `+0x1ec0`: the same field that `CarGateHit` lowers.
            c.ai.stop.c_1ec0 = c.laps.progress.lap_penalty;
            let s = bx::stop_step(
                &mut c.ai.stop,
                c.ai.bits_1ea0,
                &e,
                &mut self.smoke.rand_below,
                &self.player.trig,
            );
            c.laps.progress.lap_penalty = c.ai.stop.c_1ec0;
            let progress = c.laps.progress.clone();
            crate::ai_body::stop_script(c, &s, &progress);
            c.ai.bits_1ea0 = s.bits_1ea0;
            if s.far_512 {
                c.car.far = true;
            }
            if let Ok(b) = usize::try_from(c.ai.box_1ea4) {
                if s.free_owner {
                    if let Some(d) = self.pits.owner.get_mut(b) {
                        *d = bx::FREE;
                    }
                }
                if s.free_reserve {
                    if let Some(r) = self.pits.reserve.get_mut(b) {
                        *r = bx::FREE;
                    }
                }
            }
            if s.withdraw {
                self.withdrawals_4bd960 += 1;
                c.car.quit = true;
            }
            // `0x42c0b1..0x42c0cf`: `+0x2094` (`car.engine_temp`) at two thirds.
            if s.reduce_2094 {
                c.car.engine_temp = bx::two_temperature_thirds(c.car.engine_temp);
            }
            if s.without_box {
                c.ai.box_1ea4 = bx::WITHOUT_BOX;
            }
            if s.flame_6c15d8 {
                if let Some(body) = c.body.as_mut() {
                    let rng = &mut self.smoke.rng;
                    crate::ai_body::stop_435900(
                        body,
                        || {
                            use lm24_engine::particles::Random;
                            rng.rand_module(100)
                        },
                        self.player.dat_7062e0,
                        self.player.dat_706264,
                        pits,
                        pro,
                    );
                }
                // `(*0x6c79c0)(car)` = `FUN_0047b490`: the repair.
                c.car.damage_zones = [0; 12];
                c.car.start_pieces = 0;
                c.car.tyre_wear = 0;
            }
            if c.ai.stop.this_step != before
                && matches!(
                    c.ai.stop.this_step,
                    0x3b | bx::STOPPED_STEP
                        | bx::STEP_STARTS
                        | bx::WAIT_STEP_LANE
                        | bx::STEP_EXITS
                        | bx::END_STEP
                )
                || s.bits_1ea0 & bx::IN_BOX == 0
                || s.withdraw
            {
                println!(
                    "pit: ai {} ({}) step 0x{:x} -> 0x{:x} (box {}, 4ac {}, 2090 {:#x}, retires {}, bits {:#x}, step {})",
                    k,
                    c.model,
                    before,
                    c.ai.stop.this_step,
                    c.ai.box_1ea4,
                    s.speed_4ac,
                    c.body.as_ref().map_or(0, |k| k.c_2090),
                    s.withdraw,
                    s.bits_1ea0,
                    self.steps
                );
            }
        }
    }

    /// Car `i` of the table as the AI traffic reads it ([`lm24_engine::traffic::CarInTraffic`]).
    fn car_in_traffic(&self, i: usize) -> lm24_engine::traffic::CarInTraffic {
        let box_j = self.mesh_box.unwrap_or_default();
        match self.table_car(i) {
            Some(k) if k >= 1 && k <= self.ai.len() => opponent_photo(&self.ai[k - 1], box_j),
            _ => {
                let j = &self.player;
                lm24_engine::traffic::CarInTraffic {
                    pos: j.car.pos,
                    vel: j.car.vel,
                    orient: j.car.orient,
                    p668: self.player_668,
                    p674: self.player_674,
                    box_: box_j,
                    v262c: j.car.ai_speed,
                    lines_548: self.player_548,
                    far_512: j.car.far,
                    region_16: j.laps.region_16(j.world_position()).unwrap_or(false),
                    step_1eb8: 0,
                    number_5b4: self.player_nn(),
                    node_540: j.car.node,
                    player: true,
                }
            }
        }
    }

    /// The player's `+0x674 = +0x668` and new `+0x668`, before its driver (`0x47ab5a..`).
    fn player_center_668(&mut self) {
        let c = &self.player.car;
        self.player_674 = self.player_668;
        self.player_668 = car_668(c.pos, c.orient, self.car_664.unwrap_or(0));
    }

    fn step_without_player(&mut self) {
        // The globals of `CarGateHit` (Pits On, `0x4bdb20`): without the player's step, here.
        self.player.sync_lap_cfg();
        self.ai_pits_loop();
        self.collisions_between_cars(false);
        self.environment.race_session = self.session.dat_6ea98c;
        self.environment.formation_lap = self.dat_6c15c4;
        self.player.dat_6ea98c = self.session.dat_6ea98c;
        self.player.dat_6c1aa0 = self.session.dat_6c1aa0;
        self.player.step_without_car();
        self.environment.frame = self.environment.frame.wrapping_add(1);
        if self.player.released_start {
            self.environment.step_counter = self.player.count_before_dec();
        }
        self.with_body = vec![false; self.ai.len()];
        self.ai_dynamicses(0..self.ai.len());
        self.ai_drivers(0..self.ai.len());
        self.ai_bodies();
        self.apply_blocks_end(false);
        self.lap_more_race_fast();
        self.classify_with_radio();
        self.order_step_in_track();
        self.consume_step_effects();
        self.impacts_with_track();
        self.light_smoke();
        let smoke = &mut self.smoke;
        smoke.fireworks.advance(&mut smoke.rng);
        self.smoke.sparks.advance();
        self.steps += 1;
    }

    /// The tyres chosen in the pit menu (`FUN_00484a30`/`aa0`/`b20`/`ba0`): `FUN_0042d6d0` on the
    /// player's car.
    pub fn stop_tires(&mut self, kind: i32) {
        let new = lm24_data::wheel_car_tire::new_tires(kind);
        self.player.tires = Some(new);
        if let Some(k) = self.player_driver.as_mut().and_then(|c| c.body.as_mut()) {
            (k.c_26ec, k.c_26f0, k.c_272c, k.c_2730) =
                (new[0][1], new[0][2], new[2][1], new[2][2]);
            k.tires = new;
        }
        println!("pit: tyres of kind {kind} (step {})", self.steps);
    }

    /// The pit repair (`FUN_0047b4f0`): with `f > 0` only the look of the dents; with 0 (the end)
    /// the 12 zones.
    pub fn stop_repair(&mut self, f: f32) {
        self.player.view_repair = f;
        if f != 0.0 {
            return;
        }
        let driver = self.player_driver.as_mut().map(|c| &mut c.car);
        for car in std::iter::once(&mut self.player.car).chain(driver) {
            car.damage_zones = [0; 12];
            car.start_pieces = 0;
            car.tyre_wear = 0;
        }
        println!("pit: car repaired (step {})", self.steps);
    }

    /// The event scheduler (the start of `RaceSimulateCars`, `0x47a5e7..0x47a6ca`): draws when an
    /// event happens on the track, how long it lasts and at which node.
    fn event_scheduler(&mut self) {
        let n = self.path.nodes.len() as i32;
        if matches!(self.session.dat_6ea98c, 0 | 1 | 2 | 7) || n == 0 {
            return;
        }
        if self.event_9fe40c > 0 {
            self.event_9fe40c -= 1;
            return;
        }
        let length = match self.player.race_length {
            -1 => self.session_grid.race_20e44.wrapping_mul(0x8ca),
            c => c,
        };
        let this_step = self.collision_step;
        // `DAT_006f43c4` = 1 (`FUN_00455320`, the only writer).
        let arg = (length - (this_step >> 2)) >> 1;
        if self.smoke.rand_below.below(arg) == 0 && this_step > 3000 {
            self.event_9fe408 = (n >> 1) % n + self.player.car.node;
            self.event_9fe40c = self.smoke.rand_below.below(2000) + 0x6d6;
            println!(
                "event on the track: node {} for {} steps (step {this_step})",
                self.event_9fe408, self.event_9fe40c
            );
        }
    }

    fn internal_step(&mut self) {
        // While paused nothing advances and `steps` (the frame counter) does not count.
        if self.pause {
            return;
        }
        // The held grid: nothing moves before the signal. The grid clock counts the steps.
        if !self.player.released_start {
            self.grid_steps += 1;
            return;
        }
        self.event_scheduler();
        if self.without_player() {
            self.step_without_player();
            return;
        }
        // The player's `+0x21c4` (`0x47a6ca..0x47a71e`), at the position of the previous step.
        if let Some(p) = self.path.node_track.as_ref().filter(|p| !p.regions.is_empty()) {
            let pos_u = self.player.car.pos.map(|v| v >> 6);
            let bits = crate::car_light::region_bits(&p.regions, pos_u);
            self.player.regions_d8 = bits;
            self.player.car_21c4 = crate::simulation_step::outside_track(bits);
        }
        // 1. The player (input, physics, pose and laps); after RETIRE / END PRACTICE or in the pit
        //   lane, the AI driver.
        self.player_pits_loop();
        self.ai_pits_loop();
        // The telemetry (`0x47a7a1`): with `DAT_006eac2c` on and not paused.
        self.save_telemetry();
        let in_lane = self.player.laps.progress.meta_flag();
        // 0. The integration of all cars and `CarCollisions` (`RaceSimulateCars` `0x47aa02`).
        self.collisions_between_cars(self.ai_drives_player || in_lane);
        // The order of `RaceSimulateCars`: first the driver of each car, in ascending place order,
        // then the bodies in descending order.
        let by_ai = self.ai_drives_player || in_lane;
        self.by_ai_in_step = by_ai;
        // The `DAT_006ea98c` and the `DAT_006c1aa0` that `CarDynamics` (the end block) and
        // `AiDrive` (overtaking) read.
        self.environment.race_session = self.session.dat_6ea98c;
        self.environment.formation_lap = self.dat_6c15c4;
        self.player.dat_6ea98c = self.session.dat_6ea98c;
        self.player.dat_6c1aa0 = self.session.dat_6c1aa0;
        self.player.dat_4bc816 = self.replay_4bc816;
        // 2. The AI frame (the overtaking defence is only armed every 32).
        self.environment.frame = self.environment.frame.wrapping_add(1);
        // The `DAT_006c1a74` that `AiSenseTrack`/`AiDrive` read in the middle of the step (before
        // the `DEC` of `0x47b3cb`).
        self.environment.step_counter = self.player.effective_count();
        // 2b. `CarDynamics` of all cars, from the last table index to the first, before the
        // drivers.
        let j = self.player_index_in_table.min(self.ai.len());
        self.ai_dynamicses(j..self.ai.len());
        let from_player = (!by_ai).then(|| self.player.one_dynamics_step());
        if from_player.is_some() {
            // The player's impacts, inside its `CarDynamics` (P3).
            self.player_impacts();
            self.reposition_marked();
        } else {
            self.player_dynamics_by_ai();
            self.player_impacts();
        }
        self.ai_dynamicses(0..j);
        // 3. The drivers in table order (`0x47ab50`): the opponents before the player, the player
        //   and the rest.
        self.with_body = vec![false; self.ai.len()];
        self.ai_drivers(0..j);
        self.player_center_668();
        let mut moved_by_ai = false;
        if let Some(d) = from_player {
            // Left the lane: the AI driver lets go of the car (it is created again from the current
            // car next time).
            self.player_driver = None;
            self.with_generators_in_player(|j| j.one_driver_step(d));
        } else {
            moved_by_ai = self.player_driver_by_ai();
        }
        self.ai_drivers(j..self.ai.len());
        self.ai_bodies();
        // The end block (`0x4742a0`) of all cars already ran: the globals.
        self.apply_blocks_end(by_ai);
        // 4. The player's body, last (place 0).
        if !by_ai {
            // The body lights the particles of list 0 right after their points (P3).
            self.with_spawner_in_player(|c| {
                c.with_generators_in_player(|j| j.one_body_step_in_before())
            });
        } else {
            self.player_body_by_ai(moved_by_ai);
        }
        // The Time Attack bonus of the player's gates (`CarGateHit`) and the clock
        // (`0x47aec2..0x47b051`).
        self.time_attack_bonus();
        self.arcade_clock();
        self.lap_more_race_fast();
        // `FUN_00406d20` lowers it when drawing the previous frame.
        self.dat_4bcc30 = (self.dat_4bcc30 - 1).max(0);
        self.formation_lap_end();
        self.car_race_end();
        // The smoke (`CarUpdateBodyAi/Player`): after every car has the `CarState` of this step.
        self.classify_with_radio();
        self.wrong_way_notice();
        self.order_step_in_track();
        // What the bodies did not light already (the steps without a spawner) and the impacts no
        // `CarDynamics` handled: normally nothing (P3).
        self.consume_step_effects();
        self.impacts_with_track();
        self.light_smoke();
        // The hook `DAT_004bd3f8` (`FUN_0040d0b0`, `0x47b3bf`): after `MoveEffects`, the sparks.
        let smoke = &mut self.smoke;
        smoke.fireworks.advance(&mut smoke.rng);
        self.smoke.sparks.advance();
        // `0x47b3d1..0x47b3f3`: the chase zoom after the finish, outside the demonstration.
        if self.session.dat_6ea98c != 8
            && (self.player.zoom_4bc818 > 0 || self.player.car.finished)
        {
            self.player.zoom_4bc818 = self.player.zoom_4bc818.wrapping_add(1);
        }
        self.steps += 1;
    }
}

/// **What the body's `Spawn*` read** (`SpawnWheelSmoke/Smoke2/Spray`, `SpawnSurfaceEffect`): the
/// car's particle list, the parameters, the summary and the time. A copy (all `Copy`) that the
/// body uses and gives back ([`Spawner::give_back`]), to light each particle when the original
/// lights it: right after the draws of its point, from the same `RandModulo`.
#[derive(Debug, Clone, Copy)]
pub struct Spawner {
    pub list: EffectList,
    pub smoke: SmokeParameters,
    pub spray: SprayParameters,
    pub clouds: Clouds,
    pub accumulated: EmissionSummary,
    pub rain_class: u8,
    /// `DAT_006fd860`.
    pub frame: u32,
}

impl Spawner {
    /// From list `i` of the race; `None` without it.
    pub fn from_race(f: &RaceSmoke, i: usize, frame: u32) -> Option<Self> {
        Some(Self {
            list: *f.lists.get(i)?,
            smoke: f.smoke,
            spray: f.spray,
            clouds: f.clouds,
            accumulated: f.accumulated,
            rain_class: f.rain_class,
            frame,
        })
    }

    /// Gives the list and the summary back to the race.
    pub fn give_back(self, f: &mut RaceSmoke, i: usize) {
        if let Some(l) = f.lists.get_mut(i) {
            *l = self.list;
        }
        f.accumulated = self.accumulated;
    }

    /// The `Spawn*` of an effect, with the `car+0x262c` (`speed`) of that moment.
    pub fn spawn(
        &mut self,
        e: lm24_data::car_body_effects::Event,
        speed: i32,
        rng: &mut impl particles::Random,
    ) {
        use lm24_data::car_body_effects::Event;
        let time = TimeState {
            effects_on: true,
            rain_class: self.rain_class,
            frame: self.frame,
            ..TimeState::default()
        };
        let list = &mut self.list;
        let r = &mut self.accumulated;
        match e {
            Event::Smoke(p) => {
                if particles::light_smoke_in(list, p, speed, &self.smoke, false, rng).is_some() {
                    r.smoke += 1;
                }
            }
            Event::Smoke2(p) => {
                if particles::light_smoke_in(list, p, speed, &self.smoke, true, rng).is_some() {
                    r.smoke_2 += 1;
                }
            }
            Event::Spray(p) => {
                if particles::light_spray_in(list, p, speed, &time, &self.spray, rng).is_some() {
                    r.spray += 1;
                }
            }
            Event::Surface { pos, kind, smoke } => {
                if particles::light_surface_in(list, pos, kind, smoke, &self.clouds, rng).is_some()
                {
                    r.po += 1;
                }
            }
        }
    }
}

/// The impacts of one car with the track ([`Race::impacts_with_track`]): empties its list of
/// impacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImpactSound {
    /// `car+0x5b4`: the `nn` of the car's `LMCARnn` (`FUN_00489240`).
    pub id_5b4: usize,
    pub effect: lm24_data::audio_effects::Effect,
    /// The position of the car (not of the contact) in `u`: `car+0x18..0x20 >> 6`.
    pub position_u: [i32; 3],
}

/// The `car+0x5b4` of a model: the `nn` of `LMCARnn` (`FUN_00489240` `0x489376`). Another name
/// format gives 0.
fn car_sound_id(model: &str) -> usize {
    crate::sound::engine_key(model).unwrap_or(0)
}

/// What the impact sound needs, common to all cars except `car+0x5b4`.
struct ImpactSounds<'a> {
    /// `[0x4bcfc8 + m·0x60]` (o `MATERIALSOUND`).
    material_sound: &'a [i32; lm24_data::audio_effects::MATERIALS_WITH_SOUND],
    id_5b4: usize,
    requests: &'a mut Vec<ImpactSound>,
    /// Is this the camera's car (`DAT_004bc634`)? In the race and in Practice it is the player's
    /// (`0x4bd988`); in the demonstration, the one being followed.
    from_camera: bool,
}

fn impacts_of_one_car(
    car: &mut CarState,
    collision: &mut crate::track_collision::CollisionStateWithTrack,
    damage_on: bool,
    smoke: &mut RaceSmoke,
    shock_damage: &mut u64,
    sounds: &mut ImpactSounds,
) {
    let impacts = std::mem::take(&mut collision.impacts_with_track);
    // The box is in `pos` units (×64); the original's (`body+0xcc..`) is in u.
    let box_ = collision.body_box.map(|b| {
        [b.min[0], b.max[0], b.min[1], b.max[1], b.min[2], b.max[2]].map(|v| (v >> 6) as i16)
    });
    for e in impacts {
        if damage_on {
            if let Some(box_) = box_ {
                let force = e.impulse.wrapping_abs() >> 7;
                if lm24_data::body_damage::apply_damage(
                    &mut car.damage_zones,
                    &mut car.start_pieces,
                    box_,
                    e.arm,
                    force,
                )
                .is_some()
                {
                    *shock_damage += 1;
                    if *shock_damage <= 20 {
                        println!(
                            "track damage: force {force} at corner {:?} -> zones {:?}",
                            e.arm, car.damage_zones
                        );
                    }
                }
            }
        }
        // `0x47b9a1..0x47b9b1`: no sparks with `+0x550 == 5`, except for the camera's car.
        if e.sparks && (car.lod_550 != 5 || sounds.from_camera) {
            smoke.lit_sparks += smoke.sparks.light_from_impact(
                e.point,
                car.vel,
                e.impulse,
                e.friction,
                &mut smoke.rng,
            ) as u64;
        }
        let m = usize::from(e.material);
        if let Some(effect) = lm24_data::audio_effects::impact_sound_with_track(
            e.impulse,
            e.friction,
            i32::from(e.material as i8),
            e.sparks,
            sounds.material_sound.get(m).copied().unwrap_or(0),
        ) {
            sounds.requests.push(ImpactSound {
                id_5b4: sounds.id_5b4,
                effect,
                position_u: car.pos.map(|v| v >> 6),
            });
        }
    }
}

/// One step of an AI-driven car (`CarDynamics` with `car+0x55c = DAT_004bc7fc`): the sensor, the
/// decision and the physics.
#[allow(clippy::too_many_arguments)]
/// What the script of the player's pit stop (`CarSpinOut`) asks for outside the physics; the frame
/// consumes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StopRequests {
    /// `(*0x6c15d0)()` = `FUN_0040d420`, the player's headlights (end of the wait at `0x3c`).
    pub headlights_40d420: bool,
    /// `DAT_006fd414 = 1` (step `0x5a`).
    pub cut_6fd414: bool,
    /// `DAT_004bd980` (step `0x5a`: `−10`).
    pub window_4bd980: Option<i32>,
}

/// The pit commands of the `.ls` (`RunLevelScript`): the last `SWAPPIT n` gives `n != 0`
/// (`0x48a758`).
pub fn ls_pits(ls: &LevelScript) -> lm24_engine::pits::LsPits {
    lm24_engine::pits::LsPits {
        swapped: ls
            .with("SWAPPIT")
            .last()
            .is_some_and(|c| c.arg_i64(0).unwrap_or(0) != 0),
        narrow: ls.with("NARROWPIT").next().is_some(),
        narrow_2: ls.with("NARROWPIT2").next().is_some(),
    }
}

/// One settling step of an AI car (`FUN_004235d0` `0x423b88`, with `DAT_006c1a74 = 0x5a`): the
/// driver idles and the body rests on its wheels.
fn settle_ai_car(
    c: &mut CarAi,
    cfg: &CarConfig,
    amb: &EnvironmentAi,
    player: &simulation::RaceState,
    dat_6ea98c: i32,
    fx: &mut crate::ai_body::EffectSources,
) {
    // The `CarConfig` of this car's model; without parts, the race's.
    let pieces = c.pieces.clone();
    let cfg = pieces.as_deref().map_or(cfg, |p| &p.car_cfg);
    fx.outside_track(c);
    // `0x47ad8b..0x47adad`.
    c.ai.flag = true;
    c.ai.braking = false;
    c.ai.rodalivre = true;
    c.car.steer = 0;
    c.car.throttle = 0;
    let inputs = StepInputs {
        throttle: 0,
        brake: c.car.brake,
        steer: 0,
        gear: c.car.gear,
        race_active: amb.active_race,
        ..StepInputs::default()
    };
    lm24_engine::sim::step_only_dynamics(&mut c.car, cfg, &inputs, &player.trig);
    c.wheel_contacts = Some([None; 4]);
    crate::ai_body::body_step(c, player, dat_6ea98c, fx);
    if !c.wheels.is_empty() {
        let in_world = c.in_world();
        let near = player.ground_near(c.world_position(), CAR_GROUND_RADIUS);
        c.pose = Some(player.wheel_pose(&c.wheels, &in_world, &near, &c.params));
        // `CarBuildPoseAi` after the `+0x550` gate (`0x43670e`).
        if simulation::redo_pose(&c.car, player.cut_6fd414) {
            if let Some((k, new)) =
                player.compute_body_probe(c.wheel_contacts.as_ref(), &c.car, c.body_cache)
            {
                player.point_6c98c8.after_search(k.as_ref());
                c.body_probe = Some(k);
                c.body_cache = new;
            }
            c.shadow_photo =
                Some(simulation::ShadowPhoto::from(
                    c.wheel_contacts,
                    c.body_probe,
                    &c.car,
                    c.regions_d8,
                )
                .inherit(c.shadow_photo.as_ref()));
        }
    }
    ai_car_progress(c, player);
}

/// `CarDynamics` (`0x473e90`) of an AI car, with the pedals that the previous step left on the car.
#[allow(clippy::too_many_arguments)]
fn ai_car_dynamics(
    c: &mut CarAi,
    cfg: &CarConfig,
    active_race: bool,
    player: &simulation::RaceState,
    draw: &mut Draw,
    reference: bool,
    breakdown: Option<&mut lm24_engine::pits::Withdrawal>,
    far_target: Option<[i32; 3]>,
) {
    c.dynamics = None;
    // The integration already done by `Race` (before the collisions); always used up.
    let integrate = !std::mem::take(&mut c.integrated_outside);
    let Some(body) = c.body.as_ref() else {
        return;
    };
    // Reads the live `+0x2090` of the body (the AI fuel; 0 = end, `0x4742a0`).
    c.car.fuel = body.c_2090;
    // The `CarConfig` of this car's model; without parts, the race's.
    let pieces = c.pieces.clone();
    let cfg = pieces.as_deref().map_or(cfg, |p| &p.car_cfg);
    // `+0x262c` (written by `CarUpdateBodyAi` `0x4323c3`): the longitudinal component of the speed.
    c.car.ai_speed = car_traction::world_velocity_to_local(&c.car.orient, c.car.vel)[2];
    // `car.engine_temp` is `+0x2094`; nothing between `0x473e90` and `0x473fce` reads it.
    if let Some(d) = breakdown {
        if lm24_engine::pits::breakdown_473f65_draw(d, false, c.car.race_done, c.car.engine_temp, draw)
        {
            c.car.engine_temp = lm24_engine::pits::BREAKDOWN_2094;
            d.given_4bd960 += 1;
        }
    }
    // The end block (`0x4742a0`): `reference` is the player driven by the AI (its `+0x21cc` stays
    // `>= 0`).
    let inputs = StepInputs {
        throttle: c.car.throttle,
        brake: c.car.brake,
        steer: c.car.steer,
        gear: c.car.gear,
        race_active: active_race,
        tyre_wear_active: player.race_options.pro,
        session_type: player.dat_6ea98c,
        is_reference: reference,
        dat_6c1aa0: player.dat_6c1aa0,
        reference_race_done: reference && c.car.race_done,
        player_pos: far_target,
        ..StepInputs::default()
    };
    // Only `CarDynamics`: `CarUpdateBodyAi` does the rest (`ai_body::body_step`).
    let steer = c.car.steer;
    c.dynamics = Some(lm24_engine::sim::step_only_dynamics_with(
        &mut c.car,
        cfg,
        &inputs,
        &player.trig,
        integrate,
    ));
    c.car.steer = steer;
}

/// The commentator's line for a broken car pulling over (`AiSenseTrack` `0x42fdcf..0x42fe05`): only
/// in kinds 3 and 4.
fn stop_line(dat_6ea98c: i32, withdrawals_4bd960: i32) -> Option<u32> {
    match dat_6ea98c {
        3 | 4 => Some(if withdrawals_4bd960 <= 1 { 0xb8 } else { 0xb9 }),
        _ => None,
    }
}

/// The driver of an AI car in `RaceSimulateCars`: `AiDrive` (the loop up to `0x47ae1c`).
#[allow(clippy::too_many_arguments)]
fn ai_car_driver(
    c: &mut CarAi,
    cfg: &CarConfig,
    nodes: &[No],
    amb: &EnvironmentAi,
    fx: &mut crate::ai_body::EffectSources,
    traffic: Option<&lm24_engine::traffic::Traffic>,
    pits: Option<&mut lm24_engine::pits::SensorPits>,
) -> bool {
        // The `CarConfig` of this car's model; without parts, the race's.
        let pieces = c.pieces.clone();
        let cfg = pieces.as_deref().map_or(cfg, |p| &p.car_cfg);
        // Without a body the car does not move: `Race::from_world` creates no opponents without a
        // `.car` or without wheel geometry.
        let Some(sim) = c.dynamics.take() else {
            return false;
        };
        fx.outside_track(c);
        // The car's own `+0x4ac` (written by the AI body; the sensor reads it when returning to the
        // line).
    // The width `DAT_006c79f4` is the one of the model mesh.
    let amb = &EnvironmentAi {
        own_radius: c.body.as_ref().map_or(0, |k| k.c_4ac),
        car_width: pieces.as_ref().map_or(amb.car_width, |p| p.width),
        // The `+0x2790`/`+0x2788` of `AiDrive` are the probe caches of slots 2 and 3.
        probe_2790: c.cache_probes[2].node != 0,
        probe_2788: c.cache_probes[3].node != 0,
        ..*amb
    };
    let rel = ai_step(
        &mut c.car,
        cfg,
        &c.cfg,
        &mut c.ai,
        nodes,
        amb,
        fx.rand_below,
        sim,
        traffic,
        pits,
    );
    // The `+0x2090` used up by `AiDrive` (`0x42e4ec..`) stays in the body (the same field).
    if let Some(k) = c.body.as_mut() {
        k.c_2090 = c.car.fuel;
    }
    c.last = Some(rel);
    true
}

/// The second phase of an opponent: the tyre, `CarUpdateBodyAi`, the solid faces, the node, the
/// pose and the laps.
fn ai_car_body(
    c: &mut CarAi,
    nodes: &[No],
    player: &simulation::RaceState,
    dat_6ea98c: i32,
    fx: &mut crate::ai_body::EffectSources,
    collide_with_track: bool,
) {
    let Some(rel) = c.last.take() else {
        return;
    };
    // The ground around the car (spatial index, performance only; see [`CAR_GROUND_RADIUS`]).
    let near = player.ground_near(c.world_position(), CAR_GROUND_RADIUS);
    let ground: &[GroundTriangle] = &near;
        // The body (`CarUpdateBodyAi` `0x430760`): the steering, the rpm, the gearbox and the
        // vertical of the suspension.
        c.wheel_contacts = Some([None; 4]);
        // The tyre (`CarUpdateWheelsSimple`, `RaceSimulateCars` `0x47accc`): outside the pit lane.
        if c.ai.bits_1ea0 & lm24_engine::pits::IN_LANE == 0 {
            crate::ai_body::wheel_tires(c, &player.tire_global());
        }
        if c.ai.bits_1ea0 & lm24_engine::pits::IN_BOX == 0 {
            crate::ai_body::body_step(c, player, dat_6ea98c, fx);
        }
        // The solid faces (`FUN_00483600` → `FUN_00474f60`): runs for every car with `+0x512 == 0`.
        if collide_with_track && !c.car.far && !c.car.stopped {
            let flag_511 = c.body.as_ref().is_some_and(|k| k.c_511 != 0);
            crate::track_collision::CollisionWithTrack {
                car: &mut c.car,
                est: &mut c.collision,
                track: player.collision_track(),
                flag_511,
                player: false,
            }
            .collide_with_solid();
        }
        // The node of the car (`CarTrackProgress` `0x47ce60`): `+0x540` is the node of the cached
        // face of the first probe in contact.
        let before = c.car.node;
        if let Some(k) = [1usize, 0, 3, 2]
            .iter()
            .map(|&i| c.cache_probes[i])
            .find(|k| k.node != 0 && !c.car.recovery)
        {
            c.car.node = i32::from(k.face_node);
        }
        if c.car.node != before {
            c.node_advances += 1;
        }
        // The pose (the 4 ground contacts), with the exact origin.
        if !c.wheels.is_empty() {
            let in_world = c.in_world();
            c.pose = Some(player.wheel_pose(&c.wheels, &in_world, ground, &c.params));
            // `CarBuildPoseAi` after the `+0x550` gate (`0x43670e`).
            if simulation::redo_pose(&c.car, player.cut_6fd414) {
                if let Some((k, new)) = player.compute_body_probe(
                    c.wheel_contacts.as_ref(),
                    &c.car,
                    c.body_cache,
                ) {
                    player.point_6c98c8.after_search(k.as_ref());
                    c.body_probe = Some(k);
                    c.body_cache = new;
                }
                c.shadow_photo =
                    Some(simulation::ShadowPhoto::from(
                        c.wheel_contacts,
                        c.body_probe,
                        &c.car,
                        c.regions_d8,
                    )
                    .inherit(c.shadow_photo.as_ref()));
            }
        }
        // What can be observed.
        if rel.brake > 0 {
            c.braking_steps += 1;
        }
        if rel.resource_mode {
            c.steps_in_resource += 1;
        }
        if c.wheels_in_ground() == 0 {
            c.steps_without_ground += 1;
        }
        // The measure applies where there is road: holes of the `world` mesh are counted apart.
        let p = c.world_position();
        if simulation::has_ground_in(ground, p[0], p[2]) {
            if c.wheels_in_ground() < 4 {
                // A wheel without ground over a hole of the `world` mesh is not the car's fault: it
                // is counted apart.
                let gap = c
                    .pose
                    .as_ref()
                    .map(|q| {
                        q.wheels.iter().any(|r| {
                            !r.found && simulation::has_ground_in(ground, r.point[0], r.point[2])
                        })
                    })
                    .unwrap_or(false);
                if gap {
                    c.steps_with_wheels_to_minus += 1;
                } else {
                    c.steps_without_road += 1;
                }
            }
        } else {
            c.steps_without_road += 1;
        }
        c.deviation_to_path = distance_to_path(nodes, c.world_position());
        c.max_deviation_to_path = c.max_deviation_to_path.max(c.deviation_to_path);
        ai_car_progress(c, player);
        c.last = Some(rel);
}

/// `CarTrackProgress` of an opponent (`0x47aefa`/`0x47afc0`): it also runs during the count.
fn ai_car_progress(c: &mut CarAi, player: &simulation::RaceState) {
    // The `+0x1ea0` of the sensor and the script goes back to the field of the gates
    // ([`Race::ai_pits_loop`]).
    c.laps.progress.state_bits = c.ai.bits_1ea0;
    // The laps of the engine, per car (the gates are the same). The session globals of `CarGateHit`
    // come from the player.
    c.laps.cfg.pits_on = player.laps.cfg.pits_on;
    c.laps.cfg.race_time_limit = player.laps.cfg.race_time_limit;
    c.laps.cfg.race_time_elapsed = player.laps.cfg.race_time_elapsed;
    // The wheels of `CarTrackProgress` (the face node and the wheel point).
    let wheels = c.body.as_ref().map(|_| {
        crate::simulation_step::wheels_in_track(
            &c.cache_probes,
            &c.wheel_blocks,
            &c.car.orient,
            c.car.pos,
        )
    });
    if !c.car.far {
        c.laps.step_sector_gate();
    }
    c.laps.dynamics_counters(&c.car);
    c.laps.step_with_wheels(c.world_position(), wheels, c.car.recovery);
    c.laps.counters_to_car(&mut c.car);
    if !c.car.far && !c.car.stopped {
        c.laps.clock_count_2540(player.count_before_dec(), c.car.finished);
    }
    // `+0x2550`/`+0x264c` stay on the car (what the ranking `FUN_00479780` compares).
    c.car.lap_distance = c.laps.progress.sim.lap_distance;
    c.car.total_distance = c.laps.progress.sim.total_distance;
}

/// The race loop in real time, with the same contract as [`simulation::simulation_step`]. Returns
/// how many steps ran.
pub fn simulation_step(race: &mut Race, dt_s: f32) -> u32 {
    let n = race.clock.advance(dt_s);
    for _ in 0..n {
        race.one_step();
    }
    n
}

// ===========================================================================
// O LM24_SMOKE_AI (headless)
// ===========================================================================

/// `LM24_SMOKE_AI=<seconds>`: runs the race without a window for N seconds of simulated time and
/// prints each car. Returns the number of failures.
pub fn run_smoke_ai(seconds: f32) -> i32 {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        println!("[skip] no game installation in {}", root.display());
        return 0;
    }
    let cars: usize = std::env::var("LM24_AI_CARS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(CARS_PER_DEFAULT)
        .clamp(2, 32);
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

    let mut race = Race::from_world(
        &world,
        &root,
        &car_name,
        cars,
        lm24_engine::frontend::RaceDuration::WithoutLimit,
    );
    // `from_world` starts with the grid held; this run checks the AI, so it is released at once.
    race.release_start();
    // The player: the same fixed input as `LM24_SMOKE` (full throttle).
    race.player.input.device = lm24_engine::input::Device::new();
    race
        .player
        .input
        .device
        .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);

    println!("== LM24_SMOKE_AI ==");
    println!("installation: {}", root.display());
    println!("track: {} ({:?})", world.track.name, world.track.dims);
    println!(
        "{}",
        simulation::session_line(
            &world.track.name,
            world.track.dims,
            world.track.this_step,
            cars,
            &car_name
        )
    );
    println!(
        "cars: {} (1 player + {} AI); car {} (modelled wheels: {})",
        cars,
        race.ai.len(),
        car_name,
        race.player.wheels.len()
    );
    println!(
        "AI nodes: {} ({}; length {:.1} E)",
        race.path.nodes.len(),
        if race.path.from_trk {
            "the node table of the .trk (DAT_006c1ab4)"
        } else {
            "no .trk table: no nodes"
        },
        race.path.length_e,
    );
    if let Some(pn) = &race.path.node_track {
        println!(
            ".trk path: {} nodes, {} regions | translation ({:.2}, {:.2}) E, height {:.2} E | RMS {:.2} E, maximum {:.2} E",
            pn.len(),
            pn.regions.len(),
            pn.alignment.translation[0],
            pn.alignment.translation[1],
            pn.alignment.height,
            pn.alignment.rms,
            pn.alignment.maximum,
        );
    }
    println!(
        "grid: the player at the start; the AI cars lined up behind (step {STEP_BETWEEN_CARS} E, sideways {LATERAL_DEVIATION} E) - test grid, not the game's"
    );
    println!(
        "the AI: AiDrive + the body (CarUpdateBodyAi 0x430760) + the node advancing along the arc"
    );
    {
        // The box of the path (in `E`), the mean spacing between nodes and node 0.
        let u = WORLD_UNITS_PER_POS;
        let (mut min, mut max) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        for node in &race.path.nodes {
            let (x, z) = (node.center[0] as f32 / u, node.center[2] as f32 / u);
            min[0] = min[0].min(x);
            min[1] = min[1].min(z);
            max[0] = max[0].max(x);
            max[1] = max[1].max(z);
        }
        println!(
            "AI path: box x [{:.1}..{:.1}] E, z [{:.1}..{:.1}] E | mean spacing between nodes {:.3} E | node 0 at ({:.1}, {:.1}) E",
            min[0],
            max[0],
            min[1],
            max[1],
            mean_spacing(&race.path.nodes),
            race
                .path
                .nodes
                .first()
                .map(|n| n.center[0] as f32 / u)
                .unwrap_or(0.0),
            race
                .path
                .nodes
                .first()
                .map(|n| n.center[2] as f32 / u)
                .unwrap_or(0.0),
        );
    }
    println!("simulated seconds: {seconds}");

    let target = (seconds.max(0.0) * SIM_HZ as f32).round() as u64;
    let mut guards = 0u64;
    let mut next = SIM_HZ as u64;
    while race.steps < target && guards < target * 3 + 100 {
        simulation_step(&mut race, SIM_STEP);
        guards += 1;
        if race.steps >= next {
            next += SIM_HZ as u64;
            let p = race.world_position();
            let h = race.hud();
            println!(
                "  t={:>4.2} s | 0 player: pos ({:.2}, {:.2}) | {:>6.3} E | {:>6.1} km/h | gear {} | wheels {}/4",
                h.time_s, p[0], p[2], h.distance_e, h.speed_km_h, h.gear, h.wheels_in_ground
            );
            for (i, c) in race.ai.iter().enumerate() {
                let p = c.world_position();
                let rel = c.last.as_ref();
                println!(
                    "  t={:>4.2} s | car {} (AI): pos ({:.2}, {:.2}) | {:>6.3} E | {:>6.1} km/h | node {:>3} | target {:>5} | maxd {:>5} | steering {:>4} | recovery {} | wheels {}/4 | deviation {:.3} E",
                    h.time_s,
                    i + 1,
                    p[0],
                    p[2],
                    c.walked_distance(),
                    c.speed_per_step() * SIM_HZ as f32 * simulation::METERS_PER_E * 3.6,
                    c.car.node,
                    rel.map(|r| r.target).unwrap_or(0),
                    rel.map(|r| r.max_deviation).unwrap_or(0),
                    rel.map(|r| r.direction).unwrap_or(0),
                    if rel.map(|r| r.resource_mode).unwrap_or(false) { "yes" } else { "no" },
                    c.wheels_in_ground(),
                    c.deviation_to_path,
                );
            }
        }
    }

    println!(
        "\n== per car (after {:.2} s) ==",
        race.steps as f32 * SIM_STEP
    );
    let p = race.world_position();
    println!(
        "car 0 (player): pos ({:.3}, {:.3}, {:.3}) E | distance {:.3} E | {:.5} E/step = {:.3} E/s | wheels {}/4 | gear {}",
        p[0],
        p[1],
        p[2],
        race.player.walked_distance(),
        race.player.speed_per_step(),
        race.player.speed_per_step() * SIM_HZ as f32,
        race
            .player
            .pose
            .as_ref()
            .map(|q| q.wheels_in_ground)
            .unwrap_or(0),
        race.player.car.gear,
    );
    let mut all_moved = race.player.walked_distance() > 0.0;
    let mut all_in_ground = race
        .player
        .pose
        .as_ref()
        .map(|q| q.wheels_in_ground)
        .unwrap_or(0)
        > 0;
    // The criterion: the AI on the road. Per AI car: no step without ground and the deviation from
    // the path within the limit.
    let deviation_limit =
        (mean_spacing(&race.path.nodes) * 0.75).max(MAXIMUM_DEVIATION_IN_ROAD);
    let mut ai_in_road = true;
    for (i, c) in race.ai.iter().enumerate() {
        let p = c.world_position();
        let rel = c.last.as_ref();
        println!(
            "car {} (AI):      pos ({:.3}, {:.3}, {:.3}) E | distance {:.3} E | {:.5} E/step = {:.3} E/s | wheels {}/4 | node {} ({} advances) | target {} | steering {} | recovery {}/{} steps | braking {} | no ground {} | fewer wheels {} (of those with road) | no road {} | deviation from the path {:.3} E (max {:.3}) | lap {} 2550 {} 264c {} | position {}",
            i + 1,
            p[0],
            p[1],
            p[2],
            c.walked_distance(),
            c.speed_per_step(),
            c.speed_per_step() * SIM_HZ as f32,
            c.wheels_in_ground(),
            c.car.node,
            c.node_advances,
            rel.map(|r| r.target).unwrap_or(0),
            rel.map(|r| r.direction).unwrap_or(0),
            c.steps_in_resource,
            race.steps,
            c.braking_steps,
            c.steps_without_ground,
            c.steps_with_wheels_to_minus,
            c.steps_without_road,
            c.deviation_to_path,
            c.max_deviation_to_path,
            c.laps.progress.sim.lap,
            c.car.lap_distance,
            c.car.total_distance,
            race.opponent_position(i),
        );
        if c.walked_distance() <= 0.0 {
            all_moved = false;
        }
        if c.wheels_in_ground() == 0 {
            all_in_ground = false;
        }
        // The criterion applies where there is road: the steps over holes of the `world` mesh do
        // not count.
        if c.steps_with_wheels_to_minus > 0 || c.max_deviation_to_path > deviation_limit {
            ai_in_road = false;
        }
    }
    println!(
        "ranking (FUN_00479780): player {} (264c {}) | DAT_004bd998 {:?}",
        race.player_position(),
        race.player.laps.progress.sim.total_distance,
        race.standings.table_4bd998,
    );
    println!(
        "position radio (0x47b08f): kind {} | 9fd6f4 {} 9fd6f8 {} | pending {} wait {} interval {} | lines {:x?}",
        race.kind_raw_session,
        race.radio.from_9fd6f4,
        race.radio.of_before_9fd6f8,
        race.radio.pending_9fe418,
        race.radio.wait_9fe428,
        race.radio.interval_9fe434,
        race.player.car_gate_hit_lines,
    );

    // The drawing pose per car: the list that `lm24-app` draws must match the state of each car.
    println!("\n== drawing pose per car ==");
    let drawings = race.cars_to_draw();
    let mut worst_pose = 0.0f32;
    for d in &drawings {
        let p = if d.is_player {
            race.player.world_position()
        } else {
            race.ai[d.index - 1].world_position()
        };
        let o = d.in_world.origin;
        let delta = ((o[0] - p[0]).powi(2) + (o[1] - p[1]).powi(2) + (o[2] - p[2]).powi(2)).sqrt();
        worst_pose = worst_pose.max(delta);
        println!(
            "car {} ({}): drawing pose origin ({:.3}, {:.3}, {:.3}) E | state ({:.3}, {:.3}, {:.3}) E | delta {:.6} E | wheels {}",
            d.index,
            if d.is_player { "player" } else { "IA" },
            o[0],
            o[1],
            o[2],
            p[0],
            p[1],
            p[2],
            delta,
            d.wheels.len()
        );
    }
    println!(
        "drawing pose: {} car(s) in the list (1 player + {} AI); worst deviation from the state {worst_pose:.6} E",
        drawings.len(),
        race.ai.len()
    );

    println!("\n== player HUD ==");
    println!(
        "{}",
        simulation::hud_text(&race.hud(), &race.track, &race.car_name)
    );
    if all_moved && ai_in_road && worst_pose < 1e-4 {
        println!(
            "result: OK ({cars} cars moved; the AI stayed ON THE ROAD - worst allowed deviation from the path {deviation_limit:.3} E; wheels on the ground at the end: {all_in_ground})"
        );
        0
    } else {
        println!(
            "result: FAIL (all moved: {all_moved}; the AI on the road: {ai_in_road} (deviation limit {deviation_limit:.3} E); wheels on the ground at the end: {all_in_ground}; drawing pose matches the state: {})",
            worst_pose < 1e-4
        );
        1
    }
}

// Tests.

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, ENTRIES};
    use lm24_engine::ground::Plane;

    fn synthetic_ground() -> Vec<GroundTriangle> {
        let q12 = [0i16, 4096, 0, 0];
        let plane = Plane::da_q12(q12);
        let tri = |vertices: [[f32; 3]; 3]| GroundTriangle {
            vertices,
            indices: [0, 1, 2],
            plane,
            plane_q12: q12,
            material: 0,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        };
        vec![
            tri([
                [-20000.0, 0.0, -20000.0],
                [-20000.0, 0.0, 20000.0],
                [20000.0, 0.0, 20000.0],
            ]),
            tri([
                [-20000.0, 0.0, -20000.0],
                [20000.0, 0.0, 20000.0],
                [20000.0, 0.0, -20000.0],
            ]),
        ]
    }

    fn synthetic_wheels() -> Vec<[i32; 3]> {
        vec![
            [-26, 55, 150],
            [26, 55, 150],
            [-26, 55, -150],
            [26, 55, -150],
        ]
    }

    fn trig() -> CosFile {
        CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        }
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
                let ang = ai::heading(((q[0] - p[0]) * u) as i32, ((q[2] - p[2]) * u) as i32);
                No::simple(
                    [(p[0] * u) as i32, 0, (p[2] * u) as i32],
                    ang,
                    ai::NODE_WITHOUT_LIMIT,
                )
            })
            .collect()
    }

    #[test]
    fn opponent_iaconfig_comes_from_car_and_from_lmcars_ls() {
        assert_eq!(simulation::track_number("track02"), Some(2));
        assert_eq!(simulation::maxspeed_cap(307), 33655);
        let Some(c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        let cfg = c.cfg_ai.clone().expect("o IaConfig do LMCAR02");
        println!(
            "IaConfig LMCAR02 track02: 20d4 {} 2184 {} 5a0 {:#x} 20e0 {}",
            cfg.base_throttle, cfg.speed_scale, cfg.speed_cap, cfg.red_zone
        );
        assert_eq!(cfg.speed_scale, 4239, "AISPEED 2 of LMCAR02");
        assert_eq!(cfg.speed_cap, 0x8377, "MAXSPEED 307");
        for i in &c.ai {
            assert_eq!(i.cfg, cfg);
        }
    }

    #[test]
    fn firepos_and_player_fields2_comes_from_lmcars_ls() {
        let Some(c) = real_race(1) else {
            println!("[skip] no game installation");
            return;
        };
        let root = game_dir::root();
        let car = lm24_engine::car::Car::from_install(&root, "LMCAR02").unwrap();
        let r = simulation::recenter_from_drawing(&root, "LMCAR02", &car).unwrap();
        let b = car.mesh.bounds;
        let f = crate::ai_model::interpolated_fields([50, 50, 60], b, r);
        println!("LMCAR02 FIREPOS = {:?}", c.smoke.smoke_point);
        assert_eq!(c.smoke.smoke_point, f);
        assert_eq!(c.player_fields2, crate::ai_model::interpolated_fields([50, 127, 42], b, r));
    }

    #[derive(Debug, Default)]
    struct TrafficMeasure {
        line_swaps: usize,
        steps_per_line: [usize; 4],
        steps_with_planner: usize,
        pairs_near: usize,
        lateral_mean_e: f32,
        stuck: usize,
    }

    #[test]
    fn ffb_follows_car_in_real_track() {
        use lm24_engine::input::{Device, Mapping, MAX_AXIS, AXIS_Z};
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let duration = lm24_engine::frontend::RaceDuration::WithoutLimit;
        let mut c = Race::from_world(&world, &root, "LMCAR02", 1, duration);
        c.release_start();
        c.one_step();
        c.ffb_step();
        assert_eq!(c.steering_wheel_forces, None, "without a connected wheel nothing is computed");
        c.ffb_on = true;
        c.ffb_step();
        let f = c.steering_wheel_forces.take().unwrap();
        assert_eq!((f.grip, f.rough, f.rough_grip, f.centering), (35000, Some(0), 0, 0));
        let d = Device { analog: true, ..Device::new() }.with_axis(AXIS_Z, MAX_AXIS);
        c.player.input.steering_wheel = Some((d, Mapping::modern_steering_wheel()));
        c.player.input.update_device_in_usage();
        let (mut vibrated, mut peak, mut spring) = (0, 0, 0);
        for p in 0..600 {
            c.one_step();
            c.ffb_step();
            let f = c.steering_wheel_forces.take().unwrap();
            vibrated += u32::from(f.rough.is_some_and(|m| m > 0));
            if p % 60 == 0 {
                println!("step {p}: v {} {f:?}", c.player.car.speed_mag);
            }
            assert!((0..=0x9c40).contains(&f.grip) && (0..=10_000).contains(&f.centering), "{f:?}");
            assert!(f.rough.unwrap_or(0) <= 9999 && (0..=100_000).contains(&f.rough_grip), "{f:?}");
            peak = peak.max(c.player.car.speed_mag);
            spring = spring.max(f.centering);
        }
        assert!(peak > 200, "the throttle pedal of the wheel accelerates: {peak}");
        assert!(spring > 0x222e + 400, "the spring grows with the speed: {spring}");
        assert!(vibrated > 0);
    }

    fn measure_traffic(without_traffic: bool, seconds: u64) -> Option<TrafficMeasure> {
        let root = lm24_core::game_dir::root();
        let world = lm24_engine::world::World::from_install(&root, 2).ok()?;
        let g = FrontendGrid {
            session_kind: 8,
            list: vec![1, 2, 3, 4, 5, 8, 9, 10],
            order: vec![0; 8],
            player: 0,
            rain_20e60: None,
            laps_20e48: 0,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            hour_and_scale: [0xc4e0, 0, 0],
            weather_20e4c: 0,
        };
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root))?;
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.without_traffic = without_traffic;
        c.release_start();
        let mut m = TrafficMeasure::default();
        let mut lines: Vec<i32> = c.ai.iter().map(|i| i.ai.line).collect();
        let mut lateral_sum = 0.0f32;
        let start = 16 * SIM_HZ as u64;
        for this_step in 0..(start + seconds * SIM_HZ as u64) {
            c.one_step();
            for (k, i) in c.ai.iter().enumerate() {
                if i.ai.line != lines[k] {
                    m.line_swaps += 1;
                    lines[k] = i.ai.line;
                }
            }
            if this_step < start {
                continue;
            }
            for i in &c.ai {
                m.steps_per_line[i.ai.line.clamp(0, 3) as usize] += 1;
                if i.ai.resource_mode {
                    m.steps_with_planner += 1;
                }
            }
            let l = &c.order_in_track.list_4bc658;
            for w in 0..l.len().saturating_sub(1) {
                let (a, b) = (l[w], l[w + 1]);
                let (pa, pb) = (c.table_world_position(a), c.table_world_position(b));
                let d = [pb[0] - pa[0], pb[2] - pa[2]];
                let dist = (d[0] * d[0] + d[1] * d[1]).sqrt();
                if dist < 1.0 {
                    let o = match c.table_car(a) {
                        Some(k) if k >= 1 => c.ai[k - 1].car.orient,
                        _ => c.player.car.orient,
                    };
                    let f = lm24_engine::ai::nose(&o);
                    let n = ((f[0] as f32).powi(2) + (f[2] as f32).powi(2)).sqrt().max(1.0);
                    let lateral = ((f[0] as f32 * d[1] - f[2] as f32 * d[0]) / n).abs();
                    m.pairs_near += 1;
                    lateral_sum += lateral;
                    if lateral < 0.05 && dist < 0.5 {
                        m.stuck += 1;
                    }
                }
            }
        }
        m.lateral_mean_e = lateral_sum / m.pairs_near.max(1) as f32;
        Some(m)
    }

    #[test]
    fn ai_traffic_changes_from_line_and_takes_row_cars() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let (Some(with), Some(without)) = (measure_traffic(false, 60), measure_traffic(true, 60)) else {
            return;
        };
        println!("with traffic: {with:?}");
        println!("without traffic: {without:?}");
        assert!(with.line_swaps > without.line_swaps, "{with:?} / {without:?}");
        assert!(with.steps_per_line[2] > 0, "{with:?}");
        assert!(with.stuck * 4 < without.stuck, "{with:?} / {without:?}");
    }

    #[test]
    fn one_opponent_with_tires_usages_to_in_box_and_exits() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let g = FrontendGrid {
            session_kind: 8,
            list: vec![1, 2, 3, 4, 5, 8, 9, 10],
            order: vec![0; 8],
            player: 0,
            rain_20e60: None,
            laps_20e48: 0,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            hour_and_scale: [0xc4e0, 0, 0],
            weather_20e4c: 0,
        };
        let Some(grid) = SessionGrid::from_frontend(&g, &ls_car_ids(&root)) else {
            return;
        };
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.pits.nodes.is_empty() || c.ai.first().and_then(|i| i.body.as_ref()).is_none() {
            println!("[skip] no pits or no AI body");
            return;
        }
        c.player.set_race_options(crate::simulation::RaceOptions {
            pits_on: true,
            pro: true,
            ..Default::default()
        });
        c.release_start();
        for _ in 0..16 * SIM_HZ as u64 {
            c.one_step();
        }
        if let Some(k) = c.ai[0].body.as_mut() {
            for b in k.tires.iter_mut() {
                b[3] = 0x40_0000;
            }
        }
        let (mut reserved, mut in_lane, mut in_box, mut stopped, mut exited) =
            (None, None, None, None, None);
        let mut a_box = -2;
        for this_step in 0..400 * SIM_HZ as u64 {
            c.one_step();
            let a = &c.ai[0];
            let bits = a.ai.bits_1ea0;
            if reserved.is_none() && a.ai.box_1ea4 >= 0 {
                reserved = Some(this_step);
                a_box = a.ai.box_1ea4;
            }
            if in_lane.is_none() && bits & lm24_engine::pits::IN_LANE != 0 {
                in_lane = Some(this_step);
            }
            if in_box.is_none() && bits & lm24_engine::pits::IN_BOX != 0 {
                in_box = Some(this_step);
            }
            if stopped.is_none() && a.ai.stop.this_step == lm24_engine::pits::STOPPED_STEP {
                stopped = Some(this_step);
            }
            if in_box.is_some() && exited.is_none() && bits & lm24_engine::pits::IN_BOX == 0 {
                exited = Some(this_step);
                break;
            }
        }
        let a = &c.ai[0];
        let k = a.body.as_ref().expect("body");
        println!(
            "reserved {reserved:?} (box {a_box}), lane {in_lane:?}, box {in_box:?}, stopped {stopped:?}, left {exited:?}; tyres {:#x}, 2090 {:#x}, 1ea4 {}, far {}",
            k.tires[0][3], k.c_2090, a.ai.box_1ea4, a.car.far
        );
        assert!(reserved.is_some(), "did not reserve a box");
        assert!(in_lane.is_some() && in_box.is_some() && stopped.is_some(), "did not stop");
        assert!(exited.is_some(), "did not leave the box");
        if !a.car.far {
            assert!(k.tires[0][3] > 0xf0_0000, "did not change the tyres: {:#x}", k.tires[0][3]);
            assert_eq!(a.ai.box_1ea4, lm24_engine::pits::WITHOUT_BOX);
            assert_eq!(c.pits.owner.get(a_box as usize), Some(&lm24_engine::pits::FREE));
            assert_eq!(c.pits.reserve.get(a_box as usize), Some(&lm24_engine::pits::FREE));
        }
        assert!(c.environment.failed_lane_4bd3f4 > 0);
        assert_ne!(c.ai[0].ai.bits_1ea0 & lm24_engine::pits::GO_TO_LANE, 0);
        for _ in 0..60 * SIM_HZ as u64 {
            c.one_step();
            if c.ai[0].ai.bits_1ea0 & lm24_engine::pits::GO_TO_LANE == 0 {
                break;
            }
        }
        println!("0x08 cleared at node {}", c.ai[0].car.node);
        assert_eq!(c.ai[0].ai.bits_1ea0 & lm24_engine::pits::GO_TO_LANE, 0, "node {}", c.ai[0].car.node);
    }

    #[test]
    fn debug_camera_switches_car_and_wraps_the_table() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        assert!(!c.demo_camera_active());
        let n = c.n_in_table();
        let j = c.player_index_in_table;
        assert_eq!(c.switch_camera_car(1), (j + 1) % n);
        assert!(c.demo_camera_active());
        c.debug_tv_camera = Some(0);
        assert_eq!(c.switch_camera_car(-1), n - 1);
        c.debug_tv_camera = None;
        assert!(!c.demo_camera_active());
    }

    #[test]
    fn ai_engine_breakdown_respects_maximum() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        if c.ai.iter().all(|i| i.body.is_none()) {
            println!("[skip] no AI body");
            return;
        }
        assert_eq!(c.player.race_length, -1, "race by laps");
        c.withdrawals_4bd3ec = 1;
        c.withdrawals_4bd960 = 0;
        for _ in 0..20 * SIM_HZ as u64 {
            for i in c.ai.iter_mut() {
                i.laps.cfg.race_laps = 0;
            }
            c.one_step();
        }
        let broken = c
            .ai
            .iter()
            .filter(|i| i.car.engine_temp >= lm24_engine::pits::BREAKDOWN_2094)
            .count();
        println!("broken {broken}, 4bd960 {}", c.withdrawals_4bd960);
        assert_eq!(c.withdrawals_4bd960, 1);
        assert_eq!(broken, 1);
        assert!(c.player.c2094 < lm24_engine::pits::BREAKDOWN_2094);
    }

    #[test]
    fn player_stopped_far_opponent_stays_of_outside() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        if c.ai.iter().all(|i| i.body.is_none()) {
            println!("[skip] no AI body");
            return;
        }
        c.ai[0].car.engine_temp = 0xfff000;
        c.ai[0].car.far_timer = 3000;
        c.player.car.pos[1] = c.ai[0].car.pos[1].wrapping_add(0x9000 << 6);
        c.one_step();
        println!("far {} timer {}", c.ai[0].car.far, c.ai[0].car.far_timer);
        assert!(c.ai[0].car.far, "0x474106");
        let pos = c.ai[0].car.pos;
        for _ in 0..SIM_HZ as u64 {
            c.one_step();
        }
        assert_eq!(c.ai[0].car.pos, pos, "the far car does not move");
        assert!(!c.ai[1].car.far);
    }

    #[test]
    fn opponent_dynamics_runs_before_drivers() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        if c.ai.iter().any(|i| i.body.is_none()) {
            println!("[skip] no AI body");
            return;
        }
        for _ in 0..60 {
            c.one_step();
        }
        let n = c.ai.len();
        let pedals = |c: &Race| -> Vec<_> {
            c.ai.iter().map(|i| (i.car.throttle, i.car.brake, i.car.gear, i.car.steer)).collect()
        };
        c.ai[0].car.throttle = 1234;
        let (before, vel) = (pedals(&c), c.ai[0].car.vel);
        c.ai_dynamicses(0..n);
        assert_eq!(pedals(&c), before, "the pedals belong to the driver");
        assert_ne!(c.ai[0].car.vel, vel, "the drag already ran");
        assert!(c.ai.iter().all(|i| i.dynamics.is_some()));
        c.with_body = vec![false; n];
        c.ai_drivers(0..n);
        assert!(c.ai.iter().all(|i| i.dynamics.is_none() && i.last.is_some()));
        assert_ne!(c.ai[0].car.throttle, 1234, "AiDrive wrote the pedal");
    }

    #[test]
    fn opponents_leave_tire_marks() {
        use crate::tire_marks::{race_inputs, Owner};
        let Some(mut c) = real_race(3) else {
            return;
        };
        if c.ai.iter().all(|i| i.body.is_none()) {
            println!("[skip] no AI body");
            return;
        }
        let (mut with_511, mut max_f, mut max_2190) = (0, [0i32; 4], 0i32);
        for _ in 0..40 * SIM_HZ as u64 {
            c.one_step();
            let e: Vec<_> = race_inputs(&c)
                .into_iter()
                .filter(|(d, _)| matches!(d, Owner::Opponent(_)))
                .collect();
            for (_, x) in &e {
                with_511 += usize::from(x.wheels_ran);
                for i in 0..4 {
                    max_f[i] = max_f[i].max(x.forces[i].wrapping_abs());
                }
                max_2190 = max_2190.max(x.torque);
                assert!(x.ground.iter().all(|&s| s), "the 4 cached tiles on the road");
            }
            c.marks.generate_cars(&e, c.collision_step);
        }
        for _ in 0..8 {
            c.one_step();
            c.ai[0].body.as_mut().expect("body").c_2190 = 624;
            let e: Vec<_> = race_inputs(&c)
                .into_iter()
                .filter(|(d, _)| matches!(d, Owner::Opponent(_)))
                .collect();
            c.marks.generate_cars(&e, c.collision_step);
        }
        let owners: Vec<_> = race_inputs(&c).into_iter().map(|(d, _)| d).collect();
        let created = c.marks.marks.iter().filter(|m| m.life > 0).count();
        println!("owners {owners:?} | with 511 {with_511} | max forces {max_f:?} | 2190 max {max_2190} | segments {created}");
        assert_eq!(owners.len(), c.n_in_table());
        assert!(with_511 > 0, "the +0x511 of the AI body");
        assert!(created > 0, "the opponents add segments");
        assert_eq!(c.marks.opponents.len(), c.ai.len());
    }

    #[test]
    fn player_and_race_share_rand_module() {
        use lm24_engine::particles::Random;
        let Some(mut c) = real_race(1) else {
            return;
        };
        let mut g = lm24_engine::particles::Generator::with_state(123_456);
        c.smoke.rng = g;
        c.smoke.rand_below = Draw::from_state(654_321);
        c.with_generators_in_player(|j| {
            assert_eq!(j.rng_6f239c, g, "the player receives the race's generator");
            assert_eq!(j.rng_6f23a0.state, 654_321, "and RandBelow");
            j.rng_6f239c.rand_module(100);
            j.rng_6f23a0.rand_module(0xc);
        });
        g.rand_module(100);
        assert_eq!(c.smoke.rng, g, "and returns it advanced");
        let mut b = Draw::from_state(654_321);
        b.below(0xc);
        assert_eq!(c.smoke.rand_below, b, "the same Park-Miller in both types");
        let mark = lm24_engine::particles::Generator::with_state(42);
        c.player.rng_6f239c = mark;
        for _ in 0..200 {
            c.one_step();
        }
        assert_ne!(c.player.rng_6f239c, mark);
    }

    /// `+0x1ec0` of qualifyings 10/11 (`FUN_004267c0` `0x426a68..0x426ab8`): the places that are
    /// multiples of 3 get 0, the others `RandBelow(3) + 2` in table order; type 9 and the race do
    /// not touch it.
    #[test]
    fn the_qualifying_draws_the_laps_until_the_pits() {
        let Some(mut c) = real_race(6) else {
            return;
        };
        c.kind_raw_session = 11;
        c.smoke.rand_below = Draw::from_state(4242);
        c.variant_laps_until_pits();
        let mut s = Draw::from_state(4242);
        for u in 0..=c.ai.len() {
            let expected = if u % 3 == 0 { 0 } else { s.below(3) + 2 };
            let v = match c.table_car(u) {
                Some(0) => c.player.laps.progress.lap_penalty,
                Some(k) => c.ai[k - 1].laps.progress.lap_penalty,
                None => continue,
            };
            assert_eq!(v, expected, "place {u}");
            assert!(v == 0 || (2..=4).contains(&v));
        }
        assert_eq!(c.smoke.rand_below, s, "one draw per place outside the multiples of 3");
        for kind in [5, 9] {
            let Some(mut d) = real_race(6) else {
                return;
            };
            d.kind_raw_session = kind;
            d.ai[0].laps.progress.lap_penalty = 7;
            d.variant_laps_until_pits();
            assert_eq!(d.ai[0].laps.progress.lap_penalty, 7, "type {kind}");
        }
    }

    fn real_race(how_many: usize) -> Option<Race> {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return None;
        }
        let world = lm24_engine::world::World::from_install(&root, 2).ok()?;
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            how_many,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        c.player.count = -0x1f;
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        Some(c)
    }

    /// The [`lm24_engine::ground::SolidIndex`] only speeds up the track collision: at positions over
    /// the whole `track02` (on every 40th triangle, with a car box and three headings), the search
    /// with the index gives exactly the contacts of the whole list, in the same order.
    #[test]
    fn the_solid_index_gives_the_contacts_of_the_whole_list() {
        use lm24_engine::ground::{new_contacts, new_contacts_with_index, NewDetectionInput, SolidIndex};
        let Some(c) = real_race(1) else { return };
        let ground = &c.player.ground;
        let index = SolidIndex::new(ground);
        let headings: [[i16; 9]; 3] = [
            [4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
            [0, 0, 4096, 0, 4096, 0, -4096, 0, 0],
            [2896, 0, 2896, 0, 4096, 0, -2896, 0, 2896],
        ];
        let limits = [-1000, 1000, -400, 400, -2400, 2400];
        let (mut positions, mut with_contact) = (0, 0);
        for t in ground.iter().step_by(40) {
            let Some(loc) = t.local else { continue };
            let Some(po) = loc.pos_object_u else { continue };
            let base: [i32; 3] = std::array::from_fn(|k| i32::from(loc.vertices[0][k]) + po[k]);
            for (r, orient) in headings.iter().enumerate() {
                let pos_body_u = [base[0] + 300 * r as i32, base[1] + 200, base[2] - 500];
                let e = NewDetectionInput {
                    pos_body_u,
                    orient,
                    delta_loc: [0, -40, 120],
                    limits,
                    previous: &[],
                    persistent: false,
                };
                let all = new_contacts(ground, &e);
                assert_eq!(new_contacts_with_index(ground, Some(&index), &e), all, "at {pos_body_u:?}");
                positions += 1;
                with_contact += usize::from(!all.list.is_empty());
            }
        }
        println!("{positions} positions, {with_contact} with contacts");
        assert!(positions > 500 && with_contact > 50, "{positions} positions, {with_contact} with contacts");
    }

    fn cup_grid() -> FrontendGrid {
        FrontendGrid {
            session_kind: 2,
            list: vec![1, 2, 3, 4, 5, 8, 9, 10],
            order: vec![2, 10, 9, 8, 5, 4, 3, 1],
            player: 2,
            rain_20e60: None,
            laps_20e48: 3,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            hour_and_scale: [0xc4e0, 0, 0],
            weather_20e4c: 0,
        }
    }

    #[test]
    fn cars_slot_frontend_grid_and_session_spacing() {
        let ls = [1, 2, 3, 4, 5, 8, 9, 10, 11, 12];
        let s = SessionGrid::from_frontend(&cup_grid(), &ls).unwrap();
        assert_eq!(s.n, 8);
        assert_eq!(s.player_slot, Some(0), "the player at order[0] gets the last slot");
        assert_eq!(s.spacing, GridSpacing { spacing: 0x1ce8, recoil: 3700 });
        assert_eq!(s.ai.len(), 7);
        assert_eq!(s.ai[0], (1, 7), "1 is the last of the order: the front");
        let practice = FrontendGrid { session_kind: 0, list: vec![2], order: vec![2], player: 2, rain_20e60: None, laps_20e48: 0, race_20e44: 1, test_car_20c78: false, targets_20a0c: lm24_engine::frontend::START_TARGETS, hour_and_scale: [0xc4e0, 0, 0], weather_20e4c: 0 };
        let p = SessionGrid::from_frontend(&practice, &ls).unwrap();
        assert_eq!((p.n, p.player_slot, p.ai.len()), (1, Some(0), 0));
        let without = FrontendGrid { player: 77, ..cup_grid() };
        assert!(SessionGrid::from_frontend(&without, &ls).is_none());
        let quali = SessionGrid::from_frontend(&FrontendGrid { session_kind: 10, ..cup_grid() }, &ls)
            .unwrap();
        assert_eq!((quali.n, quali.ai.len()), (8, 7));
        let e = quali.with_lap_length(13_000).spacing;
        assert_eq!(e, GridSpacing { spacing: 1300 * 0xb9, recoil: 0x2422 });
        let cup = SessionGrid::from_frontend(&cup_grid(), &ls).unwrap();
        assert_eq!(cup.with_lap_length(13_000), cup, "kind 2 does not depend on the lap");
    }

    #[test]
    fn demo_mount_if_without_player_and_camera_follows_one_car() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let g = FrontendGrid { session_kind: 8, order: vec![0; 8], player: 0, ..cup_grid() };
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).expect("kind 8 grid");
        assert!(grid.without_player);
        assert_eq!(grid.ai.iter().map(|c| c.1).collect::<Vec<_>>(), (0..8).collect::<Vec<_>>());
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR01",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert!(c.without_player());
        assert_eq!((c.ai.len(), c.n_in_table(), c.variant_laps()), (8, 8, 999));
        assert!(!c.track_cameras.is_empty(), "the .ls of track 2 has cameras");
        assert!(c.cars_to_draw().iter().all(|d| !d.is_player));
        c.release_start();
        let mut s = crate::demo_camera::DemoCameraState::default();
        let mut g = lm24_engine::particles::Generator::with_state(7);
        let mut last = None;
        for _ in 0..400 {
            c.one_step();
            let cars = c.camera_cars();
            let e = crate::demo_camera::DemoCameraInput {
                cars: &cars,
                cameras: &c.track_cameras,
                order: &c.order_in_track,
                laps_4bd96c: c.variant_laps(),
                fixed_car_4a9330: None,
                fog_6fd856: false,
                visible_6fd54c: 1,
                pause: false,
            };
            last = crate::demo_camera::demo_camera(&mut s, &e, &mut g);
        }
        assert!(last.is_some());
        let cars = c.camera_cars();
        assert!(
            cars[s.car_4bc634].ai_speed.abs() >= crate::demo_camera::MINIMUM_SPEED,
            "the camera follows a car that moves ({:?})",
            s
        );
        let mut indices = c.order_in_track.index_544.clone();
        indices.sort();
        assert_eq!(indices, (0..8).collect::<Vec<_>>(), "+0x544 is a permutation");
    }

    #[test]
    fn cup_grid_race_puts_8_cars_in_its_slots() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let grid = SessionGrid::from_frontend(&cup_grid(), &ls_car_ids(&root))
            .expect("the cup grid is mounted with lmcars.ls");
        let c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let p = c.start_positions();
        assert_eq!(p.len(), 8);
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = ((p[i][0] - p[j][0]).powi(2) + (p[i][2] - p[j][2]).powi(2)).sqrt();
                assert!(d > 0.5, "cars {i} and {j} start {d} E apart");
            }
        }
        let practice = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let q = practice.start_positions()[0];
        let d = ((p[0][0] - q[0]).powi(2) + (p[0][2] - q[2]).powi(2)).sqrt();
        println!("player in slot 0 of 8: {d:.3} E behind the Practice place");
        assert!(d > 10.0 && d < 13.0, "{d}");
    }

    #[test]
    fn swap_9_to_3_redoes_grid_how_from_kind_3() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let ls = ls_car_ids(&root);
        let mount = |kind: u32| {
            let g = FrontendGrid { session_kind: kind, ..cup_grid() };
            Race::from_grid_world(
                &world,
                &root,
                "LMCAR02",
                &SessionGrid::from_frontend(&g, &ls).unwrap(),
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            )
        };
        let mut nine = mount(9);
        let three = mount(3);
        assert!(nine.ai.iter().all(|c| c.car.far) && !nine.player.car.far, "0x426321");
        assert!(three.ai.iter().all(|c| !c.car.far));
        let before = nine.start_positions();
        assert_ne!(before, three.start_positions(), "9 has another spacing (0x4844)");
        assert_eq!(nine.mesh_starts(), before);
        nine.change_session_kind(3);
        assert_eq!(nine.session_grid.spacing, three.session_grid.spacing);
        assert_eq!(nine.start_positions(), three.start_positions());
        // The meshes were baked on kind 9's places and are not rebuilt: the drawing undoes those.
        assert_eq!(nine.mesh_starts(), before);
        assert_eq!(nine.player.initial_direction, three.player.initial_direction);
        nine.restart();
        assert_eq!(nine.player.initial_position, three.player.initial_position);
        assert!(nine.ai.iter().all(|c| !c.car.far), "the 0x4270e3 of kind 3 sets 0");
    }

    #[test]
    fn restart_puts_variant_512() {
        let mut c = crate::simulation_binding::tests::race(3);
        assert!(!c.ai.is_empty());
        c.change_session_kind(9);
        c.restart();
        assert!(c.ai.iter().all(|i| i.car.far) && !c.player.car.far);
        c.change_session_kind(3);
        c.restart();
        assert!(c.ai.iter().all(|i| !i.car.far));
    }

    #[test]
    fn restart_guard_24f0_and_9_10_11_put_player_to_minus_1() {
        let mut c = crate::simulation_binding::tests::race(3);
        c.change_session_kind(3);
        c.player.laps.progress.best_lap = 1234;
        for i in c.ai.iter_mut() {
            i.laps.progress.best_lap = 2280;
        }
        c.restart();
        assert_eq!(c.player.laps.progress.best_lap, 1234);
        assert!(c.ai.iter().all(|i| i.laps.progress.best_lap == 2280));
        c.change_session_kind(9);
        c.restart();
        assert_eq!(c.player.laps.progress.best_lap, -1);
    }

    #[test]
    fn qualify_and_track_t1_in_car_block() {
        let ls = lm24_data::ls::LevelScript::parse(
            "CAR A x
QUALIFY 2 100 1 1
QUALIFY 3 200 2 2
CAR B y
QUALIFY 2 300 3 3
",
        );
        let q = |m: &str, p: i32| simulation::controls_qualify(Some(&ls), m, Some(p));
        assert_eq!((q("A", 2), q("A", 3), q("B", 2)), (100, 200, 300));
        assert_eq!(q("A", 4), crate::qualifying::WITHOUT_QUALIFY_24F0);
        assert_eq!(simulation::track_number("track22"), Some(2), "above 0x14 it subtracts 0x14");
        let root = lm24_core::game_dir::root();
        if lm24_core::game_dir::exists(&root) {
            assert_eq!(simulation::car_qualify(&root, "LMCAR02", "track02"), 2280);
        }
    }

    /// The 1st loop of the mode variant draws each opponent's `+0x21c8` (`RandModulo(30) + 30`,
    /// from the race `RandModulo`) before the tyre draw of `FUN_00420fa0`. In modes 0 and 1,
    /// `FUN_00420fa0` also runs in that loop (one extra draw per car); in 8 it runs only there.
    #[test]
    fn variant_draws_21c8_before_the_420fa0_tyres() {
        use lm24_engine::particles::Random;
        for kind in [3, 1, 8] {
            let Some(mut c) = real_race(4) else {
                println!("[skip] no game installation");
                return;
            };
            c.kind_raw_session = kind;
            c.smoke.rng = Generator::with_state(4242);
            let mut g = Generator::with_state(4242);
            let n = c.ai.len();
            assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), n);
            let mut expected = Vec::new();
            for _ in 0..n {
                expected.push(g.rand_module(30) + 30);
                if matches!(kind, 1 | 8) {
                    g.rand_module(100);
                }
            }
            if kind != 8 {
                for _ in 0..n {
                    g.rand_module(100);
                }
            }
            assert_eq!(c.hysteresis_21c8, expected, "kind {kind}");
            assert!(expected.iter().all(|h| (30..60).contains(h)));
            assert_eq!(c.smoke.rng, g, "kind {kind}: the draws in this order and none more");
            let f = c.headlight_hysteresis();
            assert_eq!((f[0], &f[1..]), (0, &expected[..]), "the player does not draw");
        }
    }

    /// With the race options on the grid, the load runs `FUN_00425da0` of 9/10/11 before the
    /// settling (`FUN_004235d0` calls the variant before the 61 steps and the race tyres), so the
    /// pole already exists when `from_grid_world` returns.
    #[test]
    fn load_with_options_runs_425da0_before_settling() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install_with_index(&root, 2, Some(4)) else {
            return;
        };
        let quali = FrontendGrid { session_kind: 9, ..cup_grid() };
        let mut grid = SessionGrid::from_frontend(&quali, &ls_car_ids(&root)).unwrap();
        grid.race_options = Some(crate::simulation::RaceOptions::default());
        let c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.ai.is_empty() {
            return;
        }
        assert!(c.qualifying_pole.is_some(), "FUN_00425da0 already ran inside the load");
        assert_eq!(c.hysteresis_21c8.len(), c.ai.len());
    }

    #[test]
    fn session_9_puts_qualifying_times_and_restart_accumulates() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install_with_index(&root, 2, Some(4)) else {
            return;
        };
        let quali = FrontendGrid { session_kind: 9, ..cup_grid() };
        let grid = SessionGrid::from_frontend(&quali, &ls_car_ids(&root)).unwrap();
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.ai.is_empty() {
            return;
        }
        let initial: Vec<i32> = c
            .ai
            .iter()
            .map(|i| simulation::car_qualify(&root, &i.model, "track02"))
            .collect();
        assert!(c.ai.iter().zip(&initial).all(|(i, &t)| i.laps.progress.best_lap == t));
        assert_eq!(c.player.laps.progress.best_lap, -1);
        c.player.set_race_options(crate::simulation::RaceOptions::default());
        c.pits_in_load();
        let (pole, partial) = c.qualifying_pole.expect("FUN_00425da0 runs with sky 4");
        assert!(partial.is_some(), "track02 has SPLITS");
        let cond = crate::qualifying::QualifyingConditions {
            rain_6eae14: c.ai_tire_weather.and_then(|k| k.rain).unwrap(),
            sky_6eabf8: c.sky_6eabf8.unwrap(),
            pits_6eac28: i32::from(c.player.race_options.pits_on),
            pro_6eae10: i32::from(c.player.race_options.pro),
        };
        let base = |t: i32| {
            let mut without = DrawZero;
            crate::qualifying::qualifying_time(t, &cond, &mut without)
        };
        let after: Vec<i32> = c.ai.iter().map(|i| i.laps.progress.best_lap).collect();
        println!("session 9 track02: initial {initial:?} after {after:?} pole {pole} ({cond:?})");
        for (&a, &d) in initial.iter().zip(&after) {
            assert!((base(a) - 14..=base(a) + 14).contains(&d), "{a} -> {d}");
        }
        assert_eq!(pole, *after.iter().min().unwrap());
        c.restart();
        assert_eq!(c.player.laps.progress.best_lap, -1);
        for (i, &d) in c.ai.iter().zip(&after) {
            let t = i.laps.progress.best_lap;
            assert!((base(d) - 14..=base(d) + 14).contains(&t), "restart: {d} -> {t}");
        }
    }

    #[test]
    fn menu_factors_change_opponent_gait() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let run = |k: f32| {
            let g = FrontendGrid { session_kind: 3, race_20e44: 4, ..cup_grid() };
            let g = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).unwrap();
            let mut c = Race::from_grid_world(
                &world,
                &root,
                "LMCAR02",
                &g,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            assert_eq!(c.player.laps.cfg.race_laps, 4);
            assert!(c.ai.iter().all(|i| i.laps.cfg.race_laps == 4));
            let mut o = c.player.race_options;
            o.ai_factors = ai::AiFactors { c15e0: k, c15e4: k, c1a6c: k };
            c.player.set_race_options(o);
            c.release_start();
            c.player.count = -1000;
            for _ in 0..1500 {
                c.one_step();
            }
            let d: Vec<_> = c.ai.iter().map(|i| i.laps.progress.sim.total_distance).collect();
            println!("factor {k}: distances {d:?} positions {:?}", c.standings.position_2558);
            d.iter().map(|&x| i64::from(x)).sum::<i64>()
        };
        let (full, middle) = (run(1.0), run(0.7));
        assert!(middle * 10 < full * 9, "{middle} against {full}");
    }

    #[test]
    fn session_11_uses_sky_0_and_frontend_rain() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install_with_index(&root, 7, Some(0)) else {
            return;
        };
        let g = FrontendGrid { session_kind: 11, rain_20e60: Some(1), ..cup_grid() };
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).unwrap();
        assert_eq!(grid.rain_20e60, Some(1));
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.ai.is_empty() {
            return;
        }
        assert_eq!(c.sky_6eabf8, Some(0));
        assert_eq!(c.ai_tire_weather.and_then(|k| k.rain), Some(1));
        c.player.set_race_options(crate::simulation::RaceOptions::default());
        c.pits_in_load();
        let (pole, _) = c.qualifying_pole.expect("FUN_00425da0 runs in 11");
        println!("session 11 track07: pole {pole}");
        assert_eq!(c.player.laps.progress.best_lap, -1);
        assert_eq!(c.player.laps.cfg.race_laps, 3);
        assert!(c.ai.iter().all(|i| i.laps.cfg.race_laps == 3));
        c.change_session_kind(5);
        assert_eq!(c.player.laps.cfg.race_laps, 300_000);
        assert_eq!(c.player.race_length, 300_000);
    }

    #[test]
    fn the_24_hours_race_mount_grid_24() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(t) =
            lm24_data::car_table::CarTable::open(root.join("Bin").join("frontend.dll"))
        else {
            return;
        };
        let mut m = lm24_engine::frontend::Menus::default();
        m.teams_that_exist = t.cars.iter().map(|c| c.number as u8).collect();
        m.campaign.careers[usize::from(lm24_engine::frontend::REGION_LE_MANS)].player_team = 2;
        m.go_to(lm24_engine::frontend::LE_MANS_TRACK);
        m.mut_block().selected = 1;
        m.run_step(lm24_engine::frontend::Input::Confirm);
        let g = FrontendGrid::from_game(&m.game);
        assert_eq!((g.session_kind, g.list.len(), g.player), (5, 24, 2));
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).expect("is built");
        println!("24h: {} cars, player in slot {:?}, ai {:?}", grid.n, grid.player_slot, grid.ai);
        let Ok(world) = lm24_engine::world::World::from_install_with_index(&root, 7, Some(0)) else {
            return;
        };
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        println!("24h: {} opponents created", c.ai.len());
        assert_eq!(c.ai.len() + 1, grid.n as usize);
        let p = c.start_positions();
        let mut less = (f32::MAX, 0, 0);
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = ((p[i][0] - p[j][0]).powi(2) + (p[i][2] - p[j][2]).powi(2)).sqrt();
                if d < less.0 {
                    less = (d, i, j);
                }
            }
        }
        println!("24h: the smallest distance at the start is {:.3} E (cars {} and {})", less.0, less.1, less.2);
        if let Some(b) = c.player.collision.body_box {
            let e = |v: i32| v as f32 / crate::simulation::WORLD_UNITS_PER_POS;
            println!(
                "24h: body box in E: x {:.3}..{:.3}, z {:.3}..{:.3}",
                e(b.min[0]), e(b.max[0]), e(b.min[2]), e(b.max[2])
            );
        }
        assert!(less.0 > 0.5, "cars {} and {} start {} E apart", less.1, less.2, less.0);
        c.release_start();
        let t0 = std::time::Instant::now();
        for _ in 0..120 {
            c.one_step();
        }
        println!("24h: 120 steps with {} cars in {:?}", grid.n, t0.elapsed());
    }

    #[test]
    fn championship_qualifying_carries_sky_and_frontend_rain() {
        use lm24_engine::frontend as fe;
        let root = lm24_core::game_dir::root();
        let Some(seasons) = fe::install_calendar() else {
            return;
        };
        let mut m = fe::Menus::default();
        m.campaign.seasons = seasons;
        m.campaign.region = 0;
        m.campaign.player_team = 2;
        m.campaign.standings = [2u8, 1, 3, 4, 5, 8, 9, 10]
            .iter()
            .map(|&t| lm24_data::sav::Standing { team_id: t, points: 0 })
            .collect();
        m.go_to(fe::NEXT_RACE);
        m.mut_block().selected = 0;
        assert!(m.run_step(fe::Input::Confirm).contains(&fe::Request::OpenRace));
        let sky = crate::menus::frontend_sky_index(&m.game);
        println!(
            "championship: kind {} track {} weather {} c44 {:#x} sky {sky:?} rain {:?}",
            m.game.session_kind, m.game.track_number, m.game.weather, m.game.fields.c44, m.game.rain_20e60
        );
        assert_eq!(m.game.session_kind, 9);
        let g = FrontendGrid::from_game(&m.game);
        let grid = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).expect("is built");
        let Ok(world) = lm24_engine::world::World::from_install_with_index(&root, m.game.track_number, sky)
        else {
            return;
        };
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.player.set_race_options(crate::simulation::RaceOptions::default());
        c.pits_in_load();
        println!("championship: pole {:?}", c.qualifying_pole.map(|p| p.0));
        assert_eq!(c.qualifying_pole.is_some(), sky.is_some() && !c.ai.is_empty());
    }

    struct DrawZero;
    impl lm24_engine::particles::Random for DrawZero {
        fn rand_module(&mut self, _n: i32) -> i32 {
            0
        }
    }

    #[test]
    fn session_10_race_puts_8_cars_with_lap_spacing() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let quali = FrontendGrid { session_kind: 10, ..cup_grid() };
        let grid = SessionGrid::from_frontend(&quali, &ls_car_ids(&root)).unwrap();
        let c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let Some(comp) = c.path.node_track.as_ref().map(|p| p.length_1aa8) else {
            return;
        };
        let e = grid.with_lap_length(comp).spacing;
        println!("session 10 on track02: DAT_006c1aa8 {comp} | spacing {} setback {}", e.spacing, e.recoil);
        assert!(e.spacing > 0);
        let p = c.start_positions();
        assert_eq!(p.len(), 8);
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = ((p[i][0] - p[j][0]).powi(2) + (p[i][2] - p[j][2]).powi(2)).sqrt();
                assert!(d > 0.5, "cars {i} and {j} start {d} E apart");
            }
        }
    }

    #[test]
    fn one_thrown_opponent_against_wall_matches_and_not_crosses() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        let (contacts, minimum) = throw_opponent_against_wall(&mut c);
        assert!(contacts > 0, "the opponent did not touch the wall");
        assert!(minimum > 0.0, "the opponent went through the wall: {minimum} E");
    }

    #[test]
    fn opponent_that_matches_in_wall_stays_dented_with_pits_and_pro() {
        let run = |pits_e_pro: bool| {
            let mut c = real_race(2)?;
            c.player.race_options.pits_on = pits_e_pro;
            c.player.race_options.pro = pits_e_pro;
            let (contacts, _) = throw_opponent_against_wall(&mut c);
            Some((contacts, c.ai[0].car.damage_zones, c.shock_damage))
        };
        let Some((contacts, zones, n)) = run(true) else {
            return;
        };
        println!("contacts {contacts} | damages {n} | opponent's zones {zones:?}");
        assert!(contacts > 0, "it hit");
        assert!(n > 0 && zones.iter().any(|&v| v > 0), "the dented opponent: {zones:?}");
        let (_, zones, n) = run(false).unwrap();
        assert_eq!((n, zones), (0, [0; 12]), "Practice without Pits/Pro: no damage");
    }

    fn throw_opponent_against_wall(c: &mut Race) -> (u32, f32) {
        assert!(c.ai[0].collision.body_box.is_some(), "the object box of the model");
        let p0 = c.ai[0].world_position();
        let ground = c.player.ground.clone();
        let side = lm24_data::car_sim::local_to_world(&c.ai[0].car.orient, [4096, 0, 0])
            .map(|v| v as f32 / 4096.0);
        let a = [p0[0], p0[1] + 0.3, p0[2]];
        let (dir, wall) = [1.0f32, -1.0]
            .into_iter()
            .filter_map(|s| {
                let d = side.map(|v| v * s);
                let b = [a[0] + d[0] * 20.0, a[1], a[2] + d[2] * 20.0];
                lm24_engine::ground::solid_contact(&ground, a, b).map(|k| (d, k))
            })
            .min_by(|x, y| x.1.t.total_cmp(&y.1.t))
            .expect("a wall beside the grid");
        let plane = ground[wall.index].plane;
        let s = if plane.distance(p0) >= 0.0 { 1.0f32 } else { -1.0 };
        let u = |x: f32| (x * simulation::WORLD_UNITS_PER_POS) as i32;
        c.ai[0].car.vel = [u(dir[0] * 0.15), 0, u(dir[2] * 0.15)];
        let mut contacts = 0;
        let mut minimum = f32::MAX;
        for _ in 0..2 * SIM_HZ as u64 {
            c.one_step();
            if c.ai[0].collision.wall_contact.is_some() {
                contacts += 1;
            }
            let q = c.ai[0].world_position();
            let far = ((q[0] - wall.point[0]).powi(2) + (q[2] - wall.point[2]).powi(2)).sqrt();
            if far < 1.5 {
                minimum = minimum.min(plane.distance(q) * s);
            }
        }
        println!(
            "wall {} at {:.2} E (material {}) | steps with contact {contacts} | smallest distance from the centre to the plane {minimum:.3} E",
            wall.index,
            wall.t * 20.0,
            wall.material_code
        );
        (contacts, minimum)
    }

    #[test]
    fn one_thrown_opponent_against_player_matches_and_not_crosses() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        let f = lm24_data::car_sim::local_to_world(&c.player.car.orient, [0, 0, 4096]);
        let mut a = c.player.car.clone();
        a.driver = Driver::Ai;
        for k in 0..3 {
            a.pos[k] = c.player.car.pos[k] - f[k] * 64 * 2048 / 4096;
            a.prev_pos[k] = a.pos[k];
            a.vel[k] = f[k] * 64 * 60 / 4096;
        }
        c.ai[0].car = a;
        c.without_traffic = true;
        let mut less = f32::MAX;
        let mut more_live = 0;
        for _ in 0..(3 * SIM_HZ as u64) {
            c.one_step();
            let (p, q) = (c.player.world_position(), c.ai[0].world_position());
            let d = ((p[0] - q[0]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            less = less.min(d);
            more_live = more_live.max(c.smoke.sparks.live());
        }
        println!(
            "collisions {} | smallest distance between centres {less:.3} E | state {:?} | sparks lit {} (at most {more_live} alive)",
            c.shocks_between_cars,
            c.collisions.iter().map(|e| (e.c508, e.c4b0)).collect::<Vec<_>>(),
            c.smoke.lit_sparks
        );
        assert!(c.shocks_between_cars > 0, "collided");
        assert!(c.smoke.lit_sparks > 0, "the collision lights sparks");
        assert!(less > 0.09, "the rear car went through the front one: {less} E");
    }

    fn throw_one_against_other(
        c: &mut Race,
        side: [i32; 3],
        distance: i32,
        v: i32,
        of_front: bool,
    ) -> (u64, f32, f32) {
        let j = c.player.car.clone();
        let d = lm24_data::car_sim::local_to_world(&j.orient, side.map(|x| x * 4096));
        let mut a = j.clone();
        a.driver = Driver::Ai;
        if of_front {
            for i in [0, 2, 3, 5, 6, 8] {
                a.orient[i] = -a.orient[i];
                a.previous_orient[i] = -a.previous_orient[i];
            }
        }
        for k in 0..3 {
            a.pos[k] = j.pos[k] + d[k] * 64 * distance / 4096;
            a.prev_pos[k] = a.pos[k];
            a.vel[k] = -d[k] * 64 * v / 4096;
            c.player.car.vel[k] = d[k] * 64 * v / 4096;
        }
        c.ai[0].car = a;
        c.without_traffic = true;
        let mut less = f32::MAX;
        let mut advance_less = f32::MAX;
        let du = d.map(|x| x as f32 / 4096.0);
        for this_step in 0..(2 * SIM_HZ as u64) {
            c.one_step();
            if this_step == 0 {
                let fa = lm24_data::car_sim::local_to_world(&c.ai[0].car.orient, [0, 0, 4096]);
                let fj = lm24_data::car_sim::local_to_world(&c.player.car.orient, [0, 0, 4096]);
                let dot = (fa[0] as i64 * fj[0] as i64 + fa[2] as i64 * fj[2] as i64) >> 12;
                println!("after the 1st step: opponent's front . player's front = {dot}");
            }
            let (p, q) = (c.player.world_position(), c.ai[0].world_position());
            less = less.min(((p[0] - q[0]).powi(2) + (p[2] - q[2]).powi(2)).sqrt());
            advance_less = advance_less.min((q[0] - p[0]) * du[0] + (q[2] - p[2]) * du[2]);
        }
        println!(
            "side {side:?} head-on {of_front} at {v} u/step: collisions {} | smallest distance between centres {less:.3} E | smallest advance along the side {advance_less:.3} E | final vel player {:?} opponent {:?}",
            c.shocks_between_cars, c.player.car.vel, c.ai[0].car.vel
        );
        (c.shocks_between_cars, less, advance_less)
    }

    fn box_half(c: &mut Race, axis: usize) -> f32 {
        let b = c.shadow_box_of(0).expect("the player's box");
        let (lo, hi) = (b[2 * axis] as f32, b[2 * axis + 1] as f32);
        println!("player's box {b:?}: axis {axis} from {lo} to {hi} u");
        (hi - lo) / 2.0 / 4096.0
    }

    #[test]
    fn two_thrown_cars_of_front_one_against_other_not_if_cross() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        let middle = box_half(&mut c, 2);
        let (shocks, less, advance) = throw_one_against_other(&mut c, [0, 0, 1], 1024, 60, true);
        assert!(shocks > 0, "collided");
        assert!(advance > 0.0, "the opponent passed behind the player: {advance} E");
        assert!(less > middle, "they went through each other: {less} E (half length {middle} E)");
    }

    #[test]
    fn side_two_thrown_cars_one_against_other_not_if_cross() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        let middle = box_half(&mut c, 0);
        let (shocks, less, _) = throw_one_against_other(&mut c, [1, 0, 0], 512, 40, false);
        assert!(shocks > 0, "collided");
        assert!(less > middle, "they went through each other: {less} E (half width {middle} E)");
    }

    #[test]
    fn wall_sparks_wait_by_lod_550_0_minus_in_camera_car() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        assert_eq!(c.ai[0].car.lod_550, 5, "FUN_00421470 sets it to 5");
        assert_eq!(c.player.car.lod_550, 5);
        let impact = |car: &CarState| crate::simulation::ImpactWithTrack {
            arm: [0; 3],
            point: car.pos.map(|v| v >> 6),
            impulse: 0x1000,
            friction: 0,
            sparks: true,
            material: 0,
        };
        let e = impact(&c.ai[0].car);
        c.ai[0].collision.impacts_with_track.push(e);
        c.impacts_with_track();
        assert_eq!(c.smoke.sparks.live(), 0, "with +0x550 at 5, no sparks");
        let e = impact(&c.player.car);
        c.player.collision.impacts_with_track.push(e);
        c.impacts_with_track();
        assert_eq!(c.smoke.sparks.live(), 8, "the camera's car lights them anyway");
        c.zero_lod_550();
        assert_eq!((c.player.car.lod_550, c.ai[0].car.lod_550), (0, 0));
        let e = impact(&c.ai[0].car);
        c.ai[0].collision.impacts_with_track.push(e);
        c.impacts_with_track();
        assert_eq!(c.smoke.sparks.live(), 16);
        c.ai[0].car.lod_550 = 5;
        c.ai[0].car.far = true;
        c.zero_lod_550();
        assert_eq!(c.ai[0].car.lod_550, 5);
    }

    #[test]
    fn restart_clears_radio_interval_minus_in_mode_8() {
        let Some(mut c) = real_race(2) else {
            return;
        };
        c.notice_9fe41c = 0x96;
        c.restart();
        assert_eq!(c.notice_9fe41c, 0);
        c.session.dat_6ea98c = 8;
        c.notice_9fe41c = 0x50;
        c.restart();
        assert_eq!(c.notice_9fe41c, 0x50);
    }

    #[test]
    fn shock_between_cars_near_camera_makes_sound_and_radio() {
        let run = |with_camera: bool| {
            let mut c = real_race(2)?;
            let f = lm24_data::car_sim::local_to_world(&c.player.car.orient, [0, 0, 4096]);
            let mut a = c.player.car.clone();
            a.driver = Driver::Ai;
            for k in 0..3 {
                a.pos[k] = c.player.car.pos[k] - f[k] * 64 * 2048 / 4096;
                a.prev_pos[k] = a.pos[k];
                a.vel[k] = f[k] * 64 * 60 / 4096;
            }
            c.ai[0].car = a;
            c.without_traffic = true;
            if with_camera {
                c.camera_6fd418 = Some(c.player.car.pos.map(|v| v >> 6));
            }
            let mut sounds = Vec::new();
            let mut radios = Vec::new();
            for _ in 0..(3 * SIM_HZ as u64) {
                c.one_step();
                sounds.append(&mut c.impact_sounds);
                radios.extend(
                    c.smoke.with_play_requests.drain(..).filter(|&r| r == 0x93 || r == 0x94),
                );
            }
            println!(
                "camera {with_camera}: collisions {} | sounds {:?} | radios {radios:x?} | 9fe41c {}",
                c.shocks_between_cars,
                sounds.iter().map(|s| (s.id_5b4, s.effect.id, s.effect.volume)).collect::<Vec<_>>(),
                c.notice_9fe41c
            );
            Some((c.shocks_between_cars, sounds, radios, c.notice_9fe41c))
        };
        let Some((shocks, sounds, radios, notice)) = run(true) else {
            return;
        };
        assert!(shocks > 0, "collided");
        assert!(
            sounds.iter().any(|s| matches!(s.effect.id, 0x1e | 0x21) && s.effect.volume > 0),
            "the collision makes a sound"
        );
        assert_eq!(radios.len(), 1, "{radios:x?}");
        assert_eq!(notice, 0x96);
        let (_, sounds, radios, notice) = run(false).unwrap();
        assert!(sounds.is_empty(), "without a camera there is no touch or wall sound: {sounds:?}");
        assert!(radios.is_empty());
        assert_eq!(notice, 0);
    }

    #[test]
    fn crash_per_behind_dents_rear_of_one_and_front_of_other() {
        let run = |pits_e_pro: bool| {
            let mut c = real_race(2)?;
            c.player.race_options.pits_on = pits_e_pro;
            c.player.race_options.pro = pits_e_pro;
            let f = lm24_data::car_sim::local_to_world(&c.player.car.orient, [0, 0, 4096]);
            let mut a = c.player.car.clone();
            a.driver = Driver::Ai;
            for k in 0..3 {
                a.pos[k] = c.player.car.pos[k] - f[k] * 64 * 2048 / 4096;
                a.prev_pos[k] = a.pos[k];
                a.vel[k] = f[k] * 64 * 250 / 4096;
            }
            c.ai[0].car = a;
            for _ in 0..(3 * SIM_HZ as u64) {
                c.one_step();
            }
            Some((c.player.car.damage_zones, c.ai[0].car.damage_zones, c.shock_damage))
        };
        let Some((j, a, n)) = run(true) else {
            return;
        };
        println!("damages {n} | player {j:?} | opponent {a:?}");
        assert!(n > 0, "there was damage");
        assert!(j[..8].iter().any(|&v| v > 0), "the player dented at the rear or the middle: {j:?}");
        assert!(j[8..].iter().all(|&v| v == 0), "not at the player's front: {j:?}");
        assert!(a[8..].iter().any(|&v| v > 0), "the opponent's front: {a:?}");
        assert!(a[..8].iter().all(|&v| v == 0), "only the opponent's front: {a:?}");
        let (j, a, n) = run(false).unwrap();
        assert_eq!((n, j, a), (0, [0; 12], [0; 12]), "Practice without Pits/Pro: no damage");
    }

    #[test]
    fn impact_in_track_dents_corner_and_lights_sparks() {
        let Some(mut c) = real_race(0) else {
            return;
        };
        let box_ = c.player.collision.body_box.expect("the box of LMCAR02");
        let with_sparks: Vec<usize> = (0..12u8)
            .filter(|&m| c.player.contact_material(m).sparks)
            .map(usize::from)
            .collect();
        println!("track02: materials with sparks (+0x65) {with_sparks:?}");
        let corner = [box_.max[0], box_.min[1], box_.max[2]].map(|v| v >> 6);
        let impact = crate::simulation::ImpactWithTrack {
            arm: corner,
            point: c.player.car.pos.map(|v| v >> 6),
            impulse: 0x1000,
            friction: 0,
            sparks: true,
            material: 0,
        };
        c.player.collision.impacts_with_track.push(impact);
        c.impacts_with_track();
        assert_eq!(c.player.car.damage_zones, [0; 12], "Practice without Pits Pro: no damage");
        assert_eq!(c.smoke.sparks.live(), 8);
        let sounds = std::mem::take(&mut c.impact_sounds);
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].id_5b4, car_sound_id(&c.car_name));
        assert_eq!((sounds[0].effect.id, sounds[0].effect.volume, sounds[0].effect.pitch), (0x1e, 1982, 22050));
        assert_eq!(sounds[0].position_u, c.player.car.pos.map(|v| v >> 6));
        c.session.dat_6ea98c = 2;
        c.player.collision.impacts_with_track.push(impact);
        c.impacts_with_track();
        let z = c.player.car.damage_zones;
        println!("box {box_:?} | corner {corner:?} | zones {z:?}");
        assert_eq!(z[10], 1, "{z:?}");
        assert_eq!(z.iter().sum::<i32>(), 1);
    }

    #[test]
    fn each_cup_opponent_moves_with_its_model() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let grid = SessionGrid::from_frontend(&cup_grid(), &ls_car_ids(&root))
            .unwrap();
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &grid,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert_eq!(c.session.dat_6ea98c, 2);
        c.release_start();
        c.player.count = -0x1f;
        for _ in 0..(30 * SIM_HZ as u64) {
            c.one_step();
        }
        let n = c.path.nodes.len() as u64;
        for (k, i) in c.ai.iter().enumerate() {
            let p = i.pieces.as_ref().expect("each opponent has its own model");
            println!(
                "opponent {k}: {} | ceiling {:#x} scale {} | {} nodes in 30 s ({:.2} laps) | no ground {} | fewer wheels {} | max deviation {:.2} E",
                p.name,
                i.cfg.speed_cap,
                i.cfg.speed_scale,
                i.node_advances,
                i.node_advances as f64 / n as f64,
                i.steps_without_ground,
                i.steps_with_wheels_to_minus,
                i.max_deviation_to_path
            );
            assert_eq!(Some(p.name.as_str()).map(lm24_engine::grid::name_id), Some(Some(grid.ai[k].0)));
            assert!(i.body.is_some(), "{}: the AI body turned on", p.name);
            println!(
                "  drawing: mesh {} ({} faces) | offset {:?} E | shadow {:?}",
                p.car.name,
                p.car.mesh.faces.len(),
                c.drawing_deviation_of(k + 1),
                c.shadow_box_of(k + 1)
            );
            assert!(p.car.name.eq_ignore_ascii_case(&p.name), "{}", p.car.name);
            assert!(c.shadow_box_of(k + 1).is_some(), "{}: the shadow", p.name);
            assert_eq!(i.model, p.name);
            let ls = lm24_data::ls::LevelScript::open(
                game_dir::data_dir(&root).join("lmcars").join("lmcars.ls"),
            )
            .unwrap();
            let set = lm24_data::engine_audio::sets_per_model(&ls)
                .get(&p.name.to_ascii_uppercase())
                .copied();
            println!(
                "  sound: key {:?} | SAMPLESET {set:?}",
                crate::sound::engine_key(&i.model)
            );
            assert!(set.is_some(), "{}: SAMPLESET", p.name);
            assert!(i.node_advances > 20, "{}: covered {} nodes", p.name, i.node_advances);
        }
    }

    #[test]
    #[ignore]
    fn measure_time_per_step() {
        for n in [1usize, 4] {
            let Some(mut c) = real_race(n) else { return; };
            println!("ground: {} triangles", c.player.ground.len());
            for _ in 0..30 { c.one_step(); }
            let t = std::time::Instant::now();
            for _ in 0..300 { c.one_step(); }
            let dt = t.elapsed();
            println!("cars {n}: {:.2} ms/step", dt.as_secs_f64() * 1000.0 / 300.0);
            let t = std::time::Instant::now();
            let mut fx = crate::ai_body::EffectSources::from_race(&c.path, &mut c.smoke);
            if let Some(a) = c.ai.first_mut() {
                for _ in 0..300 { crate::ai_body::body_step(a, &c.player, 1, &mut fx); }
                println!("  only body_step of 1 car: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 300.0);
            }
            if let (Some(box_), Some(a)) = (c.shadow_box, c.ai.first()) {
                let t = std::time::Instant::now();
                for _ in 0..100 {
                    let _ = crate::car_shadow_bevy::corners_of_one_car(a.wheel_contacts.as_ref(), &a.car, &c.player.ground, a.body_probe.as_ref().map(Option::as_ref), box_, [-1753, -2433, 0], 0);
                }
                println!("  shadow of 1 car: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
            }
            println!("  live particles: {}", c.smoke.live());
            if let Some(a) = c.ai.first() {
                let t = std::time::Instant::now();
                for _ in 0..100 {
                    let _ = lm24_engine::car::resolve_wheel_pose(&a.wheels, &a.in_world(), &c.player.ground, &a.params);
                }
                println!("  pose of 1 car: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
                let t = std::time::Instant::now();
                for _ in 0..100 {
                    let nodes: [(u32, &[GroundTriangle]); 1] = [(lm24_engine::ground::LIST_NODE, &c.player.ground)];
                    for k in a.cache_probes { let _ = lm24_engine::ground::wheel_contact_with_cache(&nodes, k, [0.0; 3], [0.0, -1.0, 0.0]); }
                }
                println!("  4 probes through the cache: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 100.0);
            }
        }
    }

    #[test]
    #[ignore]
    fn measure_opponents() {
        {
            let Some(mut c) = real_race(4) else {
                println!("[skip] no game installation");
                return;
            };
            assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 3);
            c.restart();
            c.release_start();
            let n = c.ai.len();
            let mut without4 = vec![0u32; n];
            let mut first = vec![None; n];
            let mut steps = 0u64;
            while steps < 600 * SIM_HZ as u64 && c.ai.iter().any(|a| a.laps.lap() < 4) {
                c.one_step();
                steps += 1;
                for (k, a) in c.ai.iter().enumerate() {
                    if a.wheels_in_ground() < 4 {
                        without4[k] += 1;
                    }
                    if first[k].is_none() && a.laps.lap() >= 2 {
                        first[k] = Some(steps as f32 / SIM_HZ as f32);
                    }
                }
            }
            println!("== {:.1} s", steps as f32 / SIM_HZ as f32);
            for (k, a) in c.ai.iter().enumerate() {
                println!(
                    "  ai[{k}]: lap {} | recovery {} steps | without 4 wheels {} steps | max deviation {:.2} E | 1st lap at {:?} s | nodes {}",
                    a.laps.lap(),
                    a.steps_in_resource,
                    without4[k],
                    a.max_deviation_to_path,
                    first[k],
                    a.node_advances
                );
            }
        }
    }

    #[test]
    fn player_body_runs_after_ai() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 1);
        let mut seen = 0;
        for _ in 0..60 {
            c.one_step();
            let j = &c.player;
            if j.wheel_contacts.is_some_and(|r| r.iter().all(Option::is_some)) {
                assert_eq!(j.point_6c98c8.read(), j.points_after_probes[3]);
                seen += 1;
            }
        }
        assert!(seen > 0, "the player never had the 4 wheels on the ground");
    }

    #[test]
    fn ai_tire_runs_and_body_reads_blocks() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        c.player.race_options.pits_on = true;
        c.player.race_options.pro = true;
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 1);
        assert!(c.player.dat_6c1ab0 >= 0xcd6000, "ramp {:#x}", c.player.dat_6c1ab0);
        for _ in 0..30 * 20 {
            c.one_step();
        }
        let k = c.ai[0].body.as_ref().expect("body");
        assert!(k.tires[0][3] < 0x100_0000, "the tyre did not wear: {:#x}", k.tires[0][3]);
        assert_eq!((k.c_26ec, k.c_26f0), (k.tires[0][1], k.tires[0][2]));
        assert_eq!((k.c_272c, k.c_2730), (k.tires[2][1], k.tires[2][2]));
        assert!(c.ai[0].node_advances > 10, "did not move");
    }

    #[test]
    fn with_body_portado_ai_moves_in_ground_and_tilts() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 1);
        let (mut min, mut max) = (i32::MAX, i32::MIN);
        for _ in 0..30 * 40 {
            c.one_step();
            let m5 = i32::from(c.ai[0].car.orient[5]);
            min = min.min(m5);
            max = max.max(m5);
        }
        let a = &c.ai[0];
        assert!(a.node_advances > 20, "did not move: {} nodes", a.node_advances);
        assert_eq!(a.steps_in_resource, 0);
        assert!(a.max_deviation_to_path < 1.0, "went off: {} E", a.max_deviation_to_path);
        assert_eq!(a.wheels_in_ground(), 4);
        assert!(max - min > 100, "the nose did not tilt: {min}..{max}");
    }

    #[test]
    fn ai_node_and_from_face_under_wheels() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        assert!(c.path.from_trk, "the nodes are those of the .trk");
        let n = c.path.nodes.len() as i32;
        let mut worst = 0;
        let start = c.ai[0].car.node;
        for _ in 0..20 * SIM_HZ as u64 {
            c.one_step();
            let a = &c.ai[0];
            let near = nearest_node(&c.path.nodes, a.car.pos) as i32;
            let d = (a.car.node - near).rem_euclid(n);
            worst = worst.max(d.min(n - d));
        }
        println!("face node: from {start} to {}, worst difference to the nearest {worst} nodes", c.ai[0].car.node);
        assert!(worst <= 3, "the face node moved away from the nearest one: {worst}");
        assert!(c.ai[0].node_advances > 20, "the node did not advance: {}", c.ai[0].node_advances);
    }

    #[test]
    fn grid_cars_spawn_in_distinct_places() {
        let Some(c) = real_race(4) else {
            println!("[skip] no game installation");
            return;
        };
        let p = c.start_positions();
        assert_eq!(p.len(), 4);
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                let d = ((p[i][0] - p[j][0]).powi(2) + (p[i][2] - p[j][2]).powi(2)).sqrt();
                println!("cars {i} and {j}: {d:.3} E");
                assert!(d > 0.5, "cars {i} and {j} start {d} E apart");
            }
        }
    }

    #[test]
    fn with_body_portado_ai_raises_po_and_spray() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        c.restart();
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 1);
        c.settle_grid();
        c.release_start();
        let run = |c: &mut Race, steps: u64| {
            let before = (c.smoke.accumulated.po, c.smoke.accumulated.spray);
            for _ in 0..steps {
                c.one_step();
            }
            (c.smoke.accumulated.po - before.0, c.smoke.accumulated.spray - before.1)
        };
        let (po, spray) = run(&mut c, 10 * SIM_HZ as u64);
        println!(
            "no rain: dust {po}, spray {spray}, 21c4 {}, vel {}",
            c.ai[0].c_21c4,
            c.ai[0].body.as_ref().map_or(0, |k| k.c_262c)
        );
        assert_eq!(spray, 0, "without rain there is no spray");
        c.turn_on_weather_severity(3, true, 0);
        let (po, spray) = run(&mut c, 5 * SIM_HZ as u64);
        println!("with rain: dust {po}, spray {spray}, 21c4 {}", c.ai[0].c_21c4);
        assert!(po == 0 || c.ai[0].c_21c4, "with rain and on track there is no dust");
        assert!(spray > 0, "with rain the opponent raised no spray");
    }

    #[test]
    fn with_body_portado_ai_settles_in_grid_without_driver() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        c.restart();
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(3)), 1);
        let before = c.ai[0].car.pos;
        let m_before = c.ai[0].car.orient;
        c.settle_grid();
        let a = &c.ai[0];
        let d = [
            a.car.pos[0] - before[0],
            a.car.pos[1] - before[1],
            a.car.pos[2] - before[2],
        ];
        println!(
            "AI settling: d = {d:?} (pos), vel {:?}, matrix {:?} -> {:?}, wheels on the ground {}",
            a.car.vel,
            m_before,
            a.car.orient,
            a.wheels_in_ground()
        );
        assert_eq!((a.car.throttle, a.car.steer), (0, 0));
        assert!(a.ai.flag && a.ai.rodalivre && !a.ai.braking);
        assert_ne!(d[1], 0, "the body did not run (y did not move)");
        let horizontal = ((d[0] as f64).powi(2) + (d[2] as f64).powi(2)).sqrt();
        assert!(
            horizontal < f64::from(WORLD_UNITS_PER_POS) * 0.5,
            "left its place: {horizontal} pos"
        );
        assert_eq!(a.wheels_in_ground(), 4);
        assert_eq!(a.node_advances, 0);
    }

    #[test]
    fn with_body_portado_restart_restores_ai_how_in_start() {
        let Some(mut c) = real_race(2) else {
            println!("[skip] no game installation");
            return;
        };
        assert_eq!(crate::ai_body::turn_on(&mut c, 0, Some(0)), 1);
        c.restart();
        let photo = |c: &Race| {
            let a = &c.ai[0];
            (a.car.pos, a.car.orient, a.car.vel, format!("{:?}", a.body))
        };
        let start = photo(&c);
        let body = c.ai[0].body.as_ref().unwrap();
        assert_eq!(body.c_209c, body.c_20e0);
        assert_eq!((body.c_26ec, body.c_26f0), BASE_IS_K_PER_MODE_3);
        c.release_start();
        for _ in 0..30 * 10 {
            c.one_step();
        }
        assert_ne!(photo(&c).0, start.0, "the AI did not move");
        c.restart();
        let after = photo(&c);
        assert_eq!(after.0, start.0, "pos");
        assert_eq!(after.1, start.1, "matrix");
        assert_eq!(after.2, start.2, "vel");
        assert_eq!(after.3, start.3, "body");
    }

    #[test]
    fn race_without_player_only_has_ai_cars() {
        let radius = 12.0f32;
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let grid = SessionGrid {
            n: 3,
            spacing: GridSpacing::PRACTICE,
            player_slot: None,
            ai: vec![(0, 0), (0, 1), (0, 2)],
            player_index: 0,
            session_kind: 8,
            rain_20e60: None,
            scale_and_condition: [0, 0],
            laps_20e48: 0,
            race_20e44: 300_000,
            test_car_20c78: false,
            targets_20a0c: lm24_engine::frontend::START_TARGETS,
            without_player: true,
            race_options: None,
        };
        let mut c = Race::from_grid_pieces(
            synthetic_ground(),
            synthetic_wheels(),
            PoseParameters::default(),
            cfg,
            trig(),
            TrackPath::from_nodes(ring(radius, 24)),
            [0.0, 0.0, radius],
            [0.0, 0.0, radius],
            0.0,
            [-1.0, 0.0],
            &grid,
            &[],
        );
        c.session.dat_6ea98c = 8;
        assert!(c.without_player());
        assert_eq!((c.ai.len(), c.n_in_table()), (3, 3));
        assert!(c.cars_to_draw().iter().all(|d| !d.is_player));
        assert_eq!(c.current_positions().len(), 3);
        assert_eq!((0..4).map(|i| c.table_car(i)).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), None]);
        let ai_before: Vec<_> = c.ai.iter().map(|k| k.car.pos).collect();
        c.release_start();
        let count = c.player.count;
        for _ in 0..120 {
            c.one_step();
        }
        assert!(c.player.count < count, "the count 6c1a74 goes down without a player");
        let _ = ai_before;
        assert_eq!((c.steps, c.player.steps), (120, 120), "the step runs without the player's car");
        assert_eq!(c.standings.position_2558.len(), 3);
    }

    #[test]
    fn stop_speaker_only_in_kinds_3_is_4() {
        assert_eq!(stop_line(3, 0), Some(0xb8));
        assert_eq!(stop_line(4, 1), Some(0xb8));
        assert_eq!(stop_line(3, 2), Some(0xb9));
        for t in [0, 1, 2, 5, 6, 7, 8, 9] {
            assert_eq!(stop_line(t, 0), None, "type {t}");
        }
    }

    #[test]
    fn stuck_opponent_goes_to_its_in_and_lap_to_game() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        for _ in 0..30 {
            c.one_step();
        }
        assert!(!c.ai[1].car.recovery && c.ai[1].car.state > 0);
        c.ai[1].car.recovery_timer = 0xb4;
        c.one_step();
        let car = c.ai[1].car.clone();
        assert!(car.recovery && car.recovery_done, "marked and put on a node");
        let t = c.path.table.as_ref().expect("track with nodes");
        let l = lm24_engine::grid::place_in_node(t, car.node as usize, (4, 4)).expect("node");
        let dx = (car.pos[0] - l.pos_raw[0]).abs() >> 6;
        let dz = (car.pos[2] - l.pos_raw[2]).abs() >> 6;
        assert!(dx < 40 && dz < 40, "at the centre of the node: dx {dx} u, dz {dz} u");
        assert_eq!(car.recovery_timer, 0, "FUN_00421470 clears +0x25d4");
        let mut steps = 0;
        while c.ai[1].car.recovery && steps < 300 {
            c.one_step();
            steps += 1;
        }
        let car = &c.ai[1].car;
        assert!(!car.recovery, "released after {steps} steps");
        assert!(car.resched_timer > 0x1d);
        println!("released after {steps} steps, +0x25dc = {}", car.resched_timer);
    }

    #[test]
    fn stuck_player_goes_to_edge_of_its_node() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        for _ in 0..30 {
            c.one_step();
        }
        let fuel = c.player.c2090;
        c.player.car.recovery_timer = 0xb4;
        c.one_step();
        let car = c.player.car.clone();
        assert!(car.recovery_done, "put on a node");
        let t = c.path.table.as_ref().expect("track with nodes");
        let l = lm24_engine::grid::place_in_node(t, car.node as usize, (1, 7)).expect("node");
        let dx = (car.pos[0] - l.pos_raw[0]).abs() >> 6;
        let dz = (car.pos[2] - l.pos_raw[2]).abs() >> 6;
        assert!(dx < 40 && dz < 40, "at the side of the node: dx {dx} u, dz {dz} u");
        assert_eq!(c.player.c2090, fuel);
        let mut steps = 0;
        while c.player.car.recovery && steps < 300 {
            c.one_step();
            steps += 1;
        }
        assert!(!c.player.car.recovery, "released after {steps} steps");
    }

    #[test]
    fn without_ai_player_cars_move_in_real_track() {
        let Some(mut c) = real_race(3) else {
            return;
        };
        c.session_grid.without_player = true;
        c.session.dat_6ea98c = 8;
        c.standings = Standings::new(c.n_in_table());
        let player = c.player.car.pos;
        let before: Vec<_> = c.ai.iter().map(|k| k.car.pos).collect();
        c.release_start();
        for _ in 0..30 * 10 {
            c.one_step();
        }
        assert_eq!(c.player.car.pos, player);
        assert!(c.ai.iter().zip(&before).all(|(k, a)| k.car.pos != *a), "every AI car moves");
    }

    const BASE_IS_K_PER_MODE_3: (i32, i32) = crate::simulation_step::BASE_IS_K_PER_MODE[3];

    fn ring_race(how_many: usize) -> Race {
        let radius = 12.0f32;
        let nodes = ring(radius, 24);
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let mut c = Race::from_pieces(
            synthetic_ground(),
            synthetic_wheels(),
            PoseParameters::default(),
            cfg,
            trig(),
            TrackPath::from_nodes(nodes),
            [0.0, 0.0, radius],
            [0.0, 0.0, radius],
            0.0,
            [-1.0, 0.0],
            how_many,
        );
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        c
    }

    #[test]
    fn standings_sorts_by_distance_in_car_table() {
        let mut c = ring_race(3);
        c.player_index_in_table = 1;
        c.path.from_trk = true;
        let t: Vec<_> = (0..4).map(|i| c.table_car(i)).collect();
        assert_eq!(t, vec![Some(1), Some(0), Some(2), None]);
        c.restart();
        assert!(c.standings.position_2558.iter().all(|&p| (1..=3).contains(&p)), "{:?}", c.standings.position_2558);
        c.player.laps.progress.sim.total_distance = 500;
        c.ai[0].laps.progress.sim.total_distance = 700;
        c.ai[1].laps.progress.sim.total_distance = 300;
        c.classify();
        assert_eq!(c.standings.position_2558, vec![1, 2, 3]);
        assert_eq!(c.player_position(), 2);
        assert_eq!(
            c.standings.table_4bd998,
            vec![None, Some(0), Some(1), Some(2)]
        );
        let d = c.car_in_highlight();
        assert!(d.is_player);
        assert_eq!(d.position_2558, 2);
        c.ai[1].laps.progress.sim.total_distance = 600;
        c.classify();
        assert_eq!(c.player_position(), 3);
        c.path.from_trk = false;
        c.player.laps.progress.sim.total_distance = 900;
        c.classify();
        assert_eq!(c.player_position(), 3);
        c.restart();
        assert_eq!(c.standings.position_2558, vec![0x7fff_ffff, 3, 0x7fff_ffff]);
        assert_eq!((c.radio.from_9fd6f4, c.radio.of_before_9fd6f8), (3, 3));
    }

    /// `FUN_00425ad0`: the restart takes the slots from list `6eacf8`. With nothing written by the
    /// engine the front end order stays; with the qualifying ranking (reversed) the 1st starts
    /// from the last slot (the pole); `-1` matches no car and that one stays where it was.
    #[test]
    fn the_restart_takes_the_slots_from_list_6eacf8() {
        let mut c = ring_race(3);
        c.player_index_in_table = 0;
        c.car_name = "LMCAR02".into();
        c.ai[0].model = "LMCAR31".into();
        c.ai[1].model = "LMCAR45".into();
        c.session_grid.player_slot = Some(0);
        c.session_grid.ai = vec![(31, 1), (45, 2)];
        c.player_2144_slot = 0;
        assert!(!c.slots_of_425ad0(), "the front end order changes nothing");
        // Qualifying is over: 31 on pole (last slot), the player 2nd, 45 3rd.
        c.arrival.order_6eacf8[0] = Some(45);
        c.arrival.order_6eacf8[1] = Some(2);
        c.arrival.order_6eacf8[2] = Some(31);
        assert!(c.slots_of_425ad0());
        assert_eq!(c.session_grid.player_slot, Some(1));
        assert_eq!(c.player_2144_slot, 1);
        assert_eq!(c.session_grid.ai, vec![(31, 2), (45, 0)]);
        // The `-1` of `0x472620` in the 1st entry: 45 no longer matches and keeps its slot.
        c.arrival.order_6eacf8[0] = Some(u32::MAX);
        assert!(!c.slots_of_425ad0());
        assert_eq!(c.session_grid.ai, vec![(31, 2), (45, 0)]);
    }

    #[test]
    fn arrival_guard_positions_by_number_and_writes_order() {
        let mut c = ring_race(3);
        c.player_index_in_table = 1;
        c.path.from_trk = true;
        c.restart();
        c.car_name = "LMCAR02".into();
        c.ai[0].model = "LMCAR31".into();
        c.ai[1].model = "LMCAR45".into();
        c.player.laps.progress.sim.total_distance = 500;
        c.ai[0].laps.progress.sim.total_distance = 700;
        c.ai[1].laps.progress.sim.total_distance = 300;
        c.fix_arrival(false);
        let p = &c.arrival.position_per_number_4a94f4;
        assert_eq!((p[31], p[2], p[45]), (1, 2, 3));
        assert!(c.arrival.order_6eacf8.iter().all(Option::is_none), "only on exit");
        let t = &c.arrival.frozen_table_4bda5c;
        assert_eq!(t.len(), 0x30);
        assert_eq!(&t[..3], &c.standings.table_4bd998[1..4]);
        assert!(t[..3].iter().all(Option::is_some));
        assert!(t[3..].iter().all(Option::is_none));
        c.write_arrival_order();
        assert_eq!(&c.arrival.order_6eacf8[..4], &[Some(31), Some(2), Some(45), None]);
    }

    #[test]
    fn telemetry_only_saves_in_test_car_with_previous_speed() {
        let mut c = ring_race(1);
        c.restart();
        c.player.car.vel = [0, 0, 20_000];
        c.player.car.node = 12;
        c.collision_step = 150;
        c.save_telemetry();
        assert_eq!((c.telemetry.samples, c.telemetry.largest_node), (0, 0), "without +0x20c78");
        assert_eq!(c.player_previous_speed, [0, 0, 20_000], "the copy of +0x80 always runs");
        c.session_grid.test_car_20c78 = true;
        c.player.car.vel = [0, 0, 21_000];
        c.save_telemetry();
        let mut g = lm24_engine::telemetry::TelemetryRecorder::default();
        g.save(
            &lm24_engine::telemetry::CarInTelemetry {
                speed: [0, 0, 21_000],
                previous_speed: [0, 0, 20_000],
                c4ac: 0,
                node: 12,
            },
            150,
        );
        assert_eq!(c.telemetry, g);
        assert_eq!((c.telemetry.samples, c.telemetry.position[2]), (2, 12));
        assert!(c.telemetry.longitudinal[2] > 0x80, "accelerating");
    }

    #[test]
    fn radio_says_player_descent_after_wait() {
        let mut c = ring_race(3);
        c.player_index_in_table = 1;
        c.path.from_trk = true;
        c.kind_raw_session = 1;
        c.restart();
        c.player.released_start = true;
        c.player.in_settling = false;
        c.player.count = -0x60;
        c.player.laps.progress.sim.total_distance = 500;
        c.ai[0].laps.progress.sim.total_distance = 700;
        c.ai[1].laps.progress.sim.total_distance = 300;
        for _ in 0..0x1e {
            c.classify_with_radio();
        }
        assert_eq!(c.player_position(), 2);
        assert_eq!(c.player.car_gate_hit_lines, vec![0x6a]);
        for _ in 0..0x96 {
            c.classify_with_radio();
        }
        c.ai[1].laps.progress.sim.total_distance = 600;
        for _ in 0..0x1e {
            c.classify_with_radio();
        }
        assert_eq!(c.player_position(), 3);
        assert_eq!(c.player.car_gate_hit_lines, vec![0x6a, 0x8a]);
        let mut c2 = ring_race(3);
        c2.path.from_trk = true;
        c2.player.released_start = true;
        c2.player.in_settling = false;
        c2.player.count = -0x5b;
        c2.ai[0].laps.progress.sim.total_distance = 700;
        for _ in 0..0x40 {
            c2.classify_with_radio();
        }
        assert!(c2.player.car_gate_hit_lines.is_empty());
    }

    #[test]
    fn time_attack_sum_bonus_in_gates() {
        let mut c = ring_race(1);
        c.session.dat_6ea98c = 1;
        c.session.dat_6c1aa0 = 10;
        c.player.laps.cfg.race_laps = 3;
        c.player.laps.began_lap = true;
        assert_eq!(c.time_attack_bonus(), 0);
        assert!(c.session.dat_9fe410 && c.session.dat_6c1aa0 == 10);
        c.player.laps.marked_sectors = 1;
        assert_eq!(c.time_attack_bonus(), 1);
        assert_eq!((c.session.dat_6c1aa0, c.session.lap), (160, 2));
        assert_eq!(c.session.dat_9fd700, 2);
        assert_eq!(c.player.car_gate_hit_lines.last(), Some(&0x5d));
        c.player.laps.began_lap = true;
        assert_eq!(c.time_attack_bonus(), 1);
        assert_eq!(c.session.dat_6c1aa0, 310);
        c.player.laps.marked_sectors = 2;
        c.time_attack_bonus();
        assert_eq!(c.session.dat_6c1aa0, 310);
        c.player.car.finished = true;
        c.player.laps.marked_sectors = 1;
        assert_eq!(c.time_attack_bonus(), 0);
        c.player.car.finished = false;
        c.session.dat_6ea98c = 0;
        c.player.laps.marked_sectors = 1;
        assert_eq!(c.time_attack_bonus(), 0);
        assert_eq!(c.player.laps.marked_sectors, 0, "always empties");
    }

    #[test]
    fn race_end_per_laps_is_per_time() {
        let in_meta = |v: &mut crate::laps::Laps, lap: i32| {
            v.began_lap_in_step = true;
            v.progress.lap_started = lap;
        };
        let mut c = ring_race(2);
        c.session.dat_6ea98c = 3;
        c.player.laps.cfg.race_laps = 3;
        c.player.laps.cfg.race_time_limit = -1;
        in_meta(&mut c.player.laps, 3);
        in_meta(&mut c.ai[0].laps, 4);
        c.car_race_end();
        assert!(c.ai[0].car.race_done && !c.player.car.race_done && !c.finished_race);
        in_meta(&mut c.player.laps, 4);
        c.car_race_end();
        assert!(c.player.car.race_done && c.finished_race && c.ai_drives_player);
        assert!(!c.session.frozen);
        c.restart();
        assert!(!c.finished_race && !c.ai_drives_player && !c.player.car.race_done);
        c.session.dat_6ea98c = 5;
        c.player.laps.cfg.race_time_limit = 0x5460;
        c.player.laps.cfg.race_time_elapsed = 0x545f;
        in_meta(&mut c.player.laps, 4);
        in_meta(&mut c.ai[0].laps, 4);
        c.car_race_end();
        assert!(!c.finished_race && !c.ai[0].car.race_done);
        c.player.laps.cfg.race_time_elapsed = 0x5460;
        c.player.laps.began_lap_in_step = false;
        c.car_race_end();
        assert!(!c.finished_race && !c.ai[0].car.race_done, "only at the player's finish");
        c.player.laps.began_lap_in_step = true;
        c.car_race_end();
        assert!(c.finished_race && c.ai.iter().all(|i| i.car.race_done));
    }

    #[test]
    fn arcade_clock_goes_down_and_exhausts_time() {
        let mut c = ring_race(1);
        c.session.dat_6ea98c = 0;
        c.session.dat_6c1aa0 = 2;
        assert!(!c.arcade_clock());
        assert_eq!(c.session.dat_6c1aa0, 2);
        c.session.dat_6ea98c = 1;
        c.player.released_start = true;
        c.player.in_settling = false;
        c.player.count = 0;
        c.arcade_clock();
        assert_eq!(c.session.dat_6c1aa0, 2);
        c.player.count = -1;
        c.session.frame_end = true;
        c.arcade_clock();
        assert_eq!(c.session.dat_6c1aa0, 2, "at the end it does not go down");
        c.session.frame_end = false;
        c.arcade_clock();
        c.arcade_clock();
        assert_eq!(c.session.dat_6c1aa0, 0);
        c.player.car_4ac_body = 5;
        assert!(!c.arcade_clock());
        c.player.car_4ac_body = 0;
        c.player.car.tyre_worn = true;
        assert!(c.arcade_clock());
        assert!(c.player.car.finished && !c.player.car.tyre_worn);
        assert!(c.session.exhausted_time_9fd6cc && c.session.exhausted_time_request);
        assert_eq!(c.player.car_gate_hit_lines.last(), Some(&0x64));
        assert!(!c.arcade_clock(), "only once");
        c.restart();
        assert_eq!(c.session.dat_6c1aa0, 150);
        assert!(!c.session.exhausted_time_9fd6cc);
    }

    #[test]
    fn player_end_global_freeze_session() {
        let mut c = ring_race(3);
        assert_eq!(c.apply_blocks_end(false), 0);
        assert!(!c.session.frozen);
        c.player.car.driver = Driver::Player;
        c.player.car.fuel = 0;
        let inputs = StepInputs {
            is_reference: true,
            session_type: c.session.dat_6ea98c,
            ..StepInputs::default()
        };
        let rel = lm24_engine::sim::step_only_dynamics(
            &mut c.player.car,
            &c.player.cfg,
            &inputs,
            &c.player.trig,
        );
        assert!(rel.dynamics.end.to_game && c.player.car.finished);
        c.player.last = Some(rel);
        assert_eq!(c.apply_blocks_end(false), 1);
        assert!(c.session.frozen && c.session.paused_sound && c.session.paused_radio);
        assert!(c.session.abandonment);
        assert_eq!(c.session.dat_6eacf8, -1);
        assert_eq!(c.arrival.order_6eacf8[0], Some(u32::MAX));
    }

    #[test]
    fn smoke_lights_by_car_state_of_each_car() {
        let mut c = ring_race(3);
        c.smoke.smoke = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        c.light_smoke();
        assert_eq!(c.smoke.live(), 0);
        c.player.car.tyre_flat = true;
        c.player.car.ai_speed = 500;
        c.ai[0].car.tyre_worn = true;
        c.ai[0].car.ai_speed = 500;
        c.light_smoke();
        assert_eq!(c.smoke.accumulated.smoke, 2);
        assert_eq!(c.smoke.accumulated.smoke_2, 2 + 2);
        assert!(c.smoke.lists[0].live() >= 1);
        assert!(c.smoke.lists[1].live() >= 1);
        assert_eq!(c.smoke.lists[2].live(), 0, "the sound car does not smoke");
        c.player.car.ai_speed = 20_000;
        c.light_smoke();
        assert_eq!(c.smoke.lists[0].from_kind(2), 0);
    }

    #[test]
    fn the_spawner_lights_in_the_list_and_gives_the_summary_back() {
        use lm24_data::car_body_effects::Event;
        let mut c = ring_race(2);
        c.smoke.smoke = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        // The player with the spawner: the body lights in list 0 and leaves no events.
        c.with_spawner_in_player(|c| {
            let a = c.player.spawner.as_mut().expect("lent");
            let mut g = Generator::with_state(7);
            a.spawn(Event::Smoke([1, 2, 3]), 500, &mut g);
            c.player.accumulate_step_effects(&lm24_data::car_body_step::StepOutput {
                executed: true,
                events: vec![Event::Smoke([1, 2, 3])],
                ..Default::default()
            });
        });
        assert!(c.player.spawner.is_none(), "given back");
        assert_eq!(c.smoke.accumulated.smoke, 1);
        assert!(c.smoke.lists[0].live() >= 1);
        assert_eq!(c.smoke.lists[1].live(), 0);
        assert!(c.player.step_events.is_empty(), "already lit in the body");
    }

    #[test]
    fn step_events_turn_particles_and_sound_stays_request() {
        use lm24_data::car_body_effects::Event;
        let mut c = ring_race(2);
        c.smoke.smoke = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        c.player.car.ai_speed = 500;
        c.player.step_events = vec![
            Event::Smoke([1, 2, 3]),
            Event::Smoke2([4, 5, 6]),
            Event::Spray([7, 8, 9]),
        ];
        c.player.sound_of_rotate_request = Some(0x91);
        c.consume_step_effects();
        assert_eq!(c.smoke.accumulated.smoke, 1);
        assert_eq!(c.smoke.accumulated.smoke_2, 1);
        assert_eq!(c.smoke.accumulated.spray, 0);
        assert!(c.smoke.lists[0].live() >= 1);
        assert_eq!(c.smoke.lists[1].live(), 0, "only the player's list");
        assert_eq!(c.smoke.with_play_requests, vec![0x91]);
        assert!(c.player.step_events.is_empty());
        assert_eq!(c.player.sound_of_rotate_request, None);
        c.consume_step_effects();
        assert_eq!(c.smoke.with_play_requests.len(), 1);
    }

    #[test]
    fn the_24h_open_by_grid_order_and_start_thrown() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 7) else {
            return;
        };
        let ls = ls_car_ids(&root);
        let s = lm24_engine::attract_24h::draw_grid_24(0, 2, |id| ls.contains(&id), &mut Default::default())
            .unwrap();
        let gr = lm24_engine::attract_24h::race_24h_grid(s.ids, 2);
        let g = FrontendGrid {
            session_kind: 5,
            list: gr.e20c84.to_vec(),
            order: gr.e20d44.to_vec(),
            ..cup_grid()
        };
        let g = SessionGrid::from_frontend(&g, &ls).unwrap();
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &g,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.session.dat_6ea98c = 5;
        c.settle_grid();
        let slots: Vec<i32> = (0..24)
            .map(|k| match c.list_4bd99c_car(k).unwrap() {
                0 => g.player_slot.unwrap(),
                ci => g.ai[ci - 1].1,
            })
            .collect();
        assert_eq!(slots, (0..24).rev().collect::<Vec<_>>());
        {
            let mut c = c.clone();
            let mut r = crate::branch_binding::BranchesInRace::new();
            let s = crate::branch_binding::RaceSession { session_kind: 5, track: 7, ..Default::default() };
            r.start(s, 1);
            while r.intro1.index < 23 || r.intro1.timer == 0 {
                crate::branch_binding::opening_step(&mut r, &mut c, false);
            }
            c.speaking_commentary_4b20ac = true;
            for _ in 0..600 {
                assert!(crate::branch_binding::opening_step(&mut r, &mut c, false), "cut in the middle of the line");
            }
            c.speaking_commentary_4b20ac = false;
            assert!(!crate::branch_binding::opening_step(&mut r, &mut c, false));
            assert!(!c.stop_commentary);
        }
        for skip in [false, true] {
            let mut c = c.clone();
            let mut r = crate::branch_binding::BranchesInRace::new();
            let s = crate::branch_binding::RaceSession { session_kind: 5, track: 7, ..Default::default() };
            r.start(s, 1);
            let mut f = 0;
            while crate::branch_binding::opening_step(&mut r, &mut c, skip && f == 50) && f < 20_000 {
                f += 1;
            }
            assert!(!r.running_intro());
            assert_eq!(c.steps, if skip { 161 } else { 322 });
            assert!(c.player.released_start && c.dat_6c15c4);
            assert_eq!((c.player.count, c.collision_step), (-(c.steps as i32), 0));
            println!("24h skip {skip}: {f} frames, v {:#x}", c.player.car.ai_speed);
            assert!(c.player.car.ai_speed > 0x2000, "launched");
            let mut nearest = f64::MAX;
            while c.dat_6c15c4 && c.steps < 1500 {
                c.one_step();
                let p = c.player.car.pos;
                for x in &c.ai {
                    let [a, b] = [0, 2].map(|k| f64::from((x.car.pos[k] - p[k]) >> 6));
                    nearest = nearest.min(a.hypot(b));
                }
            }
            println!("24h: finish at step {}, the nearest at {nearest:.0} u", c.steps);
            assert!(!c.dat_6c15c4 && nearest > 1000.0);
        }
    }

    #[test]
    fn each_model_has_its_drag_and_arrives_to_its_maxspeed() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let ls = ls_car_ids(&root);
        for (id, c2514) in [(3u32, 0x1000), (49, 0xe00), (62, 0x1000)] {
            let g = FrontendGrid { session_kind: 5, list: vec![2, id], order: vec![2, id], ..cup_grid() };
            let g = SessionGrid::from_frontend(&g, &ls).unwrap();
            let mut c = Race::from_grid_world(
                &world,
                &root,
                "LMCAR02",
                &g,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            let k = simulation::car_fields(&root, &format!("LMCAR{id:02}")).unwrap();
            let drag = lm24_data::car_fields::derived_534(k[3], k[6], k[7]);
            let from_model = |c: &Race| {
                let x = &c.ai[0].car;
                (x.drag_wear_coef, x.car_2514, x.bias, c.player.car.bias)
            };
            let expected = (drag, c2514, k[11] >> 6, 2880);
            assert_eq!(from_model(&c), expected);
            let p = &c.ai[0].pieces.as_ref().unwrap().car_cfg;
            assert_eq!((p.engine_force_coef_worn, p.engine_force_coef), (k[6] * 50 + k[7], (k[6] * 50 + k[7]) >> 1));
            c.restart();
            assert_eq!(from_model(&c), expected, "after the restart");
            c.settle_grid();
            c.release_start();
            c.player.count = -1000;
            c.without_traffic = true;
            c.session.dat_6ea98c = 5;
            c.dat_6c15c4 = false;
            let mut v = 0;
            for _ in 0..3000 {
                c.one_step();
                v = v.max(c.ai[0].car.ai_speed);
            }
            let cap = c.ai[0].cfg.speed_cap;
            println!("LMCAR{id:02}: drag {drag} vmax {v} ceiling {cap}");
            assert!(v * 100 > cap * 97, "LMCAR{id:02}: {v} of {cap}");
        }
    }

    #[test]
    fn start_248_u_settles_in_suspension() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            4,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let y = |c: &Race| -> Vec<i32> {
            std::iter::once(c.player.car.pos[1]).chain(c.ai.iter().map(|x| x.car.pos[1])).collect()
        };
        c.settle_grid();
        let resting = y(&c);
        c.start_height();
        let high = y(&c);
        assert!(high.iter().zip(&resting).all(|(a, p)| a - p > 100 << 6), "{high:?} {resting:?}");
        c.settle_grid();
        for (d, p) in y(&c).iter().zip(&resting) {
            assert!((d - p).abs() <= 2 << 6, "{d} {p}");
        }
        assert!(c.player.car.vel.iter().all(|v| v.abs() <= 1), "{:?}", c.player.car.vel);
    }

    #[test]
    fn in_player_opening_engine_accelerates_dry() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let g = FrontendGrid { session_kind: 4, ..cup_grid() };
        let g = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).unwrap();
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &g,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.session.dat_6ea98c = 4;
        c.settle_grid();
        let pos = c.player.car.pos;
        let mut rpm = std::collections::BTreeSet::new();
        for _ in 0..60 {
            c.opening_ai_drive();
            rpm.insert(c.player.engine.rpm);
        }
        println!("rpm {:?}..{:?}, {} values", rpm.first(), rpm.last(), rpm.len());
        assert!(rpm.len() > 10, "the player's engine goes up and down");
        assert_eq!(c.player.car.pos, pos);
        c.release_start();
        c.one_step();
        assert!(c.player_driver.is_none(), "PlayerDrive is driving");
    }

    #[test]
    fn formation_lap_finishes_in_meta_and_returns_car() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let g = FrontendGrid { session_kind: 5, ..cup_grid() };
        let g = SessionGrid::from_frontend(&g, &ls_car_ids(&root)).unwrap();
        let mut c = Race::from_grid_world(
            &world,
            &root,
            "LMCAR02",
            &g,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.session.dat_6ea98c = 5;
        assert!(c.dat_6c15c4 && c.ai_drives_player);
        c.settle_grid();
        c.release_start();
        c.one_step();
        assert_eq!(c.player.count, 0x58, "the fast forward");
        let (mut vmax, mut n) = (0, 1);
        while c.dat_6c15c4 && n < 30 * 60 {
            c.one_step();
            n += 1;
            vmax = vmax.max(c.player.car.ai_speed);
        }
        println!("formation: {n} steps, maximum speed {vmax:#x}, lap {}", c.player.laps.lap());
        assert!(!c.dat_6c15c4 && !c.ai_drives_player, "the finish line did not end the lap");
        assert_eq!(c.dat_4bcc30, 0x1e);
        assert!(c.smoke.with_play_requests.contains(&0x65), "the GO line");
        let e = c.flag_input(false);
        println!("formation: flag {e:?}");
        assert!(e.front.is_some() && e.behind.is_some() && e.n_nodes == 341);
        assert_eq!(c.player.laps.progress.lap_started, 1);
        assert!(vmax > 0x3000 && vmax < 0x4c00, "{vmax:#x}");
        c.one_step();
        assert!(c.player_driver.is_none(), "PlayerDrive is driving");
        assert_eq!(c.dat_4bcc30, 0x1d);
        c.restart();
        assert!(c.dat_6c15c4 && c.ai_drives_player);
    }

    #[test]
    fn event_scheduler_draws_half_lap() {
        let mut c = ring_race(1);
        let n = c.path.nodes.len() as i32;
        c.session.dat_6ea98c = 2;
        let before = c.smoke.rand_below.state();
        c.event_scheduler();
        assert_eq!(c.smoke.rand_below.state(), before);
        c.session.dat_6ea98c = 5;
        c.player.race_length = 2;
        c.event_scheduler();
        assert_eq!(c.event_9fe40c, 0, "before step 3001");
        c.collision_step = 3001;
        c.player.race_length = 752;
        c.event_scheduler();
        assert_eq!(c.event_9fe408, n / 2 + c.player.car.node);
        let last = c.event_9fe40c;
        assert!((1750..3750).contains(&last), "{last}");
        c.event_scheduler();
        assert_eq!(c.event_9fe40c, last - 1);
        c.restart();
        assert_eq!((c.event_9fe40c, c.event_9fe408, c.collision_step), (0, 0, 0));
    }

    #[test]
    fn stop_swap_tires_and_repairs_car() {
        for (pits, pro) in [(false, false), (true, false), (true, true)] {
            let Some(mut c) = real_race(1) else {
                return;
            };
            (c.player.race_options.pits_on, c.player.race_options.pro) = (pits, pro);
            c.player.car.damage_zones[0] = 40;
            c.player.car.damage_zones[9] = 60;
            c.one_step();
            let expected = if pits && pro { 100 } else { 0 };
            assert_eq!(c.player.car.tyre_wear, expected, "{pits} {pro}");
            c.ai_drives_player = true;
            c.one_step();
            assert!(c.player_driver.as_ref().unwrap().body.is_some());
            assert_eq!(c.player.car.tyre_wear, expected, "with the AI, {pits} {pro}");
            c.stop_tires(3);
            c.stop_repair(0.5);
            assert_eq!(c.player.car.damage_zones[9], 60);
            c.one_step();
            assert_eq!(c.player.tire_kind(), 3);
            assert_eq!(c.player_driver.as_ref().unwrap().body.as_ref().unwrap().tires[0][7], 3);
            c.stop_repair(0.0);
            c.one_step();
            assert_eq!((c.player.car.tyre_wear, c.player.car.damage_zones), (0, [0; 12]));
            c.ai_drives_player = false;
            c.one_step();
            assert_eq!(c.player.player_body_wheels()[0].car_2180, 3);
            c.restart();
            assert_eq!(c.player.tire_kind(), i32::from(c.player.race_options.tyres));
        }
    }

    #[test]
    fn car_setup_options_change_race() {
        let run = |tc: bool, downforce: i32| -> Option<Vec<i32>> {
            let mut c = real_race(1)?;
            let mut o = c.player.race_options;
            o.traction_control = tc;
            o.downforce_1ed8 = Some(downforce);
            c.player.set_race_options(o);
            c.player.input.automatic = true;
            let mut v = Vec::new();
            for k in 1..=5 * SIM_HZ as usize {
                c.one_step();
                if [15, 60, 150].contains(&k) {
                    v.push(c.player.step_body.as_ref().map_or(0, |p| p.body.car_262c));
                }
            }
            println!("TC {tc} downforce {downforce}: v a 0,5/2/5 s {v:?}");
            Some(v)
        };
        let Some(base) = run(false, 1) else {
            return;
        };
        let tc = run(true, 1).unwrap();
        assert_ne!(base, tc);
        assert!((tc[2] - 15_599).abs() < 200, "{tc:?}");
        assert!(run(true, 0).unwrap()[2] > run(true, 2).unwrap()[2] + 1000);
    }

    #[test]
    fn brake_assist_brakes_before_curves() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        let mut spot = None;
        let p = c.path.node_track.as_ref().unwrap();
        let trig = lm24_data::cos::sin_exact_q12;
        let (mut brake, mut without_limit) = (0, 0);
        for (i, node) in p.nodes.iter().enumerate() {
            let a = i32::from(node.angles[0]);
            let (s, co) = (trig((a & 0xfff) as usize), trig(((a + 0x400) & 0xfff) as usize));
            let mut o = [0i16; 9];
            (o[2], o[8]) = (-(co as i16), -(s as i16));
            let r = crate::chase_camera::angle_4532b0(i32::from(o[2]), i32::from(o[8]));
            let d = (r - a) & 0xfff;
            assert!(d <= 2 || d >= 0xffe, "node {i}: {r} against {a}");
            let braking = |v| crate::simulation_step::brake_assistant(p, &o, i as i32, v);
            assert!(!braking(0));
            if node.speed == 0xab4a {
                without_limit += 1;
                assert!(!braking(40_000));
            } else {
                brake += usize::from(braking(16_000));
                if braking(16_000) {
                    spot = Some((i as i32, o));
                }
            }
        }
        println!("brake assist: {brake} of {} nodes brake at 16000, {without_limit} without a limit", p.nodes.len());
        assert!(brake > 0 && brake < p.nodes.len());
        let j = &mut c.player;
        (j.car.node, j.car.orient) = spot.unwrap();
        (j.car_262c_previous, j.step_body) = (16_000, None);
        j.regime_step(0xF00, 0, None);
        assert_eq!((j.car_2500, j.car_2508), (0, 0), "off");
        j.race_options.brake_assist = true;
        j.regime_step(0xF00, 0, None);
        assert_eq!((j.car_2500, j.car_2508), (0xc00, 0));
    }

    #[test]
    fn player_last_lap_turns_on_4bc81e() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        let before = c.session.counter_4bc81e;
        for (laps, began, count) in [(3, 2, 0), (3, 3, 1), (3, 4, 1), (1, 1, 1)] {
            c.player.laps.cfg.race_laps = laps;
            c.player.laps.progress.lap_started = began;
            c.player.laps.began_lap_in_step = true;
            c.lap_more_race_fast();
            assert_eq!(c.session.counter_4bc81e - before, count, "{began}/{laps}");
        }
    }

    #[test]
    fn commentator_warns_wrong_way_one_time() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        assert!(c.path.node_track.is_some());
        c.smoke.with_play_requests.clear();
        c.wrong_way_notice();
        assert!(!c.wrong_way_4bd98c && c.smoke.with_play_requests.is_empty());
        for k in [0, 2, 6, 8] {
            c.player.car.orient[k] = -c.player.car.orient[k];
        }
        for _ in 0..3 {
            c.wrong_way_notice();
        }
        assert!(c.wrong_way_4bd98c);
        assert_eq!(c.smoke.with_play_requests, vec![0x68]);
    }

    #[test]
    fn player_hot_engine_lays_smoke() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        assert_ne!(c.player.smoke_206c_point, [0; 3], "the FIREPOS of the model");
        let mut o = c.player.race_options;
        o.pits_on = true;
        c.player.set_race_options(o);
        c.release_start();
        c.one_step();
        c.one_step();
        assert_eq!(c.smoke.accumulated.smoke_2, 0);
        c.player.c2094 = 0xe8_0000;
        for _ in 0..5 {
            c.one_step();
        }
        println!("smoke {} / dark {}", c.smoke.accumulated.smoke, c.smoke.accumulated.smoke_2);
        assert!(c.player.car.tyre_worn);
        assert!(c.smoke.accumulated.smoke_2 > 0);
    }

    #[test]
    fn player_tires_pass_to_ai_body_and_return() {
        let Some(mut c) = real_race(1) else {
            return;
        };
        c.release_start();
        for _ in 0..3 {
            c.one_step();
        }
        let mut usages = c.player.tires.expect("the tyres after the 1st step");
        for b in usages.iter_mut() {
            b[3] = 0x40_0000;
        }
        c.player.tires = Some(usages);
        c.player.car.slip_263c = [1, 2, 3, 4];
        let mut k = crate::ai_body::player_body(&c.player).expect("the AI body");
        assert_eq!(k.tires, usages);
        assert_eq!((k.c_26ec, k.c_2730), (usages[0][1], usages[2][2]));
        assert_eq!(k.c_263c_a_2648, [1, 2, 3, 4]);
        k.tires[0][3] = 0x30_0000;
        crate::ai_body::return_to_player(&k, &mut c.player);
        assert_eq!(c.player.tires.unwrap()[0][3], 0x30_0000);
    }

    #[test]
    fn drawing_feeds_counter_and_class_and_player_body_does_not_duplicate_smoke() {
        let mut c = ring_race(1);
        c.feed_from_drawing(7, 2);
        assert_eq!(c.player.counter_fd860, 7);
        assert_eq!(c.smoke.rain_class, 2);
        assert_eq!(c.player.dat_6c1ab0, 0);
        c.smoke.smoke = SmokeParameters::from_fields(&[31, 20, 15, 20]).unwrap();
        c.player.car.tyre_flat = true;
        c.player.car.ai_speed = 500;
        c.player.step_body = Some(Default::default());
        c.light_smoke();
        assert_eq!(c.smoke.live(), 0);
        c.player.step_body = None;
        c.light_smoke();
        assert!(c.smoke.live() > 0);
    }

    #[test]
    fn without_setfire_has_no_smoke_and_restart_clears() {
        let mut c = ring_race(2);
        c.player.car.tyre_flat = true;
        c.light_smoke();
        assert_eq!(c.smoke.live(), 0);
        c.smoke.smoke = SmokeParameters::from_fields(&[31, 0, 0, 0]).unwrap();
        c.light_smoke();
        assert!(c.smoke.live() > 0);
        c.restart();
        assert_eq!(c.smoke.live(), 0);
        assert_eq!(c.smoke.lists.len(), 2);
    }

    #[test]
    fn n_cars_advance_in_same_step_and_ai_does_not_exit_from_ground() {
        let how_many = 4;
        let Some(mut c) = real_race(how_many) else {
            return;
        };
        assert_eq!(c.ai.len(), how_many - 1, "1 player + N-1 AI");
        for k in 0..c.ai.len() {
            assert!(
                c.ai[k].walked_distance() < 1e-3,
                "AI {k} must start standing on the grid (dist {} E)",
                c.ai[k].walked_distance()
            );
            assert_ne!(c.ai[k].initial_position, [0.0, 0.0, 20.0]);
        }
        let steps = 6 * SIM_HZ as u64;
        for _ in 0..steps {
            c.one_step();
        }
        assert_eq!(
            c.steps, steps,
            "the N cars advance in the same step (one counter)"
        );
        assert_eq!(c.player.steps, steps, "the player too");

        assert!(
            c.player.walked_distance() > 0.0,
            "the player did not move: {}",
            c.player.walked_distance()
        );
        assert!(c.player.pose.as_ref().unwrap().wheels_in_ground >= 1);
        for (i, ai) in c.ai.iter().enumerate() {
            assert!(
                ai.walked_distance() > 0.0,
                "AI {i} did not move (distance 0)"
            );
            assert!(
                ai.wheels_in_ground() >= 1,
                "AI {i} left the ground (wheels on the ground: {})",
                ai.wheels_in_ground()
            );
            assert!(
                ai.node_advances > 0,
                "AI {i} did not advance its node (did not follow the path)"
            );
            assert_eq!(
                ai.steps_without_ground, 0,
                "AI {i} had no ground in {} steps",
                ai.steps_without_ground
            );
        }
    }

    #[test]
    fn center_and_pack_radius_measure_grid() {
        let mut c = ring_race(3);
        let ps = c.current_positions();
        assert_eq!(ps.len(), 1 + c.ai.len(), "one position per car");
        let center = c.pack_center();
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for p in &ps {
            for k in 0..3 {
                min[k] = min[k].min(p[k]);
                max[k] = max[k].max(p[k]);
            }
        }
        for k in 0..3 {
            assert!(
                (center[k] - (min[k] + max[k]) * 0.5).abs() < 1e-6,
                "centre[{k}] = {} should be {}",
                center[k],
                (min[k] + max[k]) * 0.5
            );
        }
        let manual = ps
            .iter()
            .map(|p| {
                ((p[0] - center[0]).powi(2)
                    + (p[1] - center[1]).powi(2)
                    + (p[2] - center[2]).powi(2))
                .sqrt()
            })
            .fold(0.0f32, f32::max);
        assert!(
            (c.pack_radius() - manual).abs() < 1e-6,
            "the radius must be the largest"
        );
        assert!(c.pack_radius() > 0.0, "with 3 cars the radius is > 0");
        for _ in 0..(6 * SIM_HZ as u64) {
            c.one_step();
        }
        let end = c.pack_radius();
        assert!(end >= 0.0 && end.is_finite(), "radius after moving: {end}");
        let end_center = c.pack_center();
        assert!(
            end_center.iter().all(|v| v.is_finite()),
            "the centre of the pack must be finite: {end_center:?}"
        );
    }

    #[test]
    fn game_probes_find_ground_in_track02() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert!(c.player.resource_meshes.is_some(), "without the meshes of the resource");
        c.release_start();
        let (mut steps, mut with_4, mut cells) = (0u32, 0u32, std::collections::BTreeSet::new());
        for s in 0..(6 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s > SIM_HZ as u64 {
                d.load_key(K[0]);
            }
            c.player.input.device = d;
            c.one_step();
            if s < SIM_HZ as u64 / 2 {
                continue;
            }
            steps += 1;
            let k = c.player.cache_probes;
            if k.iter().all(|k| k.node != 0) {
                with_4 += 1;
            }
            cells.extend(k.iter().map(|k| k.node));
        }
        let v = c.player.hud().speed_km_h;
        println!("game probes: {with_4}/{steps} steps with the 4 caches; cells {cells:?}; {v:.1} km/h");
        assert_eq!(with_4, steps);
        assert!(cells.iter().all(|&n| n != lm24_engine::ground::LIST_NODE), "the cache still points into the list");
        assert!(v > 30.0, "the car must move: {v} km/h");
    }

    #[test]
    fn probes_whole_measures_find_ground_in_track02() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.player.measure_probes.is_none() {
            println!("[skip] without measured probes of LMCAR02");
            return;
        }
        c.player.use_probes_measures = true;
        let vy = c.player.probe_vy_raw();
        let segs = c.player.probes_u(&c.player.wheels, &c.player.car, c.player.measure_probes.as_ref(), vy);
        assert!(segs.is_some(), "the whole path must be active");
        c.release_start();
        let (mut steps, mut with_4) = (0u32, 0u32);
        for s in 0..(6 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s > SIM_HZ as u64 {
                d.load_key(K[0]);
            }
            c.player.input.device = d;
            c.one_step();
            if s < SIM_HZ as u64 / 2 {
                continue;
            }
            steps += 1;
            if c.player.cache_probes.iter().all(|k| k.node != 0) {
                with_4 += 1;
            }
        }
        let v = c.player.hud().speed_km_h;
        println!("whole measured probes: {with_4}/{steps} steps with the 4 caches; {v:.1} km/h");
        assert_eq!(with_4, steps);
    }

    #[test]
    fn body_probe_finds_road_in_track02() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let j = &c.player;
        let mut wheels = j.wheel_contacts.expect("the wheel probes ran while mounting");
        if wheels.iter().all(Option::is_some) {
            assert!(j.compute_body_probe(Some(&wheels), &j.car, Default::default()).is_none());
        }
        wheels[3] = None;
        let (k1, cache) = j
            .compute_body_probe(Some(&wheels), &j.car, Default::default())
            .expect("runs with one wheel without contact");
        let k1 = k1.expect("road underneath");
        assert!(cache.node != 0, "the cache fills");
        let y_u = j.car.pos[1] >> 6;
        let p_u = (k1.point[1] * 4096.0).round() as i32;
        assert!(p_u <= y_u && p_u >= y_u - 0x5c8, "contact {p_u} outside [{}, {y_u}]", y_u - 0x5c8);
        let (k2, cache2) = j.compute_body_probe(Some(&wheels), &j.car, cache).expect("runs");
        assert_eq!(k2.map(|k| k.point), Some(k1.point));
        assert_eq!(cache2, cache);
        println!("body probe: car y {y_u} u, contact {p_u} u, cache {cache:?}");
    }

    #[test]
    fn lf09_practice_player_spawns_turned_to_lap_direction() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let mut misses = Vec::new();
        for t in game_dir::tracks(&root) {
            let Ok(world) = World::from_install(&root, t.number) else {
                continue;
            };
            let c = Race::from_world(
                &world,
                &root,
                "LMCAR02",
                1,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            if !c.path.from_trk || c.path.nodes.len() < 3 {
                continue;
            }
            let p = c.player.world_position();
            let nodes = &c.path.nodes;
            let u = WORLD_UNITS_PER_POS;
            let q = |n: &No| [n.center[0] as f32 / u, n.center[2] as f32 / u];
            let i = nearest_node(nodes, c.player.car.pos);
            let (a, b) = (q(&nodes[i]), q(&nodes[(i + 1) % nodes.len()]));
            let sense = [b[0] - a[0], b[1] - a[1]];
            let nose = lm24_engine::ai::nose(&c.player.car.orient);
            let dot = nose[0] as f32 * sense[0] + nose[2] as f32 * sense[1];
            let road = simulation::road_height_in_ground(&c.player.ground, p[0], p[2]);
            println!(
                "{}: pos {p:?} node {i} direction {sense:?} nose {nose:?} dot {dot:.1} road {road:?} grid {:?}",
                t.number, c.path.grid
            );
            let height = Car::from_install(&root, "LMCAR02")
                .map(|c| c.origin_height_above_road())
                .unwrap_or(0.0);
            let deviation = road.map(|y| (p[1] - y) - height);
            if dot <= 0.0 || deviation.map_or(true, |d| d.abs() > 0.05) {
                misses.push((t.number, dot, deviation));
            }
        }
        assert!(
            misses.is_empty(),
            "wrong start (track, dot, seat deviation in E): {misses:?}"
        );
    }

    #[test]
    fn lmcar02_shadow_box_and_measure_in_ce() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no track02");
            return;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert_eq!(c.shadow_box, Some([-156, 156, -49, 84, -318, 439]));
        assert_eq!(c.car_664, Some(60));
    }

    #[test]
    fn car_668_and_position_plus_664_by_matrix_third_line() {
        let id = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        assert_eq!(car_668([64 * 10, 64 * 20, 64 * 30], id, 60), [10, 20, 90]);
        let half = [-4096, 0, 0, 0, 4096, 0, 0, 0, -4096];
        assert_eq!(car_668([0, 0, 0], half, 60), [0, 0, -60]);
        assert_eq!(car_668([-1, 0, 0], [0, 0, 0, 0, 0, 0, -1, 0, 0], 1), [-2, 0, 0]);
    }

    #[test]
    fn car_664_and_z_recentered_middle_round_to_low() {
        assert_eq!(mesh_car_664([0, 0, 0, 0, -100, 300], 50), 50);
        assert_eq!(mesh_car_664([0, 0, 0, 0, -101, 100], 0), -1);
        assert_eq!(mesh_car_664([0, 0, 0, 0, -3, 0], 0), -2);
    }

    #[test]
    fn opponent_shadow_stays_under_its() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            2,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let box_ = c.shadow_box.expect("box");
        let sun = [-1753, -2433, 0];
        let mut seen = 0;
        for _ in 0..(6 * SIM_HZ as u64) {
            c.one_step();
            let a = &c.ai[0];
            let Some(q) = crate::car_shadow_bevy::corners_of_one_car(
                a.wheel_contacts.as_ref(),
                &a.car,
                &c.player.ground,
                a.body_probe.as_ref().map(Option::as_ref),
                box_,
                sun,
                0,
            ) else {
                continue;
            };
            seen += 1;
            let pos = a.car.pos.map(|v| v >> 6);
            for p in q {
                assert!((-400..=0).contains(&(p[1] - pos[1])), "corner {p:?}, car {pos:?}");
                let dh = (((p[0] - pos[0]).pow(2) + (p[2] - pos[2]).pow(2)) as f32).sqrt();
                assert!(dh < 600.0, "corner {p:?} far from the car {pos:?}");
            }
        }
        assert!(seen > 5 * SIM_HZ as u64, "the opponent's shadow almost always: {seen}");
    }

    #[test]
    fn player_shadow_stays_in_ground_under_car() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let box_ = c.shadow_box.expect("box");
        let sun = [-1753, -2433, 0];
        let mut seen = 0;
        for s in 0..(4 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s > SIM_HZ as u64 {
                d.load_key(K[0]);
            }
            c.player.input.device = d;
            c.one_step();
            let Some(q) = crate::car_shadow_bevy::player_corners(&c.player, box_, sun)
            else {
                if s % SIM_HZ as u64 == 0 {
                    let p = c.player.pose.as_ref();
                    println!(
                        "step {s}: no shadow; wheels on the ground {:?}, normals {:?}",
                        p.map(|p| p.wheels_in_ground),
                        p.map(|p| p.wheels.iter().map(|r| r.normal).collect::<Vec<_>>())
                    );
                }
                continue;
            };
            seen += 1;
            let pos = c.player.car.pos.map(|v| v >> 6);
            for p in q {
                let dy = p[1] - pos[1];
                assert!(
                    (-400..=0).contains(&dy),
                    "step {s}: corner {p:?}, car {pos:?}"
                );
                let dh = ((p[0] - pos[0]).pow(2) + (p[2] - pos[2]).pow(2)) as f32;
                assert!(
                    dh.sqrt() < 600.0,
                    "step {s}: corner {p:?} far from the car {pos:?}"
                );
            }
            if s % SIM_HZ as u64 == 0 {
                let ground: Vec<Option<f32>> = q
                    .iter()
                    .map(|p| {
                        let e = p.map(|v| v as f32 / 4096.0);
                        lm24_engine::ground::wheel_contact(
                            &c.player.ground,
                            [e[0], e[1] + 0.2, e[2]],
                            [e[0], e[1] - 0.2, e[2]],
                        )
                        .map(|k| k.point[1] * 4096.0)
                    })
                    .collect();
                println!("step {s}: corners {q:?} car {pos:?}; ground under the corners (u) {ground:?}");
            }
        }
        assert!(
            seen > 3 * SIM_HZ as u64,
            "the shadow almost always present: {seen}"
        );
    }

    #[test]
    fn shadow_only_if_redoes_with_550_0_or_with_cut() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert!(c.player.cut_6fd414, "the settling runs with the cut");
        c.release_start();
        let before = c.player.shadow_photo.clone().expect("the settling made the shadow");
        c.player.cut_6fd414 = false;
        c.player.car.lod_550 = 5;
        for _ in 0..(30 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            d.load_key(K[0]);
            c.player.input.device = d;
            c.one_step();
            if (0..3).all(|i| (c.player.car.pos[i] >> 6) != (before.pos[i] >> 6)) {
                break;
            }
        }
        assert_ne!(c.player.car.pos, before.pos, "the car moved (the physics has no gate)");
        assert_eq!(c.player.shadow_photo, Some(before.clone()), "with 5 the shadow is not redone");
        let box_ = c.shadow_box.expect("box");
        let sun = [-1753, -2433, 0];
        let ground = &c.player.ground;
        let q0 = crate::car_shadow_bevy::photo_corners(&before, before.pos, ground, box_, sun)
            .expect("corners");
        let q1 = crate::car_shadow_bevy::player_corners(&c.player, box_, sun).expect("corners");
        let d: [i32; 3] = std::array::from_fn(|i| (c.player.car.pos[i] >> 6) - (before.pos[i] >> 6));
        assert_eq!(q1[0], [0, 1, 2].map(|i| q0[0][i] + d[i]));
        c.zero_lod_550();
        c.one_step();
        let f = c.player.shadow_photo.expect("snapshot");
        assert_eq!(f.pos, c.player.car.pos, "with 0 it is redone in this step");
    }

    #[test]
    fn shadow_already_exists_in_orbit_before_start() {
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert!(!c.released_start(), "the grid is still held");
        assert_eq!(c.player.steps, 0, "the settling does not count steps");
        let box_ = c.shadow_box.expect("box");
        let q = crate::car_shadow_bevy::player_corners(&c.player, box_, [-1753, -2433, 0])
            .expect("the shadow exists before the signal");
        let pos = c.player.car.pos.map(|v| v >> 6);
        let dy: Vec<i32> = q.iter().map(|p| p[1] - pos[1]).collect();
        println!("orbit: corners {q:?} car {pos:?}; relative y {dy:?}; pos {:?}", c.player.car.pos);
        for d in dy {
            assert!((-80..=-64).contains(&d), "corner {d} u from the car (expected −72)");
        }
        let ce = [-18721624, 87918, -202649];
        for i in 0..3 {
            let d = (c.player.car.pos[i] - ce[i]).abs();
            assert!(d < 2 * 64, "axis {i}: {} against the measured {} ({d} Q6)", c.player.car.pos[i], ce[i]);
        }
    }

    #[test]
    fn shadow_does_not_blink_when_one_wheel_exits_from_ground() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let box_ = c.shadow_box.expect("box");
        let sun = [-1753, -2433, 0];
        let (mut without, mut before, mut worst) = (0, None::<[i32; 3]>, (0, 0u64));
        let mut wheels = [0u32; 5];
        for s in 0..(30 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            d.load_key(K[0]);
            c.player.input.device = d;
            c.one_step();
            if let Some(p) = c.player.pose.as_ref() {
                wheels[p.wheels_in_ground.min(4) as usize] += 1;
            }
            let pos = c.player.car.pos.map(|v| v >> 6);
            match crate::car_shadow_bevy::player_corners(&c.player, box_, sun) {
                None => {
                    without += 1;
                    before = None;
                }
                Some(q) => {
                    let r = [0, 1, 2].map(|i| q[0][i] - pos[i]);
                    if let Some(a) = before {
                        let d = (0..3).map(|i| (r[i] - a[i]).abs()).max().unwrap();
                        if d > worst.0 {
                            worst = (d, s);
                        }
                    }
                    before = Some(r);
                }
            }
        }
        println!(
            "no shadow {without} of {}; wheels on the ground (0..4) {wheels:?}; largest jump {} u at step {}; vel {:?}",
            30 * SIM_HZ,
            worst.0,
            worst.1,
            c.player.car.vel
        );
        assert_eq!(without, 0, "the shadow vanished in {without} steps");
        if wheels[..4].iter().sum::<u32>() == 0 {
            println!("note: no step with a wheel off the ground on this run");
        }
    }

    #[test]
    fn player_body_lf09_box_this_on_is_and_plausible() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let mut seen = 0;
        for t in game_dir::tracks(&root) {
            let Ok(world) = World::from_install(&root, t.number) else {
                continue;
            };
            let c = Race::from_world(
                &world,
                &root,
                "LMCAR02",
                1,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            let b = c.player.collision.body_box.expect("box on");
            let car = Car::from_install(&root, "LMCAR02").unwrap();
            let raw_per_e = (64 * 4096) as f32;
            let dim = [0, 1, 2].map(|i| (b.max[i] - b.min[i]) as f32 / raw_per_e);
            let wheels = car.wheel_positions();
            println!(
                "track {}: bounds {:?} wheels_q12 {wheels:?} raw box {b:?} dim E {dim:?}",
                t.number, car.mesh.bounds
            );
            assert_eq!(c.player.collision.body_box.is_some(), true);
            assert!(dim[0] > 0.0 && dim[1] > 0.0 && dim[2] > dim[0]);
            assert!(((b.min[0] + b.max[0]) as f32 / raw_per_e).abs() < 0.3 * dim[0]);
            let q = |r: usize, i: usize| wheels[r][i] as f32;
            let lane = (q(0, 0) - q(1, 0)).abs();
            let between_axes = (q(0, 2) - q(2, 2)).abs();
            let (l, comp) = (dim[0] * 4096.0, dim[2] * 4096.0);
            assert!((1.0..1.4).contains(&(l / lane)), "width/track {}", l / lane);
            assert!(
                (1.5..2.0).contains(&(comp / between_axes)),
                "length/wheelbase {}",
                comp / between_axes
            );
            seen += 1;
            break;
        }
        assert!(seen > 0, "no track loaded");
    }

    #[test]
    fn lf16_track07_start_falls_in_a_road_triangle() {
        lf16_start(7, true);
    }

    #[test]
    fn lf16_diag_track02() {
        lf16_start(2, false);
    }

    #[test]
    #[ignore = "diagnostic: the original also starts astride the wall"]
    fn lf16_diag_1o_frame() {
        let mut gaps = Vec::new();
        for number in [7u32, 2] {
            gaps.extend(lf16_diag_wheels(number));
        }
        println!("diagnostic only, nothing asserted: {gaps:#?}");
    }

    #[test]
    fn lf16b_track07_start_matches_with_game_in_xz() {
        const GAME_X_RAW: f32 = 9_623_438.0;
        const GAME_Z_RAW: f32 = 8_973_596.0;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let Ok(world) = World::from_install(&root, 7) else {
            println!("[skip] no track07");
            return;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if c.path.node_track.is_none() {
            println!("[skip] track07 without .trk nodes");
            return;
        }
        let by_e = (track::RAW_PER_U as f32) * track::U_PER_E;
        let game = [GAME_X_RAW / by_e, 0.0, GAME_Z_RAW / by_e];
        let p = c.player.world_position();
        let d = ((p[0] - game[0]).powi(2) + (p[2] - game[2]).powi(2)).sqrt();
        println!(
            "track07: app ({:.4}, {:.4}) game ({:.4}, {:.4}) dist {d:.4} E",
            p[0], p[2], game[0], game[2]
        );
        assert!(
            d <= 0.05,
            "the app's start is {d} E from the game's (max 0.05)"
        );
    }

    #[test]
    fn track_lf16c_t_static() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        for number in 1u32..=14 {
            let Ok(world) = World::from_install(&root, number) else {
                continue;
            };
            let name = world.track.name.to_lowercase();
            let trk = game_dir::data_dir(&root)
                .join(&name)
                .join(format!("{name}.trk"));
            let Ok(t) = TrkFile::open(&trk) else { continue };
            let Ok(tab) = Table::from_trk(&t) else {
                continue;
            };
            let static_ = measure_cell_translation(&t, &world.track);
            let start = world.start.map(|p| p.point).unwrap_or([0.0; 3]);
            let icp = track::align_road(&tab, &world.track, start).map(|a| a.translation);
            println!(
                "{name}: static {static_:?} icp {icp:?} root {:?}",
                t.grid_root()
            );
            if let Some(e) = static_ {
                assert!(e[0].abs() < 0.01 && e[1].abs() < 0.01, "{name}: {e:?}");
            }
            if let Some(y) = measure_cell_height(&t, &world.track) {
                assert!(y.abs() < 0.01, "{name}: y {y}");
            }
        }
    }

    #[test]
    #[ignore = "slow diagnostic (~50 s); run with --ignored --nocapture"]
    fn coverage_lf16_diag_landscape() {
        use std::collections::HashMap;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        for number in [7u32, 2] {
            let Ok(world) = World::from_install(&root, number) else {
                continue;
            };
            let name = world.track.name.to_lowercase();
            let trk = game_dir::data_dir(&root)
                .join(&name)
                .join(format!("{name}.trk"));
            let Ok(t) = TrkFile::open(&trk) else { continue };
            let Ok(tab) = Table::from_trk(&t) else {
                continue;
            };
            let c = Race::from_world(
                &world,
                &root,
                "LMCAR02",
                1,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            let pn = c.path.node_track.as_ref().unwrap();
            let icp = pn.alignment.translation;
            let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
            let tris: Vec<&GroundTriangle> = c
                .player
                .ground
                .iter()
                .filter(|t| t.plane.normal[1] < -0.7)
                .collect();
            for (i, tr) in tris.iter().enumerate() {
                let xs = tr.vertices.map(|v| v[0]);
                let zs = tr.vertices.map(|v| v[2]);
                let (x0, x1) = (
                    xs.iter().cloned().fold(f32::MAX, f32::min),
                    xs.iter().cloned().fold(f32::MIN, f32::max),
                );
                let (z0, z1) = (
                    zs.iter().cloned().fold(f32::MAX, f32::min),
                    zs.iter().cloned().fold(f32::MIN, f32::max),
                );
                for gx in (x0.floor() as i32)..=(x1.floor() as i32) {
                    for gz in (z0.floor() as i32)..=(z1.floor() as i32) {
                        grid.entry((gx, gz)).or_default().push(i);
                    }
                }
            }
            let covered = |w: [f32; 2]| -> bool {
                let Some(l) = grid.get(&(w[0].floor() as i32, w[1].floor() as i32)) else {
                    return false;
                };
                l.iter().any(|&i| {
                    let v = tris[i].vertices;
                    let sd = |a: [f32; 3], b: [f32; 3]| {
                        (b[0] - a[0]) * (w[1] - a[2]) - (b[2] - a[2]) * (w[0] - a[0])
                    };
                    let (d0, d1, d2) = (sd(v[0], v[1]), sd(v[1], v[2]), sd(v[2], v[0]));
                    (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
                })
            };
            let points: Vec<([f32; 2], [f32; 2])> = tab
                .nodes
                .iter()
                .map(|n| {
                    let q = |p: [i32; 3]| [p[0] as f32 / 4096.0, p[2] as f32 / 4096.0];
                    (q(n.points[0]), q(n.points[1]))
                })
                .collect();
            let score = |tx: f32, tz: f32| -> f32 {
                let mut cob = 0u32;
                let mut tot = 0u32;
                for (a, b) in &points {
                    for s in 0..=16 {
                        let f = s as f32 / 16.0;
                        let w = [a[0] + (b[0] - a[0]) * f + tx, a[1] + (b[1] - a[1]) * f + tz];
                        tot += 1;
                        if covered(w) {
                            cob += 1;
                        }
                    }
                }
                cob as f32 / tot as f32
            };
            println!(
                "== track{number}: ICP T {icp:?} coverage {:.4}",
                score(icp[0], icp[1])
            );
            if number == 2 {
                println!(
                    "   T of the game's base (102.942,-4.841): coverage {:.4}",
                    score(102.942, -4.841)
                );
            }
            let mut best = (0.0f32, 0.0f32, 0.0f32);
            for ix in -30..=30 {
                for iz in -30..=30 {
                    let (dx, dz) = (ix as f32 * 0.02, iz as f32 * 0.02);
                    let s = score(icp[0] + dx, icp[1] + dz);
                    if s > best.0 {
                        best = (s, dx, dz);
                    }
                }
            }
            println!(
                "   best: coverage {:.4} at (dx {:+.2}, dz {:+.2}) from the ICP",
                best.0, best.1, best.2
            );
        }
    }

    #[test]
    #[ignore = "diagnostic (prints); run with --ignored --nocapture"]
    fn node_lf16_diag_section() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        for (number, nodes) in [(7u32, 556usize..=561usize), (2, 338..=340)] {
            let Ok(world) = World::from_install(&root, number) else {
                continue;
            };
            let name = world.track.name.to_lowercase();
            let trk = game_dir::data_dir(&root)
                .join(&name)
                .join(format!("{name}.trk"));
            let Ok(t) = TrkFile::open(&trk) else { continue };
            let Ok(tab) = Table::from_trk(&t) else {
                continue;
            };
            let c = Race::from_world(
                &world,
                &root,
                "LMCAR02",
                1,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            let pn = c.path.node_track.as_ref().unwrap();
            println!(
                "== track{number}: T {:?} height {:.3} grid node {:?}",
                pn.alignment.translation,
                pn.alignment.height,
                c.path.grid.map(|g| g.node)
            );
            for i in nodes {
                let n = &tab.nodes[i];
                let ctr = n.center();
                let (p0, p1) = (n.points[0], n.points[1]);
                let wide = (((p1[0] - p0[0]) as f32).powi(2) + ((p1[2] - p0[2]) as f32).powi(2))
                    .sqrt()
                    / 4096.0;
                let mut line = String::new();
                for s in 0..=48 {
                    let f = s as f32 / 48.0;
                    let q = [0, 1, 2].map(|k| (p0[k] as f32 + (p1[k] - p0[k]) as f32 * f) / 4096.0);
                    let w = pn.alignment.to_world(q);
                    let (mut low, mut top) = (false, false);
                    for tr in c.player.ground.iter() {
                        let nn = tr.plane.normal;
                        if nn[1].abs() < 0.7 {
                            continue;
                        }
                        let v = tr.vertices;
                        let sd = |a: [f32; 3], b: [f32; 3]| {
                            (b[0] - a[0]) * (w[2] - a[2]) - (b[2] - a[2]) * (w[0] - a[0])
                        };
                        let (d0, d1, d2) = (sd(v[0], v[1]), sd(v[1], v[2]), sd(v[2], v[0]));
                        if (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0)
                            || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
                        {
                            if nn[1] < 0.0 {
                                low = true;
                            } else {
                                top = true;
                            }
                        }
                    }
                    let ch = match (low, top) {
                        (true, _) => 'R',
                        (false, true) => 'u',
                        _ => '.',
                    };
                    line.push(if s == 12 {
                        ch.to_ascii_lowercase().max('a').min('z')
                    } else {
                        ch
                    });
                }
                println!("node {i:4} width {wide:.3} E centre_u {:?} | {line}", ctr);
            }
        }
    }

    fn lf16_diag_wheels(number: u32) -> Vec<String> {
        let mut gaps: Vec<String> = Vec::new();
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return gaps;
        }
        let Ok(world) = World::from_install(&root, number) else {
            return gaps;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        println!("== track{number}: seat {:.4}", c.player.seat);
        let inside = |t: &GroundTriangle, x: f32, z: f32| -> bool {
            let v = t.vertices;
            let s =
                |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (z - a[2]) - (b[2] - a[2]) * (x - a[0]);
            let (d0, d1, d2) = (s(v[0], v[1]), s(v[1], v[2]), s(v[2], v[0]));
            (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
        };
        for phase in ["1st frame (grid held)"] {
            let p = c.player.world_position();
            let nm = c.player.in_world();
            let nose = lm24_engine::ai::nose(&c.player.car.orient);
            println!("-- {phase}: pos {p:?} nose {nose:?}");
            let mut points: Vec<(String, [f32; 3])> = vec![("origin".into(), p)];
            for (i, r) in c.player.wheels.iter().enumerate() {
                let l = [
                    r[0] as f32 / 4096.0,
                    r[1] as f32 / 4096.0,
                    r[2] as f32 / 4096.0,
                ];
                points.push((format!("wheel{i}"), nm.point_in_world(l)));
            }
            for (name, q) in points {
                println!("  {name}: ({:.4}, {:.4}, {:.4})", q[0], q[1], q[2]);
                for t in c.player.ground.iter().filter(|t| inside(t, q[0], q[2])) {
                    let n = t.plane.normal;
                    if n[1].abs() < 0.2 {
                        continue;
                    }
                    let y = (t.plane.d - n[0] * q[0] - n[2] * q[2]) / n[1];
                    println!(
                        "     tri y {y:.4} (dy {:+.4}) n {:.2},{:.2},{:.2} mat {} cod {} flags {:#x}",
                        y - q[1],
                        n[0],
                        n[1],
                        n[2],
                        t.material,
                        t.material_code,
                        t.flags
                    );
                }
                let mut walls = 0;
                let mut near = f32::MAX;
                for t in c.player.ground.iter() {
                    if t.plane.normal[1].abs() >= 0.7 {
                        continue;
                    }
                    let ys = t.vertices.map(|v| v[1]);
                    let (lo, hi) = (
                        ys.iter().cloned().fold(f32::MAX, f32::min),
                        ys.iter().cloned().fold(f32::MIN, f32::max),
                    );
                    if q[1] + 0.05 < lo || q[1] - 0.05 > hi {
                        continue;
                    }
                    let mut d = f32::MAX;
                    for k in 0..3 {
                        let (a, b) = (t.vertices[k], t.vertices[(k + 1) % 3]);
                        let (vx, vz) = (b[0] - a[0], b[2] - a[2]);
                        let l2 = vx * vx + vz * vz;
                        let u = if l2 < 1e-12 {
                            0.0
                        } else {
                            (((q[0] - a[0]) * vx + (q[2] - a[2]) * vz) / l2).clamp(0.0, 1.0)
                        };
                        d = d.min(
                            ((q[0] - a[0] - u * vx).powi(2) + (q[2] - a[2] - u * vz).powi(2))
                                .sqrt(),
                        );
                    }
                    if d < 0.03 {
                        walls += 1;
                        near = near.min(d);
                    }
                }
                println!("     vertical faces at <0.03 E: {walls} (nearest {near:.4})");
                if near < 0.01 {
                    gaps.push(format!(
                        "track {number} ({phase}) {name}: {near:.4} E from a vertical face (wall)"
                    ));
                }
                if name.starts_with("wheel") {
                    let in_road = c.player.ground.iter().any(|t| {
                        let n = t.plane.normal;
                        n[1] < -0.7
                            && inside(t, q[0], q[2])
                            && ((t.plane.d - n[0] * q[0] - n[2] * q[2]) / n[1] - q[1]).abs() < 0.05
                    });
                    if !in_road {
                        gaps.push(format!(
                            "track {number} ({phase}) {name} {q:?}: no ground face underneath"
                        ));
                    }
                }
            }
        }
        gaps
    }

    fn lf16_start(number: u32, assert: bool) {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let Ok(world) = World::from_install(&root, number) else {
            println!("[skip] no track07");
            return;
        };
        let c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        if !c.path.from_trk {
            println!("[skip] track07 without .trk nodes");
            return;
        }
        let p = c.player.world_position();
        let inside = |t: &GroundTriangle| -> bool {
            if t.plane.normal[1].abs() < 0.7 {
                return false;
            }
            let v = t.vertices;
            let s = |a: [f32; 3], b: [f32; 3]| {
                (b[0] - a[0]) * (p[2] - a[2]) - (b[2] - a[2]) * (p[0] - a[0])
            };
            let (d0, d1, d2) = (s(v[0], v[1]), s(v[1], v[2]), s(v[2], v[0]));
            (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0)
        };
        let in_road = c.player.ground.iter().any(inside);
        println!(
            "track07: start {p:?} grid {:?} on_road {in_road}",
            c.path.grid
        );
        assert!(
            in_road,
            "the start of track07 {p:?} falls on no road triangle"
        );
        let i = nearest_node(&c.path.nodes, c.player.car.pos);
        let u = WORLD_UNITS_PER_POS;
        let node = &c.path.nodes[i];
        let (nx, nz) = (node.center[0] as f32 / u, node.center[2] as f32 / u);
        let dist_axis = ((p[0] - nx).powi(2) + (p[2] - nz).powi(2)).sqrt();
        println!("track{number}: node {i} at {dist_axis:.2} E from the axis");
        if !assert {
            return;
        }
        assert!(dist_axis <= 6.0, "{dist_axis} E from the axis of node {i}");
    }

    #[test]
    fn grid_puts_cars_in_row_behind_start() {
        let point = [10.0f32, -3.0, 5.0];
        let direction = [0.0f32, 1.0];
        let c1 = grid_position(point, direction, 0.02, 1);
        let c2 = grid_position(point, direction, 0.02, 2);
        assert!(
            (c1[2] - (point[2] - STEP_BETWEEN_CARS)).abs() < 1e-5,
            "{c1:?}"
        );
        assert!(
            (c2[2] - (point[2] - STEP_BETWEEN_CARS)).abs() < 1e-5,
            "{c2:?}"
        );
        assert!(
            (c1[0] - (point[0] - LATERAL_DEVIATION)).abs() < 1e-5,
            "side A: {c1:?}"
        );
        assert!(
            (c2[0] - (point[0] + LATERAL_DEVIATION)).abs() < 1e-5,
            "side B: {c2:?}"
        );
        let c3 = grid_position(point, direction, 0.02, 3);
        assert!(
            (c3[2] - (point[2] - 2.0 * STEP_BETWEEN_CARS)).abs() < 1e-5,
            "{c3:?}"
        );
        assert!((c1[1] - (point[1] + 0.02)).abs() < 1e-6);
        assert!(c1[2] < point[2], "must be behind");
    }

    #[test]
    fn ai_race_runs_in_real_track() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let number = std::env::var("LM24_TRACK")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .or_else(|| game_dir::tracks(&root).first().map(|t| t.number));
        let Some(number) = number else {
            println!("[skip] no track installed");
            return;
        };
        let world = match World::from_install(&root, number) {
            Ok(m) => m,
            Err(e) => {
                println!("[skip] could not build the world of track {number}: {e}");
                return;
            }
        };
        let car_name = std::env::var("LM24_CAR").unwrap_or_else(|_| "LMCAR02".to_string());
        let mut c = Race::from_world(
            &world,
            &root,
            &car_name,
            4,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        println!(
            "real race: track {} | nodes {} (from the .trk: {}) | {} cars",
            world.track.name,
            c.path.nodes.len(),
            c.path.from_trk,
            c.ai.len() + 1
        );
        {
            let u = WORLD_UNITS_PER_POS;
            let q = |n: &No| [n.center[0] as f32 / u, n.center[2] as f32 / u];
            let n = c.path.nodes.len();
            let sample: Vec<String> = (0..n.min(4))
                .map(|i| format!("{:?}", q(&c.path.nodes[i])))
                .collect();
            println!("  first nodes (E): {}", sample.join(" "));
            if n > 4 {
                let ult: Vec<String> = (n.saturating_sub(4)..n)
                    .map(|i| format!("{:?}", q(&c.path.nodes[i])))
                    .collect();
                println!("  last nodes (E):   {}", ult.join(" "));
            }
            println!(
                "  mean spacing between nodes: {:.3} E",
                mean_spacing(&c.path.nodes)
            );
        }
        for _ in 0..(8 * SIM_HZ as u64) {
            c.one_step();
        }
        assert!(
            c.player.walked_distance() > 0.0,
            "the player did not move"
        );
        if c.path.nodes.len() >= 8 {
            for (i, ai) in c.ai.iter().enumerate() {
                println!(
                    "  AI {}: pos {:?} | dist {:.3} E | {:.3} E/s | wheels {}/4 | node {} ({} advances) | recovery {}/{} | no ground {}",
                    i + 1,
                    ai.world_position().map(|v| (v * 100.0).round() / 100.0),
                    ai.walked_distance(),
                    ai.speed_per_step() * SIM_HZ as f32,
                    ai.wheels_in_ground(),
                    ai.car.node,
                    ai.node_advances,
                    ai.steps_in_resource,
                    c.steps,
                    ai.steps_without_ground,
                );
                assert!(
                    ai.walked_distance() > 0.0,
                    "AI {i} did not move on the real track"
                );
                assert!(ai.wheels_in_ground() >= 1, "AI {i} left the ground");
                assert!(ai.node_advances > 0, "AI {i} did not advance its node");
                let d = distance_to_path(&c.path.nodes, ai.world_position());
                let e = mean_spacing(&c.path.nodes).max(0.5);
                assert!(
                    d < e,
                    "AI {i} is {d:.3} E from the path (spacing {e:.3} E) - it crossed the track"
                );
            }
        } else {
            println!("[note] track {number} gave few nodes - the AI cannot follow");
        }
    }


    #[test]
    fn drawing_list_has_n_cars_with_state_pose() {
        let how_many = 4;
        let Some(mut c) = real_race(how_many) else {
            return;
        };
        for _ in 0..(2 * SIM_HZ as u64) {
            c.one_step();
        }
        let list = c.cars_to_draw();
        assert_eq!(list.len(), how_many, "1 player + {} AI", how_many - 1);
        assert!(list[0].is_player, "the 1st is the player");
        assert_eq!(list[0].wheels.len(), 4, "the player has the 4 wheels");
        for (i, d) in list.iter().enumerate() {
            assert_eq!(d.index, i, "the player comes first");
            assert_eq!(d.is_player, i == 0, "only the 1st is the player");
            assert_eq!(d.wheels.len(), 4, "each car has the 4 wheels of the model");
            let (car, p, pose) = if d.is_player {
                (
                    &c.player.car,
                    c.player.world_position(),
                    c.player.pose.clone(),
                )
            } else {
                let ai = &c.ai[i - 1];
                (&ai.car, ai.world_position(), ai.pose.clone())
            };
            for k in 0..3 {
                assert!(
                    (d.in_world.origin[k] - p[k]).abs() < 1e-6,
                    "car {i}: the origin of the drawing pose {:?} is not the position of the state {p:?}",
                    d.in_world.origin
                );
            }
            let state = InWorld::from_state(car);
            assert_eq!(
                d.in_world.orientation, state.orientation,
                "car {i}: the orientation is not the state's"
            );
            let pose = pose.expect("the step solved the pose (there are wheels)");
            assert_eq!(
                d.in_world.origin, pose.in_world.origin,
                "car {i}: the drawing pose is not the one used by the wheel pose solver"
            );
            assert_eq!(
                d.in_world.orientation, pose.in_world.orientation,
                "car {i}: the orientation of the drawing pose is not the solved pose's"
            );
        }
        let before: Vec<[f32; 3]> = list.iter().map(|d| d.in_world.origin).collect();
        for _ in 0..(SIM_HZ as u64) {
            c.one_step();
        }
        for (i, d) in c.cars_to_draw().iter().enumerate() {
            assert_ne!(
                d.in_world.origin, before[i],
                "car {i}: the drawing pose stood still (does not follow the state)"
            );
        }
    }

    #[test]
    fn ai_to_player_steering_wheel_does_not_stay_tilted() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else { return };
        let Ok(world) = World::from_install(&root, number) else { return };
        let mut c = Race::from_world(&world, &root, "LMCAR02", 2,
            lm24_engine::frontend::RaceDuration::WithoutLimit);
        c.release_start();
        {
            let a = 0.1f32;
            let (sn, cs) = (a.sin(), a.cos());
            let rx = [[1.0, 0.0, 0.0], [0.0, cs, -sn], [0.0, sn, cs]];
            let o = c.player.car.orient;
            let mut n = [0i16; 9];
            for i in 0..3 { for j in 0..3 {
                let v: f32 = (0..3).map(|k| o[i * 3 + k] as f32 * rx[k][j]).sum();
                n[i * 3 + j] = v.round() as i16;
            } }
            c.player.car.orient = n;
            let f = lm24_data::car_sim::local_to_world(&n, [0, 0, 4096]);
            let _ = f;
        }
        c.ai_drives_player = true;
        let mut ant = [c.player.car.pos, c.ai[0].car.pos];
        let mut est = [(0f32, 0u32, 0u32, 0u32); 2];
        let mut peak = [0u64; 2];
        for s in 0..(240 * SIM_HZ as u64) {
            c.one_step();
            let cars = [(&c.player.car, &c.player.pose), (&c.ai[0].car, &c.ai[0].pose)];
            for (k, (car, pose)) in cars.into_iter().enumerate() {
                let d = [car.pos[0] - ant[k][0], car.pos[1] - ant[k][1], car.pos[2] - ant[k][2]];
                ant[k] = car.pos;
                let h = ((d[0] as f32).powi(2) + (d[2] as f32).powi(2)).sqrt();
                if h < 200.0 { continue; }
                if s < 4 * SIM_HZ as u64 { continue; }
                let _ = pose;
                let fi = lm24_data::car_sim::local_to_world(&car.orient, [0, 0, 4096]);
                let f = [fi[0] as f32, fi[1] as f32, fi[2] as f32];
                let pf = f[1].atan2((f[0] * f[0] + f[2] * f[2]).sqrt());
                let pv = (d[1] as f32).atan2(h);
                let dif = (pf - pv).to_degrees();
                let e = &mut est[k];
                if dif.abs() > e.0 {
                    peak[k] = s;
                }
                e.0 = e.0.max(dif.abs());
                e.3 += 1;
                if dif.abs() > 4.0 { e.1 += 1; e.2 = e.2.max(e.1); } else { e.1 = 0; }
            }
        }
        println!("player (AI): max {:.1} degrees (step {}), longest run >4 degrees {} steps, {} samples", est[0].0, peak[0], est[0].2, est[0].3);
        println!("opponent 0: max {:.1} degrees, longest run >4 degrees {} steps, {} samples", est[1].0, est[1].2, est[1].3);
        assert!(est[0].0 < 8.0, "the player driven by the AI stayed tilted {:.1} degrees", est[0].0);
    }

    #[test]
    fn in_pits_ai_lane_drives_player_by_line_1_until_flag_exit() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else { return };
        let Ok(world) = World::from_install(&root, number) else { return };
        let mut c = Race::from_world(&world, &root, "LMCAR02", 1,
            lm24_engine::frontend::RaceDuration::WithoutLimit);
        c.release_start();
        for _ in 0..30 {
            c.one_step();
        }
        assert!(c.player_driver.is_none(), "outside the lane PlayerDrive drives");
        assert!(!c.player.race_options.pits_on);
        c.player.laps.progress.state_bits |= lm24_data::car_race::META_FLAG;
        c.one_step();
        assert!(!c.player.laps.progress.meta_flag(), "Pits Off: & 0xffffff3f");
        assert!(c.player_driver.is_none(), "PlayerDrive drives through the lane without a stop");
        let mut o = c.player.race_options;
        o.pits_on = true;
        c.player.set_race_options(o);
        c.player.laps.progress.state_bits |= lm24_data::car_race::META_FLAG;
        for _ in 0..10 {
            c.one_step();
            if !c.player.laps.progress.meta_flag() {
                break;
            }
            let ai = &c.player_driver.as_ref().expect("the AI drives in the pit lane").ai;
            assert!(ai.pits_lane);
            assert_eq!((ai.line, ai.previous_line), (1, 0), "0x47ad5f: +0x26b4 = 1, +0x26b8 = 0");
            assert!(ai.target <= lm24_data::ai_sense::SPEED_PIT_LANE, "the lane ceiling: {:#x}", ai.target);
        }
        c.player.laps.progress.state_bits &= !lm24_data::car_race::META_FLAG;
        c.one_step();
        assert!(c.player_driver.is_none());
    }

    #[test]
    fn with_pits_on_player_has_box_0_and_in_in_its_puts_0x20() {
        use lm24_engine::pits::{FREE, IN_BOX, NEAR_BOX};
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(t) = game_dir::tracks(&root).into_iter().find(|t| t.number == 2) else { return };
        let Ok(world) = World::from_install(&root, t.number) else { return };
        let mut c = Race::from_world(&world, &root, "LMCAR02", 1,
            lm24_engine::frontend::RaceDuration::WithoutLimit);
        if !c.path.from_trk {
            println!("[skip] no .trk nodes");
            return;
        }
        assert_eq!(c.pits.nodes.len(), 11);
        assert_eq!(c.pits.box_node(0), Some(0));
        assert_eq!(c.pits.reserve[0], FREE, "before the race options");
        let mut o = c.player.race_options;
        o.pits_on = true;
        c.player.set_race_options(o);
        c.pits_in_load();
        assert_eq!(c.pits.reserve[0], 2, "0x4bc82f = car+0x5b4");
        c.release_start();
        let p = c.path.nodes[0].line(1);
        c.player.car.pos = p;
        c.player.car.prev_pos = p;
        c.player.laps.progress.state_bits =
            lm24_data::car_race::META_FLAG | NEAR_BOX;
        c.one_step();
        let ai = &c.player_driver.as_ref().expect("the AI drives in the pit lane").ai;
        println!("node {} bits {:#x} heading {}", c.player.car.node, ai.bits_1ea0, ai.stop.heading);
        assert_eq!(ai.box_1ea4, 0);
        assert_ne!(c.player.laps.progress.state_bits & IN_BOX, 0, "+0x1ea0 |= 0x20");
        assert_eq!(c.pits.owner[0], 2, "0x4bc82e[0] = car+0x5b4");
        let d = if c.ls_pits.swapped { 0x10 } else { -0x10 };
        assert_eq!(ai.stop.heading, (c.path.nodes[0].angle(1) - d) & 0xfff);
        assert_eq!(ai.stop.this_step, 1);
        c.restart();
        assert_eq!((c.pits.owner[0], c.pits.reserve[0]), (FREE, 2));
    }

    #[test]
    fn with_pits_on_player_to_in_box_wait_menu_and_exits() {
        use lm24_engine::pits::{self as bx, FREE, IN_BOX, NEAR_BOX};
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(t) = game_dir::tracks(&root).into_iter().find(|t| t.number == 2) else { return };
        let Ok(world) = World::from_install(&root, t.number) else { return };
        let mut c = Race::from_world(&world, &root, "LMCAR02", 1,
            lm24_engine::frontend::RaceDuration::WithoutLimit);
        if !c.path.from_trk {
            println!("[skip] no .trk nodes");
            return;
        }
        println!("ls: {:?}", c.ls_pits);
        let mut o = c.player.race_options;
        o.pits_on = true;
        c.player.set_race_options(o);
        c.pits_in_load();
        c.release_start();
        let mut p = c.path.nodes[0].line(1);
        p[1] += 248 << 6;
        c.player.car.pos = p;
        c.player.car.prev_pos = p;
        c.player.laps.progress.state_bits =
            lm24_data::car_race::META_FLAG | NEAR_BOX;
        c.player.c2094 = 0x60_0000;
        c.player.count = -1000;
        c.player.laps.progress.sim.lap = 1;
        c.player.laps.progress.lap_started = 1;
        c.player.car.field_253c = 1;
        c.one_step();
        let run_step = |c: &Race| c.player_stop().map_or(-1, |p| p.this_step);
        let v4ac = |c: &Race| c.player_driver.as_ref().map_or(-1, |k| k.c4ac);
        assert_eq!(run_step(&c), 1);
        assert_eq!(v4ac(&c), 0x2242, "step 0: the entry speed");
        let start = c.player.car.pos;
        let mut n = 0;
        while run_step(&c) < bx::STOPPED_STEP {
            c.one_step();
            n += 1;
            assert!(n < 100, "the script did not reach 0x3c (step {:#x})", run_step(&c));
        }
        assert_ne!((c.player.car.pos[0], c.player.car.pos[2]), (start[0], start[2]), "braked while moving");
        assert_eq!(c.player.c2094, 0x40_0000, "0x3b: +0x2094 at two thirds");
        c.one_step();
        let stopped = c.player.car.pos;
        for _ in 0..10 {
            let before = c.player.laps.progress.sector_time;
            c.one_step();
            assert_eq!(run_step(&c), bx::STOPPED_STEP, "the menu did not close yet");
            let after = c.player.laps.progress.sector_time;
            assert_eq!(after, [before[0] + 2, before[1], before[2]]);
            assert_eq!((c.player.car.state, c.player.engine.wheelspin), (4, 4000));
            assert_eq!(c.player.body_car_511, Some(true));
            assert_eq!(c.player.engine.rpm, 1000, "the rpm of the stopped script");
            assert_eq!((c.player.car.pos[0], c.player.car.pos[2]), (stopped[0], stopped[2]));
            assert_eq!(c.player.car.vel, [0, 0, 0]);
        }
        c.player_stop_mut().unwrap().closed_menu = true;
        c.one_step();
        assert_eq!(run_step(&c), bx::STEP_STARTS);
        if c.session.dat_6ea98c != 0 {
            assert_eq!(c.player.car_gate_hit_lines.last(), Some(&bx::LINE_SHORT_STOP));
        }
        assert!(std::mem::take(&mut c.stop_requests).headlights_40d420);
        let mut window = None;
        let mut n = 0;
        let mut maximum = 0;
        while c.player.laps.progress.state_bits & IN_BOX != 0 {
            c.one_step();
            if run_step(&c) <= bx::END_STEP {
                maximum = maximum.max(v4ac(&c));
            }
            let pd = std::mem::take(&mut c.stop_requests);
            if pd.window_4bd980.is_some() {
                window = pd.window_4bd980;
                assert!(pd.cut_6fd414);
                assert_ne!(c.player.laps.progress.state_bits & bx::EXITING, 0);
            }
            n += 1;
            assert!(n < 200, "the script did not finish (step {:#x})", run_step(&c));
        }
        println!("node {} step {:#x} bits {:#x}", c.player.car.node, run_step(&c),
            c.player.laps.progress.state_bits);
        assert_eq!(window, Some(bx::EXITING_WINDOW));
        assert_eq!(maximum, 0x21af, "the exit goes up to (149·0x2242 − 0xc0b34)/60");
        assert_eq!(run_step(&c), bx::END_STEP + 1);
        assert_eq!(v4ac(&c), 0x2242, "0x96: +0x4ac = 0x2242");
        assert_eq!((c.pits.owner[0], c.pits.reserve[0]), (FREE, 2));
        let mut n = 0;
        let mut without_0x80 = false;
        let mut touches_in_wall = 0;
        while c.player_driver.is_some() {
            c.one_step();
            touches_in_wall += u32::from(c.player.collision.wall_contact.is_some());
            without_0x80 |= c.player.laps.progress.state_bits & bx::EXITING == 0;
            n += 1;
            assert!(n < 2000, "did not leave the lane (node {}, bits {:#x})", c.player.car.node,
                c.player.laps.progress.state_bits);
        }
        println!("PlayerDrive back at node {} after {n} steps, bits {:#x}",
            c.player.car.node, c.player.laps.progress.state_bits);
        assert!(without_0x80);
        assert_eq!(touches_in_wall, 0, "the AI crashed before giving the control back");
        assert_eq!(c.player.laps.progress.state_bits & lm24_data::car_race::META_FLAG, 0);
        assert!(c.player_stop().is_none());
    }

    #[test]
    fn automatic_driver_drives_player_without_keys() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            println!("[skip] no track installed");
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            println!("[skip] could not mount the world of track {number}");
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        c.ai_drives_player = true;
        let arcs = node_arcs(&c.path.nodes);
        let total = arcs[c.path.nodes.len()];
        let mut previous = projection_in_path(&c.path.nodes, c.player.world_position()).0;
        let mut moved = 0.0f32;
        let mut stopped_max = 0u32;
        let mut stopped = 0u32;
        for _ in 0..(90 * SIM_HZ as u64) {
            c.one_step();
            let s = projection_in_path(&c.path.nodes, c.player.world_position()).0;
            let mut d = s - previous;
            if d < -total / 2.0 {
                d += total;
            } else if d > total / 2.0 {
                d -= total;
            }
            moved += d;
            previous = s;
            let v = car_traction::world_velocity_to_local(&c.player.car.orient, c.player.car.vel)[2];
            if c.player.effective_count() >= 1 {
                continue;
            }
            if v.abs() < 200 {
                stopped += 1;
                stopped_max = stopped_max.max(stopped);
            } else {
                stopped = 0;
            }
        }
        println!(
            "autopilot: {moved:.1} E of {total:.1} in 90 s; longest stop {stopped_max} steps"
        );
        assert!(moved > 80.0, "covered {moved} of {total}");
        assert!(stopped_max < 60, "stopped {stopped_max} steps in a row");
    }

    #[test]
    fn brake_and_turn_wheel_forces_make_chiar() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let mut largest = 0;
        for s in 0..(10 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s < 8 * SIM_HZ as u64 {
                d.load_key(K[0]);
            } else {
                d.load_key(K[1]);
                d.load_key(K[2]);
            }
            c.player.input.device = d;
            c.one_step();
            let v = crate::sound::car_regime(&c.player.car);
            let sum: i32 = c.player.wheel_forces.iter().map(|f| f.abs()).sum::<i32>().min(0x7fff);
            largest = largest.max(((sum * v) >> 15).min(0x2000));
        }
        println!("largest u6 braking and turning: {largest}");
        assert!(largest >= 0x49, "the squeal never passes the threshold: u6 {largest}");
    }

    #[test]
    fn resting_steering_wheel_outside_center_does_not_pull_keyboard_car() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        use lm24_engine::input::{Device, Mapping, AXIS_X};
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let drive = |arrow: u8, deviation: i32| -> Vec<i32> {
            let without_limit = lm24_engine::frontend::RaceDuration::WithoutLimit;
            let mut c = Race::from_world(&world, &root, "LMCAR02", 1, without_limit);
            c.release_start();
            let run_step = |s| {
                let mut d = Device::new();
                d.load_key(K[0]);
                if (180..200).contains(&s) {
                    d.load_key(arrow);
                }
                let e = &mut c.player.input;
                e.device = d;
                let steering_wheel = Device::new().with_axis(AXIS_X, deviation);
                e.steering_wheel = (deviation != 0).then(|| (steering_wheel, Mapping::modern_steering_wheel()));
                e.update_device_in_usage();
                c.one_step();
                c.player.car.steer
            };
            (0..240).map(run_step).collect()
        };
        for arrow in [K[2], K[3]] {
            let without = drive(arrow, 0);
            assert!(without[199].abs() > 30 && without[239] == 0, "{:?}", &without[180..]);
            for deviation in [-0x200, 0x60, 0x200, 0x700] {
                assert_eq!(drive(arrow, deviation), without, "arrow {arrow:#x}, wheel at {deviation:#x}");
            }
        }
    }

    #[test]
    fn brake_and_turn_leaves_tire_marks() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        println!("skid per material: {:?}", c.marks.skid);
        println!("half width: {:?}", c.marks.width_half);
        let mut in_straight = 0;
        for s in 0..(10 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s < 8 * SIM_HZ as u64 {
                d.load_key(K[0]);
            } else {
                d.load_key(K[1]);
                d.load_key(K[2]);
            }
            c.player.input.device = d;
            c.one_step();
            let e = crate::tire_marks::player_input(&c.player, c.marks.width_half);
            c.marks.generate(&e);
            c.marks.age(false);
            if s == 8 * SIM_HZ as u64 - 1 {
                in_straight = c.marks.live().count();
            }
        }
        let live: Vec<_> = c.marks.live().collect();
        let total = live.len() - in_straight.min(live.len());
        println!("marks: {in_straight} accelerating, {total} braking and turning");
        if let Some(m) = live.last() {
            println!("last mark: {m:?} alpha now {}", m.current_alpha());
            let y_car = c.player.car.pos[1] >> 6;
            assert!((m.edges[0][1] - y_car).abs() < 400, "{} against {y_car}", m.edges[0][1]);
        }
        assert!(total > 0, "braking and turning left no marks");
    }

    #[test]
    fn brake_and_turn_lights_tire_smoke() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let mut in_straight = 0;
        for s in 0..(10 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            if s < 8 * SIM_HZ as u64 {
                d.load_key(K[0]);
            } else {
                d.load_key(K[1]);
                d.load_key(K[2]);
            }
            c.player.input.device = d;
            c.feed_from_drawing(s as i32, 0);
            c.one_step();
            if s == 8 * SIM_HZ as u64 - 1 {
                in_straight = c.smoke.accumulated.po;
            }
        }
        let a = c.smoke.accumulated;
        println!("tyre smoke: {in_straight} accelerating, {} braking and turning ({a:?})", a.po - in_straight);
        assert!(a.po > in_straight, "braking and turning lit no smoke");
    }

    #[test]
    fn move_player_wheels_rotate() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let mut seen = std::collections::HashSet::new();
        for s in 0..(8 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            d.load_key(K[0]);
            c.player.input.device = d;
            c.feed_from_drawing(s as i32, 0);
            c.one_step();
            seen.insert(c.player.car.wheel_angle);
        }
        println!(
            "wheel angles: {} different values, inc {:?}",
            seen.len(),
            c.player.car.wheel_angle_inc
        );
        assert!(seen.len() > 10, "the player's wheels do not spin");
    }

    #[test]
    fn brake_lights_brake_light() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let Some(number) = game_dir::tracks(&root).first().map(|t| t.number) else {
            return;
        };
        let Ok(world) = World::from_install(&root, number) else {
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        let mut accelerating = 0;
        let mut braking = 0;
        for s in 0..(6 * SIM_HZ as u64) {
            let mut d = lm24_engine::input::Device::new();
            d.load_key(if s < 4 * SIM_HZ as u64 { K[0] } else { K[1] });
            c.player.input.device = d;
            c.feed_from_drawing(s as i32, 0);
            c.one_step();
            let v = c.player.car.smooth_value;
            if s < 4 * SIM_HZ as u64 {
                accelerating = accelerating.max(v);
            } else if s < 4 * SIM_HZ as u64 + 10 {
                braking = braking.max(v);
            }
        }
        println!("+0x2654: {accelerating} accelerating, {braking} braking");
        assert_eq!(accelerating, 0, "the brake light came on while accelerating");
        assert!(braking >= 0x70, "the brake light did not come on while braking ({braking})");
    }

    #[test]
    #[ignore = "AI outside the scope of Practice"]
    fn ai_follows_real_track_without_exit_from_road() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let number = std::env::var("LM24_TRACK")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .or_else(|| game_dir::tracks(&root).first().map(|t| t.number));
        let Some(number) = number else {
            println!("[skip] no track installed");
            return;
        };
        let world = match World::from_install(&root, number) {
            Ok(m) => m,
            Err(e) => {
                println!("[skip] could not build the world of track {number}: {e}");
                return;
            }
        };
        let car_name = std::env::var("LM24_CAR").unwrap_or_else(|_| "LMCAR02".to_string());
        let mut c = Race::from_world(
            &world,
            &root,
            &car_name,
            4,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        let seconds = 60u64;
        let arcs = node_arcs(&c.path.nodes);
        let total = arcs[c.path.nodes.len()];
        let start: Vec<f32> =
            c.ai.iter()
                .map(|ai| projection_in_path(&c.path.nodes, ai.world_position()).0)
                .collect();
        for _ in 0..(seconds * SIM_HZ as u64) {
            c.one_step();
        }
        println!(
            "{} s of race on track {} | path of {} nodes ({} E) | mean spacing {:.3} E | deviation limit {:.3} E",
            seconds,
            world.track.name,
            c.path.nodes.len(),
            total,
            mean_spacing(&c.path.nodes),
            MAXIMUM_DEVIATION_IN_ROAD,
        );
        for (i, ai) in c.ai.iter().enumerate() {
            let p = ai.world_position();
            let arc = projection_in_path(&c.path.nodes, p).0;
            let mut covered = arc - start[i];
            if covered < 0.0 {
                covered += total;
            }
            println!(
                "  AI {}: pos ({:.2}, {:.2}) E | arc covered {:.1} E | wheels {}/4 | node {} ({} advances) | in recovery {}/{} | no ground {} | fewer wheels {} | no road {} | deviation {:.3} E (max {:.3})",
                i + 1,
                p[0],
                p[2],
                covered,
                ai.wheels_in_ground(),
                ai.car.node,
                ai.node_advances,
                ai.steps_in_resource,
                c.steps,
                ai.steps_without_ground,
                ai.steps_with_wheels_to_minus,
                ai.steps_without_road,
                ai.deviation_to_path,
                ai.max_deviation_to_path,
            );
            assert!(
                ai.steps_with_wheels_to_minus == 0,
                "AI {i} lost wheels WHERE THERE IS ROAD in {} steps - it left the track",
                ai.steps_with_wheels_to_minus
            );
            assert_eq!(
                ai.steps_in_resource, 0,
                "AI {i} lost the line in {} steps",
                ai.steps_in_resource
            );
            assert!(
                ai.max_deviation_to_path <= MAXIMUM_DEVIATION_IN_ROAD,
                "AI {i} reached {:.3} E from the path (limit {MAXIMUM_DEVIATION_IN_ROAD:.3})",
                ai.max_deviation_to_path
            );
            assert!(
                covered > total * 0.15,
                "AI {i} only covered {covered:.1} E of {total:.1} E"
            );
        }
    }

    /// With a time scale ≠ 0, `0x706268` is the `rain` of the initial condition (`FUN_0048f890`).
    #[test]
    fn rain_of_24h_is_that_of_initial_ws_condition() {
        let ws = lm24_data::ws::WeatherScript::parse(
            "WCONDNUM 2\nWCOND 0 0 0 0 0 0 0 0 40 ;Sun\nWCOND 1 1 0 0 0 0 0 300 40 ;Rain\nWCONDTABLE 0 100\nWCONDTABLE 0 100\n",
        );
        assert!(!super::condition_rain(&ws, 0));
        assert!(super::condition_rain(&ws, 1));
        assert!(!super::condition_rain(&ws, 2));
        assert!(!super::condition_rain(&ws, -1));
    }
}
