//! The state of the player's car and its fixed-step loop.
//!
//! For each window frame the fixed-step clock ([`lm24_core::fixed_timestep::FixedStepper`])
//! advances and N physics steps run at 30 Hz, as in the original. Pure Rust (no Bevy, no window),
//! so it runs headless with `LM24_SMOKE`.
//!
//! Units: `u` is the unit of the original (positions are stored in Q6, 64 per `u`); `E` is the
//! world unit of the engine, 4096 `u`.

use std::path::Path;

use lm24_core::fixed_timestep::{FixedStepper, SIM_HZ, SIM_STEP};
use lm24_core::game_dir;

use lm24_data::car_contacts;
use lm24_data::car_player_body::{new_player_body, BodyInputPlayer, BodyOutputPlayer};
use lm24_data::car_settings::CarSettings;
use lm24_data::car_sim::{CarConfig, CarState, Driver, TEMP_SYNTHETIC_START, POS_SHIFT};
use lm24_data::car_traction;
use lm24_data::cos::{self, CosFile, ENTRIES};
use lm24_data::keydll::KEYBOARD_DEFAULTS;

use lm24_engine::car::{InWorld, PoseParameters, Pose};
use lm24_engine::input::{Device, InputState, Mapping};
use lm24_engine::sim::{self, Report};
use lm24_engine::ground::{wheel_contact_with_cache, ProbeCache, GroundTriangle, LIST_NODE};
use lm24_engine::world::World;

use lm24_data::car_wheel_height::MaterialFields;
use lm24_data::car_tire::SurfaceTable;

use crate::simulation_step::{
    height_adjustment, wheel_heights, step_car_2568, HeightAdjustment, HeightsPerWheel,
    WheelContact, HeightContext, WheelGeometry,
};
use crate::simulation_step::{step_car_251b, step_brake};
use crate::track_collision::{CollisionWithTrack, CollisionStateWithTrack, CollisionTrack};
use crate::laps::{RacePhase, Laps};

/// The unit of the car's `pos`: `1 << POS_SHIFT` = `64` (Q6, `car_sim::POS_SHIFT`).
pub const UNITS_PER_POS: f32 = (1u32 << POS_SHIFT) as f32;

/// How many raw `pos` units there are in a world unit of the engine (`E`): `64 x 4096`. The
/// conversion at the border between the physics and the world.
pub const WORLD_UNITS_PER_POS: f32 = UNITS_PER_POS * 4096.0;

// ---- The state of the race ----

/// The global contact point `DAT_006c98c8/cc/d0`, shared by every probe of the game: a probe that
/// finds nothing leaves the point of the previous one.
#[derive(Debug, Default)]
pub struct ProbePoint([std::sync::atomic::AtomicI32; 3]);

impl Clone for ProbePoint {
    fn clone(&self) -> Self {
        use std::sync::atomic::Ordering::Relaxed;
        Self(std::array::from_fn(|i| self.0[i].load(Relaxed).into()))
    }
}

impl ProbePoint {
    pub fn read(&self) -> [i32; 3] {
        self.0.each_ref().map(|a| a.load(std::sync::atomic::Ordering::Relaxed))
    }

    pub fn write(&self, p: [i32; 3]) {
        for (a, v) in self.0.iter().zip(p) {
            a.store(v, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// A search: on a hit it writes the point; without one the global stays.
    pub fn after_search(&self, c: Option<&lm24_engine::ground::GroundContact>) {
        if let Some(c) = c {
            self.write(crate::simulation_step::WheelContact::from_ground(c).point_u);
        }
    }
}

/// What `CarUpdateBodyPlayer` reads from the global right after each of the 4 probes (`0x43a8d4`
/// and the next ones).
pub fn points_after_probes(
    global: &ProbePoint,
    contacts: &[Option<lm24_engine::ground::GroundContact>; 4],
) -> [[i32; 3]; 4] {
    let mut p = [[0; 3]; 4];
    for (i, c) in contacts.iter().enumerate() {
        global.after_search(c.as_ref());
        p[i] = global.read();
    }
    p
}

/// What [`RaceState::one_dynamics_step`] leaves for the [`RaceState::one_driver_step`] of the same
/// step.
pub struct AfterDynamics {
    stimulus: lm24_engine::input::PlayerStimulus,
    inputs: lm24_data::car_sim::StepInputs,
    automatic: bool,
    go_up: bool,
    go_down: bool,
    report: Report,
}

/// `DAT_006eae38`: the view of the player kept between races (a global of the game: 0 when the
/// program starts).
pub static KEPT_VIEW_6EAE38: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// The next view (`PlayerDrive` `0x4396f8..0x43970b`): `+1`, and 0 after 2.
pub fn view_request(key: bool, latch: bool, camera_in_player: bool) -> bool {
    key && !latch && camera_in_player
}

pub fn next_view(v: u8) -> u8 {
    if v >= 2 {
        0
    } else {
        v + 1
    }
}

/// The race state of one car (that of the player): the physics, the input, the world (the ground)
/// and the pose.
pub fn redo_pose(car: &CarState, cut_6fd414: bool) -> bool {
    cut_6fd414
        || lm24_engine::car::PoseLod::from_level(car.lod_550) == lm24_engine::car::PoseLod::Always
}

/// What `CarBuildPose*` used the last time it ran and the corners `O+0x98..0xb0` it computed,
/// kept relative to the car as in the original. The 4 wheel contacts, the body probe, the position
/// and the orientation are those of that step; `regions_d8` is that step's `obj+0xd8`, which
/// `CarRegionFlags` (`RaceSimulateCars` `0x47a6ed`) writes at the start of the step, before the
/// body. The sun (`DAT_006fd908`) is that of the frame in which the step ran (`Main_Temporal`
/// `0x451482`, before `RaceSimulateCars`): the corners are computed once, at the first drawing that
/// sees the photo ([`Self::relative_corners`]), and stay until the `+0x550` gate lets the shadow be
/// redone.
#[derive(Debug, Clone)]
pub struct ShadowPhoto {
    pub wheels: Option<[Option<lm24_engine::ground::GroundContact>; 4]>,
    pub probe: Option<Option<lm24_engine::ground::GroundContact>>,
    pub pos: [i32; 3],
    pub orient: [i16; 9],
    pub regions_d8: u32,
    /// The corners relative to `pos >> 6`, or `None` (`O+0xb8 = 0`); empty = not drawn yet.
    corners: std::sync::OnceLock<Option<[[i32; 3]; 4]>>,
    /// The corners the object already had before this step ([`ShadowPhoto::inherit`]): with
    /// `O+0xb8 = 0`, `CarBuildPose*` does not rewrite `O+0x98..0xb0` (`0x4364f0`, l. 172–175), and
    /// the light glow (`FUN_004150f0`, `body+0x9a/+0xaa`) reads these.
    previous: Option<[[i32; 3]; 4]>,
}

/// Two photos are the same if `CarBuildPose*` used the same; the corners follow from that.
impl PartialEq for ShadowPhoto {
    fn eq(&self, o: &Self) -> bool {
        self.wheels == o.wheels
            && self.probe == o.probe
            && self.pos == o.pos
            && self.orient == o.orient
            && self.regions_d8 == o.regions_d8
    }
}

impl ShadowPhoto {
    pub fn from(
        wheels: Option<[Option<lm24_engine::ground::GroundContact>; 4]>,
        probe: Option<Option<lm24_engine::ground::GroundContact>>,
        car: &CarState,
        regions_d8: u32,
    ) -> Self {
        Self {
            wheels,
            probe,
            pos: car.pos,
            orient: car.orient,
            regions_d8,
            corners: std::sync::OnceLock::new(),
            previous: None,
        }
    }

    /// Keeps the corners the object had in the `previous` photo (its own, if already computed and
    /// with a shadow, else those it inherited). The corners are computed every frame for every car
    /// (`corners_of_all`), so the previous photo already has them, unless two steps ran without a
    /// drawing between them.
    ///
    /// Without a `previous` photo (the car's 1st step) the corners of the newly created object
    /// stay: `ReadTrackMeshRecords` allocates it with the typed `X2C_NEW` (`0x456d6b`/`0x456e9c`/
    /// `0x45701e`), which zeroes it (`xrMM_SetNil` = `memset 0`), and only `CarBuildPose*` writes
    /// `+0x98..0xb6`. Corners at 0 = at the car's height.
    #[must_use]
    pub fn inherit(mut self, previous: Option<&ShadowPhoto>) -> Self {
        self.previous = match previous {
            None => Some([[0; 3]; 4]),
            Some(a) => a.corners.get().copied().flatten().or(a.previous),
        };
        self
    }

    /// The object's corners (`O+0x98..0xb0`): those of this step, or with `O+0xb8 = 0` those left
    /// from before. The shadow does not use them in that case (it is not drawn); the light glow does.
    pub fn object_corners(
        &self,
        compute: impl FnOnce() -> Option<[[i32; 3]; 4]>,
    ) -> Option<[[i32; 3]; 4]> {
        self.relative_corners(compute).or(self.previous)
    }

    /// The stored corners; on the first call they are computed with `compute` (the frame's sun).
    pub fn relative_corners(
        &self,
        compute: impl FnOnce() -> Option<[[i32; 3]; 4]>,
    ) -> Option<[[i32; 3]; 4]> {
        *self.corners.get_or_init(compute)
    }
}

#[derive(Clone)]
pub struct RaceState {
    /// The state of the car (`lm24_data::car_sim::CarState`), written by `CarDynamics`.
    pub car: CarState,
    /// The constants of the step (`lm24_data::car_sim::CarConfig`).
    pub cfg: CarConfig,
    /// `COS.BIN` (the sine/cosine tables of the matrix rotation).
    pub trig: CosFile,
    /// The input of the player (the device + the map + the gearbox).
    pub input: InputState,
    /// The 4 wheel positions in Q12 (those of the `Car`, or synthetic): the source of the pose.
    pub wheels: Vec<[i32; 3]>,
    /// The geometry of the ground (every triangle of the cells), in the world.
    pub ground: Vec<GroundTriangle>,
    /// The parameters of the suspension probe ([`PoseParameters`]).
    pub params: PoseParameters,
    /// The fixed-step clock (the same type that the `Runtime` of the engine uses).
    pub clock: FixedStepper,
    /// How many physics steps have run.
    pub steps: u64,
    /// The last resolved [`Pose`] (`None` without wheels).
    pub pose: Option<Pose>,
    /// The starting position in the world (to measure the distance covered).
    pub initial_position: [f32; 3],
    /// The starting direction (`(dx, dz)`, like `Start::direction`), kept for the restart.
    pub initial_direction: [f32; 2],
    /// The laps of the engine: the `CHECKPOINT` gates of the `.ls` and `CarTrackProgress`.
    pub laps: Laps,
    /// Is the grid locked? (`false` = counting: no physics step runs until the signal.)
    pub released_start: bool,
    /// A settling step is running ([`Self::settling_step`]): the count is [`SETTLING_COUNT`].
    pub in_settling: bool,
    /// The start count `DAT_006c1a74` (starts at `0x5f`, goes down by 1 per step in
    /// `RaceSimulateCars`).
    pub count: i32,
    /// How far (in `E`) the `y` of the car's origin is above the road at the start.
    #[cfg(test)]
    pub seat: f32,
    /// The last report of `sim::run_step` (what the step left observable).
    pub last: Option<Report>,
    /// The engine of the player: the tuning and the rpm `+0x2524` per step.
    pub engine: sim::PlayerEngine,
    /// The state of the collision of this car with the track (the cache `car+0x2798`, the live ones
    /// `car+0x4b8/0x560/0x4f8`).
    pub collision: CollisionStateWithTrack,
    /// `E` (elasticity) of each `SETMATERIAL` of the `.ls`, by material index.
    pub elasticities: Vec<f32>,
    /// `E`/`BF`/`MaxBF` by `SETMATERIAL` (`LevelScript::contact_materials`); empty = only
    /// `elasticities`.
    pub materials: Vec<car_contacts::ContactMaterial>,
    /// The sound id of each material (`DAT_004bcfc8 + kind*0x60`: defaults of the executable,
    /// overwritten by the `.ls`).
    pub material_sound: [i32; lm24_data::audio_effects::MATERIALS_WITH_SOUND],
    /// `car+0x2574/78/7c/80`: the forces per wheel of the last body step, read by
    /// `Sound::player_surface`.
    pub wheel_forces: [i32; 4],
    /// `Res` (resistance, `+0x04` of the material block `4bcf6c`) of each `SETMATERIAL`, in Q12.
    pub resistances_q12: Vec<i32>,
    /// The material lines that the force feedback reads (`LevelScript::ffb_materials`).
    pub ffb_materials: Vec<lm24_data::car_ffb::FfbMaterials>,
    /// The 27 fields of the player's `.car` (`CarSettings::sanitized`), for the base of each wheel.
    pub car_fields: Option<[i32; 27]>,
    /// `car+0x25b8` set by the menu (the *Steering* option or page 1 of the pits); `None` = that of
    /// the `.car`.
    pub menu_car_25b8: Option<i32>,
    /// The collision switches of this state (the defaults are the new detection and the other
    /// constants).
    pub collision_options: CollisionOptions,
    /// Menu options read by the game (`Pits`, `pro`, `Tyres`); the default is Pits Off.
    pub race_options: RaceOptions,
    /// The cache of the 4 contact probes (`car+0x2778..0x2794`): tile + face of the last face
    /// found.
    pub cache_probes: [ProbeCache; 4],
    /// The `+0x24` of the wheel blocks (`car+0x2768/276c/2770/2774`, per slot): the `local_ec` that
    /// the heights read.
    pub wheel_block_24: [i32; 4],
    /// `car+0x25e8/25ec/25f0/25f4` (hysteresis of the height of each wheel, from the previous
    /// step), per slot.
    pub car_25e8_25ec_25f0_25f4: [i32; 4],
    /// `car+0x25fc/25fd/25fe/25ff` (the flag of each slot; `1` = grip). Default `[0; 4]`.
    pub flags_25fc_25ff: [u8; 4],
    /// `car+0x262c` of the previous step (the heights read it before the game writes it).
    pub car_262c_previous: i32,
    /// Live `car+0x2090` (the fuel) of the player: `PlayerDrive` spends it with Pits On.
    pub c2090: i32,
    /// Live `car+0x2094` (the engine temperature) of the player: `PlayerDrive` raises it with the
    /// rpm and lets it cool.
    pub c2094: i32,
    /// `DAT_004bdb20` (the length of the event, `FUN_00455320`): `-1` except in type 5 (the
    /// `+0x20e44`).
    pub race_length: i32,
    /// `DAT_006c9536`: the "low fuel" notice (`0xc1`) was already played (`0x43a3e6..0x43a418`).
    pub little_notice_fuel: bool,
    /// `DAT_006c9537`: the "out of fuel" notice was already asked for (`0x43a39f..0x43a3d4`).
    pub notice_without_fuel: bool,
    /// The lines that `PlayerDrive` asks of the commentator in this step: `0xc1` (low fuel) and the
    /// out of fuel one.
    pub player_drive_lines: Vec<u32>,
    /// The lines that `CarGateHit` asks for when opening the pit menu (`0x9d`/`0x9f`,
    /// `0x47cc4f..0x47cc6e`).
    pub car_gate_hit_lines: Vec<u32>,
    /// The player's `CarDynamics` warnings (`0x9c` worn tyres or hot engine, `0x9b` blown engine;
    /// `0x4741b8`, `0x47425f`, `0x474297`), played by the commentator.
    pub car_dynamics_lines: Vec<u32>,
    /// The constants of the `.car` (`20ec..2100`) and `wheel+0x134` that the heights per wheel read
    /// ([`WheelGeometry`]).
    pub wheel_geometry: Option<WheelGeometry>,
    /// `B.y` (27 tunings + `20ec` + `wheel_134[0]`) and `[miny-sy, maxy-sy]` of the mesh.
    pub measure_probes: Option<(lm24_engine::car::ProbeHeights, [i16; 2])>,
    /// Use [`Self::measure_probes`] in [`Self::probe_contacts`]? Default `USE_B_Y_MEASURED`, or
    /// `LM24_MEASURED_PROBES`.
    pub use_probes_measures: bool,
    /// `Race` already integrated the position of this step (before the collisions between cars, as
    /// in `RaceSimulateCars`).
    pub integrated_outside: bool,
    /// `wf`/roughness/threshold of each material type of the `.ls` (`LevelScript::material_fields`,
    /// 12 lines).
    pub material_fields: Vec<MaterialFields>,
    /// The lines `4bcf6c/74/84` by material type of the `.ls` (`LevelScript::surface_tables`, 12
    /// lines).
    pub surface_tables: Vec<SurfaceTable>,
    /// The table `car+0x21d0` (`compute_table_21d0`) and `car+0x2108` for the adjustment of the
    /// heights.
    pub height_adjustment: Option<HeightAdjustment>,
    /// `car+0x2570` of the last step of the heights (`l18 + car+0x2568`; 0 without wheels in
    /// contact).
    pub car_2570: i32,
    /// `car+0x511` of the last step that computed `car+0x2570` (`CarUpdateBodyPlayer` starts it at
    /// 0).
    pub body_car_511: Option<bool>,
    /// `car+0x25e7` of the last `player_body` (`0x43becf`: `car+0x2600 <` wheels in contact in this
    /// step): a wheel landed.
    pub body_car_25e7: Option<bool>,
    /// `car+0x2108` (mask of the wheels in contact in the previous step; written by
    /// `CarUpdateBodyPlayer`).
    pub car_2108: i32,
    /// `car+0x251b` (`PlayerDrive`; only advances with `the new engine speed`).
    pub car_251b: u8,
    /// `car+0x2500` (effective brake).
    pub car_2500: i32,
    /// `car+0x24f8` (filtered throttle).
    pub car_24f8: i32,
    /// The fraction already repaired in the pit stop (`FUN_0047b4f0`): read only by the drawing of
    /// the dents.
    pub view_repair: f32,
    /// `car+0x2508`.
    pub car_2508: i32,
    /// `car+0x24f4`: the steering target of the step.
    pub car_24f4: i32,
    /// Output of the last `new_player_body` (`None` with `the new player body` off).
    pub player_body: Option<lm24_data::car_player_body::BodyOutputPlayer>,
    /// Observed output of `box_step` + `CarDynamics` (`None` with `player_body` off).
    pub dynamics_box: Option<BoxObservationDynamics>,
    /// Effects (smoke/spray) asked for by the last body step; only gathered here.
    pub step_events: Vec<lm24_data::car_body_effects::Event>,
    /// The spawner of the player's list, lent by the race around the body
    /// (`Race::with_spawner_in_player`): with it the body lights each particle right after its
    /// point, like the original's `Spawn*`, and the events do not go to [`Self::step_events`].
    pub spawner: Option<crate::race::Spawner>,
    /// `DAT_006c9560/6564` (rolling sound); kept between steps.
    pub sound_of_rotate: lm24_data::car_body_effects::StateSoundOfRotate,
    /// Id for `g_dwComPlay` asked for by the last step (`0x90/0x91/0x92`).
    pub sound_of_rotate_request: Option<u32>,
    /// `car+0x25a4` of the previous `StepOutput` (feeds `StepInput::car_25a4`); starts at 0.
    pub car_25a4: i32,
    /// `car+0x4ac` and `car+0x25a8` of the last step in which the player's body ran (with
    /// `+0x538 != 0` the body does not run and the previous ones stay); they start at 0.
    pub car_4ac_body: i32,
    pub car_25a8_body: i32,
    /// Brake: `car+0x25a0` = `local_188 >> 3` of the previous body step.
    pub car_25a0: i32,
    pub car_251a: bool,
    pub car_2519: bool,
    /// Gears: `car+0x25d0`, the gear change timer of the body and of `PlayerDrive`.
    pub car_25d0: i32,
    /// `car+0x26e4` of the player: the view (0 chase, 1 on board by `CAMPOS2/3`, 2 the chase with
    /// another eye).
    pub view_26e4: u8,
    /// `DAT_004a806e`: the latch of the view key of `SamplePlayerInput` (`0x401538..0x401545`).
    pub view_latch_806e: bool,
    /// How many times the view changed: on each change the camera cuts (`DAT_006fd414 = 1`).
    pub view_swaps: u32,
    /// `DAT_004bc634 == player`: the camera car is that of the player. Always so in the race.
    pub camera_in_player: bool,
    /// `DAT_004bc818`: the zoom of the chase after the finish line (`RaceSimulateCars`
    /// `0x47b3d1..f3`).
    pub zoom_4bc818: i32,
    /// `car+0x9c`: the copy of `car+0x90` that `PlayerDrive` keeps at the end of the steering.
    pub car_9c: i32,
    /// Output of the last `body_step_player` (`None` with `player_body` off).
    pub step_body: Option<lm24_data::car_body_step::StepOutput>,
    /// Yaw term (`car_yaw`) of the last body step; only observed.
    pub player_yaw: Option<i32>,
    /// `stop_3` (slip) that each wheel hands to the spring (`SlipSpring` through `update_wheels`),
    /// from the last step.
    pub wheel_slips: [i32; 4],
    /// `DAT_006fd860`: counter of rendered frames (incremented in `RaceRender` `0x459532`, NOT per
    /// physics step).
    pub counter_fd860: i32,
    /// `DAT_004bc816` (the replay is playing), copied by `Race` from its own.
    pub dat_4bc816: bool,
    /// `DAT_006c1ab0`: wetness/severity ramp (`UpdateDaylight` `0x42b1e0`, limited to `[0xcd6000,
    /// 0x1000000]`).
    pub dat_6c1ab0: i32,
    /// `DAT_00706264`: the value of the severity (`UpdateDaylight`, the same as `0x4bd154`;
    /// `0..0x1000`, 0 without rain).
    pub dat_706264: i32,
    /// `DAT_007062e0`: the hour of the day in seconds (`FUN_004669e0`, the clock of `RaceFrame`).
    pub dat_7062e0: i32,
    /// Raw `DAT_006ea98c` (the session type), copied from `StepSession` at the start of each step.
    pub dat_6ea98c: i32,
    /// `DAT_006c1aa0` (the time of the Arcade), copied from the session like [`Self::dat_6ea98c`].
    pub dat_6c1aa0: i32,
    /// The 4 tyre blocks of the player `+0x26e8/2708/2728/2748` (`wheel_car_tire`): `None` until
    /// the 1st step.
    pub tires: Option<[[i32; 8]; 4]>,
    /// `car+0x2630` (`CarUpdateBodyPlayer`: the `local_24`) of the previous step, for the tyre.
    pub car_2630: i32,
    /// Live severity (`UpdateDaylight` + rain `DAT_00706268`). `None` (default) = it does not run.
    severity: Option<(crate::simulation_step::Severity, bool)>,
    /// `DAT_006eade4`: set to 1 when the renderer starts.
    pub mode_eade4: i32,
    /// `car+0x206c/70/74`: the `FIREPOS` of the player's model in `lmcars.ls` (the origin of the
    /// smoke).
    pub smoke_206c_point: [i32; 3],
    /// `car+0x21c4`: the car is in a region 14 or 15 of the `.trk`, written at the start of
    /// `RaceSimulateCars`.
    pub car_21c4: bool,
    /// `obj+0xd8`: the region bits that `CarRegionFlags` writes with `+0x21c4`; the shadow reads
    /// them in `CarBuildPosePlayer` (`0x441199`). Without regions it stays as it was.
    pub regions_d8: u32,
    /// The `RandModulo` (`0x452e20`, state `0x6f239c`) that the body of the player draws from; lent
    /// by the frame.
    pub rng_6f239c: lm24_engine::particles::Generator,
    /// The `RandBelow` (`0x452eb0`, state `0x6f23a0`, Park-Miller); lent by the frame.
    pub rng_6f23a0: lm24_engine::particles::Generator,
    /// The spatial index of [`Self::ground`] (only for speed), built in the 1st search.
    ground_grid: std::sync::OnceLock<lm24_engine::ground::GroundGrid>,
    /// The solid index of [`Self::ground`] for the track collision (only for speed), built in the
    /// 1st collision ([`Self::collision_track`]).
    solid_index: std::sync::OnceLock<lm24_engine::ground::SolidIndex>,
    /// The meshes of the grid for the fallback of the probes (`WheelContactFallback`); `None` in
    /// synthetic scenes.
    pub resource_meshes: Option<std::sync::Arc<lm24_data::resource_wheel::GridMeshes>>,
    /// The cache of the body probe (`car+0x2798`/`+0x279c`, `CarBuildPosePlayer`).
    pub body_cache: ProbeCache,
    /// The contact of the body probe in the last step with fewer than 4 wheels on the ground.
    pub body_probe: Option<Option<lm24_engine::ground::GroundContact>>,
    /// What `CarBuildPosePlayer` used the last time it passed the `+0x550` gate ([`redo_pose`]);
    /// the shadow reads it.
    pub shadow_photo: Option<ShadowPhoto>,
    /// The cut `DAT_006fd414` of the frame, set by `simulate_cars` before the steps.
    pub cut_6fd414: bool,
    /// The 4 contacts of the wheel probes of the last step ([`Self::probe_contacts`]), per slot.
    pub wheel_contacts: Option<[Option<lm24_engine::ground::GroundContact>; 4]>,
    /// The global `DAT_006c98c8/cc/d0` ([`ProbePoint`]): every probe of the race writes it.
    pub point_6c98c8: ProbePoint,
    /// The global right after each wheel probe of the last step ([`points_after_probes`]).
    pub points_after_probes: [[i32; 3]; 4],
    /// The wheel probes already ran in this step (the body runs them; otherwise the end of the step
    /// does).
    probes_in_step: bool,
    /// The index `(cell, face) -> triangle` of [`Self::ground`], made in the 1st probe.
    ground_index: std::sync::OnceLock<std::collections::HashMap<([i32; 3], usize), usize>>,
}

/// What `box_step`, `aero_friction`, `angle_lap` and `smoke_flags` returned in the last step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxObservationDynamics {
    pub box_: lm24_data::car_auto_box::BoxOutput,
    pub vel_with_friction: [i32; 3],
    pub wheel_angle: [i32; 2],
    pub smoke: lm24_data::car_dynamics::SmokeFlags,
}

/// `car+0x25e8/25ec/25f0/25f4` with the car standing on the grid, after the body ran.
#[cfg(test)]
pub const STATE_25E8_STOPPED: [i32; 4] = [549, 549, 613, 613];
/// `car+0x25e8..25f4` when the car is placed: `0x7fff` (`FUN_00421470`).
pub const PLACING_STATE_25E8: [i32; 4] = [0x7fff; 4];

/// What [`RaceState::reorient_by_cuts`] decided: how many axes rebuilt the base and on which axes
/// the speed was cleared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AppliedCuts {
    pub done: usize,
    pub zero: [bool; 3],
}

/// An impact of the car with the track (`FUN_00474f60`, a contact with `local_194 > 0`): what the
/// game passes to `FUN_0047b980`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImpactWithTrack {
    /// The arm of the corner (`DAT_006c97dc..`) in the reference of the car.
    pub arm: [i32; 3],
    /// The point in the world (u): `M * arm >> 12 + pos >> 6`.
    pub point: [i32; 3],
    /// `local_194` (the normal impulse, with the bounce of the material).
    pub impulse: i32,
    /// `local_1b4` (the size of the friction).
    pub friction: i32,
    /// The `+0x65` of the material (makes sparks).
    pub sparks: bool,
    /// The material of the face (`*(char *)(face + 3)`, the 7th argument of `FUN_0047b980`):
    /// chooses the sound.
    pub material: u8,
}

/// Switches of the step of the player's car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollisionOptions {
    /// The engine speed of `PlayerDrive` (`car_251b`, `car_2500`, `car_24f8`, `local_154`); on in
    /// the game.
    pub new_regime: bool,
    /// Runs `lm24_data::car_player_body::new_player_body` at the end of the step and keeps its
    /// output.
    pub player_body: bool,
    /// Writes the `StepOutput` back to `CarState` (`apply_step_to_car`); on in the game.
    pub write_step_in_car: bool,
}

/// `LM24_MEASURED_PROBES=1`: turns on the measured `A.y`/`B.y` of the probes.
fn measure_probes_request() -> bool {
    std::env::var_os("LM24_MEASURED_PROBES").is_some_and(|v| v == "1")
}


/// The real car for the tests: `LMCAR02` on `track02` (the grid released and the count at its end).
#[cfg(test)]
pub(crate) fn test_real_state() -> Option<RaceState> {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        return None;
    }
    let world = World::from_install(&root, 2).ok()?;
    let mut e = RaceState::from_world(&world, &root, "LMCAR02");
    e.count = -0x1f;
    Some(e)
}

impl Default for CollisionOptions {
    fn default() -> Self {
        Self {
            // The physics of the game: the engine speed of `PlayerDrive`, the body of the player
            // and its output on the car.
            new_regime: true,
            player_body: true,
            write_step_in_car: true,
        }
    }
}

/// `car+0x2154 = 1` and `car+0x20d8 = 200`: fixed constants that `FUN_00486360` sets in every car.
pub const CAR_2154_FIXED: i32 = 1;
/// `car+0x2158` = 64: the gain of the torque `+0x7c` of `CarDynamics`.
pub const CAR_2158_MEASURED: i32 = 64;
pub const CAR_20D8_FIXED: i32 = 200;
/// `car+0x25bc = 0x200`, `+0x21b0 = 21000`, `+0x25c0 = 5`, `+0x25c4 = 10`: fixed constants.
pub const CAR_25BC_FIXED: i32 = 0x200;
pub const CAR_21B0_FIXED: i32 = 21000;
pub const CAR_25C0_FIXED: i32 = 5;
pub const CAR_25C4_FIXED: i32 = 10;
/// `car+0x2140`: the base stop of the steering (initial `local_20` of `PlayerDrive`).
pub const CAR_2140: i32 = 0x32;
/// `DAT_006c9584` (`PlayerDrive`): `0x18`, set only by `FUN_00442120` (`0x4421ef`).
pub const DAT_006C9584: i32 = 0x18;

/// Menu options that the game reads: `DAT_006eac28` (Pits: 1 = On), `DAT_006eae10` (`pro`) and the
/// others.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaceOptions {
    pub pits_on: bool,
    pub pro: bool,
    pub tyres: u8,
    /// Fuel (float `eae1c`, default 1.0).
    pub fuel: f32,
    /// `DAT_006eae2c` (argument of `FUN_004849a0`): 0/1/2 -> `car+0x25b8` = 3/4/5. `None` = that of
    /// the `.car`.
    pub direction_25b8: Option<i32>,
    /// `DAT_006eae20` (*Downforce*, 0..2) -> `car+0x1ed8` (`FUN_004235d0` `0x423d68`). `None` =
    /// that of the `.car`.
    pub downforce_1ed8: Option<i32>,
    /// `DAT_006eae30` (*Traction Control*): wheel spin takes 4 times more from the throttle.
    pub traction_control: bool,
    /// `DAT_006eae34` (*Brake Assist*).
    pub brake_assist: bool,
    /// `DAT_006eadc0/c4/c8` (`+0x20e0c/10/14`): the pace of the opponents.
    pub ai_factors: lm24_engine::ai::AiFactors,
}

/// `FUN_004849a0`: `car+0x25b8` = 3 if `arg==0`, 4 if 1, 5 if 2; another value changes nothing.
pub fn menu_car_25b8(arg: i32) -> Option<i32> {
    match arg {
        0..=2 => Some(arg + 3),
        _ => None,
    }
}

impl Default for RaceOptions {
    fn default() -> Self {
        Self {
            pits_on: false,
            pro: false,
            tyres: 0,
            fuel: 1.0,
            direction_25b8: None,
            downforce_1ed8: None,
            traction_control: false,
            brake_assist: false,
            ai_factors: Default::default(),
        }
    }
}

impl RaceOptions {
    /// `car+0x25b8` to write in the player's car (`None` = do not touch).
    pub fn car_25b8(&self) -> Option<i32> {
        self.direction_25b8.and_then(menu_car_25b8)
    }

    /// `car+0x2090` = round-down(fuel x 2^24).
    pub fn car_2090(&self) -> i32 {
        (self.fuel * 16_777_216.0).floor() as i32
    }

    /// `car+0x2094`: 0 with Pits On, 0x800000 with Pits Off.
    pub fn car_2094(&self) -> i32 {
        if self.pits_on {
            0
        } else {
            PITS_OFF_2094
        }
    }
}

/// The "out of fuel" line asked for by `PlayerDrive` (`0x43a3a9`): the commentator replaces it by
/// the right `id`.
pub const LINE_WITHOUT_FUEL: u32 = u32::MAX;

/// `car+0x2090` (fuel) with Pits Off.
pub const PITS_OFF_2090: i32 = 0x100_0000;
/// `car+0x2094` with Pits Off.
pub const PITS_OFF_2094: i32 = 0x80_0000;

/// `lim = max(|dx|,|dy|,|dz|) + 0x2e` (0x483700..): slack of the clamp of `off`.
pub const OFF_CLAMP_GAP: i32 = 0x2e;

/// State between steps: the contact slots (normal, depth, correction, active) and the last `off`.
#[derive(Clone, Debug, Default)]
pub struct PenetrationState {
    pub slots: Vec<car_contacts::ActiveContact>,
    pub last_off: [i32; 3],
}

/// An active contact of the step: `n` = `[ESP+0x4c0..]`, depth `[ESP+0x40c]`, `n_ref`
/// `[ESP+0x420]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PenetrationInput {
    pub normal: [i32; 3],
    pub depth: i32,
    pub n_ref: i32,
}

/// Ensures `n` slots (new ones inactive, depth `0x7fffffff`).
pub(crate) fn ensure_slots(slots: &mut Vec<car_contacts::ActiveContact>, n: usize) {
    let inactive = car_contacts::ActiveContact {
        normal: [0; 3],
        depth: 0x7fff_ffff,
        previous_corr: [0; 3],
        active: false,
    };
    if slots.len() < n {
        slots.resize(n, inactive);
    }
}

/// A slot of the penetration correction: `e = None` is a cancelled contact (it becomes inactive,
/// keeping its normal).
pub(crate) fn correct_one_slot(
    slots: &mut [car_contacts::ActiveContact],
    k: usize,
    e: Option<&PenetrationInput>,
    previous_pos: [i32; 3],
    pos: [i32; 3],
    off: &mut [i32; 3],
) -> bool {
    let Some(e) = e else {
        slots[k].active = false;
        return false;
    };
    let recoil = car_contacts::RecoilState {
        current_pos: previous_pos,
        previous_pos: pos,
        off: *off,
    };
    let color = car_contacts::correct_penetration(
        e.normal,
        e.depth,
        e.n_ref,
        &slots[..k],
        slots[k].previous_corr,
        &recoil,
    );
    slots[k] = car_contacts::ActiveContact {
        normal: e.normal,
        depth: e.depth,
        previous_corr: color.vector,
        active: true,
    };
    for c in 0..3 {
        off[c] = off[c].wrapping_add(color.vector[c]);
    }
    color.moved_back
}

/// Clamp of `off` per component to `±(max(|dx|,|dy|,|dz|) + 0x2e)` with `delta` in `u` (player
/// only).
#[must_use]
pub fn limit_off(off: [i32; 3], delta: [i32; 3]) -> [i32; 3] {
    let lim = delta
        .iter()
        .map(|d| d.unsigned_abs().min(i32::MAX as u32) as i32)
        .max()
        .unwrap_or(0)
        .saturating_add(OFF_CLAMP_GAP);
    off.map(|c| c.clamp(-lim, lim))
}

/// `off` of a car after the penetration step (`FUN_00483600`): the clamp ([`limit_off`]) is for the
/// player only.
#[must_use]
pub fn step_off(off: [i32; 3], delta: [i32; 3], player: bool) -> [i32; 3] {
    if player {
        limit_off(off, delta)
    } else {
        off
    }
}

/// The start count `DAT_006c1a74` while the grid is locked (`0x5f`, `0x425ce1`).
const COUNTING_COUNT: i32 = 0x5f;
/// The count at the moment of the signal: the original repeats the body of the step while
/// `DAT_006c1a74 >= 0x5a`.
const FINISHED_COUNT: i32 = 0x59;
/// The count in the settling steps of the setup (`FUN_004235d0` `0x423b88`).
pub(crate) const SETTLING_COUNT: i32 = 0x5a;
/// The driver's door in `RaceSimulateCars` (`DAT_006c1a74 < 0x5a` before `car+0x55c`).
const DRIVER_DOOR: i32 = 0x5a;
/// The last index of the settling loop (`0x423ba0`: `CMP i, 0x3c; JLE`): 61 steps.
pub(crate) const LAST_SETTLING_STEPS: i32 = 0x3c;

/// `car+0x2120 + (g+shift)*4` for `g` in `0..8` (`r[n]` = `relations[n]`); outside `r[0..=6]` it is
/// 0.
fn relation_table(r: &[i32; 7], desl: i32) -> [i32; 8] {
    let mut t = [0; 8];
    for (g, v) in t.iter_mut().enumerate() {
        let n = g as i32 + desl;
        if (0..7).contains(&n) {
            *v = r[n as usize];
        }
    }
    t
}

impl RaceState {
    /// `car+0x26e5` of the player: the chase camera (`FUN_0040f360`) sets it to 0 on entry
    /// (`0x40f371`).
    pub fn car_26e5(&self) -> bool {
        self.view_26e4 == 2 && self.zoom_4bc818 < 1
    }

    /// The triangles of [`Self::ground`] around `center` (square of side `2*radius` in plan),
    /// through the index.
    pub fn ground_near(&self, center: [f32; 3], radius: f32) -> Vec<GroundTriangle> {
        self.ground_grid
            .get_or_init(|| lm24_engine::ground::GroundGrid::new(&self.ground))
            .near(&self.ground, center, radius)
    }

    /// The 4 probes in integer `u` ([`lm24_engine::car::probes_u_segments`]) of a car.
    pub fn probes_u(
        &self,
        wheels: &[[i32; 3]],
        car: &lm24_data::car_sim::CarState,
        measures: Option<&(lm24_engine::car::ProbeHeights, [i16; 2])>,
        vy_raw: i32,
    ) -> Option<[([i32; 3], [i32; 3]); 4]> {
        if !self.use_probes_measures || self.resource_meshes.is_none() {
            return None;
        }
        let (alt, by) = measures?;
        lm24_engine::car::probes_u_segments(wheels, &car.orient, car.pos, alt, *by, vy_raw)
    }

    /// The body probe of a car in this step (`CarBuildPose*` `0x44158a..0x441620`).
    pub fn compute_body_probe(
        &self,
        wheels: Option<&[Option<lm24_engine::ground::GroundContact>; 4]>,
        car: &lm24_data::car_sim::CarState,
        cache: ProbeCache,
    ) -> Option<(Option<lm24_engine::ground::GroundContact>, ProbeCache)> {
        if wheels?.iter().all(Option::is_some) {
            return None;
        }
        let meshes = self.resource_meshes.as_deref()?;
        let index = self
            .ground_index
            .get_or_init(|| lm24_engine::ground::ground_index(&self.ground));
        let s = lm24_engine::ground::GameGround {
            meshes,
            ground: &self.ground,
            index,
        };
        Some(lm24_engine::ground::game_body_probe(&s, cache, car.pos))
    }

    /// The pose of a car ([`lm24_engine::car::resolve_wheel_pose_with`]).
    pub fn wheel_pose(
        &self,
        wheels: &[[i32; 3]],
        in_world: &InWorld,
        ground: &[GroundTriangle],
        params: &PoseParameters,
    ) -> Pose {
        let Some(meshes) = self.resource_meshes.as_deref() else {
            return lm24_engine::car::resolve_wheel_pose(wheels, in_world, ground, params);
        };
        let index = self
            .ground_index
            .get_or_init(|| lm24_engine::ground::ground_index(&self.ground));
        let s = lm24_engine::ground::GameGround {
            meshes,
            ground: &self.ground,
            index,
        };
        lm24_engine::car::resolve_wheel_pose_with(wheels, in_world, params, |a, b, _| {
            lm24_engine::ground::game_wheel_contact(&s, ProbeCache::default(), a, b).0
        })
    }

    /// [`Self::compute_body_probe`] of the player itself, stored.
    pub fn update_body_probe(&mut self) {
        if let Some((c, k)) =
            self.compute_body_probe(self.wheel_contacts.as_ref(), &self.car, self.body_cache)
        {
            // `CarBuildPosePlayer` -> `BodyGroundContact`/`GroundContactFallback`: they write the
            // global too.
            self.point_6c98c8.after_search(c.as_ref());
            self.body_probe = Some(c);
            self.body_cache = k;
        }
    }

    /// [`Self::wheel_probe`] with the points in integer `u` (needs the meshes).
    pub fn wheel_u_probe(
        &self,
        cache: ProbeCache,
        a: [i32; 3],
        b: [i32; 3],
    ) -> (Option<lm24_engine::ground::GroundContact>, ProbeCache) {
        let Some(meshes) = self.resource_meshes.as_deref() else {
            return (None, ProbeCache::default());
        };
        let index = self
            .ground_index
            .get_or_init(|| lm24_engine::ground::ground_index(&self.ground));
        let s = lm24_engine::ground::GameGround {
            meshes,
            ground: &self.ground,
            index,
        };
        lm24_engine::ground::game_u_wheel_contact(&s, cache, a, b)
    }

    /// A wheel probe with the cache `cache`: with [`Self::resource_meshes`], the path of the game.
    pub fn wheel_probe(
        &self,
        ground: &[GroundTriangle],
        cache: ProbeCache,
        a: [f32; 3],
        b: [f32; 3],
    ) -> (Option<lm24_engine::ground::GroundContact>, ProbeCache) {
        match self.resource_meshes.as_deref() {
            Some(meshes) => {
                let index = self
                    .ground_index
                    .get_or_init(|| lm24_engine::ground::ground_index(&self.ground));
                let s = lm24_engine::ground::GameGround {
                    meshes,
                    ground: &self.ground,
                    index,
                };
                lm24_engine::ground::game_wheel_contact(&s, cache, a, b)
            }
            None => {
                let nodes: [(u32, &[GroundTriangle]); 1] = [(LIST_NODE, ground)];
                wheel_contact_with_cache(&nodes, cache, a, b)
            }
        }
    }

    /// Builds the state from its pieces (the world, the wheels of the car, the input, `COS.BIN`).
    pub fn from_pieces(
        ground: Vec<GroundTriangle>,
        wheels: Vec<[i32; 3]>,
        params: PoseParameters,
        cfg: CarConfig,
        trig: CosFile,
        spot: [f32; 3],
        direction: [f32; 2],
    ) -> Self {
        let car = car_in_rest(spot, direction);
        // The laps: without a `.ls`/gates the synthetic state stays in the 1st one.
        let laps = Laps::without_gates(&car);
        // How far the `y` of the start is above the road.
        #[cfg(test)]
        let seat = road_height_in_ground(&ground, spot[0], spot[2])
            .map(|y| spot[1] - y)
            .unwrap_or(0.0);
        // The gearbox of the player starts in 1st (`+0x2520`); the map is that of the keyboard.
        let input = InputState::new(Mapping::keyboard());
        Self {
            car,
            cfg,
            trig,
            input,
            wheels,
            ground,
            params,
            clock: FixedStepper::new(),
            steps: 0,
            pose: None,
            initial_position: spot,
            initial_direction: direction,
            laps,
            released_start: true,
            in_settling: false,
            count: FINISHED_COUNT,
            #[cfg(test)]
            seat,
            last: None,
            engine: sim::PlayerEngine::default(),
            elasticities: Vec::new(),
            materials: Vec::new(),
            material_sound: lm24_data::audio_effects::DEFAULT_MATERIAL_SOUND,
            wheel_forces: [0; 4],
            resistances_q12: Vec::new(),
            ffb_materials: Vec::new(),
            car_fields: None,
            menu_car_25b8: None,
            collision: CollisionStateWithTrack::default(),
            collision_options: CollisionOptions::default(),
            race_options: RaceOptions::default(),
            cache_probes: [ProbeCache::default(); 4],
            wheel_block_24: [0; 4],
            car_25e8_25ec_25f0_25f4: PLACING_STATE_25E8,
            flags_25fc_25ff: [0; 4],
            car_262c_previous: 0,
            c2090: PITS_OFF_2090,
            c2094: PITS_OFF_2094,
            race_length: -1,
            little_notice_fuel: false,
            notice_without_fuel: false,
            player_drive_lines: Vec::new(),
            car_gate_hit_lines: Vec::new(),
            car_dynamics_lines: Vec::new(),
            wheel_geometry: None,
            measure_probes: None,
            use_probes_measures: lm24_engine::car::USE_B_Y_MEASURED || measure_probes_request(),
            integrated_outside: false,
            material_fields: Vec::new(),
            surface_tables: Vec::new(),
            height_adjustment: None,
            car_2570: 0,
            body_car_511: None,
            body_car_25e7: None,
            car_2108: 15,
            car_251b: 0,
            car_2500: 0,
            car_24f8: 0,
            view_repair: 0.0,
            car_2508: 0,
            car_24f4: 0,
            player_body: None,
            dynamics_box: None,
            step_events: Vec::new(),
            spawner: None,
            sound_of_rotate: Default::default(),
            sound_of_rotate_request: None,
            car_25a4: 0,
            car_4ac_body: 0,
            car_25a8_body: 0,
            car_25a0: 0,
            car_251a: false,
            car_2519: false,
            car_25d0: 0,
            view_26e4: KEPT_VIEW_6EAE38.load(std::sync::atomic::Ordering::Relaxed),
            view_latch_806e: false,
            view_swaps: 0,
            camera_in_player: true,
            zoom_4bc818: 0,
            car_9c: 0,
            step_body: None,
            player_yaw: None,
            wheel_slips: [0; 4],
            counter_fd860: 0,
            dat_4bc816: false,
            dat_6c1ab0: 0,
            dat_706264: 0,
            dat_7062e0: 0,
            dat_6ea98c: 0,
            dat_6c1aa0: 0,
            tires: None,
            car_2630: 0,
            severity: None,
            mode_eade4: 1,
            smoke_206c_point: [0; 3],
            car_21c4: false,
            regions_d8: 0,
            rng_6f239c: lm24_engine::particles::Generator::with_state(
                crate::start::seed(crate::start::DEFAULT_STEPS).1,
            ),
            rng_6f23a0: lm24_engine::particles::Generator::with_state(
                crate::start::seed(crate::start::DEFAULT_STEPS).0,
            ),
            ground_grid: std::sync::OnceLock::new(),
            solid_index: std::sync::OnceLock::new(),
            resource_meshes: None,
            body_cache: ProbeCache::default(),
            body_probe: None,
            shadow_photo: None,
            cut_6fd414: false,
            wheel_contacts: None,
            point_6c98c8: ProbePoint::default(),
            points_after_probes: [[0; 3]; 4],
            probes_in_step: false,
            ground_index: std::sync::OnceLock::new(),
        }
    }

    /// Sets `DAT_006fd860` (counter of rendered frames; see the field).
    pub fn set_counter_frames(&mut self, counter: i32) {
        self.counter_fd860 = counter;
    }

    /// Turns on the live severity, initialised like `FUN_0042c930`: without rain the level is
    /// `0x1000000`, with rain it depends on the weather bucket.
    pub fn sync_lap_cfg(&mut self) {
        self.laps.cfg.pits_on = self.race_options.pits_on;
        self.laps.cfg.race_time_limit = self.race_length;
    }

    pub fn set_race_options(&mut self, o: RaceOptions) {
        self.race_options = o;
        // The starting fuel and temperature (`FUN_00420fa0`/`FUN_004235d0` `0x4241b8`).
        self.c2090 = o.car_2090();
        self.c2094 = o.car_2094();
        self.apply_tuning();
        self.engine.cut = lm24_data::car_engine_limit::init_209c(
            self.engine.rpm_max,
            self.engine.rpm_min_pass,
            o.pits_on,
        );
    }

    /// The *Steering* and *Downforce* options on the car (`FUN_004235d0` `0x423d57..0x423e02`).
    fn apply_tuning(&mut self) {
        self.menu_car_25b8 = self.race_options.car_25b8();
        if let Some(n) = self.race_options.downforce_1ed8 {
            self.set_downforce(n);
        }
    }

    /// `car+0x1ed8 = n` and what comes from it: `+0x20d4` (from field 06), `+0x2114` and `+0x534`.
    pub fn set_downforce(&mut self, n: i32) {
        if let Some(k) = self.car_fields.as_mut() {
            k[6] = n;
            self.cfg.engine_force_coef_worn = n * 0x32 + k[7];
            self.engine.wear_drag = lm24_data::car_fields::derived_534(k[3], n, k[7]);
        }
    }

    /// `car+0x25b8`.
    #[must_use]
    pub fn car_25b8(&self) -> i32 {
        self.menu_car_25b8
            .unwrap_or_else(|| self.car_fields.map_or(4, |k| k[0]))
    }

    pub fn turn_on_severity(&mut self, bucket: u32, rain: bool, ramp: i32) {
        use lm24_data::race_24h::{severity_target, SEVERITY_LEVEL_MAX};
        let level = if rain {
            severity_target(bucket).min(SEVERITY_LEVEL_MAX)
        } else {
            SEVERITY_LEVEL_MAX
        };
        self.dat_6c1ab0 = level;
        self.severity = Some((
            crate::simulation_step::Severity {
                level,
                bucket,
                ramp,
            },
            rain,
        ));
    }

    /// The `DAT_006c1ab0` and the `DAT_00706264` of a resumed race (`FUN_0042d0d0`).
    pub fn set_severity_level(&mut self, level: i32, value: i32) {
        (self.dat_6c1ab0, self.dat_706264) = (level, value);
        if let Some((s, _)) = self.severity.as_mut() {
            s.level = level;
        }
    }

    /// The `DAT_006fb77c` of the severity already on (`FUN_00455320` runs in each session setup).
    pub fn set_severity_ramp(&mut self, ramp: i32) {
        if let Some((s, _)) = self.severity.as_mut() {
            s.ramp = ramp;
        }
    }

    /// Is the live severity on?
    pub fn severity_on(&self) -> bool {
        self.severity.is_some()
    }

    /// Updates only the weather (`DAT_006eae14`, `DAT_00706268`) of the severity, without touching
    /// the level.
    pub fn set_severity_weather(&mut self, bucket: u32, rain: bool) {
        if let Some((s, c)) = self.severity.as_mut() {
            s.bucket = bucket;
            *c = rain;
        }
    }

    /// `DAT_00706268 != 0` (the rain), as the severity received it
    /// ([`Self::set_severity_weather`]).
    pub fn rain_706268(&self) -> bool {
        self.severity.as_ref().is_some_and(|(_, c)| *c)
    }

    /// Builds the state of the player from a loaded [`World`].
    pub fn from_world(world: &World, root: &Path, car_name: &str) -> Self {
        let mut player = crate::race::Race::from_world(
            world,
            root,
            car_name,
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        )
        .player;
        player.release_start();
        player
    }

    /// The placement of the car in the world ([`InWorld`]): the pose of the physics.
    pub fn in_world(&self) -> InWorld {
        InWorld {
            origin: self.world_position(),
            ..InWorld::from_state(&self.car)
        }
    }

    /// The exact position of the car in the world (`E`): the `pos` of the physics (Q6) divided by
    /// the unit.
    pub fn world_position(&self) -> [f32; 3] {
        pos_world_position(self.car.pos)
    }

    /// The `y` of the ground under the car (a vertical probe of 1 u at the point where the physics
    /// puts it).
    pub fn ground_height(&self) -> Option<f32> {
        let p = self.world_position();
        lm24_engine::ground::wheel_contact(
            &self.ground,
            [p[0], p[1] + 1.0, p[2]],
            [p[0], p[1] - 1.0, p[2]],
        )
        .map(|c| c.point[1])
    }

    /// The deviation of the car from the road: `y` of the origin - `y` of the ground. `None`
    /// without ground.
    pub fn ground_deviation(&self) -> Option<f32> {
        self.ground_height().map(|s| self.world_position()[1] - s)
    }


    /// Raw `vy` of the probes (`0x43a77d`): with the flag, the 2nd component of `world_to_local`.
    pub fn probe_vy_raw(&self) -> i32 {
        if self.use_probes_measures {
            lm24_data::car_sim::world_to_local(&self.car.orient, self.car.vel)[1]
        } else {
            self.car.vel[1]
        }
    }

    /// The placement that the probes read: the matrix and position that the body last received.
    pub fn in_probe_world(&self) -> InWorld {
        // `CarDynamics` copies the matrix and pos to the body at the end of the same step
        // (0x474abb).
        self.in_world()
    }

    /// The `initial_request` of the solver (`CarUpdateBodyPlayer`): right after each probe, the
    /// pair it reads from the global contact point.
    pub fn probe_initial_request(&self) -> [[i32; 2]; 4] {
        let mut p = [[0; 2]; 4];
        if self.wheel_contacts.is_none() {
            return p;
        }
        for (i, slot) in [2usize, 3, 0, 1].into_iter().enumerate() {
            let u = self.points_after_probes[slot];
            p[i] = [u[0], u[2]];
        }
        p
    }

    /// The forces of the steering wheel in this step (`FUN_00483a40`, once per step after the
    /// body).
    pub fn steering_wheel_forces(&mut self) -> lm24_data::car_ffb::FfbOutput {
        use lm24_data::car_ffb::{compute_ffb_with, FfbInput};
        use lm24_engine::particles::Random;
        let body = self.step_body.as_ref().map(|p| &p.body);
        let ground = self.wheel_contacts.unwrap_or_default();
        let f = self.wheel_forces;
        let e = FfbInput {
            c262c: self.previous_step_car_262c(),
            c4ac: self.car_4ac_body,
            count_6c1a74: self.effective_count(),
            g_706264: self.dat_706264,
            wheels: ground.map(|c| self.ffb_materials.get(usize::from(c?.material_code)).copied()),
            c2574: f[0],
            c257c: f[2],
            c2580: f[3],
            c25d0: self.car_25d0,
            f1ed4_1ed7: body
                .and_then(|c| c.slices.as_ref())
                .map_or([false; 4], |f| f.car_1ed4_a_1ed7.map(|b| b != 0)),
            c2624_2627: body.map_or([0; 4], |c| c.car_2624_a_2627.map(|b| b as i8)),
        };
        let rng = &mut self.rng_6f239c;
        compute_ffb_with(&e, &mut |n| rng.rand_module(n))
    }

    /// The 4 contacts of the probes (`WheelGroundContact` with the cache `car+0x2778..0x2794`), per
    /// slot.
    pub fn probe_contacts(
        &mut self,
    ) -> Option<[Option<lm24_engine::ground::GroundContact>; 4]> {
        let vy = self.probe_vy_raw();
        // The probes with the meshes: the integer points of the original down to the contact.
        if let Some(segs) = self.probes_u(&self.wheels, &self.car, self.measure_probes.as_ref(), vy) {
            let mut contacts = [None; 4];
            for (i, (a, b)) in segs.into_iter().enumerate() {
                let (c, new) = self.wheel_u_probe(self.cache_probes[i], a, b);
                self.cache_probes[i] = new;
                contacts[i] = c;
            }
            self.points_after_probes = points_after_probes(&self.point_6c98c8, &contacts);
            self.wheel_contacts = Some(contacts);
            self.probes_in_step = true;
            return Some(contacts);
        }
        let measure = self.measure_probes.as_ref().map(|(alt, by)| (alt, *by, vy));
        let node = self.in_probe_world();
        let segs = lm24_engine::car::probe_segments_with(
            &self.wheels,
            &node,
            &self.params,
            self.use_probes_measures,
            measure,
        )?;
        let mut contacts = [None; 4];
        for (i, (a, b)) in segs.into_iter().enumerate() {
            let (c, new) = self.wheel_probe(&self.ground, self.cache_probes[i], a, b);
            self.cache_probes[i] = new;
            contacts[i] = c;
        }
        self.points_after_probes = points_after_probes(&self.point_6c98c8, &contacts);
        self.wheel_contacts = Some(contacts);
        self.probes_in_step = true;
        Some(contacts)
    }

    /// The heights per wheel (`CarUpdateBodyPlayer`): for each slot, the contact, the height and
    /// the material.
    #[cfg(test)]
    pub fn heights_per_wheel(&mut self) -> Option<HeightsPerWheel> {
        self.heights_per_wheel_with(true)
    }

    /// The wheel blocks (`car+0x2768..2774`, per slot) in local `u`.
    pub fn wheel_blocks(&self) -> Option<[[i32; 3]; 4]> {
        let b = self.wheel_geometry.as_ref()?.blocks?;
        let (x0, x2) = lm24_data::car_body_step::lateral_i_var33_i_var14(b.x[1], b.x[3]);
        let x = [x0, b.x[1], x2, b.x[3]];
        Some(std::array::from_fn(|s| [x[s], self.wheel_block_24[s], b.z[s]]))
    }

    /// The wheels of `CarTrackProgress` ([`crate::simulation_step::wheels_in_track`]): the cache of
    /// the probes.
    pub fn wheels_in_track(&self) -> Option<[Option<crate::simulation_step::WheelInTrack>; 4]> {
        let blocks = self.wheel_blocks()?;
        Some(crate::simulation_step::wheels_in_track(
            &self.cache_probes,
            &blocks,
            &self.car.orient,
            self.car.pos,
        ))
    }

    /// [`Self::heights_per_wheel`]; with `adjust = false` returns the heights before the adjustment
    /// of table `21d0`.
    pub fn heights_per_wheel_with(&mut self, adjust: bool) -> Option<HeightsPerWheel> {
        let geometry = self.wheel_geometry?;
        if self.material_fields.is_empty() {
            return None;
        }
        let contacts = self
            .probe_contacts()?
            .map(|c| c.as_ref().map(WheelContact::from_ground));
        let ctx = HeightContext {
            orient: &self.car.orient,
            car_pos: self.car.pos,
            car_262c: self.car_262c_previous,
            engine_force: self.car.engine_force,
            wheel_height: self.car.wheel_height,
            geometry: &geometry,
            table: &self.material_fields,
        };
        let r = wheel_heights(
            &ctx,
            contacts,
            self.car_25e8_25ec_25f0_25f4,
            self.flags_25fc_25ff,
        );
        self.car_25e8_25ec_25f0_25f4 = r.car_25e8_25ec_25f0_25f4;
        self.flags_25fc_25ff = r.flags_25fc_25ff;
        self.wheel_block_24 = r.location_ec_per_slot();
        let mut r = r;
        let car_2108_before = self.car_2108;
        self.car_2108 = (0..4).fold(0, |m, s| m | (i32::from(r.in_contact[s]) << s));
        if let Some(aj) = self.height_adjustment.filter(|_| adjust) {
            let alt = r.outputs.map(|s| s.height);
            let (h, c2570) = height_adjustment(
                alt,
                r.in_contact,
                r.car_25e8_25ec_25f0_25f4,
                car_2108_before,
                step_car_2568(&self.car.orient, self.car.engine_force),
                &aj.table,
            );
            for (s, h) in r.outputs.iter_mut().zip(h) {
                s.height = h;
            }
            self.car_2570 = c2570;
            self.body_car_511 = Some(c2570 > 0);
        }
        Some(r)
    }

    /// `car+0x511` (copied to `DAT_00a18b84`): `CarUpdateBodyPlayer` sets it to 0 and then to 1
    /// when the body touches the ground.
    pub fn flag_511(&self) -> bool {
        self.body_car_511.unwrap_or(false)
    }

    /// The track of the collision (the ground, the materials and the switches of this state).
    pub fn collision_track(&self) -> CollisionTrack<'_> {
        CollisionTrack {
            ground: &self.ground,
            elasticities: &self.elasticities,
            materials: &self.materials,
            index: Some(self.solid_index()),
        }
    }

    /// The [`lm24_engine::ground::SolidIndex`] of [`Self::ground`].
    fn solid_index(&self) -> &lm24_engine::ground::SolidIndex {
        self.solid_index
            .get_or_init(|| lm24_engine::ground::SolidIndex::new(&self.ground))
    }

    /// The collision of the player's car with the track, read only ([`CollisionWithTrack`]).
    #[cfg(test)]
    pub fn collision_read(&self) -> CollisionWithTrack<'_, &CarState, &CollisionStateWithTrack> {
        CollisionWithTrack {
            car: &self.car,
            est: &self.collision,
            track: self.collision_track(),
            flag_511: self.flag_511(),
            player: true,
        }
    }

    /// The collision of the player's car with the track, writing ([`CollisionWithTrack`]).
    pub fn mut_collision(
        &mut self,
    ) -> CollisionWithTrack<'_, &mut CarState, &mut CollisionStateWithTrack> {
        let flag_511 = self.flag_511();
        let index = self
            .solid_index
            .get_or_init(|| lm24_engine::ground::SolidIndex::new(&self.ground));
        CollisionWithTrack {
            car: &mut self.car,
            est: &mut self.collision,
            track: CollisionTrack {
                ground: &self.ground,
                elasticities: &self.elasticities,
                materials: &self.materials,
                index: Some(index),
            },
            flag_511,
            player: true,
        }
    }


    /// See [`CollisionWithTrack::contact_material`].
    #[cfg(test)]
    pub fn contact_material(&self, code: u8) -> car_contacts::ContactMaterial {
        self.collision_read().contact_material(code)
    }

    /// See [`CollisionWithTrack::set_body_box`].
    pub fn set_body_box(&mut self, box_: Option<lm24_data::car_race::BodyBox>) {
        self.mut_collision().set_body_box(box_)
    }

    /// See [`CollisionWithTrack::new_detection_contacts`].
    #[cfg(test)]
    pub fn new_detection_contacts(&self) -> Option<lm24_engine::ground::NewContacts> {
        self.collision_read().new_detection_contacts()
    }

    /// See [`CollisionWithTrack::replay_contacts_in_response`].
    #[cfg(test)]
    pub fn replay_contacts_in_response(
        &self,
        in_from_detection: &[u32],
    ) -> Option<lm24_engine::ground::NewContacts> {
        self.collision_read().replay_contacts_in_response(in_from_detection)
    }

    #[cfg(test)]
    fn node_corner_distances(&self, index: usize) -> Option<[i32; 8]> {
        self.collision_read().node_corner_distances(index)
    }

    #[cfg(test)]
    fn corner_distances_with_off(&self, index: usize, off: [i32; 3]) -> Option<[i32; 8]> {
        self.collision_read().corner_distances_with_off(index, off)
    }

    #[cfg(test)]
    fn node_face(&self, index: usize, side: u8, off: [i32; 3]) -> Option<([i32; 3], i32)> {
        self.collision_read().node_face(index, side, off)
    }

    #[cfg(test)]
    fn node_side(&self, index: usize) -> u8 {
        self.collision_read().node_side(index)
    }

    /// See [`CollisionWithTrack::live_contacts_by_dependency`].
    #[cfg(test)]
    pub fn live_contacts_by_dependency(
        &self,
        contacts: &[lm24_engine::ground::SolidContact],
        flags: &[u8],
    ) -> Vec<bool> {
        self.collision_read().live_contacts_by_dependency(contacts, flags)
    }

    /// See [`CollisionWithTrack::reorient_body_axes`].
    #[cfg(test)]
    pub fn reorient_body_axes(&mut self, world_normal: [i64; 3], axes: [bool; 3]) -> usize {
        self.mut_collision().reorient_body_axes(world_normal, axes)
    }

    /// See [`CollisionWithTrack::reorient_by_cuts`].
    #[cfg(test)]
    pub fn reorient_by_cuts(
        &mut self,
        index: usize,
        world_normal: [i64; 3],
        live: usize,
    ) -> AppliedCuts {
        self.mut_collision().reorient_by_cuts(index, world_normal, live)
    }

    /// See [`CollisionWithTrack::found_by_new_detection`].
    #[cfg(test)]
    pub fn found_by_new_detection(&self) -> Vec<lm24_engine::ground::SolidContact> {
        self.collision_read().found_by_new_detection()
    }

    /// See [`CollisionWithTrack::found_by_new_detection_with_flags`].
    #[cfg(test)]
    pub fn found_by_new_detection_with_flags(
        &self,
    ) -> Vec<(lm24_engine::ground::SolidContact, u8)> {
        self.collision_read().found_by_new_detection_with_flags()
    }

    /// See [`CollisionWithTrack::contact_input`].
    #[cfg(test)]
    pub fn contact_input(
        &self,
        world_normal: [i64; 3],
        arm: [i64; 3],
        code: u8,
    ) -> car_contacts::ContactInput {
        self.collision_read().contact_input(world_normal, arm, code)
    }

    /// The collision of the player's car with the solid faces of the track: see
    /// [`CollisionWithTrack`].
    pub fn collide_with_solid(&mut self) {
        self.mut_collision().collide_with_solid()
    }

    /// The distance covered (plane `x/z`) since the start, in world units.
    pub fn walked_distance(&self) -> f32 {
        let p = self.world_position();
        let dx = p[0] - self.initial_position[0];
        let dz = p[2] - self.initial_position[2];
        (dx * dx + dz * dz).sqrt()
    }

    /// The speed in world units of the engine (`E`) per step: `|vel|` (Q6) divided by the unit.
    pub fn speed_per_step(&self) -> f32 {
        let v = &self.car.vel;
        ((v[0] as f64) * (v[0] as f64)
            + (v[1] as f64) * (v[1] as f64)
            + (v[2] as f64) * (v[2] as f64))
            .sqrt() as f32
            / WORLD_UNITS_PER_POS
    }

    /// The numbers of the debug HUD, all from the engine (pure function).
    pub fn hud(&self) -> Hud {
        let is_per_step = self.speed_per_step();
        let is_per_s = is_per_step * SIM_HZ as f32;
        // The deviation comes from the pose, already resolved in the step.
        let deviation = match &self.pose {
            Some(p) if p.wheels_in_ground > 0 => Some(self.world_position()[1] - p.mean_value[1]),
            _ => None,
        };
        Hud {
            speed_u_per_step: self.car.speed_mag,
            speed_and_per_step: is_per_step,
            speed_and_per_s: is_per_s,
            // 1 E is about 24 m (`METERS_PER_E`) -> m/s -> x3.6 = km/h.
            speed_km_h: is_per_s * METERS_PER_E * 3.6,
            gear: self.car.gear,
            time_s: self.steps as f32 * SIM_STEP,
            steps: self.steps,
            lap: self.laps.lap(),
            phase: self.phase(),
            gate: self.laps.gate(),
            next_gate: self.laps.next_gate(),
            distance_e: self.walked_distance(),
            ground_e_deviation: deviation,
            wheels_in_ground: self.pose.as_ref().map(|p| p.wheels_in_ground).unwrap_or(0),
        }
    }

    /// The phase of the race: counting down (the grid locked) / racing / finish line.
    pub fn phase(&self) -> RacePhase {
        if !self.released_start {
            RacePhase::Counting
        } else if self.laps.finished() {
            RacePhase::Meta
        } else {
            RacePhase::Running
        }
    }

    /// The start signal: releases the grid (idempotent). In the game the signal is a key.
    pub fn release_start(&mut self) {
        self.released_start = true;
        // The original starts at `0x5f` and repeats the body while `>= 0x5a` (fast advance of the
        // grid).
        self.count = COUNTING_COUNT;
    }

    /// The fast advance of the grid (`RaceSimulateCars`): from the initial count `0x5f` to `0x59`.
    pub(crate) fn grid_fast_advance(&mut self) -> i32 {
        if !self.released_start || self.count <= FINISHED_COUNT {
            return 0;
        }
        let n = self.count - FINISHED_COUNT;
        self.count = FINISHED_COUNT;
        n
    }

    /// The `DAT_006c1a74` before the `DEC` of `0x47b3cb` (the end of `RaceSimulateCars`).
    #[must_use]
    pub fn count_before_dec(&self) -> i32 {
        self.effective_count().saturating_add(i32::from(self.released_start))
    }

    /// The count as the rest of the step sees it: always `0x5f` while locked.
    #[must_use]
    pub fn effective_count(&self) -> i32 {
        if self.in_settling {
            SETTLING_COUNT
        } else if self.released_start {
            self.count
        } else {
            COUNTING_COUNT
        }
    }

    /// The restart: puts the state back as [`Self::from_pieces`] builds it, with the car at the
    /// start.
    pub fn restart(&mut self) {
        // Belongs to the model, not to the time.
        let adjustment = (self.car.car_2510, self.car.car_2514, self.car.bias);
        self.car = car_in_rest(self.initial_position, self.initial_direction);
        (self.car.car_2510, self.car.car_2514, self.car.bias) = adjustment;
        self.engine.restore();
        let automatic = self.input.automatic;
        self.input = InputState::new(self.input.slot.clone());
        self.input.automatic = automatic;
        self.clock = FixedStepper::new();
        self.steps = 0;
        self.pose = None;
        self.body_cache = ProbeCache::default();
        self.body_probe = None;
        self.wheel_contacts = None;
        self.collision.wall_contact = None;
        self.cache_probes = Default::default();
        self.wheels_in_rest();
        self.car_2570 = 0;
        self.body_car_511 = None;
        self.body_car_25e7 = None;
        self.tires = None;
        self.car_2630 = 0;
        self.car_2108 = 15;
        // `FUN_00421470` `0x421495..0x4214a2`: the view goes back to the one kept.
        self.view_26e4 = KEPT_VIEW_6EAE38.load(std::sync::atomic::Ordering::Relaxed);
        self.car_251b = 0;
        self.car_2500 = 0;
        self.view_repair = 0.0;
        self.car_2508 = 0;
        self.car_24f4 = 0;
        self.wheel_forces = [0; 4];
        self.car_24f8 = 0;
        self.car_25e8_25ec_25f0_25f4 = PLACING_STATE_25E8;
        self.flags_25fc_25ff = [0; 4];
        self.car_262c_previous = 0;
        self.c2090 = self.race_options.car_2090();
        self.c2094 = self.race_options.car_2094();
        self.apply_tuning();
        self.little_notice_fuel = false;
        self.notice_without_fuel = false;
        self.player_drive_lines.clear();
        self.car_dynamics_lines.clear();
        self.last = None;
        self.step_events.clear();
        self.sound_of_rotate = Default::default();
        self.sound_of_rotate_request = None;
        self.car_25a4 = 0;
        self.car_4ac_body = 0;
        self.car_25a8_body = 0;
        self.car_25a0 = 0;
        self.car_251a = false;
        self.car_2519 = false;
        self.car_25d0 = 0;
        self.car_9c = 0;
        self.step_body = None;
        self.player_yaw = None;
        self.laps.restart(&self.car);
        // `FUN_0042c930`: the severity goes back to the initial level of the weather.
        if let Some((s, rain)) = self.severity {
            self.turn_on_severity(s.bucket, rain, s.ramp);
        }
        self.count = if self.released_start {
            COUNTING_COUNT
        } else {
            COUNTING_COUNT
        };
    }

    /// The `+0x24` of the wheels at rest (`FUN_00421470` `0x42239c..0x4223de`, in the setup, the
    /// restart and the repositioning).
    pub fn wheels_in_rest(&mut self) {
        if let Some(g) = self.wheel_geometry.as_ref() {
            self.wheel_block_24 = [g.car_20ec, g.car_20ec, g.car_20f0, g.car_20f0];
        }
    }

    /// The `FUN_00421470` of the repositioning (`0x4205c0`) on the player's car.
    pub fn restore_by_repositioner(&mut self, pos: [i32; 3], orient: [i16; 9]) {
        crate::repositioner::restore_state_421470(&mut self.car, pos, orient);
        self.wheels_in_rest();
        // `+0x2570`, `+0x2630`, `+0x2108`, `+0x251b = 1`, `+0x2500`, `+0x24f4`, `+0x24f8`.
        self.car_2570 = 0;
        self.car_2630 = 0;
        self.car_2108 = 0;
        self.car_251b = 1;
        self.car_2500 = 0;
        self.car_24f4 = 0;
        self.car_24f8 = 0;
        // `+0x25e8..25f4 = 0x7fff`, `+0x25fc..25ff = 0`, `+0x262c`.
        self.car_25e8_25ec_25f0_25f4 = PLACING_STATE_25E8;
        self.flags_25fc_25ff = [0; 4];
        self.car_262c_previous = 0;
        // `+0x25a4`, `+0x4ac`, `+0x25a8`, `+0x25a0`, `+0x251a`, `+0x2519`, `+0x25d0`, `+0x511`, `+0x25e7`.
        self.car_25a4 = 0;
        self.car_4ac_body = 0;
        self.car_25a8_body = 0;
        self.car_25a0 = 0;
        self.car_251a = false;
        self.car_2519 = false;
        self.car_25d0 = 0;
        self.body_car_511 = None;
        self.body_car_25e7 = None;
        // `+0x1ea0 = 0` (the pit lane), `+0x2540` (the race clock).
        self.laps.progress.state_bits = 0;
        self.laps.clock_2540 = 0;
        // `+0x2778..2794` (the caches of the probes), `+0x2798/279c` (that of the wall), `+0x4b4`
        // (the live ones).
        self.cache_probes = Default::default();
        self.body_cache = ProbeCache::default();
        self.body_probe = None;
        self.wheel_contacts = None;
        self.collision.wall_contact = None;
        self.collision.previous_collision_sides.clear();
        self.step_body = None;
    }

    /// Builds [`BodyInputPlayer`] from `CarState` and runs `new_player_body`.
    pub fn player_player_body(&mut self) -> Option<BodyOutputPlayer> {
        if !self.collision_options.player_body {
            return None;
        }
        // The tyre (`CarUpdateWheelsSteered`) runs before the body, with the outputs of the
        // previous one.
        self.rotate_player_tires();
        // The heights and the material of each wheel, before the rest of the body.
        let car_2108_before = self.car_2108;
        let heights = self.heights_per_wheel_with(false);
        // Local copies (`&ratios` lives in the input; `self` is changed further down).
        let ratios = self.engine.relations;
        let geometry = self.wheel_geometry;
        let fields = self.car_fields;
        let c = &self.car;
        let link = step_bindings(&c.orient, c.vel, c.ang_vel);
        // `car+0x2630 = local_24`, read by the tyre of the next step.
        self.car_2630 = link.local_24;
        let input = BodyInputPlayer {
            // l.807: `FUN_00448bf0(&local_24,&local_20,&local_1c, car+0x30/34/38)`.
            local_24_b: link.local_24,
            local_1c_b: link.local_1c,
            // The local angular velocity of yaw/roll.
            local_5c: link.local_5c,
            local_58: link.local_58,
            car_538: u8::from(c.stopped),
            slot_heights: c.wheel_height,
            car_78: c.engine_force,
            car_2108: self.car_2108 as u32,
            car_25e8_25ec_25f0_25f4: self.car_25e8_25ec_25f0_25f4,
            car_2600: c.state,
            car_262c: self.car_262c_previous,
            // `CarUpdateBodyPlayer`: the body starts by setting it to 0.
            car_530: 0,
            car_18_1c_20: c.pos,
            car_a6_ac_b2: [c.orient[1], c.orient[4], c.orient[7]].map(i32::from),
            car_30_34_38: c.vel,
            w_8c_90_94: c.ang_vel,
            car_2524: self.engine.rpm as i32,
            car_251b: self.car_251b,
            car_2090: c.fuel,
            car_24f8: self.car_24f8,
            car_2500: self.car_2500,
            car_2520: c.gear,
            car_25d4: c.recovery_timer,
            car_4b0: c.field_4b0,
            car_c: c.bias_effective,
            // `iVar35` = y of `M^T * (0,-0x83,0)` (-0x83 with the car level).
            iva35: crate::simulation_step::seat_y(&c.orient),
            // `local_24/20/1c` = the local velocity (`FUN_00448ab0`, world -> local), with the term
            // of the rotation added to x/z.
            local_24_a: {
                let wl = lm24_data::car_sim::world_to_local(&c.orient, c.vel);
                let g = lm24_data::car_sim::world_to_local(&c.orient, [0, -0x83, 0]);
                wl[0].wrapping_add(g[0])
            },
            local_20_a: lm24_data::car_sim::world_to_local(&c.orient, c.vel)[1],
            local_1c_a: {
                let wl = lm24_data::car_sim::world_to_local(&c.orient, c.vel);
                let g = lm24_data::car_sim::world_to_local(&c.orient, [0, -0x83, 0]);
                wl[2].wrapping_add(g[2])
            },
            // Values of the `.car`/geometry.
            car_20fc: geometry.as_ref().map_or(0, |g| g.car_20fc),
            car_2100: geometry.as_ref().map_or(0, |g| g.car_2100),
            table_21d0: self
                .height_adjustment
                .as_ref()
                .map_or_else(Default::default, |a| a.table),
            ratios_2120: &ratios,
            car_20e4: self.engine.rpm_peak,
            car_20d0: self.engine.perimeter,
            car_20dc: fields.map_or(0, |k| lm24_data::car_fields::power(k[12])),
            car_20d4: fields.map_or(0, |k| (k[13] >> 12) + (2 - k[6]) * 2),
            car_209c: self.engine.cut,
            car_2190: self.engine.wheelspin,
            car_2194: 0x28f,
            dat_006c1a74: self.effective_count(),
            // Fixed constant of `FUN_00486360` for every car (`2154 = 1`).
            car_2154: CAR_2154_FIXED,
            // `iVar22 = DAT_004b619a[car+0x25b4 & 0xfff]` (the sine of the steering; table 1 of
            // `COS.BIN`).
            sen_25b4: i32::from(self.trig.sin_q12(c.steer)),
            // The brake of the solver: `2504 = .car c8`, `250c = .car c9`.
            car_2504: fields.map_or(0, |k| k[8]),
            car_250c: fields.map_or(0, |k| k[9]),
            car_2508: self.car_2508,
            car_25a0: self.car_25a0,
            // The forces of the rear wheels of the previous step, which feed `+0x2190` (the wheel
            // spin).
            car_257c: self.wheel_forces[2],
            car_2580: self.wheel_forces[3],
            car_251a: u8::from(self.car_251a),
            car_2519: u8::from(self.car_2519),
            // The automatic gearbox of the body (`car+0x2150 != 0`) and the timer `25d0`.
            car_2150: u8::from(self.input.automatic),
            car_25d0: self.car_25d0,
            // `flag_4bcfc6` stays `None`: it only decides `+0x25e0`, which nothing reads in the
            // executable.
            ..Default::default()
        };
        let mut input = input;
        // Twin car: `car+0x25a8` of the previous body step.
        input.car_25a8_in = self.car_25a8_body;
        // The wheel nodes `2768/276c/2770/2774` = slots `[C, D, A, B]`.
        if let Some(g) = geometry.as_ref() {
            let r134 = g.wheel_134.map(i32::from);
            input.wheel_134 = r134;
            if let Some(b) = g.blocks {
                input.pos_c_28 = b.z[0];
                input.pos_a_28 = b.z[2];
            }
            if let Some(r) = &heights {
                for s in 0..4 {
                    input.wheel_24_minus_134[s] = r.outputs[s].local_ec.wrapping_sub(r134[s]);
                }
            }
        }
        if let Some(r) = &heights {
            // Por slot `[C, D, A, B]` (`local_fc/10c/114/124`, `local_160/164/16c/174`).
            input.car_2108 = car_2108_before as u32;
            input.slot_heights = r.outputs.map(|s| s.height);
            input.idx_materials = r.outputs.map(|s| s.material);
            input.car_25e8_25ec_25f0_25f4 = r.car_25e8_25ec_25f0_25f4;
            let line = |m: i32| usize::try_from(m).ok();
            input.table_4bcf80 = r.outputs.map(|s| {
                line(s.material)
                    .and_then(|m| self.material_fields.get(m))
                    .map_or(0, |c| c.roughness)
            });
            input.sum_materials = r.outputs.map(|s| {
                let m = line(s.material);
                let t = m.and_then(|m| self.surface_tables.get(m));
                lm24_data::car_wheel_regime::SumMaterial {
                    field_6c: t.map_or(0, |t| t.grip),
                    field_70: m.and_then(|m| self.resistances_q12.get(m)).copied().unwrap_or(0),
                    field_84: t.map_or(0, |t| t.gap),
                }
            });
        }
        let output = new_player_body(&input);
        // The complete step (`body_step_player`), with the same flag.
        let empty_tab: lm24_data::car_wheel_distribution::Table = Default::default();
        // Base of each wheel (`car+0x272c/2730/2164/217c/20a4/2180`) from the `.car` + `Tyres` of
        // the menu.
        let wheels = self.player_body_wheels();
        // Lines `4bcf6c/74/84` of the `.ls` by the material that the step gives to each wheel.
        let tables = self.player_body_tables(input.idx_materials);
        // `DAT_004b619a[i & 0xfff]` = table 1 of `COS.BIN`.
        let trig = &self.trig;
        let sen = |i: usize| i32::from(trig.sin_q12(i as i32));
        // The `RandModulo` of the game (`rng_6f239c`), through a `Cell` because of the `&dyn Fn`.
        let rng = std::cell::Cell::new(self.rng_6f239c);
        let rand_module = |n: i32| {
            use lm24_engine::particles::Random;
            let mut g = rng.get();
            let v = g.rand_module(n);
            rng.set(g);
            v
        };
        // The `Spawn*` of each particle right after its point, from the same `RandModulo` (P3).
        let spawner = std::cell::RefCell::new(self.spawner.take());
        let spawn = |ev: lm24_data::car_body_effects::Event, vel: i32| {
            if let Some(a) = spawner.borrow_mut().as_mut() {
                let mut g = rng.get();
                a.spawn(ev, vel, &mut g);
                rng.set(g);
            }
        };
        let with_spawner = spawner.borrow().is_some();
        // `RandBelow(0xc)` (0x441115): peeks at the next value of the generator; the advance is
        // only stored if the draw was used.
        let (rand_12, rng_6f23a0_after) = {
            use lm24_engine::particles::Random;
            let mut g = self.rng_6f23a0;
            let v = g.rand_module(0xc);
            (v, g)
        };
        let lat = lateral_and_rear_wheels(self.wheel_geometry.as_ref());
        let ep = lm24_data::car_body_step::StepInput {
            body: input.clone(),
            local_60: link.local_60,
            local_20_b: link.local_20,
            // `lateral_i_var33_i_var14` (-x[1] / -x[3], payload +0x00).
            i_var33: lat.0,
            i_var14: lat.1,
            matrix: c.orient,
            initial_request: self.probe_initial_request(),
            fixed_requests: None,
            car_25a4: self.car_25a4,
            car_1ec8: 0,
            wheels,
            tables,
            // Column `+0x04` (Res, Q12) by material type of the `.ls`; empty without a `.ls`.
            tab_4bcf70: &self.resistances_q12,
            // The `car+0x4ac` of the previous body step.
            car_4ac: self.car_4ac_body,
            car_2114: self.cfg.engine_force_coef_worn,
            car_24f4: self.car_24f4,
            car_25b4: c.steer, // `+0x25b4` (`CarState::steer`)
            car_20e0: self.engine.rpm_max, // `+0x20e0`
            // `car+0x518` and `car+0x7c`, as `CarUpdateBodyPlayer` reads them.
            car_518: c.collision_impulse[0],
            car_7c: c.lateral_torque,
            car_520: c.collision_impulse[2],
            car_25e5: u8::from(c.finished), // `+0x25e5`
            car_20a0: self.engine.was_cut,   // `+0x20a0`
            // `CarUpdateBodyPlayer` reads `car+0x2528` (rpm of the previous step) and writes it at
            // the end.
            car_2528: self.engine.current,
            car_20e8: self.engine.rpm_min_pass, // `+0x20e8`
            rand_below_12: rand_12,
            // `FUN_00427d90` (from `geometry_sources`); empty without loading.
            tab_pitching: self
                .height_adjustment
                .as_ref()
                .map_or(&empty_tab, |a| &a.tab_pitching),
            tab_sway: self
                .height_adjustment
                .as_ref()
                .map_or(&empty_tab, |a| &a.tab_sway),
            sen: &sen,
            car_1e9c: c.tyre_flat,
            car_1e9d: c.tyre_worn,
            base_smoke: self.smoke_206c_point,
            mode_eade4: self.mode_eade4,
            counter_fd860: self.counter_fd860,
            car_21c4_zero: !self.car_21c4,
            dat_6c1ab0: self.dat_6c1ab0,
            // `*(car+0x2770/2774)+0x20/24/28` = slots 2 and 3: x (2770 = -x[3], 2774 = x[3]),
            // recentred y/z.
            wheel_2770: lat.2,
            wheel_2774: lat.3,
            dat_4bc816_zero: !self.dat_4bc816,
            sound_of_rotate: self.sound_of_rotate,
            rand_module: &rand_module,
            spawn: with_spawner
                .then_some(&spawn as &dyn Fn(lm24_data::car_body_effects::Event, i32)),
        };
        let this_step = lm24_data::car_body_step::body_step_player(&ep);
        drop(ep);
        self.rng_6f239c = rng.get();
        self.spawner = spawner.into_inner();
        if this_step.limiter.drawn {
            self.rng_6f23a0 = rng_6f23a0_after;
        }
        if this_step.executed {
            // `car+0x2574/78/7c/80` (the forces per wheel): read by the rolling/skidding sound
            // (`FUN_0047d270`).
            self.wheel_forces = this_step.tail.forces;
            self.car_25a4 = this_step.car_25a4;
            // l.1829: `car+0x25a0 = local_188 >> 3`.
            self.car_25a0 = this_step.local_188 >> 3;
            // The timer of the gear change.
            self.car_25d0 = this_step.body.car_25d0;
            // `+0x251d = 1` (`0x43c76d`): the gearbox of the body changed gear; the `0x2e` crack
            // reads and clears it.
            if this_step.body.car_251d {
                self.input.box_.swap_crack = true;
            }
        }
        // Twin car (`LM24_BODY_ONLY`): the engine speed and the cut are those of the body.
        if this_step.executed {
            let l = &this_step.limiter;
            self.engine.rpm = l.car_2524;
            self.engine.was_cut = l.car_20a0;
            self.engine.previous = l.car_252c;
            self.engine.current = l.car_2528;
            self.engine.wheelspin = this_step.car_2190;
            self.car_4ac_body = this_step.car_4ac;
            self.car_25a8_body = this_step.body.car_25a8.unwrap_or(self.car_25a8_body);
            // The spin of the wheels. The body writes `+0x25a8` (front) and `+0x25a4` (rear), and
            // `CarDynamics` accumulates the angle.
        }
        // Yaw: z_mul = z_f = z of the REAR node `car+0x2770`.
        let z_front = self
            .wheel_geometry
            .as_ref()
            .and_then(|g| g.blocks)
            .map_or(0, |b| b.z[0]);
        // Computed with the input `car` (before `apply_step_to_car`).
        self.player_yaw =
            lm24_data::car_yaw::yaw_term(&lm24_data::car_yaw::YawInput {
                car_2570: 1,
                car_4ac: this_step.car_4ac,
                v_long: link.local_1c,
                omega_pitch: crate::simulation_step::step_omega_location(&c.orient, c.ang_vel)[1],
                z_mul: lat.2[2],
                l: z_front.wrapping_sub(lat.2[2]),
                z_f: lat.2[2],
                mass: c.bias_effective,
            });
        self.accumulate_step_effects(&this_step);
        self.apply_step_to_car(&this_step);
        // The resistance of the surface (`Res` of `SETMATERIAL`, grass and gravel) that
        // `CarDynamics` reads.
        self.car.drag_wear_bias = this_step.body.car_530;
        self.update_player_wheels();
        if this_step.executed {
            self.car.wheel_angle_inc = [self.car_25a8_body, self.car_25a4];
        }
        self.body_car_511 = Some(this_step.body.car_2570 > 0);
        self.body_car_25e7 = Some(this_step.body.car_25e7);
        self.step_body = Some(this_step);
        self.player_body = Some(output.clone());
        self.player_dynamics_box();
        Some(output)
    }

    /// Writes back to `CarState` what `StepOutput` gives.
    pub fn player_body_wheels(&self) -> [lm24_data::car_tire::WheelInput; 4] {
        let mut wheels = self.car_fields.map_or([Default::default(); 4], |fields| {
            crate::simulation_step::car_wheels(&fields, Some(self.tire_kind() as u8))
        });
        // `car+0x272c/2730` (A), `274c/2750` (B), `26ec/26f0` (C), `270c/2710` (D) = the `[1]/[2]`
        // of the tyre blocks.
        if let Some(p) = self.tires.as_ref() {
            for (r, b) in wheels.iter_mut().zip([2usize, 3, 0, 1]) {
                (r.car_272c, r.car_2730) = (p[b][1], p[b][2]);
            }
        }
        wheels
    }

    /// `car+0x2180` = `car+0x2704`: the type of the fitted tyres (that of the blocks, which the pit
    /// menu changes).
    #[must_use]
    pub fn tire_kind(&self) -> i32 {
        self.tires
            .as_ref()
            .map_or(i32::from(self.race_options.tyres), |p| p[0][7])
    }

    /// `CarUpdateWheelsSteered` (`0x42b8f0`) of the player: `FUN_0042b2d0` on the 4 blocks with
    /// `stop_3 = car+0x263c..48`.
    pub fn rotate_player_tires(&mut self) {
        use lm24_data::wheel_car_tire::{wheel_tire, new_tires, TireInput};
        if self.car.race_done {
            return;
        }
        let g = self.tire_global();
        let previous = self.step_body.as_ref().map(|p| &p.body);
        let materials = previous.map_or([0; 4], |c| c.car_2624_a_2627);
        let flags = previous
            .and_then(|c| c.slices.as_ref())
            .map_or([0; 4], |f| f.car_1ed4_a_1ed7);
        let c262c = self.previous_step_car_262c();
        let kind = self.player_body_wheels()[0].car_2180;
        let (slip, c2510, c2514, c2630) =
            (self.car.slip_263c, self.car.car_2510, self.car.car_2514, self.car_2630);
        let tires = self.tires.get_or_insert_with(|| new_tires(kind));
        for i in 0..4 {
            let e = TireInput {
                slip: slip[i],
                material: i32::from(materials[i] as i8),
                c262c,
                c2630,
                front_steered: i < 2,
                c2510,
                flag_1ed4: flags[i] != 0,
                c2514,
            };
            wheel_tire(&mut tires[i], &e, &g);
        }
        // `car+0x2700/2720/2740/2760` = the `[6]` of the blocks (the puncture; `CarDynamics`
        // `0x473f18`).
        self.car.wheel_height = tires.map(|b| b[6]);
    }

    /// Lines `4bcf6c/74/84` of the `.ls` by the material of each wheel.
    pub fn player_body_tables(
        &self,
        idx_materials: [i32; 4],
    ) -> [lm24_data::car_tire::SurfaceTable; 4] {
        let mut tables = [lm24_data::car_tire::SurfaceTable::default(); 4];
        for (i, slot) in [2usize, 3, 0, 1].into_iter().enumerate() {
            if let Some(t) = usize::try_from(idx_materials[slot])
                .ok()
                .and_then(|m| self.surface_tables.get(m))
            {
                tables[i] = *t;
            }
        }
        tables
    }

    /// Calls `update_wheels` with `SlipSpring`: keeps the slips of the 4 wheels in `wheel_slips`.
    pub fn update_player_wheels(&mut self) {
        use crate::simulation_step::{update_wheels, choose_variant, SlipSpring};
        let Some(variant) = choose_variant(&self.car) else {
            return;
        };
        let mut copy = self.car.clone();
        let mut spring = SlipSpring::new(variant);
        update_wheels(&mut copy, variant, [false; 4], &mut spring);
        self.wheel_slips = spring.slips;
    }

    pub fn apply_step_to_car(&mut self, s: &lm24_data::car_body_step::StepOutput) {
        if !s.executed || !self.collision_options.write_step_in_car {
            return;
        }
        self.car.vel = s.car_30_34_38;
        self.car.ang_vel = s.car_8c_90_94;
        self.car_2108 = s.car_2108 as i32;
        // Final `car+0x18/1c/20` (`slot_heights`).
        self.car.pos = s.heights.car_pos;
        // `car+0xa4..0xb4` (the matrix): the pitch and the roll write it.
        if let Some(est) = &s.state {
            self.car.orient = est.matrix;
        }
        // `car+0x2520`: the gear chosen by the automatic gearbox of the body (with the manual one
        // it is returned unchanged).
        self.car.gear = s.body.car_2520;
        // `car+0x2600` (`0x43c22c`): the wheels on the ground, for the downforce of `CarDynamics`.
        self.car.state = s.body.car_2600;
        // `car+0x25d4` (`0x43cb10`/`0x43cb97`/`0x43fd93`): the "stuck" counter, which `CarDynamics`
        // compares with 180.
        self.car.recovery_timer = s.body.car_25d4;
        // `car+0x25e8..25f4` `[C, D, A, B]` (l.2575–2578).
        self.car_25e8_25ec_25f0_25f4 = s.heights.car_25e8;
        self.car.car_2598 = s.car_2598;
        self.car.car_20a8 = s.car_20a8;
        self.car.car_20ac = s.car_20ac;
        self.car.car_259c = s.car_259c;
        self.car.car_2560 = s.car_2560;
        // `car+0x263c/40/44/48`: cleared per frame, they add a value per wheel and decay.
        let d = &s.decay;
        self.car.slip_263c = [d.car_263c, d.car_2640, d.car_2644, d.car_2648];
    }

    /// Sends the effects and the rolling sound of a `body_step_player` to the session.
    pub fn accumulate_step_effects(&mut self, output: &lm24_data::car_body_step::StepOutput) {
        if !output.executed {
            return;
        }
        // With the spawner the body already lit them.
        if self.spawner.is_none() {
            self.step_events.extend(output.events.iter().copied());
        }
        self.sound_of_rotate = output.sound_of_rotate;
        self.sound_of_rotate_request = output.sound_of_rotate_request;
    }

    /// `local_34` of `CarDynamics` (`0x474700`): sum of the 12 wear values of the body
    /// (`body+0x1fc..0x228`).
    pub fn location_sum_34(pits_on_e_eae10: bool, damage_zones: &[i32; 12]) -> i32 {
        if pits_on_e_eae10 {
            damage_zones.iter().fold(0i32, |a, &v| a.wrapping_add(v))
        } else {
            0
        }
    }

    /// `iVar11` do `CarDynamics`: `((0x1000-(20b4>>1)) * (((l34+0x800)*534 >> 11) + 530) >> 12) + 1`.
    pub fn friction_factor_aero(extra_20b4: i32, local_34: i32, coef_534: i32, vies_530: i32) -> i32 {
        let base = (local_34.wrapping_add(0x800)).wrapping_mul(coef_534) >> 11;
        ((0x1000 - (extra_20b4 >> 1)).wrapping_mul(base.wrapping_add(vies_530)) >> 12)
            .wrapping_add(1)
    }

    /// Connects `box_step`, `aero_friction`, `angle_lap` and `smoke_flags`.
    pub fn player_dynamics_box(&mut self) -> Option<BoxObservationDynamics> {
        if !self.collision_options.player_body {
            return None;
        }
        let c = &self.car;
        // `c25d0` (gear change counter) is not a field of `CarState`.
        let box_ =
            lm24_data::car_auto_box::box_step(&lm24_data::car_auto_box::BoxInput {
                c25d0: 0,
                gear_2520: c.gear,
                rpm_2524: self.engine.rpm as i32,
                c2150: i32::from(self.input.automatic),
                c209c: self.engine.cut,
                c2190: self.engine.wheelspin,
                c20e4: self.engine.rpm_peak,
                // `car+0x2120 + g*4`, `+0x211c + g*4` and `+0x2124 + g*4` are the SAME table `r[]`
                // shifted (g-1, g, g+1).
                tab_2120: relation_table(&self.engine.relations, 0),
                tab_211c: relation_table(&self.engine.relations, -1),
                tab_2124: relation_table(&self.engine.relations, 1),
                dat_6c1a74: self.effective_count(),
            });
        // `local_34` only counts with Pits On (`DAT_006eac28 == 1`) and `DAT_006eae10 == 1`.
        let local_34 = Self::location_sum_34(
            self.race_options.pits_on && self.race_options.pro,
            &c.damage_zones,
        );
        let factor = Self::friction_factor_aero(c.extra, local_34, c.drag_wear_coef, c.drag_wear_bias);
        let vel_with_friction = lm24_data::car_dynamics::aero_friction(c.vel, factor);
        // `25ac -= 25a8>>6`, `25b0 -= 25a4>>6` (`wheel_angle_inc` = [25a8, 25a4]).
        let wheel_angle = [
            lm24_data::car_dynamics::angle_lap(c.wheel_angle[0], c.wheel_angle_inc[0]),
            lm24_data::car_dynamics::angle_lap(c.wheel_angle[1], c.wheel_angle_inc[1]),
        ];
        let smoke = lm24_data::car_dynamics::smoke_flags(local_34, c.engine_temp, c.tyre_flat);
        let o = BoxObservationDynamics {
            box_,
            vel_with_friction,
            wheel_angle,
            smoke,
        };
        self.dynamics_box = Some(o);
        Some(o)
    }

    /// The `car+0x262c` of the previous step: that of the body when it ran, otherwise the stored
    /// one.
    pub(crate) fn previous_step_car_262c(&self) -> i32 {
        self.step_body
            .as_ref()
            .filter(|p| p.executed)
            .map_or(self.car_262c_previous, |p| p.body.car_262c)
    }

    /// The fuel of `PlayerDrive` (`0x43a31f..0x43a454`), after the ramp of `+0x24f8`: with Pits On
    /// it goes down, gives the two notices and stops the engine at zero.
    fn fuel_and_stopped_engine(&mut self) {
        let pits_off = !self.race_options.pits_on;
        let k = crate::race_constants::race_constants(self.race_length, pits_off);
        self.c2090 = crate::simulation_step::step_fuel(
            self.c2090,
            self.car_24f8,
            k.d_6f57f4,
            pits_off,
        );
        if !pits_off {
            if self.c2090 == 0 {
                if !self.notice_without_fuel {
                    self.player_drive_lines.push(LINE_WITHOUT_FUEL);
                    self.notice_without_fuel = true;
                }
            } else if self.notice_without_fuel {
                self.notice_without_fuel = false;
            }
            if self.c2090 < 0x33_3333 {
                if !self.little_notice_fuel {
                    self.player_drive_lines.push(0xc1);
                    self.little_notice_fuel = true;
                }
            } else if self.c2090 > 0x33_3333 {
                self.little_notice_fuel = false;
            }
        }
        let car_262c = self.previous_step_car_262c();
        let (a, finished) = crate::simulation_step::step_stopped_engine(
            self.car_24f8,
            self.car.finished,
            self.c2094 >> 12,
            self.c2090,
            car_262c,
        );
        self.car_24f8 = a;
        if finished && !self.car.finished {
            println!(
                "engine stopped (PlayerDrive 0x43a41d): 2090 = {} 2094 = {:#x}",
                self.c2090, self.c2094
            );
            self.car.finished = true;
        }
    }

    /// The engine speed of `PlayerDrive`: `car_2500`, `car_251b` and `car_24f8`.
    pub fn without_time_in_arcade(&self) -> bool {
        self.dat_6ea98c == 1 && self.dat_6c1aa0 == 0
    }

    pub fn regime_step(&mut self, throttle: i32, brake: i32, steering_wheel: Option<i32>) {
        // The engine temperature (`PlayerDrive`), with the `+0x24f8` and the rpm of the previous
        // step.
        {
            let pits_off = !self.race_options.pits_on;
            let k = crate::race_constants::race_constants(
                self.race_length,
                pits_off,
            );
            let car_2098 = self
                .car_fields
                .map_or(0, |c| lm24_data::car_fields::oil_scale(c[25]));
            let car_262c = self.previous_step_car_262c();
            self.c2094 = crate::simulation_step::step_oil_temperature(
                self.c2094,
                car_2098,
                k.d_6fb764,
                self.car_24f8,
                self.engine.rpm,
                self.engine.rpm_max,
                self.engine.rpm_min_pass,
                car_262c,
                pits_off,
            );
        }
        // The steering of `PlayerDrive` (`simulation_step::step_direction`).
        if let Some(v) = steering_wheel {
            self.player_drive_direction(throttle, brake, v);
        }
        // The clock of the Arcade (`PlayerDrive` `0x439cce`): in type 1 with `DAT_006c1aa0` at 0
        // the pedals are cut.
        let without_time = self.without_time_in_arcade();
        let (throttle, brake) = if without_time { (0, 0) } else { (throttle, brake) };
        let count = self.effective_count();
        self.car_251b = step_car_251b(
            self.car_251b,
            throttle,
            self.c2094 >> 12,
            self.c2090,
            self.car_2500,
            count,
            self.engine.rpm,
            self.car.gear,
        );
        // During the gear change (`25d0 != 0`) `+0x24f8` and `local_30` go to 0.
        let in_swap = self.input.box_.timer() != 0 || self.car_25d0 != 0;
        if in_swap {
            self.car_24f8 = 0;
        }
        let local_30 = if in_swap { 0 } else { throttle };
        // The engine speed `car+0x2524` of `PlayerDrive`, BEFORE the body.
        let car_20d4 = self
            .car_fields
            .map_or(0, |k| (k[13] >> 12) + (2 - k[6]) * 2);
        let gear = self.car.gear;
        let r = |g: i32| {
            usize::try_from(g)
                .ok()
                .and_then(|i| self.engine.relations.get(i))
                .map_or(0, |v| v.abs())
        };
        // With throttle and a rear probe without a face (`+0x2790`/`+0x2788`, from the previous
        // step) it adds `0x28`.
        let local_2c_base = rear_sum_in_air(throttle, self.wheel_contacts.as_ref())
            + car_20d4
            + ((car_20d4.wrapping_mul(0x80).wrapping_add(DAT_006C9584) >> 7).wrapping_mul(self.car.extra) >> 12);
        let local_2c = if in_swap {
            0
        } else {
            r(gear).wrapping_mul(local_2c_base) >> 14
        };
        let (s, local_30) = crate::simulation_step::regime_and_local_30(
            crate::simulation_step::RegimeState {
                rpm: self.engine.rpm,
                gear,
                c25d0: self.car_25d0,
                c251d: false,
                c2519: false,
                c251a: false,
                c251b: self.car_251b,
            },
            crate::simulation_step::RegimeInput {
                request: throttle,
                car_2094_12: self.c2094 >> 12,
                car_2090: self.c2090,
                car_2500: self.car_2500,
                car_24f8: self.car_24f8,
                d_6c1a74: count,
                // The engine speed falls by `(20d8 >> 3)` when the time of the Arcade ran out.
                without_control: without_time,
                r: r(gear),
                r0: r(0),
                local_2c,
                d_20d8: CAR_20D8_FIXED,
            },
            local_30,
        );
        self.engine.rpm = s.rpm;
        // The gear and the `25d0` that `PlayerDrive` changes: the brake with the engine idling puts
        // it in reverse.
        self.car.gear = s.gear;
        self.car_25d0 = s.c25d0;
        if s.c251d {
            self.input.box_.swap_crack = true;
        }
        // `0x43a1d2..0x43a308`: the failures of an almost empty tank (only then it draws), and the
        // wheel spin discount of the throttle.
        let analog = self.input.analog();
        let draw = if crate::simulation_step::fuel_gap_strip(self.c2090) >= 0 {
            use lm24_engine::particles::Random;
            self.rng_6f23a0.rand_module(12_000)
        } else {
            0
        };
        self.car_24f8 = crate::simulation_step::step_car_24f8(
            self.car_24f8,
            local_30,
            self.c2090,
            draw,
            !analog,
            self.engine.wheelspin,
            i32::from(self.race_options.traction_control),
        );
        self.fuel_and_stopped_engine();
        // The brake (`0x43a454..0x43a4d0`) and *Brake Assist* (`0x43a4d6..0x43a5fd`), after the
        // engine speed.
        self.car_2500 = step_brake(self.car_2500, brake, analog);
        self.car_2508 = self.car_2500;
        if self.race_options.brake_assist
            && self.laps.node_track.as_ref().is_some_and(|p| {
                crate::simulation_step::brake_assistant(
                    p,
                    &self.car.orient,
                    self.car.node,
                    self.previous_step_car_262c(),
                )
            })
        {
            self.car_2500 = 0xc00;
        }
        // `car+0x251a`/`+0x2519`: read by the solver of the body.
        self.car_251a = s.c251a;
        self.car_2519 = s.c2519;
    }

    /// `car+0x25b4`/`+0x24f4` by the steering of `PlayerDrive`, with `car+0x9c` kept.
    fn player_drive_direction(&mut self, throttle: i32, brake: i32, steering_wheel: i32) {
        use crate::simulation_step::{location_28_adjustment, step_direction, DirectionInput};
        // `local_24 = 25c4` (-3 and `DAT_006c9594 = 0` without throttle); `car+8 < 0` => 0.
        let (local_24, d_6c9594) = if throttle < 1 {
            (CAR_25C4_FIXED - 3, 0)
        } else {
            (CAR_25C4_FIXED, 1)
        };
        // `local_28 = 25b8` (TURN SPEED, `.car` c[0], or the *Steering* of the menu) + the
        // adjustment by tyre type.
        let car_25b8 = self.car_25b8();
        let car_90 = self.car.ang_vel[1];
        // `car+0x262c` of the previous step: that of the body of the player.
        let car_262c = self
            .step_body
            .as_ref()
            .filter(|p| p.executed)
            .map_or(self.car_262c_previous, |p| p.body.car_262c);
        let (p, a) = step_direction(
            self.car.steer,
            DirectionInput {
                car_262c,
                car_25bc: CAR_25BC_FIXED,
                car_21b0: CAR_21B0_FIXED,
                car_20a8: self.car.car_20a8,
                car_25c0: CAR_25C0_FIXED,
                gear: self.car.gear,
                car_90,
                car_9c: self.car_9c,
                steering_wheel,
                brake_request: brake,
                local_20: CAR_2140,
                local_24,
                local_28: car_25b8 + location_28_adjustment(self.tire_kind() as usize),
                // `0x439b0a`: an analogue control steers directly, without a ramp.
                normal: !self.input.analog(),
                d_6c9594,
            },
        );
        self.car_24f4 = a;
        self.car.steer = p;
        self.car_9c = car_90;
    }

    /// A settling step (`FUN_004235d0` `0x423b88..0x423bac`): one `RaceSimulateCars` with the
    /// settling count.
    pub fn settling_step(&mut self) {
        let (steps, count) = (self.steps, self.count);
        self.in_settling = true;
        self.one_step();
        self.in_settling = false;
        // The `INC 0x6c1a74` and the `DEC 0x4bc828` after each call.
        self.steps = steps;
        self.count = count;
    }

    /// A complete step: the input, the physics, the body and the pose.
    pub fn one_step(&mut self) {
        self.one_step_until_to_driver();
        self.one_body_step_in_before();
    }

    /// The globals of a step without a player car (type 8, [`crate::race::Race::without_player`]).
    pub fn step_without_car(&mut self) {
        self.grid_fast_advance();
        if self.released_start {
            self.count = self.count.saturating_sub(1);
        }
        if let Some((s, rain)) = self.severity.as_mut() {
            let o = crate::simulation_step::update_severity(s, *rain);
            self.dat_6c1ab0 = s.level;
            self.dat_706264 = o.value;
        }
        self.steps += 1;
    }

    /// The dynamics and then the driver: the step of the player alone ([`Self::one_step`]).
    pub fn one_step_until_to_driver(&mut self) {
        let d = self.one_dynamics_step();
        self.one_driver_step(d);
    }

    /// The `CarDynamics` of the player (`RaceSimulateCars` runs it for every car before the loop of
    /// the drivers).
    pub fn one_dynamics_step(&mut self) -> AfterDynamics {
        // The integration already done by `Race` (before the collisions between cars).
        let integrate = !std::mem::take(&mut self.integrated_outside);
        // 0. The gear (`car+0x2520`) belongs only to `PlayerDrive` and to the body.
        let automatic = self.input.automatic;
        self.input.automatic = true;
        // 1-2. The input of the player (`SamplePlayerInput`, once per step).
        let stimulus = self.input.run_step();
        self.input.automatic = automatic;
        // `DAT_006eafd6/d7` are the level of the keys (`key_checkKB`, without an edge).
        let (go_up, go_down) = (stimulus.go_up, stimulus.go_down);
        // The view: `SamplePlayerInput` (`0x401520..0x401562`) gives 1 in `DAT_004a8000` only in
        // the step in which the key goes down.
        let requested_view =
            view_request(stimulus.view, self.view_latch_806e, self.camera_in_player);
        self.view_latch_806e = stimulus.view;
        if requested_view {
            self.view_26e4 = next_view(self.view_26e4);
            KEPT_VIEW_6EAE38.store(self.view_26e4, std::sync::atomic::Ordering::Relaxed);
            self.view_swaps = self.view_swaps.wrapping_add(1);
        }
        // The limiter `+0x209c` (`PlayerDrive` `0x43964a`): only with Pits On (`DAT_006eac28`), the
        // `revdown` and `revup` keys.
        if self.race_options.pits_on {
            self.engine.cut = lm24_data::car_engine_limit::step_209c(
                self.engine.cut,
                stimulus.revdown,
                stimulus.revup,
                self.engine.rpm_max,
                self.engine.rpm_min_pass,
            );
        }
        let mut inputs = stimulus.to_step_inputs();
        inputs.gear = self.car.gear;
        // The wheel in the convention of the game: the body of the original does the steering
        // (`sen_25b4`).

        // 3. The physics (`CarDynamics`); the force and the steering come from the body.
        self.car.drag_wear_coef = self.engine.wear_drag;
        // `+0x08 = field11 >> 6` (`FUN_00486360`), the divisor of the rotations.
        if let Some(k) = self.car_fields {
            self.car.bias = lm24_data::car_fields::inertia(k[11]);
        }
        // The force comes only from the body (`body_step_player`): here only `CarDynamics`.
        let previous_steer = self.car.steer;
        let previous_gear = self.car.gear;
        // `CarDynamics` reads `+0x2090` (the fuel, 0 = end) and `+0x2094` (the oil temperature).
        self.car.fuel = self.c2090;
        self.car.engine_temp = self.c2094;
        // The end block (`0x4742a0`): the player is the reference `DAT_004bd988`. Damage only
        // counts with Pits On and `pro`.
        inputs.race_active = self.race_options.pits_on;
        inputs.tyre_wear_active = self.race_options.pro;
        inputs.session_type = self.dat_6ea98c;
        inputs.is_reference = true;
        inputs.dat_6c1aa0 = self.dat_6c1aa0;
        inputs.reference_race_done = self.car.race_done;
        inputs.replay_4bc816 = self.dat_4bc816;
        if self.collision_options.new_regime {
            (inputs.throttle, inputs.brake) = (self.car_24f8, self.car_2500);
        }
        let report =
            sim::step_only_dynamics_with(&mut self.car, &self.cfg, &inputs, &self.trig, integrate);
        let d = &report.dynamics;
        self.car_dynamics_lines.extend(d.radio[..d.len_radio].iter().map(|&id| id as u32));
        self.car.steer = previous_steer;
        self.car.gear = previous_gear;
        AfterDynamics {
            stimulus,
            inputs,
            automatic,
            go_up,
            go_down,
            report,
        }
    }

    /// The driver of the player (`PlayerDrive`, in its turn of the loop `0x47ab50`).
    pub fn one_driver_step(&mut self, d: AfterDynamics) {
        let AfterDynamics {
            stimulus,
            inputs,
            automatic,
            go_up,
            go_down,
            report,
        } = d;
        // 0a. The start count goes down by 1 per step (`0x47b3cb`) after the signal, from `0x5f`.
        self.grid_fast_advance();
        if self.released_start {
            self.count = self.count.saturating_sub(1);
        }

        // The collision with the solid faces runs after the body, as in the original.

        // 5. The pose (the 4 ground contacts): the final position only comes out of the body.

        // The engine speed of `PlayerDrive`, behind the driver's door (`RaceSimulateCars`).
        let with_driver = !self.car.finished && self.effective_count() < DRIVER_DOOR;
        if self.collision_options.new_regime && !with_driver {
            self.car_2519 = true;
            self.car_251a = false;
            self.car_251b = 1;
            self.car.steer = 0;
            self.car_24f8 = 0;
        }
        if self.collision_options.new_regime && with_driver {
            self.regime_step(
                stimulus.throttle,
                stimulus.brake,
                Some(inputs.steer),
            );
            // The manual gearbox (`car+0x2150 == 0`), after the engine speed.
            if !automatic {
                let g = self.car.gear;
                let next = usize::try_from(g + 1)
                    .ok()
                    .and_then(|i| self.engine.relations.get(i))
                    .copied()
                    .unwrap_or(0);
                let (gear, c25d0, swap) = crate::simulation_step::player_drive_manual_box(
                    g,
                    self.car_25d0,
                    go_up,
                    go_down,
                    next,
                );
                self.car.gear = gear;
                self.car_25d0 = c25d0;
                if swap {
                    self.input.box_.swap_crack = true;
                }
            }
        }

        // The end of `PlayerDrive` (`0x43a603..0x43a654`): the temperature of the brakes.
        if self.collision_options.new_regime && with_driver {
            self.car.brake_heat = lm24_data::car_sim::player_drive_brakes(
                self.car.brake_heat,
                self.car_2500,
                self.car.gear,
                self.previous_step_car_262c(),
            );
        }

        // `+0x24f8`/`+0x2500` are a single field in the original: the sound, the HUD and the body
        // read the new values.
        if self.collision_options.new_regime {
            (self.car.throttle, self.car.brake) = (self.car_24f8, self.car_2500);
        }

        // 6. The report of `CarDynamics` becomes observable.
        self.last = Some(report);
    }

    /// The 2nd phase of the player's step: the body (the tyre, `CarUpdateBodyPlayer`), the solid
    /// faces and the pose.
    pub fn one_body_step_in_before(&mut self) {
        self.step_events.clear();
        self.sound_of_rotate_request = None;
        self.probes_in_step = false;
        // The severity (`UpdateDaylight`), only with `turn_on_severity`.
        if let Some((s, rain)) = self.severity.as_mut() {
            let o = crate::simulation_step::update_severity(s, *rain);
            self.dat_6c1ab0 = s.level;
            self.dat_706264 = o.value;
        }
        // `new_player_body` (only with `the new player body`).
        self.player_player_body();
        // The collision with the solid faces: `FUN_00483600` -> `FUN_00474f60`.
        self.collide_with_solid();
        if !self.wheels.is_empty() {
            let in_world = self.in_world();
            self.pose = Some(self.wheel_pose(&self.wheels, &in_world, &self.ground, &self.params));
            // The 4 wheel probes run once per step in `CarUpdateBodyPlayer` (with the cache
            // `car+0x2778..0x2794`).
            if !self.probes_in_step {
                let _ = self.probe_contacts();
            }
            // `CarBuildPosePlayer` after the `+0x550` gate (`0x441397`): the body probe and the
            // shadow.
            if redo_pose(&self.car, self.cut_6fd414) {
                self.update_body_probe();
                self.shadow_photo = Some(ShadowPhoto::from(
                    self.wheel_contacts,
                    self.body_probe,
                    &self.car,
                    self.regions_d8,
                )
                .inherit(self.shadow_photo.as_ref()));
            }
        }

        // 6. Stores what became observable.
        self.steps += 1;
        // `LM24_TRACE`: writes one CSV line per step. Without the variable, nothing.
        let v_long = local_longitudinal(&self.car);
        crate::streak::write(&crate::streak::StreakLine {
            this_step: u64::from(self.steps),
            pos: self.car.pos,
            vel: self.car.vel,
            v_long,
            v_wheels: self.car_4ac_body,
            rpm: self.engine.rpm,
            gear: self.car.gear,
            throttle: self.car.throttle,
            brake: self.car.brake,
            wheelspin: self.engine.wheelspin,
            cut: self.engine.was_cut,
            c25e8: self.car_25e8_25ec_25f0_25f4,
            direction: self.car.steer,
            matrix: self.car.orient,
            ang_vel: self.car.ang_vel,
            c2564_2570: self.step_body.as_ref().map_or([0; 4], |p| {
                [
                    p.body.car_2564,
                    p.body.car_2568,
                    p.body.car_256c,
                    p.body.car_2570,
                ]
            }),
            c2600: self.step_body.as_ref().map_or(self.car.state, |p| p.body.car_2600),
            c2108: self.car_2108,
        });
        // 7. The laps of the engine (the `CHECKPOINT` gates of the `.ls`, `CarTrackProgress`).
        self.sync_lap_cfg();
        let wheels = self.wheels_in_track();
        // The sector gate (`0x47ac43`, with the nodes of the previous step) and, after
        // `CarTrackProgress`, the clock.
        if !self.car.far {
            self.laps.step_sector_gate();
        }
        self.laps.dynamics_counters(&self.car);
        self.laps.step_with_wheels(self.world_position(), wheels, self.car.recovery);
        self.laps.counters_to_car(&mut self.car);
        if !self.car.far && !self.car.stopped {
            let c = self.count_before_dec();
            self.laps.clock_count_2540(c, self.car.finished);
        }
        // The lap and the node of the engine stay in the car (`+0x2534`/`+0x540`), as in the
        // original.
        self.car.lap = self.laps.lap();
        self.car.node = self.laps.progress.sim.node;
        self.car.lap_distance = self.laps.progress.sim.lap_distance;
        self.car.total_distance = self.laps.progress.sim.total_distance;
    }
}

/// The pure, testable loop: advances the fixed-step clock by `dt_s` seconds of real time and runs
/// the steps.
pub fn simulation_step(state: &mut RaceState, dt_s: f32) -> u32 {
    let n = state.clock.advance(dt_s);
    for _ in 0..n {
        state.one_step();
    }
    n
}

/// Runs exactly `steps` physics steps (without the clock): the shortcut of the tests.
#[cfg(test)]
pub fn simulation_steps(state: &mut RaceState, steps: u64) {
    for _ in 0..steps {
        state.one_step();
    }
}

// ---- The debug HUD ----

/// How many metres a world unit of the engine (`E`) has: about 24 m.
pub const METERS_PER_E: f32 = 24.0;

/// The numbers of the session, all from the engine: what the headless modes print.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hud {
    /// The speed in `u` of the game per step: `|vel| >> 6` (the `+0x2638`).
    pub speed_u_per_step: i32,
    /// The speed in `E` (world unit of the engine) per step.
    pub speed_and_per_step: f32,
    /// The same speed in `E`/s (x `SIM_HZ` steps per second).
    pub speed_and_per_s: f32,
    /// The speed in km/h (1 E is about 24 m, [`METERS_PER_E`]).
    pub speed_km_h: f32,
    /// The gear in use (`car.gear`; `0` = reverse).
    pub gear: i32,
    /// The simulated time in seconds (`steps x SIM_STEP`).
    pub time_s: f32,
    /// How many physics steps have run.
    pub steps: u64,
    /// The lap of the engine (`+0x2534`; the 1st is that of the start), by the gates of the `.ls`.
    pub lap: i32,
    /// The phase of the race: counting down / racing / finish line.
    pub phase: RacePhase,
    /// The gate where the car is, `(index, node of the .ls)`; `None` without gates.
    pub gate: Option<(usize, i32)>,
    /// The next gate, `(index, node of the .ls)`; `None` without gates.
    pub next_gate: Option<(usize, i32)>,
    /// The distance covered since the start, in `E` (the `x`/`z` plane).
    pub distance_e: f32,
    /// The deviation of the origin from the ground, in `E` (`None` = no road under the car). It
    /// comes from the resolved pose.
    pub ground_e_deviation: Option<f32>,
    /// How many of the 4 wheels found the ground in the last pose (`0` = pose not resolved).
    pub wheels_in_ground: u8,
}

/// How many wheels the model has.
pub const WHEELS: u8 = 4;

/// The text of the debug HUD: a pure function (tested without Bevy).
pub fn hud_text(h: &Hud, track: &str, car: &str) -> String {
    let deviation = match h.ground_e_deviation {
        Some(d) => format!("{d:.3} E from the road"),
        None => "NO road under the car".to_string(),
    };
    let gate = |p: Option<(usize, i32)>| match p {
        Some((i, node)) => format!("{i} (node {node} of the .ls)"),
        None => "none (no gates)".to_string(),
    };
    format!(
        "=== {track} / {car} ===\nphase: {}\nspeed: {} u/step  =  {:.5} E/step  =  {:.3} E/s  =  {:.1} km/h\ngear: {}   (car.gear, 0 = reverse)\ntime: {:.2} s   ({} steps of 1/30 s)\nlap: {}   (of the engine: +0x2534 by gate 0 of the .ls)\ngate: {}   |   next: {}\ndistance: {:.3} E   |   deviation: {deviation}\nwheels on the ground: {}/{WHEELS}",
        h.phase.name(),
        h.speed_u_per_step,
        h.speed_and_per_step,
        h.speed_and_per_s,
        h.speed_km_h,
        h.gear,
        h.time_s,
        h.steps,
        h.lap,
        gate(h.gate),
        gate(h.next_gate),
        h.distance_e,
        h.wheels_in_ground,
    )
}

/// The line with the choice of the session: track (name, dimensions and grid step), how many cars
/// and which one.
pub fn session_line(
    track: &str,
    dims: (u32, u32),
    this_step: f32,
    cars: usize,
    car: &str,
) -> String {
    format!(
        "session: track {track} ({}x{} cells of {this_step:.0} E), {cars} car(s) (including the player's), car {car}",
        dims.0, dims.1
    )
}

/// The longitudinal component (2) of the velocity in the reference of the car.
pub(crate) fn local_longitudinal(car: &CarState) -> i32 {
    car_traction::world_velocity_to_local(&car.orient, car.vel)[2]
}

/// What `CarUpdateBodyPlayer` computes with the basic functions and goes into `StepInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct StepBindings {
    /// `local_60/5c/58` = `step_omega_location` (`FUN_00448bf0`).
    pub local_60: i32,
    pub local_5c: i32,
    pub local_58: i32,
    /// `local_24/20/1c` = `rotate_to_location(orient, vel)` (l.807).
    pub local_24: i32,
    pub local_20: i32,
    pub local_1c: i32,
}

pub(crate) fn step_bindings(
    orient: &[i16; 9],
    vel: [i32; 3],
    ang_vel: [i32; 3],
) -> StepBindings {
    let w = crate::simulation_step::step_omega_location(orient, ang_vel);
    let v = lm24_data::car_step_closing::rotate_to_location(orient, vel);
    StepBindings {
        local_60: w[0],
        local_5c: w[1],
        local_58: w[2],
        local_24: v[0],
        local_20: v[1],
        local_1c: v[2],
    }
}

// ---- Helpers ----

/// The car at rest at `spot`, facing `direction`: the starting `CarState`.
pub(crate) fn car_in_rest(spot: [f32; 3], direction: [f32; 2]) -> CarState {
    let mut car = CarState::at_rest();
    car.driver = Driver::Player;
    car.gear = 1;
    car.engine_temp = TEMP_SYNTHETIC_START;
    // On the grid `+0x2534` (the lap) starts at 0, as in the original.
    car.lap = 0;
    car.pos = world_position(spot);
    car.prev_pos = car.pos;
    car.orient = direction_orientation(direction);
    car.previous_orient = car.orient;
    // `FUN_00421470` `0x4228f2`: a car that was set up (or restarted) starts with `+0x550` at 5.
    car.lod_550 = 5;
    car
}

/// The `nn` of `LMCARnn` (`car+0x5b4`, `FUN_00489240 @0x489376`), including 0.
pub(crate) fn model_number(name: &str) -> Option<i32> {
    let b = name.as_bytes();
    if b.len() < 7 || !b[..5].eq_ignore_ascii_case(b"LMCAR") {
        return None;
    }
    if !b[5].is_ascii_digit() || !b[6].is_ascii_digit() {
        return None;
    }
    Some((b[5] - b'0') as i32 * 10 + (b[6] - b'0') as i32)
}

/// Fills `car+0x2510` and `car+0x2514` from the model (`FUN_00486360`).
pub(crate) fn apply_model_adjustment(car: &mut CarState, car_name: &str) {
    if let Some(nn) = model_number(car_name) {
        (car.car_2510, car.car_2514) = lm24_data::car_suspension::model_adjustment_2510_2514(
            nn,
            lm24_data::car_suspension::ADJUSTMENT_2510_INITIAL,
        );
    }
}

impl RaceState {
    /// The globals that `FUN_0042b2d0` reads in this event: the rain ramp ([`Self::dat_6c1ab0`])
    /// and the hour of the day.
    pub fn tire_global(&self) -> lm24_data::wheel_car_tire::TireGlobal {
        let hour = self.dat_7062e0;
        let k = crate::race_constants::race_constants(self.race_length, false);
        lm24_data::wheel_car_tire::TireGlobal {
            // The wear (`[3]`) only goes down with `0x6eac28 == 1 && 0x6eae10 == 1`; otherwise the
            // block becomes new again in each step.
            eac28: i32::from(self.race_options.pits_on),
            eae10: i32::from(self.race_options.pro),
            fba20: k.d_6fba20,
            fba18: k.d_6fba18,
            fba1c: k.d_6fba1c,
            ..lm24_data::wheel_car_tire::TireGlobal::from_start(self.dat_6c1ab0, hour)
        }
    }
}

/// The world position (`E`) of a `pos` of the physics (Q6): `pos / (64 x 4096)`.
pub fn pos_world_position(pos: [i32; 3]) -> [f32; 3] {
    [
        pos[0] as f32 / WORLD_UNITS_PER_POS,
        pos[1] as f32 / WORLD_UNITS_PER_POS,
        pos[2] as f32 / WORLD_UNITS_PER_POS,
    ]
}

/// The world position (`f32`, in `E`) as the raw `pos` of the car: the inverse of the function
/// above.
pub(crate) fn world_position(p: [f32; 3]) -> [i32; 3] {
    [
        (p[0] * WORLD_UNITS_PER_POS) as i32,
        (p[1] * WORLD_UNITS_PER_POS) as i32,
        (p[2] * WORLD_UNITS_PER_POS) as i32,
    ]
}

/// The local->world matrix (9 `i16` Q12, in a row) that puts the longitudinal axis (local `z`) in
/// the direction `(dx, dz)`.
pub fn direction_orientation(direction: [f32; 2]) -> [i16; 9] {
    let (mut dx, mut dz) = (direction[0], direction[1]);
    let n = (dx * dx + dz * dz).sqrt();
    if n < 1e-6 {
        dx = 0.0;
        dz = 1.0;
    } else {
        dx /= n;
        dz /= n;
    }
    // The columns of R are the images of the local axes: col0 = x, col1 = y, col2 = z.
    let q = |v: f32| (v * 4096.0).round() as i16;
    [
        q(dz),
        q(0.0),
        q(dx),
        q(0.0),
        q(1.0),
        q(0.0),
        q(-dx),
        q(0.0),
        q(dz),
    ]
}

/// The height of the road under `(px, pz)`, from the ground tiles that contain the point in plan
/// and are horizontal.
pub fn road_height_in_ground(ground: &[GroundTriangle], px: f32, pz: f32) -> Option<f32> {
    let mut more_low: Option<f32> = None;
    let mut nearest: Option<(f32, f32)> = None;
    for t in ground {
        let n = t.plane.normal;
        if n[1].abs() < 0.7 {
            continue;
        }
        let v = t.vertices;
        let (cx, cz) = (
            (v[0][0] + v[1][0] + v[2][0]) / 3.0,
            (v[0][2] + v[1][2] + v[2][2]) / 3.0,
        );
        let plane = |x: f32, z: f32| (t.plane.d - n[0] * x - n[2] * z) / n[1];
        let d2 = (cx - px).powi(2) + (cz - pz).powi(2);
        if nearest.map(|(d, _)| d2 < d).unwrap_or(true) {
            nearest = Some((d2, plane(px, pz)));
        }
        // Does it contain the point in plan? (the sign of the side must be the same on the 3 sides)
        let side =
            |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (pz - a[2]) - (b[2] - a[2]) * (px - a[0]);
        let (s0, s1, s2) = (side(v[0], v[1]), side(v[1], v[2]), side(v[2], v[0]));
        let inside = (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0);
        if !inside {
            continue;
        }
        let y = plane(px, pz);
        if more_low.map(|m| y < m).unwrap_or(true) {
            more_low = Some(y);
        }
    }
    more_low.or(nearest.map(|(_, y)| y))
}

/// The geometry of the steering: the axles come from the positions of the wheels.
pub fn adjust_axes_wheels(cfg: &mut CarConfig, wheels: &[[i32; 3]]) {
    if let (Some(front), Some(behind)) = (axis_of_front(wheels), axis_of_behind(wheels)) {
        cfg.axis_front = front;
        cfg.axis_behind = behind;
        cfg.yaw_inertia = (front + behind) * (front + behind) / 12;
    }
}

/// The distance to the front axle (in `u`): the largest longitudinal position of the wheels
/// (`wheels[i][2]`).
pub fn axis_of_front(wheels: &[[i32; 3]]) -> Option<i32> {
    wheels.iter().map(|r| r[2]).max().filter(|z| *z > 0)
}

/// The distance to the rear axle (in `u`): the size of the smallest longitudinal position of the
/// wheels.
pub fn axis_of_behind(wheels: &[[i32; 3]]) -> Option<i32> {
    wheels
        .iter()
        .map(|r| r[2])
        .min()
        .filter(|z| *z < 0)
        .map(|z| -z)
}

/// Is there road (a horizontal tile) containing `(px, pz)` in plan?
pub fn has_ground_in(ground: &[GroundTriangle], px: f32, pz: f32) -> bool {
    ground.iter().any(|t| {
        if t.plane.normal[1].abs() < 0.7 {
            return false;
        }
        let v = t.vertices;
        let side =
            |a: [f32; 3], b: [f32; 3]| (b[0] - a[0]) * (pz - a[2]) - (b[2] - a[2]) * (px - a[0]);
        let (s0, s1, s2) = (side(v[0], v[1]), side(v[1], v[2]), side(v[2], v[0]));
        (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0)
    })
}

/// Reads `Data\COS.BIN` of the installation; without the file, builds the exact tables of the `cos`
/// module.
pub fn read_trig(root: &Path) -> CosFile {
    let path = game_dir::data_dir(root).join("COS.BIN");
    match CosFile::open(&path) {
        Ok(c) => c,
        Err(_) => CosFile {
            sin: (0..ENTRIES).map(cos::sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos::cos_of_sin_exact).collect(),
        },
    }
}

/// The constants of the step.
pub fn car_config(root: &Path, car_name: &str) -> CarConfig {
    // `wheel_air_factor` is `DAT_006fb76c = 0x400`: compared with the puncture accumulator `[6]` of
    // the tyres.
    let mut cfg = CarConfig::default();
    cfg.recovery_base = -0x400_000;
    // `car+0x2158` (the gain of the torque `+0x7c` of `CarDynamics`): 64 in the game.
    cfg.lateral_gain = CAR_2158_MEASURED;
    // `DAT_006f57f0` and `DAT_006fb780` (`FUN_00455320`): the rear and front damage in the torque
    // `+0x7c`.
    cfg.diff_back_coef = 0xc00;
    cfg.diff_front_coef = 13_000;
    cfg.traction_coef = 0;
    let path = game_dir::data_dir(root)
        .join("lmcars")
        .join("Settings")
        .join(format!("{car_name}.car"));
    if let Ok(s) = CarSettings::open(&path) {
        let fields = s.sanitized();
        if fields.iter().any(|v| *v != 0) {
            // `+0x2114 = field06 * 50 + field07` and `+0x2118 = +0x2114 >> 1`
            // (`0x486575..0x486588`).
            cfg.engine_force_coef_worn = fields[6] * 50 + fields[7];
            cfg.engine_force_coef = cfg.engine_force_coef_worn >> 1;
        }
    }
    cfg
}

/// The 27 fields of the player's `.car` (`None` if the file does not open).
pub fn car_fields(root: &Path, car_name: &str) -> Option<[i32; 27]> {
    let path = game_dir::data_dir(root)
        .join("lmcars")
        .join("Settings")
        .join(format!("{car_name}.car"));
    CarSettings::open(&path).ok().map(|s| s.sanitized())
}

/// The track number of `DAT_006eac30` from the name (`"track02"` -> 2). `AISPEED` compares with it.
pub fn track_number(track: &str) -> Option<i32> {
    let d: String = track.chars().rev().take_while(|c| c.is_ascii_digit()).collect();
    let n: i32 = d.chars().rev().collect::<String>().parse().ok()?;
    Some(if n < 0x15 { n } else { n - 0x14 })
}

/// The `+0x5a0` of `MAXSPEED v` (`RunLevelScript`): `((v*0x2d2a8 / 3600)*0x40) / 30`.
pub fn maxspeed_cap(v: i32) -> i32 {
    let d = |x: i32, y: i32| x.wrapping_div(y).wrapping_add(x.wrapping_rem(y) >> 31);
    d(d(v.wrapping_mul(0x2d2a8), 3600).wrapping_mul(0x40), 30)
}

/// The `ConfigAi` of a car, as the original leaves it after the `CAR` command of `lmcars.ls`.
pub fn field_config_ai(
    fields: &[i32; 27],
    ls: Option<&lm24_data::ls::LevelScript>,
    model: &str,
    track: Option<i32>,
) -> lm24_engine::ai::ConfigAi {
    let mut cfg = lm24_engine::ai::ConfigAi {
        base_throttle: (fields[13] >> 12) + (2 - fields[6]) * 2,
        red_zone: fields[22] >> 12,
        speed_scale: fields[26],
        speed_cap: 0x8d51,
        bump: 0,
        field_2154: CAR_2154_FIXED,
        ..lm24_engine::ai::ConfigAi::default()
    };
    let Some(ls) = ls else {
        return cfg;
    };
    let mut in_block = false;
    for c in &ls.commands {
        match c.keyword.as_str() {
            "CAR" => {
                in_block = (0..2).any(|i| c.arg(i).is_some_and(|m| m.eq_ignore_ascii_case(model)));
            }
            "AISPEED" if in_block => {
                if let (Some(t), Some(v)) = (c.arg_i64(0), c.arg_i64(1)) {
                    if Some(t as i32) == track {
                        cfg.speed_scale = v as i32;
                    }
                }
            }
            "MAXSPEED" if in_block => {
                if let Some(v) = c.arg_i64(0) {
                    cfg.speed_cap = maxspeed_cap(v as i32);
                }
            }
            _ => {}
        }
    }
    cfg
}

/// [`field_config_ai`] with the `.car` and the `lmcars.ls` of the installation. `None` without the
/// `.car`.
pub fn car_config_ai(
    root: &Path,
    car_name: &str,
    track: &str,
) -> Option<lm24_engine::ai::ConfigAi> {
    let fields = car_fields(root, car_name)?;
    let ls =
        lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
            .ok();
    Some(field_config_ai(&fields, ls.as_ref(), car_name, track_number(track)))
}

/// The starting `+0x24f0` of a car: the `QUALIFY <track> t1 t2 t3` of its `CAR` block
/// (`RunLevelScript`).
pub fn controls_qualify(
    ls: Option<&lm24_data::ls::LevelScript>,
    model: &str,
    track: Option<i32>,
) -> i32 {
    let mut t = crate::qualifying::WITHOUT_QUALIFY_24F0;
    let Some(ls) = ls else {
        return t;
    };
    let mut in_block = false;
    for c in &ls.commands {
        match c.keyword.as_str() {
            "CAR" => {
                in_block = (0..2).any(|i| c.arg(i).is_some_and(|m| m.eq_ignore_ascii_case(model)));
            }
            "QUALIFY" if in_block => {
                if let (Some(p), Some(v)) = (c.arg_i64(0), c.arg_i64(1)) {
                    if Some(p as i32) == track {
                        t = v as i32;
                    }
                }
            }
            _ => {}
        }
    }
    t
}

/// [`controls_qualify`] with the `lmcars.ls` of the installation.
pub fn car_qualify(root: &Path, car_name: &str, track: &str) -> i32 {
    let ls =
        lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
            .ok();
    controls_qualify(ls.as_ref(), car_name, track_number(track))
}

/// `PlayerDrive` (`car+0x2154 = 1`): `0x28` to add to `local_2c` with the throttle pressed and a
/// rear wheel in the air.
fn rear_sum_in_air(
    throttle: i32,
    probes: Option<&[Option<lm24_engine::ground::GroundContact>; 4]>,
) -> i32 {
    let in_air = probes.is_some_and(|c| c[2].is_none() || c[3].is_none());
    if throttle > 0 && in_air {
        0x28
    } else {
        0
    }
}

/// The geometry of the player's wheels: `CG1` of `lmcars.ls` + `.car` + mesh + wheels.
#[cfg(test)]
pub fn player_geometry(
    root: &Path,
    car_name: &str,
    car: &lm24_engine::car::Car,
) -> Option<WheelGeometry> {
    geometry_sources(root, car_name, car).map(|(g, _)| g)
}

/// `(i_var33, i_var14, wheel_2770, wheel_2774)` of `StepInput` from the geometry.
pub fn lateral_and_rear_wheels(g: Option<&WheelGeometry>) -> (i32, i32, [i32; 3], [i32; 3]) {
    let Some(b) = g.and_then(|g| g.blocks) else {
        return (0, 0, [0; 3], [0; 3]);
    };
    let (i33, i14) = lm24_data::car_body_step::lateral_i_var33_i_var14(b.x[1], b.x[3]);
    (i33, i14, [i14, b.y[2], b.z[2]], [b.x[3], b.y[3], b.z[3]])
}

/// Geometry + the adjustment of the heights (table `car+0x21d0`).
pub fn geometry_sources(
    root: &Path,
    car_name: &str,
    car: &lm24_engine::car::Car,
) -> Option<(WheelGeometry, HeightAdjustment)> {
    use lm24_engine::car::{Axis, Side};
    let ls =
        lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
            .ok()?;
    let cg1 = lm24_data::car_recenter::car_cg1(&ls, car_name)?;
    let s = CarSettings::open(
        game_dir::data_dir(root)
            .join("lmcars")
            .join("Settings")
            .join(format!("{car_name}.car")),
    )
    .ok()?;
    let c = s.sanitized();
    let order = [
        (Side::Left, Axis::Front),
        (Side::Right, Axis::Front),
        (Side::Left, Axis::Behind),
        (Side::Right, Axis::Behind),
    ];
    let mut wheels = [[0i32; 2]; 4];
    let mut x_payload = [0i32; 4];
    let mut r134 = [0i16; 4];
    for (i, (l, e)) in order.iter().enumerate() {
        let r = car.wheel(*l, *e)?;
        wheels[i] = [r.position_q12[1], r.position_q12[2]];
        x_payload[i] = r.position_q12[0];
        r134[i] = r.wheel_134;
    }
    let ymin = i32::from(car.mesh.bounds[2]);
    let g = lm24_data::car_recenter::car_geometry(wheels, r134, ymin, cg1, c[3], c[4], c[5]);
    let blocks = lm24_data::car_recenter::block_positions(x_payload, wheels, ymin, cg1);
    let (c210c, c2110) = lm24_data::car_recenter::car_210c_2110(g.z_front, g.z_behind, c[1], c[2]);
    let table = lm24_data::car_table_21d0::compute_table_21d0(
        &read_trig(root),
        &lm24_data::car_table_21d0::ParametersTable21D0 {
            car_20fc: g.car_20fc,
            car_2100: g.car_2100,
            car_2104: 0xdac,
            car_210c: c210c,
            car_2110: c2110,
        },
    );
    // `FUN_00427d90` (tables `0x22a8`/`0x23c8`). `car+8` = `field_11 >> 6`.
    let (obj_2768_20, obj_2770_20) =
        lm24_data::car_body_step::lateral_i_var33_i_var14(blocks.x[1], blocks.x[3]);
    let (tab_pitching, tab_sway) = lm24_data::car_tables_22a8_23c8::compute_tables(
        &read_trig(root),
        &lm24_data::car_tables_22a8_23c8::TableParameters {
            car_08: lm24_data::car_fields::inertia(c[11]),
            car_20fc: g.car_20fc,
            car_2100: g.car_2100,
            car_2104: 0xdac,
            car_210c: c210c,
            car_2110: c2110,
            obj_2768_20,
            obj_2768_28: blocks.z[0],
            obj_2770_20,
            obj_2770_28: blocks.z[2],
        },
    );
    Some((
        WheelGeometry {
            car_20ec: g.car_20ec,
            car_20f0: g.car_20f0,
            car_20f4: g.car_20f4,
            car_20f8: g.car_20f8,
            car_20fc: g.car_20fc,
            car_2100: g.car_2100,
            wheel_134: g.wheel_134,
            blocks: Some(blocks),
        },
        HeightAdjustment {
            table,
            tab_pitching,
            tab_sway,
        },
    ))
}

/// The recentring of the model for the drawing (`FUN_004551e0`, called by `FUN_00489240` with the
/// `CG1 a b` of `lmcars.ls`).
pub fn recenter_from_drawing(
    root: &Path,
    car_name: &str,
    car: &lm24_engine::car::Car,
) -> Option<(i32, i32)> {
    use lm24_engine::car::{Axis, Side};
    let ls =
        lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
            .ok()?;
    let cg1 = lm24_data::car_recenter::car_cg1(&ls, car_name)?;
    let z = |side, axis| car.wheel(side, axis).map(|r| r.position_q12[2]);
    let (zf, zt) = (
        z(Side::Left, Axis::Front)?,
        z(Side::Left, Axis::Behind)?,
    );
    let ymin = i32::from(car.mesh.bounds[2]);
    Some(lm24_data::car_recenter::displacements(ymin, zf, zt, cg1))
}

/// The measured heights of the probes: `ProbeHeights::from_tuning` with the 27 tunings.
pub fn car_measure_probes(
    root: &Path,
    car_name: &str,
    car: &lm24_engine::car::Car,
    g: &WheelGeometry,
) -> Option<(lm24_engine::car::ProbeHeights, [i16; 2])> {
    use lm24_engine::car::{Axis, Side};
    let ls =
        lm24_data::ls::LevelScript::open(game_dir::data_dir(root).join("lmcars").join("lmcars.ls"))
            .ok()?;
    let cg1 = lm24_data::car_recenter::car_cg1(&ls, car_name)?;
    let s = CarSettings::open(
        game_dir::data_dir(root)
            .join("lmcars")
            .join("Settings")
            .join(format!("{car_name}.car")),
    )
    .ok()?;
    let p = s.sanitized();
    let z = |side, axis| car.wheel(side, axis).map(|r| r.position_q12[2]);
    let (zf, zt) = (
        z(Side::Left, Axis::Front)?,
        z(Side::Left, Axis::Behind)?,
    );
    let (miny, maxy) = (
        i32::from(car.mesh.bounds[2]),
        i32::from(car.mesh.bounds[3]),
    );
    let (sy, _) = lm24_data::car_recenter::displacements(miny, zf, zt, cg1);
    let alt = lm24_engine::car::ProbeHeights::from_tuning(&p, g.car_20ec, g.wheel_134[0]);
    Some((alt, [(miny - sy) as i16, (maxy - sy) as i16]))
}

/// The engine of the player from the tuning of the `.car`: `+0x20e0/+0x20e4/+0x20e8`, `r[n]` and
/// the others.
pub fn car_engine(root: &Path, car_name: &str, tire_e_radius: f32) -> sim::PlayerEngine {
    let perimeter = (tire_e_radius as f64
        * (WORLD_UNITS_PER_POS / UNITS_PER_POS) as f64
        * 0x274 as f64
        / 100.0) as i32;
    let path = game_dir::data_dir(root)
        .join("lmcars")
        .join("Settings")
        .join(format!("{car_name}.car"));
    match CarSettings::open(&path) {
        Ok(s) => {
            let fields = s.sanitized();
            if fields.iter().any(|v| *v != 0) {
                return sim::PlayerEngine::from_tuning(&fields, perimeter);
            }
            sim::PlayerEngine::default()
        }
        Err(_) => sim::PlayerEngine::default(),
    }
}

// ===========================================================================
// O LM24_SMOKE (headless)
// ===========================================================================

/// `LM24_SMOKE=<seconds>`: runs the loop without a window for N seconds of simulated time, with a
/// fixed input.
pub fn run_smoke(seconds: f32) -> i32 {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        println!("[skip] no game installation in {}", root.display());
        return 0;
    }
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

    let mut state = RaceState::from_world(&world, &root, &car_name);

    // The fixed input: full throttle with the default key of action 1.
    let sc = KEYBOARD_DEFAULTS[0];
    state.input.device = Device::new();
    state.input.device.load_key(sc);
    // `LM24_SMOKE_AUTOMATIC=1`: the race with the automatic gearbox (as in the choice screen).
    if std::env::var_os("LM24_SMOKE_AUTOMATIC").is_some_and(|v| v == "1") {
        state.input.automatic = true;
    }

    // The start/input of the report.
    let p0 = state.world_position();
    let initial_deviation = road_deviation(&world.track, p0);
    // The pose at the start (before the car moves).
    let initial_pose = lm24_engine::car::resolve_wheel_pose(
        &state.wheels,
        &state.in_world(),
        &state.ground,
        &state.params,
    );

    println!("== LM24_SMOKE ==");
    println!("installation: {}", root.display());
    println!("track: {} ({:?})", world.track.name, world.track.dims);
    // The choice of the session, by the same function as the app with a window.
    println!(
        "{}",
        session_line(
            &world.track.name,
            world.track.dims,
            world.track.this_step,
            1,
            &car_name
        )
    );
    println!(
        "car: {car_name} (modelled wheels: {})",
        state.wheels.len()
    );
    println!("simulated seconds: {seconds}");
    println!("input: full throttle (key {sc:#x}), steering 0");

    let target = (seconds.max(0.0) * SIM_HZ as f32).round() as u64;
    let mut guards = 0u64;
    // One HUD line per simulated second.
    let mut next = SIM_HZ as u64;
    // The simulated time is counted in STEPS (1/30 s each): the physics has a fixed step.
    while state.steps < target && guards < target * 3 + 100 {
        simulation_step(&mut state, SIM_STEP);
        guards += 1;
        if state.steps >= next {
            next += SIM_HZ as u64;
            let h = state.hud();
            let p = state.world_position();
            println!(
                "  HUD t={:>4.2} s: {:>4} u/step | {:>7.3} E/s | {:>6.1} km/h | gear {} | {:.2} E | lap {} | wheels {}/4 | pos ({:.2}, {:.2})",
                h.time_s,
                h.speed_u_per_step,
                h.speed_and_per_s,
                h.speed_km_h,
                h.gear,
                h.distance_e,
                h.lap,
                h.wheels_in_ground,
                p[0],
                p[2],
            );
        }
    }

    let p1 = state.world_position();
    let dist = state.walked_distance();

    println!("steps: {}", state.steps);
    println!(
        "speed: {:.5} E/step = {:.3} E/s  (raw vel {:?}, |v|>>6 = {} u/step of the engine)",
        state.speed_per_step(),
        state.speed_per_step() * SIM_HZ as f32,
        state.car.vel,
        state.car.speed_mag
    );
    println!(
        "starting position (world): [{:.3}, {:.3}, {:.3}]",
        p0[0], p0[1], p0[2]
    );
    println!(
        "final position    (world): [{:.3}, {:.3}, {:.3}]",
        p1[0], p1[1], p1[2]
    );
    println!("distance covered: {dist:.3} E");
    // The `y` against the road: a vertical probe at the car against the real ground of the track.
    match road_deviation(&world.track, p1) {
        Some(d) => println!(
            "y against the road: start {}, at the end origin {:.3}, deviation at the end {d:.3} E",
            initial_deviation
                .map(|d| format!("{d:.3} E"))
                .unwrap_or_else(|| "no ground".into()),
            p1[1]
        ),
        None => println!(
            "y against the road: start {}; at the end **no road under the car** (it moved {dist:.2} E; the track is about {:.0} E wide)",
            initial_deviation
                .map(|d| format!("{d:.3} E"))
                .unwrap_or_else(|| "no ground".into()),
            world.track.dims.0 as f32 * world.track.this_step,
        ),
    }
    if let Some(pose) = &state.pose {
        println!(
            "pose: {} of 4 wheels on the ground, mean of the contacts {:?}",
            pose.wheels_in_ground, pose.mean_value
        );
    }
    println!(
        "pose at the start: {} of 4 wheels on the ground, deviation of the origin from the ground {:?} E, mean {:?}",
        initial_pose.wheels_in_ground,
        initial_deviation.map(|d| format!("{d:.4}")),
        initial_pose.mean_value
    );
    // The debug HUD: the same numbers that the app has.
    println!("== HUD (the numbers of the engine) ==");
    println!(
        "{}",
        hud_text(&state.hud(), &world.track.name, &car_name)
    );
    println!("result: OK (distance {dist:.3} E > 0)");
    0
}

/// The deviation (`y` of the origin - surface) from the road under a car: a vertical probe of 1 u
/// up and down.
fn road_deviation(track: &lm24_engine::world::Track, p: [f32; 3]) -> Option<f32> {
    let c = track.wheel_contact([p[0], p[1] + 1.0, p[2]], [p[0], p[1] - 1.0, p[2]])?;
    Some(p[1] - c.point[1])
}

// ---- Tests ----

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore]
    fn vertical_faces_per_material() {
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no TRACK02");
            return;
        };
        let e = RaceState::from_world(&world, &root, "LMCAR02");
        let mut per_: std::collections::BTreeMap<(u8, u8, i32, bool), (usize, f32)> = Default::default();
        for t in &e.ground {
            let ny = t.plane.normal[1].abs();
            if ny > 0.5 {
                continue;
            }
            let ys = t.vertices.map(|v| v[1]);
            let alt = ys.iter().cloned().fold(f32::MIN, f32::max) - ys.iter().cloned().fold(f32::MAX, f32::min);
            let k = (t.material_code, t.flags & 0x1f, t.material, !lm24_engine::ground::flattened_normal_in_contact(t.material_code));
            let x = per_.entry(k).or_default();
            x.0 += 1;
            x.1 += alt;
        }
        println!("mat_code flags&1f material solid | faces mean_height");
        for ((c, f, m, only), (n, a)) in per_ {
            println!("{c:>3} {f:>3} {m:>4} {only:>5} | {n:>6} {:.3}", a / n as f32);
        }
    }

    #[test]
    #[ignore]
    fn play_game_streak_change() {
        let Ok(path) = std::env::var("LM24_GAME_TRACE") else {
            println!("[skip] no LM24_GAME_TRACE");
            return;
        };
        let env_n = |k: &str, d: usize| -> usize {
            std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
        };
        let (from, n_steps) = (env_n("LM24_REPLAY_FROM", 3103), env_n("LM24_REPLAY_N", 114));
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no TRACK02");
            return;
        };
        let text = std::fs::read_to_string(&path).expect("csv");
        let mut lines = text.lines();
        let cab: Vec<&str> = lines.next().unwrap().split(',').collect();
        let col = |n: &str| cab.iter().position(|c| *c == n).unwrap_or_else(|| panic!("{n}"));
        let rows: Vec<Vec<i32>> = lines
            .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(0)).collect())
            .collect();
        let g = |r: &Vec<i32>, n: &str| r[col(n)];
        let m_cols = ["m_a4", "m_a6", "m_a8", "m_aa", "m_ac", "m_ae", "m_b0", "m_b2", "m_b4"];
        let h = |r: &Vec<i32>| [g(r, "c25e8"), g(r, "c25ec"), g(r, "c25f0"), g(r, "c25f4")];
        let mut e = RaceState::from_world(&world, &root, "LMCAR02");
        e.car.bias = lm24_data::car_fields::inertia(car_fields(&root, "LMCAR02").expect(".car")[11]);
        let base_pos = e.car.pos;
        let r0 = &rows[0];
        let mut t = [
            base_pos[0] - g(r0, "pos_x_18"),
            base_pos[1] - g(r0, "pos_y_1c"),
            base_pos[2] - g(r0, "pos_z_20"),
        ];
        e.collision_options.player_body = true;
        e.collision_options.write_step_in_car = true;
        e.collision_options.new_regime = true;
        e.car.drag_wear_coef = e.engine.wear_drag;
        let by_line = |e: &mut RaceState, r: &Vec<i32>, t: [i32; 3]| {
            e.car.pos = [g(r, "pos_x_18") + t[0], g(r, "pos_y_1c") + t[1], g(r, "pos_z_20") + t[2]];
            e.car.vel = [g(r, "vel_x_30"), g(r, "vel_y_34"), g(r, "vel_z_38")];
            e.car.ang_vel = [g(r, "w_8c"), g(r, "w_90"), g(r, "w_94")];
            for (k, c) in m_cols.iter().enumerate() {
                e.car.orient[k] = g(r, c) as i16;
            }
            e.car.gear = g(r, "marcha_2520");
            e.car.steer = g(r, "dir_25b4");
            e.car.state = g(r, "c2600");
            e.car_25e8_25ec_25f0_25f4 = h(r);
            e.flags_25fc_25ff = [1; 4];
            e.car_2108 = g(r, "c2108");
            e.engine.rpm = g(r, "rpm_2524");
            e.engine.current = g(r, "rpm_2524");
            e.engine.wheelspin = g(r, "patin_2190");
            e.engine.was_cut = g(r, "corte_20a0") != 0;
            e.car_24f8 = g(r, "acel_24f8");
            e.car_2500 = g(r, "trav_2500");
            e.car_262c_previous = g(r, "v_long_262c");
            e.car_4ac_body = g(r, "v_rodas_4ac");
            e.cache_probes = Default::default();
        };
        for _ in 0..6 {
            by_line(&mut e, r0, t);
            let Some(r) = e.heights_per_wheel_with(false) else { break };
            let dh: i32 = (0..4).map(|k| r.outputs[k].height - h(r0)[k]).sum::<i32>() / 4;
            if dh.abs() < 2 {
                break;
            }
            t[1] -= dh;
        }
        e.released_start = true;
        e.count = -100;
        by_line(&mut e, &rows[from], t);
        let body_box = std::env::var_os("LM24_REPLAY_BOX").is_some();
        e.input.automatic = body_box;
        e.car_25d0 = 0;
        let step_step = std::env::var_os("LM24_REPLAY_STEP").is_some();
        let heading = |m: [i16; 9]| (f64::from(m[2])).atan2(f64::from(m[8])).to_degrees();
        println!("stretch {from}..{} (translation {t:?})", from + n_steps);
        for k in 1..=n_steps {
            let Some(r) = rows.get(from + k) else { break };
            if step_step && k > 1 {
                let (current, a25d0) = (e.engine.current, e.car_25d0);
                by_line(&mut e, &rows[from + k - 1], t);
                e.engine.current = current;
                e.car_25d0 = a25d0;
            }
            let mut inp = lm24_data::car_sim::StepInputs::default();
            inp.throttle = g(r, "acel_24f8");
            inp.brake = g(r, "trav_2500");
            inp.gear = if body_box { e.car.gear } else { g(r, "marcha_2520") };
            inp.steer = g(r, "dir_25b4");
            sim::step_only_dynamics(&mut e.car, &e.cfg, &inp, &e.trig);
            e.car.steer = g(r, "dir_25b4");
            let request = if g(r, "marcha_2520") == 0 && g(r, "trav_2500") > 0 {
                0
            } else if body_box && g(r, "acel_24f8") > 0 {
                0xF00
            } else {
                g(r, "acel_24f8")
            };
            e.regime_step(request, g(r, "trav_2500"), None);
            if !body_box {
                e.car_24f8 = g(r, "acel_24f8");
            }
            e.car_2500 = g(r, "trav_2500");
            let a25a0 = e.car_25a0;
            e.player_player_body();
            if let Some(p) = e.step_body.as_ref().filter(|p| p.executed) {
                e.engine.rpm = p.limiter.car_2524;
                e.engine.was_cut = p.limiter.car_20a0;
                e.engine.previous = p.limiter.car_252c;
                e.engine.current = p.limiter.car_2528;
                e.engine.wheelspin = p.car_2190;
                e.car_4ac_body = p.car_4ac;
                e.car_25a8_body = p.body.car_25a8.unwrap_or(e.car_25a8_body);
            }
            if std::env::var_os("LM24_DIAG_WHEELS").is_some() && k <= 4 {
                if let Some(p) = e.step_body.as_ref() {
                    for (q, w) in p.wheels.iter().enumerate() {
                        println!("   wheel {q}: 190 {} 188 {} 178 {:?} 18c {:?}", w.location_accumulator_190, w.local_188, w.local_178, w.local_18c);
                    }
                }
            }
            if step_step {
                let mut mj = [0i16; 9];
                for (q, c) in m_cols.iter().enumerate() {
                    mj[q] = g(r, c) as i16;
                }
                let vj = [g(r, "vel_x_30"), g(r, "vel_y_34"), g(r, "vel_z_38")];
                let lj = lm24_data::car_traction::world_velocity_to_local(&mj, vj);
                let la = lm24_data::car_traction::world_velocity_to_local(&mj, e.car.vel);
                let p = e.step_body.as_ref();
                println!(
                    "E;{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{};{}",
                    from + k, g(r, "marcha_2520"), g(r, "acel_24f8"), g(r, "trav_2500"), g(r, "dir_25b4"),
                    lj[0], lj[1], lj[2], la[0] - lj[0], la[1] - lj[1], la[2] - lj[2],
                    e.car.ang_vel[0] - g(r, "w_8c"), e.car.ang_vel[1] - g(r, "w_90"), e.car.ang_vel[2] - g(r, "w_94"),
                    g(r, "v_rodas_4ac"), e.car_4ac_body - g(r, "v_rodas_4ac"),
                    e.engine.rpm - g(r, "rpm_2524"), g(r, "patin_2190"), e.engine.wheelspin - g(r, "patin_2190"),
                    p.map_or(0, |p| (0..4).map(|q| e.car_25e8_25ec_25f0_25f4[q] - h(r)[q]).map(i32::abs).max().unwrap_or(0) * i32::from(p.executed)),
                );
                continue;
            }
            if k % 5 == 0 || k == n_steps || k <= 12 || std::env::var_os("LM24_REPLAY_ALL").is_some() {
                let v_app = local_longitudinal(&e.car);
                let gp = [g(r, "pos_x_18") + t[0], g(r, "pos_z_20") + t[2]];
                let dpos = (((e.car.pos[0] - gp[0]) as f64).hypot((e.car.pos[2] - gp[1]) as f64)
                    / 64.0) as i32;
                let mut mj = [0i16; 9];
                for (q, c) in m_cols.iter().enumerate() {
                    mj[q] = g(r, c) as i16;
                }
                println!(
                    "+{k:>3} g{}/{} brk {:>4} steer {:>4} | v game {:>6} app {:>6} | rpm g {:>5} a {:>5} | h g {:?} a {:?} | heading g {:>7.2} a {:>7.2} | dpos {dpos} u | 2600 g {} a {} | 2108 g {} a {} | vy g {} a {} | 4ac g {} a {} | 2190 g {} a {} | 25d0 {} | 25a0 {} | 2508 {} 251a {} 2519 {}",
                    g(r, "marcha_2520"), e.car.gear, g(r, "trav_2500"), g(r, "dir_25b4"),
                    g(r, "v_long_262c"), v_app, g(r, "rpm_2524"), e.engine.rpm,
                    h(r), e.car_25e8_25ec_25f0_25f4, heading(mj), heading(e.car.orient),
                    g(r, "c2600"), e.car.state, g(r, "c2108"), e.car_2108, g(r, "vel_y_34"), e.car.vel[1], g(r, "v_rodas_4ac"), e.car_4ac_body, g(r, "patin_2190"), e.engine.wheelspin, e.car_25d0, a25a0, e.car_2508, e.car_251a, e.car_2519,
                );
            }
        }
    }

    #[test]
    #[ignore]
    fn play_one_game_streak_step() {
        let Ok(path) = std::env::var("LM24_GAME_TRACE") else {
            println!("[skip] no LM24_GAME_TRACE");
            return;
        };
        let root = game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no TRACK02");
            return;
        };
        let text = std::fs::read_to_string(&path).expect("csv");
        let mut lines = text.lines();
        let cab: Vec<&str> = lines.next().unwrap().split(',').collect();
        let col = |n: &str| cab.iter().position(|c| *c == n).unwrap_or_else(|| panic!("{n}"));
        let rows: Vec<Vec<i32>> = lines
            .map(|l| l.split(',').map(|v| v.trim().parse().unwrap_or(0)).collect())
            .collect();
        let g = |r: &Vec<i32>, n: &str| r[col(n)];
        let mut e = RaceState::from_world(&world, &root, "LMCAR02");
        e.car.bias = lm24_data::car_fields::inertia(car_fields(&root, "LMCAR02").expect(".car")[11]);
        let base_pos = e.car.pos;
        let r0 = &rows[0];
        let mut t = [
            base_pos[0] - g(r0, "pos_x_18"),
            base_pos[1] - g(r0, "pos_y_1c"),
            base_pos[2] - g(r0, "pos_z_20"),
        ];
        for _ in 0..6 {
            e.collision_options.player_body = true;
            e.car.pos = [
                g(r0, "pos_x_18") + t[0],
                g(r0, "pos_y_1c") + t[1],
                g(r0, "pos_z_20") + t[2],
            ];
            for (k, c) in ["m_a4", "m_a6", "m_a8", "m_aa", "m_ac", "m_ae", "m_b0", "m_b2", "m_b4"]
                .iter()
                .enumerate()
            {
                e.car.orient[k] = g(r0, c) as i16;
            }
            e.car_25e8_25ec_25f0_25f4 = [g(r0, "c25e8"), g(r0, "c25ec"), g(r0, "c25f0"), g(r0, "c25f4")];
            e.flags_25fc_25ff = [1; 4];
            e.cache_probes = Default::default();
            let Some(r) = e.heights_per_wheel_with(false) else { break };
            let game = [g(r0, "c25e8"), g(r0, "c25ec"), g(r0, "c25f0"), g(r0, "c25f4")];
            let dh: i32 = (0..4).map(|k| r.outputs[k].height - game[k]).sum::<i32>() / 4;
            println!("y calibration: heights app {:?} game {game:?} -> dy {dh}", r.outputs.map(|s| s.height));
            if dh.abs() < 2 {
                break;
            }
            t[1] -= dh;
        }
        println!("translation game->app: {t:?}");
        let m_cols = ["m_a4", "m_a6", "m_a8", "m_aa", "m_ac", "m_ae", "m_b0", "m_b2", "m_b4"];
        let limit: usize = std::env::var("LM24_TRACE_TO")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1000);
        let mut n = 0;
        let since: usize = std::env::var("LM24_TRACE_FROM")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        for i in since..rows.len().saturating_sub(1).min(limit) {
            let (a, b) = (&rows[i], &rows[i + 1]);
            let braking = std::env::var_os("LM24_BRAKE_FILTER").is_some();
            let direction = std::env::var_os("LM24_STEERING_FILTER").is_some();
            let pedal_ok = if direction {
                g(a, "dir_25b4") != 0
            } else if braking {
                g(a, "trav_2500") >= 3000 && g(a, "acel_24f8") == 0
            } else {
                g(a, "acel_24f8") >= 3000
            };
            if g(a, "marcha_2520") < 1
                || !pedal_ok
                || g(a, "c2600") != 4
                || (!direction && g(a, "dir_25b4") != 0)
                || g(b, "step") != g(a, "step") + 1
                || i % 5 != 0
            {
                continue;
            }
            e.collision_options.player_body = true;
            e.collision_options.write_step_in_car = true;
            e.collision_options.new_regime = true;
            e.car.drag_wear_coef = e.engine.wear_drag;
            e.released_start = true;
            e.count = -100;
            e.car.pos = [
                g(a, "pos_x_18") + t[0],
                g(a, "pos_y_1c") + t[1],
                g(a, "pos_z_20") + t[2],
            ];
            e.car.vel = [g(a, "vel_x_30"), g(a, "vel_y_34"), g(a, "vel_z_38")];
            e.car.ang_vel = [g(a, "w_8c"), g(a, "w_90"), g(a, "w_94")];
            for (k, c) in m_cols.iter().enumerate() {
                e.car.orient[k] = g(a, c) as i16;
            }
            e.car.gear = g(a, "marcha_2520");
            e.car.steer = g(a, "dir_25b4");
            e.car.state = g(a, "c2600");
            e.car_25e8_25ec_25f0_25f4 = [g(a, "c25e8"), g(a, "c25ec"), g(a, "c25f0"), g(a, "c25f4")];
            e.flags_25fc_25ff = [1; 4];
            e.car_2108 = g(a, "c2108");
            e.engine.rpm = g(a, "rpm_2524");
            e.engine.current = g(a, "rpm_2524");
            e.engine.wheelspin = g(a, "patin_2190");
            e.engine.was_cut = g(a, "corte_20a0") != 0;
            e.car_24f8 = g(a, "acel_24f8");
            e.car_2500 = g(a, "trav_2500");
            e.car_262c_previous = g(a, "v_long_262c");
            e.car_4ac_body = g(a, "v_rodas_4ac");
            e.cache_probes = Default::default();
            let before_y = e.world_position()[1];
            let ground = e.ground_height();
            let mut inp = lm24_data::car_sim::StepInputs::default();
            inp.throttle = g(b, "acel_24f8");
            inp.brake = g(b, "trav_2500");
            inp.gear = g(a, "marcha_2520");
            inp.steer = g(b, "dir_25b4");
            sim::step_only_dynamics(&mut e.car, &e.cfg, &inp, &e.trig);
            e.car.steer = g(b, "dir_25b4");
            e.regime_step(g(b, "acel_24f8"), g(b, "trav_2500"), None);
            e.player_player_body();
            let p = e.step_body.as_ref().expect("body");
            let w = e.car.ang_vel;
            println!(
                "{:>5} v={:>6} | w game {:>6}/{:>6}/{:>6} app {:>6}/{:>6}/{:>6} | m_b2 g {:>4} a {:>4} m_ae g {:>4} a {:>4} | h g {:?} a {:?} | 2564 g{:>5} a{:>5} 256c g{:>5} a{:>5} 2570 g{:>5} a{:>5} | y-ground {:?}",
                g(a, "step"),
                g(a, "v_long_262c"),
                g(b, "w_8c"), g(b, "w_90"), g(b, "w_94"),
                w[0], w[1], w[2],
                g(b, "m_b2"), e.car.orient[7], g(b, "m_ae"), e.car.orient[5],
                [g(b, "c25e8"), g(b, "c25ec"), g(b, "c25f0"), g(b, "c25f4")],
                e.car_25e8_25ec_25f0_25f4,
                g(b, "c2564"), p.body.car_2564,
                g(b, "c256c"), p.body.car_256c,
                g(b, "c2570"), p.body.car_2570,
                ground.map(|c| before_y - c),
            );
            println!(
                "        gear {}->{} rpm {}->{} (app {}) cut {}->{} 2190 {}->{} (app {}) 4ac {}->{} (app {}) branch {:?} ped {:?} l154 {} local_60 {:?}",
                g(a, "marcha_2520"), g(b, "marcha_2520"),
                g(a, "rpm_2524"), g(b, "rpm_2524"), e.engine.rpm,
                g(a, "corte_20a0"), g(b, "corte_20a0"),
                g(a, "patin_2190"), g(b, "patin_2190"), p.car_2190,
                g(a, "v_rodas_4ac"), g(b, "v_rodas_4ac"), p.car_4ac,
                p.request_branch,
                p.requests.map(|x| x[1]),
                p.car_2598,
                p.state.map(|s| s.local_60),
            );
            println!(
                "        VY game {} -> {} | app {} | y game d{} app d{} | vel game {:?} app {:?}",
                g(a, "vel_y_34"),
                g(b, "vel_y_34"),
                e.car.vel[1],
                g(b, "pos_y_1c") - g(a, "pos_y_1c"),
                e.car.pos[1] - (g(a, "pos_y_1c") + t[1]),
                [g(b, "vel_x_30"), g(b, "vel_y_34"), g(b, "vel_z_38")],
                e.car.vel,
            );
            let link = step_bindings(&e.car.orient, e.car.vel, e.car.ang_vel);
            println!(
                "        e8 {} 20c {} 194 {} | sum e0 {} 5c {} 24 {} 214 {} e8_raw {} | local_60_in(after) {} | 2108 {} sum134 {:#x}",
                p.ceilings.local_e8, p.ceilings.local_20c, p.ceilings.local_194,
                p.sum.local_e0, p.sum.local_5c, p.sum.local_24, p.sum.local_214, p.sum.local_e8,
                link.local_60, e.car_2108, p.body.sum.local_134,
            );
            n += 1;
        }
        println!("lines reproduced: {n}");
    }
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

    fn synthetic_wall(zp: f32, code: u8) -> Vec<GroundTriangle> {
        let q12 = [0i16, 0, -4096, (-zp * 4096.0) as i16];
        let plane = Plane::da_q12(q12);
        let tri = |vertices: [[f32; 3]; 3]| GroundTriangle {
            vertices,
            indices: [0, 1, 2],
            plane,
            plane_q12: q12,
            material: 0,
            material_code: code,
            local: None,
            flags: 0,
            face: 1,
            face_node: 0,
        };
        vec![
            tri([[-20.0, -5.0, zp], [30.0, -5.0, zp], [-20.0, 5.0, zp]]),
            tri([[30.0, -5.0, zp], [30.0, 5.0, zp], [-20.0, 5.0, zp]]),
        ]
    }

    fn accelerate_against(zp: f32, code: u8) -> (RaceState, f32) {
        let mut e = synthetic_state();
        e.ground.extend(synthetic_wall(zp, code));
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        let mut z_max = f32::MIN;
        for _ in 0..(8 * SIM_HZ as u64) {
            e.one_step();
            z_max = z_max.max(e.world_position()[2]);
        }
        (e, z_max)
    }



    fn with_orient_identity() -> RaceState {
        let mut e = synthetic_state();
        e.car.orient = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        e
    }

    const V_WINDOW: [i64; 3] = [0x400, 0, 0];

    #[test]
    fn initial_request_and_point_of_each_probe_by_solver_order() {
        let mut e = with_orient_identity();
        assert_eq!(e.probe_initial_request(), [[0; 2]; 4], "without probes: 0");
        let c = |x: f32, z: f32| lm24_engine::ground::GroundContact {
            point: [x, 0.25, z],
            plane: lm24_engine::ground::Plane {
                normal: [0.0, 1.0, 0.0],
                d: 0.0,
            },
            t: 0.5,
            t_q12: 0x800,
            from: 1.0,
            db: -1.0,
            face: 0,
            material: 0,
            material_code: 0,
            normal_q12: [0, 0x1000, 0],
        };
        let wheels = [Some(c(1.0, 2.0)), None, Some(c(3.0, 4.0)), Some(c(5.0, 6.0))];
        e.points_after_probes = points_after_probes(&e.point_6c98c8, &wheels);
        e.wheel_contacts = Some(wheels);
        assert_eq!(
            e.probe_initial_request(),
            [[3 * 4096, 4 * 4096], [5 * 4096, 6 * 4096], [4096, 2 * 4096], [4096, 2 * 4096]]
        );
        let wheels = [None, Some(c(7.0, 8.0)), None, None];
        e.points_after_probes = points_after_probes(&e.point_6c98c8, &wheels);
        e.wheel_contacts = Some(wheels);
        assert_eq!(
            e.probe_initial_request(),
            [[7 * 4096, 8 * 4096], [7 * 4096, 8 * 4096], [5 * 4096, 6 * 4096], [7 * 4096, 8 * 4096]]
        );
        e.point_6c98c8.after_search(None);
        assert_eq!(e.point_6c98c8.read(), [7 * 4096, 0x400, 8 * 4096]);
        e.point_6c98c8.after_search(Some(&c(9.0, 1.0)));
        assert_eq!(e.point_6c98c8.read(), [9 * 4096, 0x400, 4096]);
    }

    #[test]
    fn wheel_rear_in_air_sum_0x28_with_throttle() {
        let mut e = synthetic_state();
        let c = e.probe_contacts().expect("probes");
        assert!(c.iter().all(Option::is_some), "the synthetic ground gives contact");
        assert_eq!(rear_sum_in_air(0xf00, Some(&c)), 0);
        for (slot, sum) in [(0, 0), (1, 0), (2, 0x28), (3, 0x28)] {
            let mut s = c;
            s[slot] = None;
            assert_eq!(rear_sum_in_air(0xf00, Some(&s)), sum, "slot {slot}");
            assert_eq!(rear_sum_in_air(0, Some(&s)), 0, "without throttle");
        }
        assert_eq!(rear_sum_in_air(0xf00, None), 0, "before the 1st probe");
    }

    #[test]
    fn flag_511_comes_from_wheels_in_ground() {
        let mut e = with_orient_identity();
        assert!(!e.flag_511());
        e.body_car_511 = Some(true);
        assert!(e.flag_511());
        e.body_car_511 = Some(false);
        assert!(!e.flag_511());
    }

    #[test]
    fn collision_with_realignment_turned_off_does_not_move_in_matrix() {
        let (e, _) = accelerate_against(2.0, 2);
        assert_eq!(e.car.orient, with_orient_identity().car.orient);
        let _ = V_WINDOW;
    }


    const N_Z: [i64; 3] = [0, 0, -0x1000];

    fn with_material(e: &mut RaceState, m: car_contacts::ContactMaterial) {
        e.materials = vec![m; 4];
    }

    #[test]
    fn contact_move_away_does_not_answer() {
        let mut e = with_orient_identity();
        e.car.vel = [0, 0, -0x1000];
        let r = car_contacts::resolve_contact(&e.contact_input(N_Z, [0; 3], 2));
        assert!(r.s <= 0);
        assert_eq!((r.j, r.dv, r.d_omega), ([0; 3], [0; 3], [0; 3]));
    }

    #[test]
    fn contact_of_front_without_arm_cancels_approximation() {
        let mut e = with_orient_identity();
        e.car.vel = [0, 0, 0x1000];
        let en = e.contact_input(N_Z, [0; 3], 2);
        let r = car_contacts::resolve_contact(&en);
        assert_eq!(r.s, 0x1000);
        assert_eq!(en.v_local[2] + r.dv[2], 0);
        assert_eq!(r.d_omega, [0; 3]);
    }

    #[test]
    fn bounce_with_material_elasticity() {
        let mut e = with_orient_identity();
        e.car.vel = [0, 0, 0x1000];
        with_material(
            &mut e,
            car_contacts::ContactMaterial {
                elasticity: 0x800,
                ..Default::default()
            },
        );
        let r = car_contacts::resolve_contact(&e.contact_input(N_Z, [0; 3], 2));
        assert_eq!(r.s, 0x1800); // s > 0xc4: s += s*E>>12
        let mut f = with_orient_identity();
        f.elasticities = vec![0.0, 0.0, 0.5];
        assert_eq!(f.contact_material(2).elasticity, 0x800);
    }

    #[test]
    fn limited_friction_by_bf_s_minimum_and_maxbf_and_25e4_not_subtracts() {
        let mut e = with_orient_identity();
        e.car.vel = [0x400, 0, 0x1000];
        e.car.bias = 0x1000;
        with_material(
            &mut e,
            car_contacts::ContactMaterial {
                body_friction: 0x1000,
                max_friction: 0x10,
                ..Default::default()
            },
        );
        let arm = [0x1000, 0, 0];
        let r = car_contacts::resolve_contact(&e.contact_input(N_Z, arm, 2));
        assert_eq!(r.t_module, 0x10);
        assert_ne!(r.dv, r.j);
        e.car.recovery = true; // car+0x25e4
        let r = car_contacts::resolve_contact(&e.contact_input(N_Z, arm, 2));
        assert_eq!(r.dv, r.j);
    }

    #[test]
    fn omega_y_only_with_511_to_zero() {
        let mut e = with_orient_identity();
        e.car.vel = [0x400, 0, 0x1000];
        e.car.bias = 0x1000;
        let arm = [0x1000, 0, 0];
        let mut en = e.contact_input(N_Z, arm, 2);
        let a = car_contacts::resolve_contact(&en);
        en.cut_yaw = true;
        let b = car_contacts::resolve_contact(&en);
        assert_eq!(b.d_omega[1], 0);
        assert_eq!(a.d_omega[0], b.d_omega[0]);
    }

    fn collide_in_tilted_wall(recovery: bool, vel_z: i32) -> RaceState {
        let zp = 2.0f32;
        let q12 = [1024i16, 0, -3976, (-3976.0 * zp) as i16];
        let plane = Plane::da_q12(q12);
        let z = |x: f32| zp + x * 1024.0 / 3976.0;
        let tri = |vertices: [[f32; 3]; 3]| GroundTriangle {
            vertices,
            indices: [0, 1, 2],
            plane,
            plane_q12: q12,
            material: 0,
            material_code: 2,
            local: None,
            flags: 0,
            face: 1,
            face_node: 0,
        };
        let mut e = with_orient_identity();
        e.ground.extend([
            tri([
                [-20.0, -5.0, z(-20.0)],
                [30.0, -5.0, z(30.0)],
                [-20.0, 5.0, z(-20.0)],
            ]),
            tri([
                [30.0, -5.0, z(30.0)],
                [30.0, 5.0, z(30.0)],
                [-20.0, 5.0, z(-20.0)],
            ]),
        ]);
        e.car.recovery = recovery;
        e.car.prev_pos = [0, 0, ((zp - 0.5) * WORLD_UNITS_PER_POS) as i32];
        e.car.pos = [0, 0, ((zp + 0.5) * WORLD_UNITS_PER_POS) as i32];
        e.car.vel = [0, 0, vel_z];
        e.collide_with_solid();
        e
    }

    #[test]
    fn realignment_turned_off_without_object_pos_and_25e4_turns_off() {
        let identity = [4096i16, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let a = collide_in_tilted_wall(false, 0x4000);
        assert_eq!(a.car.orient, identity, "realignment off");
        let b = collide_in_tilted_wall(true, 0x4000);
        assert_eq!(b.car.orient, identity, "car+0x25e4 != 0: no realignment");
        let c = collide_in_tilted_wall(false, -0x4000);
        assert_eq!(c.car.orient, identity);
    }


    fn tri_with_location(
        v_u: [[i32; 3]; 3],
        q12: [i16; 4],
        code: u8,
        face: usize,
    ) -> GroundTriangle {
        GroundTriangle {
            vertices: v_u.map(|p| p.map(|c| c as f32 / 4096.0)),
            indices: [0, 1, 2],
            plane: Plane::da_q12(q12),
            plane_q12: q12,
            material: 0,
            material_code: code,
            local: Some(lm24_engine::ground::TriangleLocation {
                vertices: v_u.map(|p| p.map(|c| i16::try_from(c).expect("fits in i16"))),
                pos_object_u: Some([0; 3]),
            }),
            flags: 0,
            face,
            face_node: 0,
        }
    }

    fn wall_z(z_u: i32, x0: i32, x1: i32) -> Vec<GroundTriangle> {
        let q = [0i16, 0, -4096, -(z_u as i16)];
        let (y0, y1) = (-5 * 4096, 5 * 4096);
        vec![
            tri_with_location([[x0, y0, z_u], [x1, y0, z_u], [x0, y1, z_u]], q, 2, 0),
            tri_with_location([[x1, y0, z_u], [x1, y1, z_u], [x0, y1, z_u]], q, 2, 1),
        ]
    }

    fn wall_x(x_u: i32, z0: i32, z1: i32) -> Vec<GroundTriangle> {
        let q = [-4096i16, 0, 0, -(x_u as i16)];
        let (y0, y1) = (-5 * 4096, 5 * 4096);
        vec![
            tri_with_location([[x_u, y0, z0], [x_u, y0, z1], [x_u, y1, z0]], q, 2, 2),
            tri_with_location([[x_u, y0, z1], [x_u, y1, z1], [x_u, y1, z0]], q, 2, 3),
        ]
    }

    fn detection_scene(ground: Vec<GroundTriangle>, z0: f32, z1: f32) -> RaceState {
        let mut e = with_orient_identity();
        e.ground = ground;
        e.set_body_box(Some(lm24_data::car_race::BodyBox::new(
            [-160 * 64, -75 * 64, -388 * 64],
            [159 * 64, 74 * 64, 387 * 64],
        )));
        let u = |z: f32| (z * WORLD_UNITS_PER_POS) as i32;
        e.car.prev_pos = [0, 0, u(z0)];
        e.car.pos = [0, 0, u(z1)];
        e
    }

    fn played_indices(e: &RaceState) -> Vec<usize> {
        let mut n: Vec<usize> = e
            .new_detection_contacts()
            .expect("there is a box")
            .list
            .iter()
            .map(|r| r.node as usize)
            .collect();
        n.sort_unstable();
        n
    }

    #[test]
    fn without_body_detection_box_does_not_invent_limits() {
        let mut e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.90, 1.92);
        e.set_body_box(None);
        assert!(e.new_detection_contacts().is_none());
        assert!(e.replay_contacts_in_response(&[0]).is_none());
    }

    #[test]
    fn detection_plays_one_wall_plane_of_front() {
        let e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.90, 1.92);
        assert!(!played_indices(&e).is_empty());
        let r = e.new_detection_contacts().unwrap();
        assert!(r.list[0].point[2] > 0);
    }

    #[test]
    fn detection_sees_two_walls_of_one_corner() {
        let mut ground = wall_z(8192, -7 * 4096, 123);
        ground.extend(wall_x(123, -7 * 4096, 8192));
        let n = played_indices(&detection_scene(ground, 1.90, 1.92));
        assert!(n.iter().any(|&i| i >= 2), "wall x missing: {n:?}");
        assert!(n.iter().any(|&i| i < 2), "wall z missing: {n:?}");
    }

    #[test]
    fn detection_sees_wall_with_stopped_car() {
        let e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.92, 1.92);
        assert!(!played_indices(&e).is_empty());
        let far = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.5, 1.5);
        assert!(played_indices(&far).is_empty());
    }

    #[test]
    fn new_detection_crash_of_front_by_swept_box() {
        let e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.80, 2.10);
        let n = played_indices(&e);
        assert!(!n.is_empty());
        let det = e.new_detection_contacts().unwrap();
        assert_eq!(det.duplicated, 0, "the detection does not deduplicate");
        assert!(det.list.iter().any(|c| c.node == n[0] as u32));
        let nodes: Vec<u32> = det.list.iter().map(|c| c.node).collect();
        let r = e.replay_contacts_in_response(&nodes).unwrap();
        assert!(
            r.list.is_empty() && r.duplicated >= 1,
            "the replay in the response should not find new nodes: {r:?}"
        );
        let r = e.replay_contacts_in_response(&[]).unwrap();
        assert_eq!(r.list.len(), det.list.len());
    }

    const X_FRONT_E: f32 = 159.0 / 4096.0;
    const Z_FRONT_E: f32 = 387.0 / 4096.0;

    fn box_lmcar01() -> lm24_data::car_race::BodyBox {
        lm24_data::car_race::BodyBox::new(
            [-160 * 64, -75 * 64, -388 * 64],
            [159 * 64, 74 * 64, 387 * 64],
        )
    }

    fn corner_in_v_in_diagonal() -> (RaceState, f32, f32) {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 2048));
        e.ground.extend(wall_x(0, -7 * 4096, 10240));
        e.set_body_box(Some(box_lmcar01()));
        let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
        e.car.pos = [u(-0.30), 0, u(1.50)];
        e.car.prev_pos = e.car.pos;
        let this_step = u(0.02);
        e.car.vel = [this_step, 0, this_step];
        let (mut x_max, mut z_max) = (f32::MIN, f32::MIN);
        for _ in 0..200 {
            e.car.prev_pos = e.car.pos;
            for c in 0..3 {
                e.car.pos[c] = e.car.pos[c].wrapping_add(e.car.vel[c]);
            }
            e.collide_with_solid();
            let p = e.world_position();
            x_max = x_max.max(p[0] + X_FRONT_E);
            z_max = z_max.max(p[2] + Z_FRONT_E);
        }
        (e, x_max, z_max)
    }

    #[test]
    fn car_does_not_cross_corner_in_v() {
        let (e, x_max, z_max) = corner_in_v_in_diagonal();
        eprintln!("front x {x_max} z {z_max} vel {:?}", e.car.vel);
        assert!(x_max > -0.05, "did not even reach wall x: {x_max}");
        assert!(z_max > 1.95, "did not even reach wall z: {z_max}");
        assert!(x_max < 0.03, "went through wall x: {x_max}");
        assert!(z_max < 2.03, "went through wall z: {z_max}");
    }

    #[test]
    fn list_several_contacts_answer_in_same_call() {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 2048));
        e.ground.extend(wall_x(0, -7 * 4096, 10240));
        e.set_body_box(Some(box_lmcar01()));
        let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
        e.car.pos = [u(-0.0373), 0, u(1.9070)];
        e.car.prev_pos = [u(-0.0383), 0, u(1.9060)];
        e.car.vel = [5000, 0, 5000];
        let indices: Vec<usize> = e
            .found_by_new_detection()
            .iter()
            .map(|c| c.index)
            .collect();
        assert!(
            indices.iter().any(|&i| (2..4).contains(&i)),
            "wall z missing: {indices:?}"
        );
        assert!(
            indices.iter().any(|&i| i >= 4),
            "wall x missing: {indices:?}"
        );
        e.collide_with_solid();
        assert!(e.car.vel[0] < 2500, "still approaching wall x: {:?}", e.car.vel);
        assert!(e.car.vel[2] <= 100, "still approaching wall z: {:?}", e.car.vel);
        assert_ne!(e.car.collision_impulse, [0; 3], "the arm gives torque");
        let arms: Vec<_> = e.collision.impacts_with_track.iter().map(|b| b.arm).collect();
        println!("arms of the impacts (u) {arms:?}");
        assert!(!arms.is_empty() && arms.iter().all(|b| *b != [0; 3]), "{arms:?}");
    }

    #[test]
    fn previous_contact_push_enters_in_distances() {
        let mut e = synthetic_state();
        e.ground.extend(wall_x(0, -7 * 4096, 10240));
        e.set_body_box(Some(box_lmcar01()));
        let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
        e.car.pos = [u(-0.0373), 0, u(1.9070)];
        e.car.prev_pos = e.car.pos;
        let node = 2;
        let n = e.ground[node].plane_q12;
        let off = [10, 0, 0];
        let desloc = (off[0] * i32::from(n[0])) >> 12;
        assert_ne!(desloc, 0);
        let without = e.node_corner_distances(node).expect("dist");
        let with = e.corner_distances_with_off(node, off).expect("distance with off");
        for i in 0..8 {
            assert_eq!(with[i], without[i] + desloc, "corner {i}");
        }
        let side = e.node_side(node);
        let (_, p0) = e.node_face(node, side, [0; 3]).expect("face");
        let (_, p1) = e.node_face(node, side, off).expect("face with off");
        assert_eq!(p1, if side == 1 { p0 - desloc } else { p0 + desloc }, "side {side}");
    }

    #[test]
    fn dependency_wall_coplanar_plane_leave_one_live() {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 7 * 4096));
        e.set_body_box(Some(box_lmcar01()));
        e.car.pos = [0, 0, (8192 + 8 - 387) << POS_SHIFT];
        e.car.prev_pos = [0, 0, (8192 + 4 - 387) << POS_SHIFT];
        let found = e.found_by_new_detection_with_flags();
        let (list, flags): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        eprintln!("wall: {} contacts, flags {flags:?}", list.len());
        assert!(!list.is_empty());
        let live = e.live_contacts_by_dependency(&list, &flags);
        eprintln!("live {live:?}");
        assert_eq!(live.iter().filter(|&&v| v).count(), 1);
    }

    #[test]
    fn dependency_corner_in_v_leaves_by_minus_one_live() {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 2048));
        e.ground.extend(wall_x(0, -7 * 4096, 10240));
        e.set_body_box(Some(box_lmcar01()));
        let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
        e.car.pos = [u(-0.030), 0, u(1.950)];
        e.car.prev_pos = [u(-0.035), 0, u(1.945)];
        let (list, flags): (Vec<_>, Vec<_>) =
            e.found_by_new_detection_with_flags().into_iter().unzip();
        let live = e.live_contacts_by_dependency(&list, &flags);
        eprintln!("V: indices {:?} flags {flags:?} live {live:?}", {
            list.iter().map(|c| c.index).collect::<Vec<_>>()
        });
        assert!(live.iter().any(|&v| v));
    }

    #[test]
    fn reorient_body_axes_saves_w_in_car_8c() {
        let n = [0x800, 0xDDB, 0];
        let ident = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let mut a = with_orient_identity();
        a.car.ang_vel = [0, 0, 0x4000];
        assert_eq!(a.reorient_body_axes(n, [false; 3]), 0);
        assert_eq!(a.car.orient, ident);
        assert_eq!(a.car.ang_vel, [0, 0, 0x4000]);
        assert_eq!(a.reorient_body_axes(n, [true, false, false]), 1);
        assert_ne!(a.car.orient, ident);
        assert_eq!((a.car.ang_vel[0], a.car.ang_vel[1]), (0, 0));
        assert!(
            a.car.ang_vel[2] < 0x4000,
            "w should have lost the part along t: {:?}",
            a.car.ang_vel
        );
    }

    fn touched_wall(vel_z: i32) -> (RaceState, usize, [i64; 3]) {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 7 * 4096));
        e.set_body_box(Some(box_lmcar01()));
        e.car.pos = [0, 0, (8192 + 8 - 387) << POS_SHIFT];
        e.car.prev_pos = [0, 0, (8192 + 4 - 387) << POS_SHIFT];
        e.car.vel = [0, 0, vel_z];
        let found = e.found_by_new_detection();
        assert!(!found.is_empty());
        let (i, n) = (found[0].index, found[0].normal_q12);
        (e, i, n)
    }

    #[test]
    fn cuts_require_approximation_linear_and_not_omega() {
        for vel in [0, -5000] {
            let (mut e, i, n) = touched_wall(vel);
            e.car.ang_vel = [3000, 3000, 3000];
            let orient = e.car.orient;
            assert_eq!(
                e.reorient_by_cuts(i, n, 1),
                AppliedCuts::default()
            );
            assert_eq!(e.car.orient, orient);
            assert_eq!(e.car.ang_vel, [3000, 3000, 3000]);
        }
        let (mut e, i, n) = touched_wall(5000);
        let r = e.reorient_by_cuts(i, n, 1);
        eprintln!("approaching cuts: {r:?} normal {n:?}");
        assert_ne!(r, AppliedCuts::default());
        let (mut e, i, n) = touched_wall(5000);
        e.car.recovery = true;
        assert_eq!(
            e.reorient_by_cuts(i, n, 1),
            AppliedCuts::default()
        );
    }

    #[test]
    fn branch_ff_cuts_require_one_live() {
        let (mut e, i, n) = touched_wall(5000);
        assert_eq!(e.node_side(i), 0xff);
        let one = e.reorient_by_cuts(i, n, 1);
        assert!(one.zero.iter().any(|&z| z), "{one:?}");
        let (mut e, i, n) = touched_wall(5000);
        assert_eq!(
            e.reorient_by_cuts(i, n, 2),
            AppliedCuts::default()
        );
    }

    #[test]
    fn side_of_in_exits_from_8_corners() {
        use lm24_data::car_detection::side_by_corners;
        let (mut e, i, _) = touched_wall(0);
        let dist = e.node_corner_distances(i).unwrap();
        eprintln!("dist (8 u) {dist:?}");
        assert_eq!(e.node_side(i), side_by_corners(dist).0);
        assert_eq!(e.node_side(i), 0xff);
        e.car.pos = [0, 0, (8192 + 180 - 387) << POS_SHIFT];
        e.car.prev_pos = e.car.pos;
        let dist = e.node_corner_distances(i).unwrap();
        eprintln!("dist (180 u) {dist:?}");
        assert_eq!(e.node_side(i), side_by_corners(dist).0);
        assert_eq!(e.node_side(i), 0);
        e.car.pos = [0, 0, (8192 + 900) << POS_SHIFT];
        e.car.prev_pos = e.car.pos;
        let dist = e.node_corner_distances(i).unwrap();
        eprintln!("dist (behind) {dist:?}");
        assert_eq!(e.node_side(i), side_by_corners(dist).0);
        assert_ne!(e.node_side(i), 0xff);
        let mut s = synthetic_state();
        s.ground.extend(wall_z(2 * 4096, -7 * 4096, 7 * 4096));
        assert_eq!(s.node_side(2), 0);
    }

    #[test]
    fn response_saves_w_and_impulse_and_omega_difference() {
        let (mut a, _, _) = touched_wall(5000);
        a.car.ang_vel = [0, 1000, 0];
        a.collide_with_solid();
        eprintln!(
            "ang_vel {:?} impulse {:?}",
            a.car.ang_vel, a.car.collision_impulse
        );
        assert_ne!(a.car.ang_vel, [0, 1000, 0], "w should have been written");
        let (mut b, _, _) = touched_wall(5000);
        b.car.ang_vel = [0; 3];
        b.collide_with_solid();
        assert_eq!(a.car.collision_impulse, b.car.collision_impulse);
    }

    #[test]
    fn a18b88_sum_per_applied_contact() {
        let mut e = synthetic_state();
        e.ground.extend(wall_z(2 * 4096, -7 * 4096, 2048));
        e.ground.extend(wall_x(0, -7 * 4096, 10240));
        e.set_body_box(Some(box_lmcar01()));
        with_material(
            &mut e,
            car_contacts::ContactMaterial {
                sum_a18b88: 5,
                ..Default::default()
            },
        );
        let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
        e.car.pos = [u(-0.030), 0, u(1.950)];
        e.car.prev_pos = [u(-0.035), 0, u(1.945)];
        e.car.vel = [5000, 0, 5000];
        e.collision.sum_a18b88 = 999;
        e.collide_with_solid();
        let n = e.found_by_new_detection().len();
        assert!(n >= 2, "contacts: {n}");
        assert!(e.collision.sum_a18b88 >= 5 && e.collision.sum_a18b88 % 5 == 0 && e.collision.sum_a18b88 < 999);
        let k = e.collision.impacts_with_track.len() as i64;
        assert_eq!(k * 5, e.collision.sum_a18b88, "one impact per applied contact");
        for b in &e.collision.impacts_with_track {
            println!("impact: {b:?}");
            assert!(b.impulse > 0 && b.arm.iter().all(|v| v.abs() <= 0x200), "{b:?}");
        }
    }

    #[test]
    fn contact_material_brings_ls_wf() {
        let ls = lm24_data::ls::LevelScript::parse(
            "SETMATERIAL TARMAC 0.90 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n\
             SETMATERIAL SAND 0.25 0.00 0 0.2 0.3 64 2000.0 100 600 2.0 30.0 0.1 0 0 0 0\n",
        );
        let mut e = synthetic_state();
        e.materials = ls.contact_materials();
        assert_eq!(e.contact_material(2).sum_a18b88, 0xED8);
        assert_eq!(e.contact_material(1).sum_a18b88, 1023);
        assert_eq!(e.contact_material(7).sum_a18b88, 0);
    }

    #[test]
    fn accumulate_step_effects_forwards_events_and_sound() {
        use lm24_data::car_body_effects::{StateSoundOfRotate, Event};
        let mut e = synthetic_state();
        let mut s = lm24_data::car_body_step::StepOutput::default();
        s.events = vec![Event::Smoke([1, 2, 3])];
        s.sound_of_rotate = StateSoundOfRotate {
            active: true,
            counter: 3,
        };
        s.sound_of_rotate_request = Some(0x90);
        e.accumulate_step_effects(&s);
        assert!(e.step_events.is_empty());
        s.executed = true;
        e.accumulate_step_effects(&s);
        assert_eq!(e.step_events, [Event::Smoke([1, 2, 3])]);
        assert_eq!(e.sound_of_rotate_request, Some(0x90));
        e.one_step();
        assert!(e.step_events.is_empty() && e.sound_of_rotate_request.is_none());
        assert!(e.sound_of_rotate.active);
    }

    const CE_IN: [i32; 3] = [-2897, 0, 2896];
    const CE_NB: [i32; 3] = [3465, 0, 2186];

    fn ent(normal: [i32; 3], depth: i32) -> Option<PenetrationInput> {
        Some(PenetrationInput {
            normal,
            depth,
            n_ref: 0x1000,
        })
    }

    fn correct(inputs: &[Option<PenetrationInput>]) -> (Vec<car_contacts::ActiveContact>, [i32; 3]) {
        let (mut slots, mut off) = (Vec::new(), [0; 3]);
        for (k, e) in inputs.iter().enumerate() {
            ensure_slots(&mut slots, k + 1);
            correct_one_slot(&mut slots, k, e.as_ref(), [0; 3], [0; 3], &mut off);
        }
        (slots, off)
    }

    #[test]
    fn ce_penetration_isolated_wall_oracles() {
        for (n, d, expected) in [
            (CE_NB, -10, [8, 0, 5]),
            (CE_NB, -5, [4, 0, 2]),
            (CE_NB, -3, [2, 0, 1]),
            (CE_NB, -7, [5, 0, 3]),
            (CE_IN, -8, [-6, 0, 5]),
            ([3933, 0, -1145], -4, [3, 0, -2]),
        ] {
            let (slots, off) = correct(&[ent(n, d)]);
            assert_eq!(off, expected, "n={n:?} depth={d}");
            assert_eq!(slots[0].previous_corr, expected);
        }
    }

    #[test]
    fn penetration_corner_in_v_off_and_active_sum() {
        let (slots, off) = correct(&[ent(CE_NB, -10), None, ent(CE_IN, -4)]);
        assert_eq!(slots[0].previous_corr, [8, 0, 5]);
        assert_eq!(
            slots[2].previous_corr,
            [-3, 0, 3],
            "reference value (not the simple one)"
        );
        assert_eq!(off, [5, 0, 8]);
        assert!(!slots[1].active);

        let (slots, off) = correct(&[ent(CE_NB, -3), None, ent(CE_IN, -7)]);
        assert_eq!(slots[2].previous_corr, [-4, 0, 5]);
        assert_eq!(off, [-2, 0, 6]);
    }

    #[test]
    fn two_opposite_walls_move_back_to_previous_step() {
        let mut slots = Vec::new();
        ensure_slots(&mut slots, 2);
        let (before, now, mut off) = ([640, 0, 0], [0, 0, 0], [0; 3]);
        let (a, b) = (ent([4096, 0, 0], -10).unwrap(), ent([-4096, 0, 0], -10).unwrap());
        assert!(!correct_one_slot(&mut slots, 0, Some(&a), before, now, &mut off));
        assert!(correct_one_slot(&mut slots, 1, Some(&b), before, now, &mut off));
        assert_eq!(off, [10, 0, 0], "the sum of the two is the way back");
    }

    #[test]
    fn off_is_limited_max_delta_more_0x2e() {
        assert_eq!(limit_off([200, -200, 5], [0; 3]), [0x2e, -0x2e, 5]);
        assert_eq!(limit_off([200, -200, 5], [100, -3, 7]), [146, -146, 5]);
    }

    #[test]
    fn off_clamp_only_holds_to_player() {
        let off = [200, -200, 5];
        assert_eq!(step_off(off, [0; 3], true), [0x2e, -0x2e, 5]);
        assert_eq!(step_off(off, [0; 3], false), off);
    }

    #[test]
    fn front_box_matches_with_center_still_before_wall() {
        let mut e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.895, 1.91);
        e.car.previous_orient = e.car.orient;
        e.car.vel = [0, 0, 0x4000];
        let mut without = e.clone();
        e.collide_with_solid();
        assert!(e.collision.wall_contact.is_some());
        assert!(e.car.vel[2] < 0x4000 / 4, "the speed against the wall is gone: {:?}", e.car.vel);
        without.set_body_box(None);
        without.collide_with_solid();
        assert!(without.collision.wall_contact.is_none());
        assert_eq!((without.car.vel, without.car.collision_impulse), ([0, 0, 0x4000], [0; 3]));
    }

    #[test]
    fn torque_corner_arm() {
        let mut e = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.88, 1.9);
        e.car.orient = [3849, 0, 1401, 0, 4096, 0, -1401, 0, 3849];
        e.car.previous_orient = e.car.orient;
        e.car.vel = [0, 0, 0x4000];
        e.collide_with_solid();
        assert_ne!(e.car.collision_impulse[1], 0, "{:?}", e.car.collision_impulse);
        let mut right = detection_scene(wall_z(8192, -7 * 4096, 7 * 4096), 1.895, 1.91);
        right.car.previous_orient = right.car.orient;
        right.car.vel = [0, 0, 0x4000];
        right.collide_with_solid();
        assert_eq!(right.car.collision_impulse[1], 0);
    }

    #[test]
    fn probe_round12_vy_and_rotation_world_to_location() {
        let mut e = synthetic_state();
        e.car.orient = [0, 4096, 0, -4096, 0, 0, 0, 0, 4096];
        e.car.vel = [1000, 2000, 3000];
        e.use_probes_measures = false;
        assert_eq!(e.probe_vy_raw(), 2000);
        e.use_probes_measures = true;
        assert_eq!(e.probe_vy_raw(), 1000);
        assert_eq!(
            e.probe_vy_raw(),
            lm24_data::car_sim::world_to_local(&e.car.orient, e.car.vel)[1]
        );
    }

    #[test]
    fn probe_round13_matrix_and_current_without_delay() {
        let mut e = synthetic_state();
        e.car.orient.swap(0, 1);
        for flag in [false, true] {
            e.use_probes_measures = flag;
            assert_eq!(e.in_probe_world(), e.in_world());
        }
    }


    #[test]
    fn panoz_engine_matches_with_game_memory() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        let Ok(car) = lm24_engine::car::Car::from_install(&root, "LMCAR02") else {
            return;
        };
        let m = car_engine(&root, "LMCAR02", car.tire_radius());
        assert_eq!(
            m.relations[..6],
            [-81360, 26691, 21665, 18424, 15867, 14112],
            "ratios"
        );
        assert_eq!((m.rpm_max, m.rpm_peak, m.rpm_min_pass), (8600, 7800, 7600));
        assert_eq!(m.perimeter, 345, "wheel perimeter");
    }

    #[test]
    fn recenter_from_lmcar02_drawing_matches_with_ce() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        let Ok(car) = lm24_engine::car::Car::from_install(&root, "LMCAR02") else {
            return;
        };
        assert_eq!(recenter_from_drawing(&root, "LMCAR02", &car), Some((-18, -61)));
    }

    #[test]
    fn player_geometry_matches_with_ce_in_panoz() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        let Ok(car) = lm24_engine::car::Car::from_install(&root, "LMCAR02") else {
            return;
        };
        let g = player_geometry(&root, "LMCAR02", &car).expect("sources");
        assert_eq!((g.car_20ec, g.car_20f0), (-15, -15));
        assert_eq!(
            (g.car_20f4, g.car_20f8, g.car_20fc, g.car_2100),
            (-3, -3, 9, 10)
        );
        assert_eq!(g.wheel_134, [55; 4]);
        let b = g.blocks.expect("blocks");
        assert_eq!(b.x, [137, -138, 121, -123]);
        assert_eq!((b.y[0], b.y[2]), (g.car_20ec, g.car_20f0));
        let (i33, i14, r2770, r2774) = lateral_and_rear_wheels(Some(&g));
        assert_eq!((i33, i14), (138, 123));
        assert_eq!(r2774, [-123, b.y[3], b.z[3]]);
        assert_eq!(r2770, [123, b.y[2], b.z[2]]);
        assert_eq!(lateral_and_rear_wheels(None), (0, 0, [0; 3], [0; 3]));
        let (_, aj) = geometry_sources(&root, "LMCAR02", &car).expect("sources");
        let expected = lm24_data::car_table_21d0::compute_table_21d0(
            &read_trig(&root),
            &lm24_data::car_table_21d0::ParametersTable21D0::PANOZ,
        );
        assert_eq!(aj.table, expected);
        let game: [([i16; 6], [i32; 3]); 8] = [
            ([-1787, 2881, -2133, -4678, -37, -3353], [469, 736, 640]),
            ([-2712, 1983, -1715, -3762, -1297, -1799], [754, 790, 640]),
            ([-1416, 3105, -2423, -4578, 469, -4139], [338, 577, 576]),
            ([-2492, 2158, -1847, -3986, -952, -2059], [658, 733, 608]),
            ([-2963, 1459, -1470, -2557, -1765, -1136], [845, 651, 618]),
            ([-2250, 2341, -2016, -4135, -579, -2373], [563, 662, 576]),
            ([-2835, 1602, -1571, -2904, -1521, -1305], [776, 644, 597]),
            ([-2996, 1060, -1257, -1281, -2013, -687], [896, 488, 608]),
        ];
        for (k, (s16, s32)) in game.iter().enumerate() {
            let e = &aj.table[k + 1];
            assert_eq!(
                (
                    [e.f_21d0, e.f_21d2, e.f_21d4, e.f_21d6, e.f_21d8, e.f_21da],
                    [e.f_21dc, e.f_21e0, e.f_21e4]
                ),
                (*s16, *s32),
                "entry {} of table 21d0 against the original",
                k + 1
            );
        }
        let empty: lm24_data::car_wheel_distribution::Table = Default::default();
        assert_ne!(aj.tab_pitching, empty);
        assert_ne!(aj.tab_sway, empty);
        let s = lm24_data::car_settings::CarSettings::open(
            game_dir::data_dir(&root)
                .join("lmcars")
                .join("Settings")
                .join("LMCAR02.car"),
        )
        .expect("car")
        .sanitized();
        let (c210c, c2110) = lm24_data::car_recenter::car_210c_2110(b.z[0], b.z[2], s[1], s[2]);
        let (t22, t23) = lm24_data::car_tables_22a8_23c8::compute_tables(
            &read_trig(&root),
            &lm24_data::car_tables_22a8_23c8::TableParameters {
                car_08: lm24_data::car_fields::inertia(s[11]),
                car_20fc: 9,
                car_2100: 10,
                car_2104: 0xdac,
                car_210c: c210c,
                car_2110: c2110,
                obj_2768_20: 138,
                obj_2768_28: b.z[0],
                obj_2770_20: 123,
                obj_2770_28: b.z[2],
            },
        );
        assert_eq!((aj.tab_pitching, aj.tab_sway), (t22, t23));
    }

    #[test]
    fn player_tire_runs_before_body_and_wheels_read_blocks() {
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        e.race_options.pits_on = true;
        e.race_options.pro = true;
        e.dat_6c1ab0 = 0x100_0000;
        assert!(e.tires.is_none());
        e.car.slip_263c = [4000, 0, 0, 0];
        let _ = e.player_player_body();
        let p = e.tires.expect("blocks created");
        assert!(p[0][3] < 0x100_0000, "wheel 0 slipped and wore");
        assert_eq!(p[1][3], 0x100_0000);
        let r = e.player_body_wheels();
        for (i, b) in [2usize, 3, 0, 1].into_iter().enumerate() {
            assert_eq!((r[i].car_272c, r[i].car_2730), (p[b][1], p[b][2]));
        }
        let mut h = synthetic_state();
        h.car.race_done = true;
        h.rotate_player_tires();
        assert!(h.tires.is_none());
    }

    #[test]
    fn inputs_with_a_source_reach_the_player_body_step() {
        let mut e = synthetic_state();
        e.collision_options.player_body = false;
        assert!(e.player_player_body().is_none());
        e.collision_options.player_body = true;
        e.car.steer = 77;
        assert!(e.player_player_body().is_some());
        let p = e.step_body.as_ref().expect("step");
        assert_eq!(p.car_2560, 77, "`+0x2560 = +0x25b4` comes from `car.steer`");
        // o `.car` real do Panoz
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        let Ok(s) = lm24_data::car_settings::CarSettings::open(
            game_dir::data_dir(&root)
                .join("lmcars")
                .join("Settings")
                .join("LMCAR02.car"),
        ) else {
            return;
        };
        let s = s.sanitized();
        let cfg = car_config(&root, "LMCAR02");
        assert_eq!(cfg.engine_force_coef_worn, s[6] * 50 + s[7]);
    }

    #[test]
    fn right_car_iva35_is_minus_0x83() {
        let id: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        let iva35 = crate::simulation_step::seat_y(&id);
        assert_eq!(iva35, -0x83);
        assert_eq!(0i32 - iva35, 0x83);
    }

    fn panoz_geometry() -> WheelGeometry {
        WheelGeometry {
            car_20ec: -15,
            car_20f0: -15,
            car_20f4: -3,
            car_20f8: -3,
            car_20fc: 9,
            car_2100: 10,
            wheel_134: [55; 4],
            ..Default::default()
        }
    }

    fn synthetic_fields() -> Vec<MaterialFields> {
        vec![
            MaterialFields {
                wf: 3686,
                roughness: 0,
                threshold: 409,
            };
            12
        ]
    }

    #[test]
    fn height_state_spawns_how_in_placing_and_restart_restores() {
        let mut e = synthetic_state();
        assert_eq!(e.car_25e8_25ec_25f0_25f4, [0x7fff; 4]);
        assert_eq!(e.flags_25fc_25ff, [0; 4]);
        e.car_25e8_25ec_25f0_25f4 = [1, 2, 3, 4];
        e.flags_25fc_25ff = [1; 4];
        e.car_262c_previous = 99;
        e.restart();
        assert_eq!(e.car_25e8_25ec_25f0_25f4, PLACING_STATE_25E8);
        assert_eq!(e.flags_25fc_25ff, [0; 4]);
        assert_eq!(e.car_262c_previous, 0);
    }

    #[test]
    fn without_geometry_or_without_ls_has_no_heights_and_state_does_not_move() {
        let mut e = synthetic_state();
        e.material_fields = synthetic_fields();
        assert!(e.heights_per_wheel().is_none(), "no geometry from the .car");
        e.wheel_geometry = Some(panoz_geometry());
        e.material_fields.clear();
        assert!(e.heights_per_wheel().is_none(), "without .ls");
        assert_eq!(e.car_25e8_25ec_25f0_25f4, PLACING_STATE_25E8);
        assert_eq!(e.flags_25fc_25ff, [0; 4]);
    }

    #[test]
    fn heights_per_wheel_use_probe_cache_and_update_state() {
        let mut e = synthetic_state();
        e.car_25e8_25ec_25f0_25f4 = STATE_25E8_STOPPED;
        e.wheel_geometry = Some(panoz_geometry());
        e.material_fields = synthetic_fields();
        let r = e.heights_per_wheel().expect("with geometry and .ls it runs");
        assert_eq!(r.with_triangle, [true; 4]);
        assert!(e.cache_probes.iter().all(|c| c.node == LIST_NODE));
        assert_eq!(e.flags_25fc_25ff, [0; 4]);
        assert_eq!(e.car_25e8_25ec_25f0_25f4, STATE_25E8_STOPPED);
        assert_eq!(r.car_25e8_25ec_25f0_25f4, e.car_25e8_25ec_25f0_25f4);
        for (slot, s) in r.outputs.iter().enumerate() {
            assert!(s.height >= STATE_25E8_STOPPED[slot], "slot {slot}: {s:?}");
        }
        let cache = e.cache_probes;
        let r2 = e.heights_per_wheel().unwrap();
        assert_eq!(e.cache_probes, cache);
        assert_eq!(r2.outputs.map(|s| s.height), r.outputs.map(|s| s.height));
    }

    #[test]
    fn adjustment_sum_f0_heights_and_saves_2570_only_with_table() {
        let mut e = synthetic_state();
        e.wheel_geometry = Some(panoz_geometry());
        e.material_fields = synthetic_fields();
        let without = e.heights_per_wheel().unwrap();
        assert_eq!(e.car_2570, 0, "without a table nothing is written");
        let mut table = [lm24_data::car_table_21d0::InputTable21D0::default(); 9];
        table[8].f_21dc = 123;
        table[8].f_21e0 = 5;
        e.height_adjustment = Some(HeightAdjustment {
            table,
            ..Default::default()
        });
        let with = e.heights_per_wheel().unwrap();
        let n = with.in_contact.iter().filter(|c| **c).count();
        if n == 4 {
            let l130 = without.outputs.iter().map(|s| s.height).sum::<i32>() >> 2;
            for s in 0..4 {
                assert_eq!(with.outputs[s].height, without.outputs[s].height + 123 - l130);
            }
            assert_eq!(
                e.car_2570,
                5 + step_car_2568(&e.car.orient, e.car.engine_force)
            );
        }
        e.restart();
        assert_eq!(e.car_2570, 0);
    }

    #[test]
    fn binding_wheels_is_body_player_tables() {
        let mut e = synthetic_state();
        assert_eq!(e.player_body_wheels(), [Default::default(); 4]);
        let line = |m: i32| SurfaceTable {
            grip: 0x100 + m,
            effort: 0x200 + m,
            gap: 0x300 + m,
        };
        assert_eq!(
            e.player_body_tables([0; 4]),
            [SurfaceTable::default(); 4]
        );
        e.surface_tables = (0..4).map(line).collect();
        let t = e.player_body_tables([0, 1, 2, 3]);
        assert_eq!(t, [line(2), line(3), line(0), line(1)]);
        let t = e.player_body_tables([9, -1, 0, 0]);
        assert_eq!(t[2], SurfaceTable::default());
        assert_eq!(t[0], line(0));
    }

    #[test]
    fn update_spring_player_guard_slip_wheels() {
        let mut e = synthetic_state();
        e.car.driver = Driver::Player;
        e.car.race_done = false;
        e.car.finished = false;
        e.car.slip_263c = [9000, 1000, 1000, 1000];
        e.car.car_2510 = -50;
        e.update_player_wheels();
        assert_eq!(e.wheel_slips, [6000, 1500, 1000, 1000]);
        e.car.race_done = true;
        e.car.slip_263c = [0; 4];
        e.update_player_wheels();
        assert_eq!(e.wheel_slips, [6000, 1500, 1000, 1000]);
    }

    fn synthetic_state() -> RaceState {
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let ground = synthetic_ground();
        let trig = CosFile {
            sin: (0..ENTRIES).map(cos::sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos::cos_of_sin_exact).collect(),
        };
        let e = RaceState::from_pieces(
            ground,
            synthetic_wheels(),
            PoseParameters::default(),
            cfg,
            trig,
            [0.0, 0.0, 0.0],
            [0.0, 1.0],
        );
        e
    }

    #[test]
    fn body_player_on_runs_in_one_step_without_panic() {
        let mut e = synthetic_state();
        assert!(e.player_body.is_none());
        e.collision_options.player_body = true;
        e.one_step();
        assert!(e.player_body.is_some());
        assert!(e.dynamics_box.is_some());
    }

    #[test]
    fn lf09_severity_without_rain_and_with_rain_per_class_and_follows_ramp() {
        use lm24_data::race_24h::severity_step;
        let mut e = synthetic_state();
        assert!(!e.severity_on());
        e.turn_on_severity(2, false, 0xc00);
        assert!(e.severity_on());
        assert_eq!(e.dat_6c1ab0, 0x100_0000);
        for n in 0u32..=3 {
            let mut e = synthetic_state();
            e.turn_on_severity(n, true, 0xc00);
            let expected = ((n as i32 * 0x10e + 0xcd6) * 0x1000).min(0x100_0000);
            assert_eq!(e.dat_6c1ab0, expected, "class {n}");
        }
        let mut e = synthetic_state();
        e.turn_on_severity(1, true, 0xc00);
        let mut level = e.dat_6c1ab0;
        for _ in 0..3 {
            e.one_step();
            level = (level + severity_step(level, 1, 0xc00)).clamp(0xcd6000, 0x100_0000);
            assert_eq!(e.dat_6c1ab0, level);
        }
        assert_eq!(level, (0x10e + 0xcd6) * 0x1000);
        e.restart();
        assert_eq!(e.dat_6c1ab0, (0x10e + 0xcd6) * 0x1000);
        e.one_step();
        let before = e.dat_6c1ab0;
        e.set_severity_weather(1, true);
        assert_eq!(e.dat_6c1ab0, before);
    }

    #[test]
    fn step_sources_defaults_and_setters() {
        let mut e = synthetic_state();
        assert_eq!((e.mode_eade4, e.counter_fd860, e.dat_6c1ab0), (1, 0, 0));
        e.set_counter_frames(42);
        assert_eq!(
            (e.mode_eade4, e.counter_fd860, e.dat_6c1ab0),
            (1, 42, 0)
        );
    }

    #[test]
    fn frame_counter_does_not_change_with_simulation_steps() {
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        e.set_counter_frames(7);
        e.one_step();
        e.one_step();
        assert_eq!(e.counter_fd860, 7);
    }

    #[test]
    fn effect_generator_only_advances_with_draws_and_and_independent() {
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        let before = e.rng_6f239c;
        e.one_step();
        assert_eq!(e.rng_6f239c, before);
    }

    #[test]
    fn prng_6f23a0_only_advances_when_limiter_draws() {
        use lm24_engine::particles::Random;
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        let before = e.rng_6f23a0;
        assert_eq!(
            before.state,
            crate::start::seed(crate::start::DEFAULT_STEPS).0
        );
        e.one_step();
        let drawn = e.step_body.as_ref().is_some_and(|p| p.limiter.drawn);
        let mut expected = before;
        if drawn {
            expected.rand_module(0xc);
        }
        assert_eq!(e.rng_6f23a0, expected);
    }

    #[test]
    fn body_on_guard_output_step_and_car_25a4_persists() {
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        e.car_25a4 = 7;
        e.one_step();
        let p1 = e.step_body.as_ref().expect("stored step");
        assert!(p1.executed);
        assert_eq!(e.car_25a4, p1.car_25a4);
        e.one_step();
        let p2 = e.step_body.as_ref().expect("stored step");
        assert_eq!(e.car_25a4, p2.car_25a4);
        e.restart();
        assert_eq!(e.car_25a4, 0);
        assert!(e.step_body.is_none());
    }

    const ROT_Y90: [i16; 9] = [0, 0, 4096, 0, 4096, 0, -4096, 0, 0];

    #[test]
    fn binding_location_60_and_omega_location_component_x() {
        let l = step_bindings(&ROT_Y90, [0; 3], [100, 200, 300]);
        let w = crate::simulation_step::step_omega_location(&ROT_Y90, [100, 200, 300]);
        assert_eq!(l.local_60, w[0]);
    }

    #[test]
    fn binding_location_24_20_1c_comes_of_rotate_to_speed_location() {
        let l = step_bindings(&ROT_Y90, [10, 20, 30], [0; 3]);
        let v = lm24_data::car_step_closing::rotate_to_location(&ROT_Y90, [10, 20, 30]);
        assert_eq!([l.local_24, l.local_20, l.local_1c], v);
        assert_eq!(l.local_20, 20);
        assert_ne!(l.local_24, l.local_1c);
    }


    #[test]
    fn apply_step_to_car_respects_flag_and_writes_vel_and_ang_vel() {
        use lm24_data::car_body_step::StepOutput;
        let s = StepOutput {
            executed: true,
            car_30_34_38: [1, -2, 3],
            car_8c_90_94: [4, 5, -6],
            car_2108: 5,
            ..Default::default()
        };
        let mut e = synthetic_state();
        e.collision_options.write_step_in_car = false;
        let (v0, w0, c0) = (e.car.vel, e.car.ang_vel, e.car_2108);
        e.apply_step_to_car(&s);
        assert_eq!((e.car.vel, e.car.ang_vel, e.car_2108), (v0, w0, c0));
        e.collision_options.write_step_in_car = true;
        let not = StepOutput {
            executed: false,
            ..s.clone()
        };
        e.apply_step_to_car(&not);
        assert_eq!((e.car.vel, e.car.ang_vel, e.car_2108), (v0, w0, c0));
        e.apply_step_to_car(&s);
        assert_eq!(e.car.vel, [1, -2, 3]);
        assert_eq!(e.car.ang_vel, [4, 5, -6]);
        assert_eq!(e.car_2108, 5);
        let s2 = StepOutput {
            executed: true,
            decay: lm24_data::car_tire::DecayOutput {
                car_263c: 1,
                car_2640: 2,
                car_2644: 3,
                car_2648: 4,
                ..Default::default()
            },
            ..Default::default()
        };
        e.apply_step_to_car(&s2);
        assert_eq!(e.car.slip_263c, [1, 2, 3, 4]);
    }

    #[test]
    fn adjustment_2510_comes_from_model_number() {
        let mut c = CarState::at_rest();
        apply_model_adjustment(&mut c, "LMCAR07");
        assert_eq!(c.car_2510, -17);
        apply_model_adjustment(&mut c, "LMCAR45");
        assert_eq!(c.car_2510, -46);
        apply_model_adjustment(&mut c, "LMCAR75");
        assert_eq!(c.car_2510, -21);
        apply_model_adjustment(&mut c, "XX");
        assert_eq!(c.car_2510, -21);
    }

    #[test]
    fn apply_step_to_car_writes_pos_25e8_and_new_fields_without_play_wheel_height() {
        use lm24_data::car_body_step::StepOutput;
        let mut s = StepOutput {
            executed: true,
            car_2598: 11,
            car_20a8: 12,
            car_20ac: 13,
            car_259c: 14,
            car_2560: 15,
            ..Default::default()
        };
        s.heights.car_pos = [7, -8, 9];
        s.heights.car_25e8 = [1, 2, 3, 4];
        let mut e = synthetic_state();
        e.collision_options.write_step_in_car = false;
        let (wh, p0, a0) = (e.car.wheel_height, e.car.pos, e.car_25e8_25ec_25f0_25f4);
        e.apply_step_to_car(&s);
        assert_eq!((e.car.pos, e.car_25e8_25ec_25f0_25f4), (p0, a0));
        assert_eq!(e.car.car_2598, 0);
        e.collision_options.write_step_in_car = true;
        e.apply_step_to_car(&s);
        assert_eq!(e.car.pos, [7, -8, 9]);
        assert_eq!(e.car_25e8_25ec_25f0_25f4, [1, 2, 3, 4]);
        assert_eq!(
            [
                e.car.car_2598,
                e.car.car_20a8,
                e.car.car_20ac,
                e.car.car_259c,
                e.car.car_2560
            ],
            [11, 12, 13, 14, 15]
        );
        assert_eq!(e.car.wheel_height, wh);
    }


    #[test]
    fn race_options_omit_pits_off() {
        let o = RaceOptions::default();
        assert!(!o.pits_on && !o.pro && o.tyres == 0);
        assert!(!synthetic_state().race_options.pits_on);
    }

    #[test]
    fn menu_car_25b8_maps_0_1_2_to_3_4_5() {
        assert_eq!(menu_car_25b8(0), Some(3));
        assert_eq!(menu_car_25b8(1), Some(4));
        assert_eq!(menu_car_25b8(2), Some(5));
        assert_eq!(menu_car_25b8(3), None);
        assert_eq!(menu_car_25b8(-1), None);
    }

    #[test]
    fn options_equal_default_old_constants() {
        let o = RaceOptions::default();
        assert_eq!(o.car_2090(), PITS_OFF_2090);
        assert_eq!(o.car_2094(), PITS_OFF_2094);
    }

    #[test]
    fn with_middle_pits_limiter_part_how_in_ce() {
        let Some(mut e) = test_real_state() else {
            return;
        };
        assert_eq!((e.engine.rpm_max, e.engine.rpm_min_pass), (8600, 7600));
        let mut o = e.race_options;
        o.pits_on = true;
        e.set_race_options(o);
        assert_eq!(e.engine.cut, 8100);
        o.pits_on = false;
        e.set_race_options(o);
        assert_eq!(e.engine.cut, 8600);
    }

    #[test]
    fn revup_only_moves_in_limiter_with_pits_on() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        for pits_on in [true, false] {
            let Some(mut e) = test_real_state() else {
                return;
            };
            let mut o = e.race_options;
            o.pits_on = pits_on;
            e.set_race_options(o);
            let before = e.engine.cut;
            for _ in 0..10 {
                e.input.device = lm24_engine::input::Device::with_keys(&[K[9]]);
                e.one_step();
            }
            println!("pits {pits_on}: 209c {before} -> {}", e.engine.cut);
            if pits_on {
                assert_eq!(e.engine.cut, before + 10 * 25);
            } else {
                assert_eq!(e.engine.cut, before);
            }
        }
    }

    #[test]
    fn with_pits_fuel_lowers_and_temperature_goes_up() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS as K;
        for pits_on in [true, false] {
            let Some(mut e) = test_real_state() else {
                return;
            };
            let mut o = e.race_options;
            o.pits_on = pits_on;
            e.set_race_options(o);
            e.release_start();
            let (c0, t0) = (e.c2090, e.c2094);
            for _ in 0..300 {
                e.input.device = lm24_engine::input::Device::with_keys(&[K[0]]);
                e.one_step();
            }
            println!("pits {pits_on}: 2090 {c0} -> {}, 2094 {t0:#x} -> {:#x}", e.c2090, e.c2094);
            if pits_on {
                assert!(e.c2090 < c0, "the fuel must go down");
                assert!(e.c2094 > t0, "the temperature must go up");
            } else {
                assert_eq!((e.c2090, e.c2094), (PITS_OFF_2090, PITS_OFF_2094));
            }
        }
    }

    #[test]
    fn pits_on_zeros_car_2094() {
        let o = RaceOptions {
            pits_on: true,
            ..RaceOptions::default()
        };
        assert_eq!(o.car_2094(), 0);
    }

    #[test]
    fn n0x800000_middle_fuel() {
        let o = RaceOptions {
            fuel: 0.5,
            ..RaceOptions::default()
        };
        assert_eq!(o.car_2090(), 0x80_0000);
    }

    #[test]
    fn location_34_in_box_only_count_with_pits_on_is_pro() {
        let new = || {
            let mut e = synthetic_state();
            e.collision_options.player_body = true;
            e.car.damage_zones = [1; 12];
            e.car.vel = [0x20000, 0x10000, -0x20000];
            e
        };
        let (mut off, mut only_pits, mut both) = (new(), new(), new());
        only_pits.race_options.pits_on = true;
        both.race_options = RaceOptions {
            pits_on: true,
            pro: true,
            tyres: 0,
            ..RaceOptions::default()
        };
        let v_off = off.player_dynamics_box().unwrap().vel_with_friction;
        let v_only = only_pits.player_dynamics_box().unwrap().vel_with_friction;
        let v_both = both.player_dynamics_box().unwrap().vel_with_friction;
        assert_eq!(v_off, v_only);
        assert_ne!(v_off, v_both);
    }

    #[test]
    fn observed_dynamics_uses_real_inputs_not_null() {
        assert_eq!(
            RaceState::friction_factor_aero(0, 0, 0x400, 0x100),
            0x501
        );
        assert_eq!(RaceState::location_sum_34(true, &[1; 12]), 12);
        assert_eq!(RaceState::location_sum_34(false, &[1; 12]), 0);
        let mut e = synthetic_state();
        e.collision_options.player_body = true;
        e.car.vel = [0x20000, 0x10000, -0x20000];
        e.car.extra = 0;
        e.car.drag_wear_coef = 0x400;
        e.car.drag_wear_bias = 0x100;
        e.car.wheel_angle = [0x10, 0x20];
        e.car.wheel_angle_inc = [0x800, 0x1000];
        e.car.engine_temp = 0xe00 << 12;
        e.car.tyre_flat = false;
        let o = e.player_dynamics_box().unwrap();
        let vel = e.car.vel;
        assert_eq!(
            o.vel_with_friction,
            lm24_data::car_dynamics::aero_friction(vel, 0x501)
        );
        assert_ne!(o.vel_with_friction, vel);
        assert_eq!(o.wheel_angle, [0xff0, 0xfe0]);
        assert!(o.smoke.f1e9d && !o.smoke.f1e9c);
    }



    #[test]
    fn without_driver_step_puts_2519_and_releases_pedals() {
        let mut e = synthetic_state();
        e.collision_options.new_regime = true;
        e.released_start = true;
        e.count = 0;
        e.car.finished = true;
        e.car_24f8 = 0x700;
        e.car_251a = true;
        e.one_step();
        assert!(e.car_2519);
        assert!(!e.car_251a);
        assert_eq!((e.car_251b, e.car_24f8), (1, 0));
    }

    #[test]
    fn new_regime_changes_car_251b_according_to_branches() {
        let mut e = synthetic_state();
        e.collision_options.new_regime = true;
        e.engine.rpm = 0x2ef;
        e.regime_step(0, 0, None);
        assert_eq!(e.car_251b, 1);
        e.engine.rpm = 0x100;
        e.regime_step(0, 0, None);
        assert_eq!(e.car_251b, 0);
        let mut e = synthetic_state();
        e.collision_options.new_regime = true;
        e.released_start = true;
        e.count = 0;
        e.car.gear = 0;
        e.regime_step(0x800, 0, None);
        assert_eq!(e.car_251b, 1);
        assert_eq!(e.car_24f8, 0x300);
        e.regime_step(0x800, 0xF00, None);
        assert_eq!(e.car_2500, 0x100);
        e.restart();
        assert_eq!((e.car_251b, e.car_2500, e.car_24f8), (0, 0, 0));
    }

    #[test]
    fn player_drive_direction_goes_up_in_ramp_until_276_stopped() {
        let mut e = synthetic_state();
        let mut k = [0i32; 27];
        k[0] = 4; // TURN SPEED do LMCAR02
        e.car_fields = Some(k);
        e.car.gear = 1;
        let mut series = Vec::new();
        for _ in 0..15 {
            e.player_drive_direction(0xF00, 0, 0x1000);
            series.push(e.car.steer);
        }
        assert_eq!(&series[..4], &[22, 44, 66, 88]);
        assert_eq!(*series.last().unwrap(), 276);
        e.player_drive_direction(0xF00, 0, 0);
        assert_eq!(e.car.steer, 272);
        for _ in 0..80 {
            e.player_drive_direction(0xF00, 0, 0);
        }
        assert_eq!(e.car.steer, 0, "without an arrow the steering goes back to the centre");
        e.car_262c_previous = 25_000;
        for _ in 0..30 {
            e.player_drive_direction(0xF00, 0, 0x1000);
        }
        assert!((18..=40).contains(&e.car.steer), "stop at 25 000: {}", e.car.steer);
    }

    #[test]
    fn wheelspin_discounts_in_throttle_how_in_streak() {
        let run_step = |tc: bool, analog: bool, wheelspin: i32| {
            let mut e = synthetic_state();
            e.released_start = true;
            e.count = 0;
            e.car.gear = 1;
            e.race_options.traction_control = tc;
            e.input.slot.analog = analog;
            e.car_24f8 = 0x200;
            e.engine.wheelspin = wheelspin;
            e.regime_step(0xF00, 0, None);
            e.car_24f8
        };
        assert_eq!(run_step(true, false, 795), 660);
        assert_eq!(run_step(true, false, 786), 696);
        assert_eq!(run_step(true, false, 3142), 0x200);
        assert_eq!(run_step(false, false, 3142), 3840 - 3142);
        assert_eq!(run_step(false, false, 0), 0x500);
        assert_eq!(run_step(true, true, 3142), 0xF00);
    }

    #[test]
    fn downforce_and_menu_direction_arrive_to_car() {
        let Some(mut e) = test_real_state() else {
            return;
        };
        let k = e.car_fields.unwrap();
        for n in 0..3 {
            let mut o = e.race_options;
            o.downforce_1ed8 = Some(n);
            o.direction_25b8 = Some(n);
            e.set_race_options(o);
            for _ in 0..2 {
                assert_eq!(e.car_25b8(), n + 3);
                assert_eq!(e.cfg.engine_force_coef_worn, n * 50 + k[7]);
                let d = (4000 + 2 * k[3] + (n * 140 + k[7]) * 150) / 925;
                assert_eq!(e.engine.wear_drag, d);
                println!("downforce {n}: 2114 {} 534 {d}", n * 50 + k[7]);
                e.restart();
            }
        }
    }

    #[test]
    fn new_regime_goes_up_2524_with_throttle_in_first() {
        let mut e = synthetic_state();
        e.collision_options.new_regime = true;
        e.released_start = true;
        e.count = 0;
        e.car.gear = 1;
        e.engine.rpm = 0x2ee;
        let mut k = [0i32; 27];
        k[13] = 28 << 12;
        k[6] = 1;
        e.car_fields = Some(k);
        let mut before = e.engine.rpm;
        for _ in 0..6 {
            e.regime_step(0xF00, 0, None);
            assert!(e.engine.rpm >= before, "the engine speed does not go down with the pedal");
            before = e.engine.rpm;
        }
        let expected = 0x2ee + [0, 0x300, 0x600, 0x900, 0xc00, 0xf00]
            .iter()
            .map(|&p| (15 * p) >> 12)
            .sum::<i32>();
        assert_eq!(e.engine.rpm, expected);
        assert!(e.engine.rpm > 0x2ee);
    }

    #[test]
    fn new_regime_on_runs_in_one_step() {
        let mut e = synthetic_state();
        e.engine.current = 0x1000;
        e.car.vel = car_traction::local_velocity_to_world(&e.car.orient, [0, 0, 1200]);
        e.collision_options.new_regime = true;
        e.engine.rpm = 0x2ef;
        e.one_step();
        assert_eq!(e.car_251b, 1);
    }


    #[test]
    fn loop_moves_with_throttle_and_to_without_it() {
        let Some(mut with) = test_real_state() else {
            return;
        };
        with.input.device = Device::new();
        with.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        simulation_steps(&mut with, 5 * SIM_HZ as u64);
        assert_eq!(with.steps, 150, "5 s at 30 Hz are 150 steps");
        let l = car_traction::world_velocity_to_local(&with.car.orient, with.car.vel);
        assert!(l[2] > 0, "the longitudinal speed should be positive: local {l:?}");
        assert!(with.walked_distance() > 0.0, "the distance should be > 0");
        assert!(
            with.walked_distance() < 20.0,
            "the car moved {} E: the u/E border is not applied",
            with.walked_distance()
        );
        let pose = with.pose.as_ref().expect("resolved pose");
        assert!(pose.wheels_in_ground >= 1, "no wheel found the ground");

        let Some(mut without) = test_real_state() else {
            return;
        };
        without.input.device = Device::new();
        simulation_steps(&mut without, 5 * SIM_HZ as u64);
        assert!(
            without.walked_distance() < 0.05,
            "without a pedal the car cannot move: {} E",
            without.walked_distance()
        );
    }

    #[test]
    fn fisica_does_not_depend_from_frames() {
        let run = |hz: f32| -> u64 {
            let mut e = synthetic_state();
            e.input.device = Device::new();
            e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
            let n = (hz * 2.0) as u32;
            for _ in 0..n {
                simulation_step(&mut e, 1.0 / hz);
            }
            e.steps
        };
        let a = run(30.0);
        let b = run(60.0);
        let c = run(144.0);
        assert_eq!(a, 60, "2 s at 30 Hz = 60 steps");
        assert!((b as i64 - a as i64).abs() <= 1, "60 Hz gave {b}");
        assert!((c as i64 - a as i64).abs() <= 1, "144 Hz gave {c}");
    }

    #[test]
    fn relation_table_shifts_r() {
        let r = [1, 2, 3, 4, 5, 6, 7];
        assert_eq!(relation_table(&r, 0), [1, 2, 3, 4, 5, 6, 7, 0]);
        assert_eq!(relation_table(&r, -1), [0, 1, 2, 3, 4, 5, 6, 7]);
        assert_eq!(relation_table(&r, 1), [2, 3, 4, 5, 6, 7, 0, 0]);
    }

    #[test]
    fn the_0x5f_count_part_and_fast_advance_carries_0x59() {
        let mut e = synthetic_state();
        e.released_start = false;
        e.release_start();
        assert_eq!(e.count, 0x5f);
        assert_eq!(e.grid_fast_advance(), 6);
        assert_eq!(e.count, FINISHED_COUNT);
        assert_eq!(e.grid_fast_advance(), 0);
        e.restart();
        assert_eq!(e.count, 0x5f);
    }

    #[test]
    fn automatic_passes_from_1a_2a_accelerate() {
        let Some(mut e) = test_real_state() else {
            return;
        };
        e.input.automatic = true;
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        let mut passed = false;
        for _ in 0..600 {
            e.one_step();
            assert!(e.engine.rpm <= e.engine.cut && e.engine.rpm >= 750);
            if e.car.gear >= 2 {
                passed = true;
                break;
            }
        }
        assert!(passed, "gear={} rpm={}", e.car.gear, e.engine.rpm);
    }

    fn state_km_h(target: f32) -> Option<RaceState> {
        let mut e = test_real_state()?;
        e.input.automatic = true;
        for _ in 0..60 * SIM_HZ as u64 {
            if km_h(&e) >= target {
                return Some(e);
            }
            e.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[0]]);
            e.one_step();
        }
        panic!("LMCAR02 did not reach {target} km/h in 60 s (stayed at {})", km_h(&e));
    }

    fn km_h(e: &RaceState) -> f32 {
        e.hud().speed_km_h
    }

    #[test]
    fn lf09_100_kmh_without_throttle_decai_is_to() {
        let Some(mut free) = state_km_h(100.0) else {
            return;
        };
        let v0 = km_h(&free);
        assert!((100.0..110.0).contains(&v0), "starting at {v0} km/h");
        let mut samples = Vec::new();
        for i in 1..=30 * SIM_HZ as u64 {
            free.input.device = Device::new();
            free.one_step();
            if i % (5 * SIM_HZ as u64) == 0 {
                samples.push(km_h(&free));
            }
        }
        println!("coasting: {samples:?}");
        assert!(
            samples[0] < v0 * 0.9,
            "coasting: after 5 s still {} km/h (from {v0}): no friction {samples:?}",
            samples[0]
        );
        assert!(
            samples.windows(2).all(|w| w[1] < w[0] || w[0] < 1.0),
            "coasting: does not decay monotonically {samples:?}"
        );
        assert!(
            km_h(&free) < v0 * 0.5,
            "coasting: after 30 s still {} km/h {samples:?}",
            km_h(&free)
        );

        let Some(mut brake) = state_km_h(100.0) else {
            return;
        };
        let mut steps_until_stop = None;
        let mut to_move_back = None;
        for i in 1..=30 * SIM_HZ as u64 {
            brake.input.device = Device::with_keys(&[KEYBOARD_DEFAULTS[1]]);
            brake.one_step();
            if km_h(&brake) < 1.0 && steps_until_stop.is_none() {
                steps_until_stop = Some(i);
            }
            if steps_until_stop.is_some_and(|p| i == p + 2 * SIM_HZ as u64) {
                to_move_back = Some((
                    brake.car.gear,
                    car_traction::world_velocity_to_local(&brake.car.orient, brake.car.vel),
                ));
            }
        }
        println!("braking: stopped after {steps_until_stop:?} steps");
        let p = steps_until_stop.expect("braking from 100 km/h never stopped in 30 s");
        assert!(
            p < 15 * SIM_HZ as u64,
            "braked too slowly: {p} steps"
        );
        let (gear, l) = to_move_back.expect("2 s after stopping");
        assert_eq!(gear, 0, "the brake held after stopping goes into reverse");
        assert!(l[2] < 0, "in reverse the car goes back: local {l:?}");
    }

    #[test]
    fn lf09_curve_high_speed_slides_from_side() {
        for key in [KEYBOARD_DEFAULTS[2], KEYBOARD_DEFAULTS[3]] {
            let Some(mut e) = state_km_h(100.0) else {
                return;
            };
            let mut max_lat = 0i32;
            let mut max_long = 0i32;
            for _ in 0..60 {
                e.input.device = Device::with_keys(&[key]);
                e.one_step();
                let l = car_traction::world_velocity_to_local(&e.car.orient, e.car.vel);
                max_lat = max_lat.max(l[0].abs());
                max_long = max_long.max(l[2].abs());
            }
            println!("key {key}: max lateral {max_lat} / longitudinal {max_long}");
            assert!(
                max_lat as f32 > 0.02 * max_long as f32,
                "no lateral slide (lat {max_lat} vs long {max_long})"
            );
        }
    }

    #[test]
    fn start_orientation_puts_front_in_direction() {
        let m = direction_orientation([0.0, 1.0]);
        assert_eq!(
            m,
            [4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
            "must be the identity"
        );
        let m = direction_orientation([1.0, 0.0]);
        assert_eq!((m[2], m[5], m[8]), (4096, 0, 0));
        let n = ((m[2] as f32).powi(2) + (m[5] as f32).powi(2) + (m[8] as f32).powi(2)).sqrt();
        assert!((n - 4096.0).abs() < 1.0);
    }


    #[test]
    fn exact_position_does_not_truncate_and_mesh_coincides_with_camera() {
        let spot = [-7.3125_f32, -3.4485, 2.9375];
        let state = RaceState::from_pieces(
            synthetic_ground(),
            synthetic_wheels(),
            PoseParameters::default(),
            CarConfig::default(),
            CosFile {
                sin: (0..ENTRIES).map(cos::sin_exact_q12).collect(),
                cos_of_sin: (0..ENTRIES).map(cos::cos_of_sin_exact).collect(),
            },
            spot,
            [0.0, 1.0],
        );
        let p = state.world_position();
        assert!(
            (p[1] - (-3.4485)).abs() < 1e-5,
            "exact position back to the world: {p:?}"
        );
        assert!(
            (p[0] - spot[0]).abs() < 1e-5 && (p[2] - spot[2]).abs() < 1e-5,
            "the position is not the origin: {p:?} vs {spot:?}"
        );
    }

    #[test]
    fn u_boundary_to_and_uses_64x4096() {
        assert_eq!(WORLD_UNITS_PER_POS, 64.0 * 4096.0);
        assert_eq!(WORLD_UNITS_PER_POS / UNITS_PER_POS, 4096.0);
        let p = [12.5_f32, -3.4485, -7.25];
        let pos = world_position(p);
        assert_eq!(pos[0], (12.5 * WORLD_UNITS_PER_POS) as i32);
        for k in 0..3 {
            let lap = pos[k] as f32 / WORLD_UNITS_PER_POS;
            assert!(
                (lap - p[k]).abs() < 1e-4,
                "round trip at {k}: {lap} vs {}",
                p[k]
            );
        }
    }

    #[test]
    fn player_car_stays_in_track02_ground() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            println!("[skip] no installation in {}", root.display());
            return;
        }
        let world = match World::from_install(&root, 2) {
            Ok(m) => m,
            Err(e) => {
                println!("[skip] could not mount TRACK02: {e}");
                return;
            }
        };
        let mut state = RaceState::from_world(&world, &root, "LMCAR02");
        simulation_steps(&mut state, 30);

        let p = state.world_position();
        let ground = state
            .ground_height()
            .expect("TRACK02 has ground under the starting point");
        let deviation = state.ground_deviation().unwrap();
        println!(
            "TRACK02: origin {p:?}; ground {ground:.4}; deviation {deviation:.4} u; wheels on the ground {:?}",
            state.pose.as_ref().map(|q| q.wheels_in_ground)
        );
        assert!(
            deviation.abs() < 0.5,
            "the origin ({p:?}) must be on the ground ({ground}): deviation {deviation}"
        );
        assert!(
            deviation > -0.05,
            "the car ended up INSIDE the road: deviation {deviation}"
        );
        let pose = state.pose.as_ref().expect("resolved pose");
        assert!(
            pose.wheels_in_ground >= 1,
            "no wheel found the ground: {pose:?}"
        );
    }



    #[test]
    fn hud_exits_from_engine_and_says_unit() {
        let Some(mut e) = test_real_state() else {
            return;
        };
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        simulation_steps(&mut e, 150); // 5 s a 30 Hz

        let h = e.hud();
        assert_eq!(h.speed_u_per_step, e.car.speed_mag);
        assert!(h.speed_u_per_step > 0, "the car moved: {h:?}");
        assert!((h.speed_and_per_step - e.speed_per_step()).abs() < 1e-6);
        assert!((h.speed_and_per_s - h.speed_and_per_step * SIM_HZ as f32).abs() < 1e-4);
        assert!(
            (h.speed_km_h - h.speed_and_per_s * METERS_PER_E * 3.6).abs() < 1e-3,
            "the units do not add up: {h:?}"
        );
        assert_eq!(h.steps, 150);
        assert!(
            (h.time_s - 5.0).abs() < 1e-6,
            "time {:.4} of 150 steps",
            h.time_s
        );
        assert_eq!(h.gear, e.car.gear);
        assert_eq!(h.lap, 1, "the car did not go back to the start: {h:?}");
        assert!((h.distance_e - e.walked_distance()).abs() < 1e-6);
        assert_eq!(h.wheels_in_ground, e.pose.as_ref().unwrap().wheels_in_ground);
        match h.wheels_in_ground {
            0 => assert_eq!(h.ground_e_deviation, None),
            _ => {
                let d = h
                    .ground_e_deviation
                    .expect("with contact there must be a deviation");
                assert!(d.abs() < 0.5, "deviation {d} from the ground");
            }
        }

        let t = hud_text(&h, "track02", "LMCAR02");
        for needle in [
            "phase:",
            "u/step",
            "E/step",
            "E/s",
            "km/h",
            "gear:",
            "time:",
            "lap:",
            "gate:",
            "distance:",
        ] {
            assert!(
                t.contains(needle),
                "the HUD text does not have {needle:?}:\n{t}"
            );
        }
        assert!(
            t.contains("track02") && t.contains("LMCAR02"),
            "the text does not give the session:\n{t}"
        );
    }

    #[test]
    fn restart_restores_start_state() {
        let Some(mut e) = test_real_state() else {
            return;
        };
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        let start = (e.world_position(), e.car.orient, e.car.gear, e.car.pos);
        assert_eq!(start.2, 1, "the gearbox of the player starts in 1st");

        simulation_steps(&mut e, 90);
        assert!(e.walked_distance() > 0.0, "the car did not move");
        assert!(e.steps > 0);
        assert_ne!(e.world_position(), start.0, "it should have left the start");

        e.restart();
        assert_eq!(e.steps, 0, "the step counter must go back to zero");
        assert!(
            (e.hud().time_s - 0.0).abs() < 1e-9,
            "the HUD time must go back to zero"
        );
        assert_eq!(e.car.vel, [0, 0, 0], "the speed must go back to zero");
        assert_eq!(e.car.gear, 1, "the gearbox must go back to 1st");
        assert_eq!(
            e.car.lap, 0,
            "the lap of the engine (+0x2534) must go back to 0 (the grid)"
        );
        assert_eq!(e.laps.lap(), 1, "the HUD shows max(1) on the grid");
        assert!(
            e.pose.is_none(),
            "the pose cannot be that of the previous race"
        );
        assert!(e.last.is_none());
        assert_eq!(e.hud().distance_e, 0.0);
        for _ in 0..=LAST_SETTLING_STEPS {
            e.settling_step();
        }
        assert_eq!(e.steps, 0, "the settling does not count steps");
        for k in 0..3 {
            assert!(
                (e.car.pos[k] - start.3[k]).abs() < 1 << 6,
                "the `pos` of the physics must go back to the start: {:?} {:?}",
                e.car.pos,
                start.3
            );
        }
        for (a, b) in e.car.orient.iter().zip(&start.1) {
            assert!((a - b).abs() < 16, "the orientation: {:?} {:?}", e.car.orient, start.1);
        }
        assert_eq!(simulation_step(&mut e, 2.0 * SIM_STEP), 2);
    }

    #[test]
    fn without_engine_gates_lap_stays_in_first() {
        let mut e = synthetic_state();
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);
        simulation_steps(&mut e, 150);
        assert_eq!(e.laps.lap(), 1, "without gates there is no lap to count");
        assert!(e.laps.gates.is_empty());
        assert_eq!(e.hud().lap, 1);
        assert_eq!(e.hud().phase, RacePhase::Running);
        assert_eq!(e.hud().gate, None);
    }

    #[test]
    fn session_line_says_choice() {
        let l = session_line("track02", (39, 42), 2.0, 1, "LMCAR02");
        assert!(l.starts_with("session:"), "{l}");
        assert!(l.contains("track02"), "{l}");
        assert!(l.contains("39x42"), "{l}");
        assert!(l.contains("1 car(s)"), "{l}");
        assert!(l.contains("LMCAR02"), "{l}");
    }
    #[test]
    fn in_real_track_car_does_not_cross_one_wall() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            return;
        }
        let Ok(world) = World::from_install(&root, 7) else {
            return;
        };
        let c = crate::race::Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let mut e = c.player;
        let ground = e.ground.clone();
        let mut tested = 0;
        for t in ground.iter().filter(|t| {
            t.plane.normal[1].abs() < 0.3
                && t.local.is_some()
        }) {
            let n = t.plane.normal;
            let ce = t.center();
            let area = {
                let (a, b, c) = (t.vertices[0], t.vertices[1], t.vertices[2]);
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let x = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt() / 2.0
            };
            if area < 0.2 {
                continue;
            }
            tested += 1;
            if tested > 6 {
                break;
            }
            e.collision.wall_contact = None;
            e.set_body_box(Some(box_lmcar01()));
            e.car.orient = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
            let u = |x: f32| (x * WORLD_UNITS_PER_POS) as i32;
            let d0 = 3.0f32;
            let ini = [ce[0] + n[0] * d0, ce[1], ce[2] + n[2] * d0];
            e.car.pos = [u(ini[0]), u(ini[1]), u(ini[2])];
            e.car.prev_pos = e.car.pos;
            let this_step = 0.02f32;
            let dir = [-n[0], -n[2]];
            let t0 = std::time::Instant::now();
            let mut minimum = f32::MAX;
            e.car.vel = [u(dir[0] * this_step), 0, u(dir[1] * this_step)];
            for _ in 0..400 {
                e.car.prev_pos = e.car.pos;
                for k in 0..3 {
                    e.car.pos[k] = e.car.pos[k].wrapping_add(e.car.vel[k]);
                }
                e.collide_with_solid();
                minimum = minimum.min(t.plane.distance(e.world_position()));
            }
            eprintln!("WALL: minimum {minimum:.3} at {:?}", t0.elapsed());
            assert!(
                minimum > 0.0,
                "went through the wall (n {n:?}): {minimum}"
            );
        }
        assert!(tested > 0, "no walls on the track");
    }
}
