//! The model of each opponent: the car parts that the command `CAR LMCARnn` of `lmcars.ls` creates
//! for that model (`FUN_00489240`: the mesh `+0x554`, the `.car` through `FUN_00486360`, the
//! commands of the `CAR` block). The sources are the same that [`crate::race::Race::from_world`]
//! reads for the player.

use std::path::Path;

use lm24_engine::car::{ProbeHeights, Car, PoseParameters};
use lm24_engine::ai::ConfigAi;
use lm24_data::car_sim::CarConfig;
use lm24_engine::sim::PlayerEngine;

use crate::simulation;
use crate::simulation_step::{HeightAdjustment, WheelGeometry};

/// The parts of a car model for an opponent.
#[derive(Debug, Clone)]
pub struct ModelPieces {
    /// The name `LMCARnn`.
    pub name: String,
    /// The physics `CarConfig` (with the gear ratios of `FUN_00486360`).
    pub car_cfg: CarConfig,
    /// The `ConfigAi` of the `.car` and the `CAR` block (`None` without the `.car`).
    pub ai: Option<ConfigAi>,
    /// The 27 fields of the `.car`, already clamped to their limits.
    pub fields: Option<[i32; 27]>,
    /// The engine (`.car` setup and wheel perimeter).
    pub engine: PlayerEngine,
    /// The wheel geometry (`CG1` of `lmcars.ls`, `.car`, mesh).
    pub geometry: Option<WheelGeometry>,
    /// The adjustment of the wheel heights.
    pub adjustment: Option<HeightAdjustment>,
    /// The measured heights of the probes.
    pub measure_probes: Option<(ProbeHeights, [i16; 2])>,
    /// The 4 wheel positions in Q12.
    pub wheels: Vec<[i32; 3]>,
    /// The parameters of the suspension probe.
    pub params: PoseParameters,
    /// The height of the origin above the road (`E`), resting on the grid.
    pub height: f32,
    /// `DAT_006c79f4`: `(i16)(bounds[1] − bounds[0])` of the mesh (used by `AiSenseTrack`).
    pub width: i32,
    /// The model (body mesh, wheels, texture indices), for drawing.
    pub car: std::sync::Arc<Car>,
    /// The offset of the drawn model (`FUN_004551e0`, `CG1`), local, in `E`: `(0, −sy, −sz)/4096`.
    pub drawing_e_deviation: [f32; 3],
    /// The shadow box (`O+0xcc..0xd6`), recentred.
    pub shadow_box: Option<[i16; 6]>,
    /// The mesh box (`+0xc8..0xd2`, recentred) and `car+0x664`, for the AI traffic.
    pub mesh_box: [i16; 6],
    pub car_664: i32,
    /// `car+0x2048/204c/2050`: `CAMPOS` of `lmcars.ls` ([`lmcar_fields`]); `[0; 3]` without it.
    pub fields_2048: [i32; 3],
    /// `car+0x206c/70/74`: `FIREPOS` of `lmcars.ls` (where the damage smoke comes out); `[0; 3]`
    /// without it.
    pub firepos_206c: [i32; 3],
}

impl ModelPieces {
    /// The parts of the model `name` on the track `track` (`AISPEED` is per track). `None` if
    /// `lmcars.trk` lacks the model.
    pub fn from_install(root: &Path, name: &str, track: &str) -> Option<Self> {
        let car = Car::from_install(root, name).ok()?;
        Some(Self::from_car(root, name, track, &car))
    }

    /// The parts with the [`Car`] already loaded.
    pub fn from_car(root: &Path, name: &str, track: &str, car: &Car) -> Self {
        let wheels = car.wheel_positions();
        let engine = simulation::car_engine(root, name, car.tire_radius());
        let mut car_cfg = simulation::car_config(root, name);
        // `DAT_006fb758` (the minimum y of the track) for the recovery, as for the player.
        if let Some(y) = simulation::track_min_y(root, track) {
            car_cfg.recovery_base = y;
        }
        // The gear ratios read by `AiDrive` (`+0x2120 + gear·4`, `0x42e0a8`), as in
        // `Race::from_world`.
        car_cfg.gear_ratios[..7].copy_from_slice(&engine.relations);
        car_cfg.gear_ratios[7] = 0;
        let (geometry, adjustment, measure_probes) = match simulation::geometry_sources(root, name, car)
        {
            Some((g, aj)) => {
                let s = simulation::car_measure_probes(root, name, car, &g);
                (Some(g), Some(aj), s)
            }
            None => (None, None, None),
        };
        let b = car.mesh.bounds;
        let recenter = simulation::recenter_from_drawing(root, name, car);
        let fields_2048 = lmcar_fields(root, name, b, recenter.unwrap_or((0, 0)));
        let firepos_206c = lmcar_trio(root, name, "FIREPOS", b, recenter.unwrap_or((0, 0)));
        let (sy0, sz0) = recenter.unwrap_or((0, 0));
        // As the player's in `Race::from_world`.
        let (drawing_e_deviation, shadow_box) =
            match recenter {
                Some((sy, sz)) => {
                    let q = lm24_data::lmcars_body::FIXED_ONE as f32;
                    (
                        [0.0, -(sy as f32) / q, -(sz as f32) / q],
                        Some(crate::race::car_shadow_box(car, sy, sz)),
                    )
                }
                None => ([0.0; 3], None),
            };
        Self {
            name: name.to_string(),
            car_cfg,
            ai: simulation::car_config_ai(root, name, track),
            fields: simulation::car_fields(root, name),
            engine,
            geometry,
            adjustment,
            measure_probes,
            wheels,
            params: PoseParameters::from_car(car),
            height: car.origin_height_above_road(),
            width: i32::from(b[1].wrapping_sub(b[0])),
            car: std::sync::Arc::new(car.clone()),
            drawing_e_deviation,
            shadow_box,
            mesh_box: crate::race::mesh_box(b, sy0, sz0),
            car_664: crate::race::mesh_car_664(b, sz0),
            fields_2048,
            firepos_206c,
        }
    }
}

/// The `CAMPOS a b c` of car `name` in `lmcars.ls` (the first one after its `CAR`,
/// `RunLevelScript`).
pub fn lmcar_fields(root: &Path, name: &str, b: [i16; 6], recenter: (i32, i32)) -> [i32; 3] {
    lmcar_trio(root, name, "CAMPOS", b, recenter)
}

/// `CAMPOS`, `CAMPOS2` (`car+0x2054/58/5c`, `0x48b9cb..0x48bb14`) and `CAMPOS3`
/// (`car+0x2060/64/68`) of car `name`.
pub fn lmcar_trio(
    root: &Path,
    name: &str,
    controller: &str,
    b: [i16; 6],
    (sy, sz): (i32, i32),
) -> [i32; 3] {
    let Ok(ls) = lm24_data::ls::LevelScript::open(
        lm24_core::game_dir::data_dir(root).join("lmcars").join("lmcars.ls"),
    ) else {
        return [0; 3];
    };
    let mut inside = false;
    for cmd in &ls.commands {
        match cmd.keyword.as_str() {
            "CAR" => {
                if inside {
                    break;
                }
                inside = (0..2).any(|i| cmd.arg(i).is_some_and(|m| m.eq_ignore_ascii_case(name)));
            }
            k if inside && k == controller => {
                let a = |i| cmd.arg_i64(i).unwrap_or(0) as i32;
                return interpolated_fields([a(0), a(1), a(2)], b, (sy, sz));
            }
            _ => {}
        }
    }
    [0; 3]
}

/// The `CAMPOS` calculation ([`lmcar_fields`]).
pub fn interpolated_fields(p: [i32; 3], b: [i16; 6], (sy, sz): (i32, i32)) -> [i32; 3] {
    let pairs = [
        (i32::from(b[0]), i32::from(b[1])),
        (i32::from((i32::from(b[2]) - sy) as i16), i32::from((i32::from(b[3]) - sy) as i16)),
        (i32::from((i32::from(b[4]) - sz) as i16), i32::from((i32::from(b[5]) - sz) as i16)),
    ];
    std::array::from_fn(|k| {
        let v = (100 - p[k]) * pairs[k].0 + p[k] * pairs[k].1;
        // With a positive divisor, `floor` is `div_euclid`.
        v.div_euclid(100) as i16 as i32
    })
}

/// The name `LMCARnn` of id `nn` (the inverse of `grid::name_id`).
pub fn name_of_id(id: u32) -> String {
    format!("LMCAR{id:02}")
}
