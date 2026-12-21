//! The sound of the race: connects the sound scene of the engine (`lm24_engine::audio`: `Scene`,
//! `Output`) to the session of the app. Pure Rust: no Bevy and no window, so it also runs headless.
//!
//! ```text
//! lm24_data::audio_mix / audio_effects   the mathematics and the rules of the original
//! lm24_engine::audio                     the scene: what to play and with which pitch, block by block
//! lm24_audio_cpal::CpalOutput            the output to a device
//! this module                            connects the scene to the session (engine speed, listener, cars)
//! ```
//!
//! - The engine of each car: the 3 voices of the `SAMPLESET` of its model
//!   ([`EngineSources::car_engine`]).
//! - The 3D: the listener is the camera ([`camera_listener`]) and each car has its position
//!   ([`sound_position`]), in sound units ([`SOUND_UNITS_PER_WORLD_UNIT`]).
//! - The delivery: each frame produces the amount of sound that `dt` asks for ([`frame_frames`]),
//!   so the queue of the sound card stays balanced.
//!
//! Headless mode: `LM24_SOUND=<seconds>` runs that many seconds of simulation, writes a `.wav` in
//! `%TEMP%` and prints the numbers (peak, RMS, pitch).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use lm24_core::fixed_timestep::{SIM_HZ, SIM_STEP};
use lm24_core::game_dir;

use lm24_data::audio_effects::{
    self, Effect, SurfaceInput, Estado2f, SurfaceState, SoundsTable,
};
use lm24_data::engine_audio::{self, RegimeThresholds, SampleTable};
use lm24_data::car_sim::CarState;
use lm24_data::car_traction;
use lm24_data::keydll::KEYBOARD_DEFAULTS;
use lm24_data::ls::LevelScript;
use lm24_data::sam::SampleBank;

use lm24_engine::audio::{
    self, camera_listener, sound_position, Scene, Format, CarEngine, Output, WavOutput,
    SOUND_UNITS_PER_WORLD_UNIT,
};
use lm24_engine::input::Device;
use lm24_engine::frontend::{self, SoundDevice, SoundOptions};
use lm24_engine::particles::{Random, Generator};
use lm24_engine::world::World;

use crate::simulation::{self, RaceState};

/// The default name of the test file (`%TEMP%\lm24-sound.wav`).
pub const WAV_NAME_PER_DEFAULT: &str = "lm24-sound.wav";

/// The minimum of sound that one frame feeds (ms). Never 0.
pub const MINIMUM_MS_PER_FRAME: f32 = 1.0;

/// The maximum of sound that one frame feeds (ms): 250 ms, for a very long frame (window being
/// dragged).
pub const MAXIMUM_MS_PER_FRAME: f32 = 250.0;

// ---- The engine speed ----

// The engine of each car: 3 voices of the `SAMPLESET` of the model, with the volume and the pitch
// given by the rpm (`+0x2524`) and the throttle (`+0x24f8`).

/// The sources of the engine sound: `LeMans.sam`, the table of samples (end of the `.trk`) and the
/// `SAMPLESET` of the models.
pub struct EngineSources {
    bank: SampleBank,
    table: SampleTable,
    sets: BTreeMap<String, u8>,
    /// `T[id]` (`4b107c + id*0x14`): the A/B/C fields of rolling/skidding, from the same table of
    /// samples.
    sounds: SoundsTable,
}

impl EngineSources {
    /// Opens the three sources. `None` (and says why) if one is missing: the game then has no
    /// engine sound, which is not an error.
    pub fn open(root: &Path) -> Option<Self> {
        let data = game_dir::data_dir(root);
        let sam = data.join("LeMans.sam");
        let bank = match SampleBank::open(&sam) {
            Ok(b) => b,
            Err(e) => {
                println!(
                    "sound: NO ENGINE: could not open {}: {e} (the game has no engine sound; not an error)",
                    sam.display()
                );
                return None;
            }
        };
        let Some(table) = SampleTable::from_data_folder(&data, None) else {
            println!("sound: NO ENGINE: no .trk has the table of samples (the game has no engine sound)");
            return None;
        };
        let ls = data.join("lmcars").join("lmcars.ls");
        let sets = match LevelScript::open(&ls) {
            Ok(ls) => engine_audio::sets_per_model(&ls),
            Err(e) => {
                println!(
                    "sound: NO ENGINE: could not open {}: {e} (without SAMPLESET there is no sample for the car)",
                    ls.display()
                );
                return None;
            }
        };
        println!(
            "sound: engine per car: {} samples in the table of the .trk, {} models with SAMPLESET",
            table.records.len(),
            sets.len()
        );
        let sounds = SoundsTable::from_sample_table(&table);
        Some(EngineSources {
            bank,
            table,
            sets,
            sounds,
        })
    }

    /// Registers in `scene` the samples of the effects (`0x2e`, `0x2f`, `0x20`, `0x30`, `0x31`).
    pub fn log_effects(&self, scene: &mut Scene) -> usize {
        let mut n = 0;
        for id in [
            audio_effects::ID_SWAP_CRACK,
            audio_effects::ID_EFFECT_2F,
            audio_effects::ID_IMPACT,
            audio_effects::ID_IMPACT_30,
            audio_effects::ID_IMPACT_31,
            audio_effects::ID_STRONG_IMPACT,
        ] {
            if let Some((pcm, rate)) = audio::sample_of_id(&self.bank, &self.table, id as usize)
            {
                scene.log_effect(id, pcm, rate);
                n += 1;
            }
        }
        n
    }

    /// Registers the samples that rolling/skidding and the generic sound per material can ask for.
    pub fn log_surfaces(&self, scene: &mut Scene) -> usize {
        let mut n = 0;
        for id in 0x1fu32..=0x37 {
            if scene.effect_samples.contains_key(&id) {
                continue;
            }
            if let Some((pcm, rate)) = audio::sample_of_id(&self.bank, &self.table, id as usize)
            {
                scene.log_effect(id, pcm, rate);
                n += 1;
            }
        }
        n
    }

    /// The `SAMPLESET` (`car+0x2658`) of a model (`LMCAR01`, upper or lower case).
    pub fn model_set(&self, model: &str) -> Option<u8> {
        self.sets.get(&model.to_ascii_uppercase()).copied()
    }

    /// The engine (3 voices) of car `id` of `model`. `rpm_reference` = `car+0x20e0`. `None` if the
    /// model has no `SAMPLESET`.
    pub fn car_engine(
        &self,
        id: usize,
        model: &str,
        rpm_reference: i32,
    ) -> Option<CarEngine> {
        let set = self.model_set(model)?;
        self.set_engine(id, set, rpm_reference)
    }

    /// The engine (3 voices) of car `id` with the `SAMPLESET` `set` already chosen.
    pub fn set_engine(
        &self,
        id: usize,
        set: u8,
        rpm_reference: i32,
    ) -> Option<CarEngine> {
        // The thresholds are constants of `CarInit` (the same in every car).
        CarEngine::from_bank(
            &self.bank,
            &self.table,
            id,
            set,
            RegimeThresholds::default(),
            rpm_reference,
        )
    }
}

/// The voice key of the engine of an AI car: the `nn` of `LMCARnn` (`car+0x5b4`, `FUN_00489240
/// @0x489376`).
pub fn engine_key(model: &str) -> Option<usize> {
    let b = model.as_bytes();
    if b.len() < 7 || !b[..5].eq_ignore_ascii_case(b"LMCAR") {
        return None;
    }
    if !b[5].is_ascii_digit() || !b[6].is_ascii_digit() {
        return None;
    }
    let nn = (b[5] - b'0') as usize * 10 + (b[6] - b'0') as usize;
    (nn != 0).then_some(nn)
}

/// The distance of a car without sound (`FUN_0047dc70`: no car or with `+0x512`).
pub const DISTANCE_OUTSIDE_SOUND: i32 = 0x7fff_ffff;

/// The distance from `pos` (Q6, `car+0x18/1c/20` or `+0x48/4c/50`) to the camera `camera_u`
/// (`DAT_006fd418/1c/20`).
pub fn camera_distance(pos: [i32; 3], camera_u: [i32; 3]) -> i32 {
    let v = std::array::from_fn(|k| (pos[k] >> 6).wrapping_sub(camera_u[k]));
    lm24_data::car_sim::normalize(v).0
}

/// The 4 cars that ask for sound (`FUN_0047dc70`): 4 rounds, each one picks the index of the table
/// with the smallest distance.
pub fn sound_four(dist: &[i32]) -> Vec<usize> {
    let mut chosen = vec![false; dist.len()];
    let mut v = Vec::with_capacity(4);
    for _ in 0..4 {
        let mut best = None;
        let mut less = DISTANCE_OUTSIDE_SOUND;
        for (i, &d) in dist.iter().enumerate() {
            if !chosen[i] && d < less {
                best = Some(i);
                less = d;
            }
        }
        if let Some(i) = best {
            chosen[i] = true;
            v.push(i);
        }
    }
    v
}

/// `DAT_004b1400`: the volume of the sound of gate 3.
pub const PIT_GATE_VOLUME: i32 = 0x4000;
/// `DAT_004b1404`: the pitch of the sound of gate 3.
pub const PIT_GATE_PITCH: i32 = 44_100;

/// The effects handle (`car+0x14`) of car `id`, different from that of the engine (`car+0x5b4`).
pub const fn effect_handle(id: usize) -> usize {
    id * 2 + 1
}

/// The handle of the track emitters (the index `i` of `FUN_00429990`), in a range above those of
/// the cars.
pub const fn emitter_handle(i: usize) -> usize {
    0x1_0000 + i
}

/// The handle of the sounds asked for with `car+0x5b4` (the `nn` of the model; `FUN_0047b980` plays
/// the impact with it).
pub const fn handle_5b4(nn: usize) -> usize {
    nn * 2
}

/// The sound state of the effects of a car that does not live in `CarState`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectState {
    /// `RandModulo` (Park-Miller, `0x452e20`, the state `0x6f239c` of the whole game): lent by the
    /// frame.
    pub rng: Generator,
    /// `car+0x21c0` (cooldown), `car+0x21bc`: the state of effect `0x2f`.
    pub e2f: Estado2f,
    /// `car+0x2594` (smoothed volume) and `car+0x266c` (accumulator of the roughness).
    pub surface: SurfaceState,
    /// `T[id]` (A/B/C) of rolling/skidding; `None` without the engine sources.
    pub sounds: Option<SoundsTable>,
}

impl Default for EffectState {
    fn default() -> Self {
        EffectState {
            rng: Generator::with_state(
                crate::start::seed(crate::start::DEFAULT_STEPS).1,
            ),
            e2f: Estado2f::default(),
            surface: SurfaceState::default(),
            sounds: None,
        }
    }
}

/// The state of `FUN_0047d270` of an opponent that does not live in `CarState`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AiEffects {
    pub e2f: Estado2f,
    pub surface: SurfaceState,
}

/// What `FUN_0047d270` reads from the body of an opponent (`CarUpdateBodyAi`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundBody {
    /// `+0x511`.
    pub c511: bool,
    /// `+0x2624..27` (`i8`; `-1` without a material).
    pub materials: [i32; 4],
    /// `+0x2574..80`.
    pub forces: [i32; 4],
    /// `+0x262c`.
    pub v262c: i32,
    /// `+0x2528` e `+0x252c`.
    pub c2528: i32,
    pub c252c: i32,
    /// `+0x20a0 != 0`.
    pub c20a0: bool,
}

impl SoundBody {
    pub fn from_body(k: &lm24_data::car_body_ai::CarAi) -> Self {
        SoundBody {
            c511: k.c_511 != 0,
            materials: k.c_2624_a_2627.map(|m| i32::from(m as i8)),
            forces: k.c_2574_a_2580,
            v262c: k.c_262c,
            c2528: k.c_2528,
            c252c: k.c_252c,
            c20a0: k.c_20a0 != 0,
        }
    }
}

/// The throttle that the sound sees: `car+0x24f8`, 0 during the gear change (`car+0x25d0 != 0`).
pub fn player_throttle(state: &RaceState) -> i32 {
    // The gear change is that of the gearbox or that of the body (`car_25d0`, the automatic one).
    if state.input.box_.in_pass() || state.car_25d0 != 0 {
        0
    } else {
        state.car.throttle.clamp(0, engine_audio::FULL)
    }
}

/// The signed longitudinal speed of the car, `+0x262c` (in the unit of the engine).
pub fn car_regime(car: &CarState) -> i32 {
    car_traction::world_velocity_to_local(&car.orient, car.vel)[2]
}

/// The "right" of a direction `(dx, dz)`, normalised: the vector that completes the basis of the
/// listener.
pub fn direction_right(direction: [f32; 2]) -> [f32; 3] {
    let n = (direction[0] * direction[0] + direction[1] * direction[1]).sqrt();
    let (dx, dz) = if n < 1e-6 {
        (0.0, 1.0)
    } else {
        (direction[0] / n, direction[1] / n)
    };
    [dz, 0.0, -dx]
}

/// How many sound frames (samples per channel) a frame of `dt_s` seconds feeds, kept between the
/// minimum and the maximum above.
pub fn frame_frames(dt_s: f32, rate: u32) -> usize {
    if rate == 0 {
        return 0;
    }
    let ms = if dt_s.is_finite() {
        (dt_s * 1000.0).clamp(MINIMUM_MS_PER_FRAME, MAXIMUM_MS_PER_FRAME)
    } else {
        MINIMUM_MS_PER_FRAME
    };
    (rate as f64 * ms as f64 / 1000.0).round() as usize
}

// ---- The sound of the session ----

/// Doppler `p2` of a car (`FUN_0047d270`, first lines): a pure function of the distance to the
/// camera now and in the previous frame.
pub fn doppler_p2(
    dist: i32,
    c54c: i32,
    dat_6fd414_zero: bool,
    player_outside_pit: bool,
    previous_dist_to_listener: i32,
) -> (i32, i32) {
    let c54c = if c54c == 0 { dist } else { c54c };
    let p2 = if dat_6fd414_zero {
        dist.wrapping_sub(c54c)
    } else if player_outside_pit {
        0
    } else {
        dist.wrapping_sub(previous_dist_to_listener)
    };
    (p2, c54c)
}

/// The sound of the game: the `Scene` (engines, listener, cars) and the output to the device.
pub struct Sound {
    /// The sound scene.
    pub scene: Scene,
    /// The output to the device; `None` = silent game (the card did not open).
    pub output: Option<lm24_audio_cpal::CpalOutput>,
    /// Is there an engine loaded (did `LeMans.sam` open)? The game can lack the engine sound and
    /// still have a card.
    pub has_engine: bool,
    /// The lowest engine speed seen (for the pitch log).
    pub regime_min: i32,
    /// The highest engine speed seen.
    pub regime_max: i32,
    /// How many times the engine speed was set (the 1st one initialises min/max).
    pub regime_steps: u64,
    /// How many blocks were handed to the output.
    pub blocks: u64,
    /// How many samples the output accepted (all channels).
    pub samples: u64,
    /// In pause (`SoundPause`), the race produces no sound.
    pub paused: bool,
    /// How many sound frames the pause silenced.
    pub blocks_in_pause: u64,
    /// The engine sources per car (`None` = no engine sound).
    pub fonts: Option<EngineSources>,
    /// The cars already tried `(id, model)`: neither the attempt nor the log is repeated.
    pub tried_cars: Vec<(usize, String)>,
    /// The state of the effects of the player (`RandModulo`, effect `0x2f`).
    pub effects: EffectState,
    /// The `car+0x54c` of each car (`slot`: 0 = the player, `k` = `ai[k-1]`): the distance to the
    /// camera.
    pub distance_54c: BTreeMap<usize, i32>,
    /// The `+0x21bc/21c0` and the `+0x2594/266c` of each opponent (`slot`), [`AiEffects`].
    pub effects_ai: BTreeMap<usize, AiEffects>,
    /// The channels of the *Channels* option (`+0x20c68`, `DAT_006eac1c`; 8/16/32/64).
    pub channels: u32,
    /// The car model of the player (`DAT_004bd988`); `None` without a player (type 8).
    pub player_model: Option<String>,
    /// The *Sound Vol* (`[0x6eac10]`): the volume that `SoundSetVolume([0x6eac10])` restores
    /// after the half volume of the opening ([`Self::half_in_opening`]).
    pub screen_2_volume: f32,
}

impl Sound {
    /// Like [`Sound::open`], but with the card and the volume chosen in screen 2.
    pub fn open_with(root: &Path, options: &RaceSoundOptions) -> Sound {
        // The engine is that of the car (3 voices of the `SAMPLESET` of the model).
        let fonts = EngineSources::open(root);
        let has_engine = fonts.is_some();
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        // `DLLOpen` `0x10002784`: `DAT_100193f0 = +0x20c68`.
        scene.slots.limit = lm24_engine::frontend::voice_limit(options.channels);
        println!("sound: voice limit {:?} (Channels)", scene.slots.limit);
        if let Some(f) = fonts.as_ref() {
            let n = f.log_effects(&mut scene);
            println!("sound: {n}/5 effect samples (0x2e/0x2f/0x20/0x30/0x31) registered");
            let s = f.log_surfaces(&mut scene);
            println!("sound: +{s} surface samples (0x1f..0x37) registered");
        }
        let output = open_sign_node(&mut scene, options.device.as_deref());
        let mut sound = Sound {
            scene,
            output,
            has_engine,
            regime_min: 0,
            regime_max: 0,
            regime_steps: 0,
            blocks: 0,
            samples: 0,
            paused: false,
            blocks_in_pause: 0,
            fonts,
            tried_cars: Vec::new(),
            effects: EffectState::default(),
            distance_54c: BTreeMap::new(),
            effects_ai: BTreeMap::new(),
            channels: options.channels,
            player_model: None,
            screen_2_volume: 1.0,
        };
        sound.effects.sounds = sound.fonts.as_ref().map(|f| f.sounds.clone());
        sound.apply_volumes(options);
        sound
    }

    /// Connects car `id` (of `model`) to the sound: opens the 3 voices of its `SAMPLESET`. Returns
    /// `true` if it has an engine.
    pub fn turn_on_car(&mut self, id: usize, model: &str, rpm_reference: i32) -> bool {
        let already = self
            .tried_cars
            .iter()
            .position(|(i, m)| *i == id && m == model);
        if already.is_some() {
            return self.scene.cars.iter().any(|c| c.id == id);
        }
        // Another model with the same `id`: the old engine goes away.
        self.scene.cars.retain(|c| c.id != id);
        self.tried_cars.retain(|(i, _)| *i != id);
        self.tried_cars.push((id, model.to_string()));
        let Some(fonts) = self.fonts.as_ref() else {
            return false;
        };
        let set = self
            .shared_set(id)
            .or_else(|| fonts.model_set(model));
        match set.and_then(|n| fonts.set_engine(id, n, rpm_reference)) {
            Some(engine) => {
                let [i0, i1, i2] = engine_audio::set_ids(engine.set);
                println!(
                    "sound: car {id} ({model}): SAMPLESET {} -> samples {i0},{i1},{i2}; thresholds L_a={} L_b={} L_c={} L_d={}; reference rpm {rpm_reference}",
                    engine.set,
                    engine.thresholds.l_a,
                    engine.thresholds.l_b,
                    engine.thresholds.l_c,
                    engine.thresholds.l_d,
                  );
                self.scene.cars.push(engine);
                self.has_engine = true;
                true
            }
            None => {
                println!(
                    "sound: car {id} ({model}): NO ENGINE: no SAMPLESET in lmcars.ls or the set does not open (silent, not an error)"
                );
                false
            }
        }
    }

    /// The `SAMPLESET` that the race setup gives to an opponent (`id != 0`) with fewer than 32
    /// channels.
    pub fn shared_set(&self, id: usize) -> Option<u8> {
        if id == 0 || self.channels >= 0x20 {
            return None;
        }
        let model = self.player_model.as_deref()?;
        self.fonts.as_ref()?.model_set(model)
    }

    /// Gives the state of car `id` in this frame: rpm `+0x2524`, throttle `+0x24f8` (0 during the
    /// gear change).
    pub fn update_car(
        &mut self,
        id: usize,
        rpm: i32,
        throttle: i32,
        world_position: [f32; 3],
    ) {
        let scale = SOUND_UNITS_PER_WORLD_UNIT;
        let p2 = self.scene.p2;
        let Some(c) = self.scene.mut_car(id) else {
            return;
        };
        c.p2 = p2;
        let position = sound_position(world_position, scale);
        self.scene.set_car(id, rpm, throttle, position);
        self.log_regime(rpm);
    }

    /// The car of the player (id 0): connects it the 1st time and gives it the rpm.
    pub fn update_player(&mut self, state: &mut RaceState, model: &str) {
        self.turn_on_car(0, model, state.engine.rpm_max);
        // engine alive = `car+0x2090 > 0` (`CarState::fuel`: with an empty tank the engine stops).
        let live = state.car.fuel > 0;
        if let Some(c) = self.scene.mut_car(0) {
            c.live = live;
        }
        self.update_car(
            0,
            state.engine.rpm,
            player_throttle(state),
            state.world_position(),
        );
        self.player_effects(state);
    }

    /// Sound of an AI car: the same as the player except the `0x2e` crack, which only the player
    /// has (`DAT_004bd988`).
    pub fn update_ai(
        &mut self,
        slot: usize,
        model: &str,
        sound_engine: Option<(i32, i32)>,
        car: &lm24_data::car_sim::CarState,
        car_25e7: bool,
        world_position: [f32; 3],
        body: Option<SoundBody>,
        material_sound: &[i32; audio_effects::MATERIALS_WITH_SOUND],
    ) {
        let pos = sound_position(world_position, SOUND_UNITS_PER_WORLD_UNIT);
        let mut ef = self.effects_ai.get(&slot).copied().unwrap_or_default();
        if let Some(k) = body {
            let input = SurfaceInput {
                active: k.c511,
                indices: k.materials,
                material_sound: *material_sound,
                forces: k.forces,
                speed: k.v262c,
            };
            let output = self
                .effects
                .sounds
                .as_ref()
                .map(|sounds| audio_effects::surface(&mut ef.surface, &input, sounds));
            if let Some(output) = output {
                if let Some(e) = output.roughness {
                    self.play_car_effect(slot, e, pos);
                }
                if let Some(e) = output.scroll {
                    self.play_car_effect(slot, e, pos);
                }
            }
        }
        if let (Some((rpm, rpm_ref)), Some(key)) = (sound_engine, engine_key(model)) {
            if self.turn_on_car(key, model, rpm_ref) {
                if let Some(c) = self.scene.mut_car(key) {
                    c.live = car.fuel > 0;
                }
                let acel = car.throttle.clamp(0, engine_audio::FULL);
                self.update_car(key, rpm, acel, world_position);
            }
        }
        if let Some(k) = body {
            let e = &mut ef.e2f;
            e.live_engine = car.fuel > 0;
            e.current_rpm = k.c2528;
            e.previous_rpm = k.c252c;
            e.brake = car.brake;
            e.cut = k.c20a0;
            e.flag_20a1 = false;
            e.speed = k.v262c;
            e.pause = self.paused;
            let rng = &mut self.effects.rng;
            if let Some(effect) = audio_effects::effect_2f(e, &mut |n| rng.rand_module(n)) {
                self.play_car_effect(slot, effect, pos);
            }
            self.effects_ai.insert(slot, ef);
        }
        if car_25e7 {
            let sum = car.engine_force.wrapping_add(car.vel[1]);
            self.play_car_effect(slot, audio_effects::impact_0x20(sum), pos);
        }
        if let Some(e) = audio_effects::impact_31(car.tyre_flat_edge) {
            self.play_car_effect(slot, e, pos);
        }
        if let Some(e) = audio_effects::impact_30(car.tyre_flat) {
            self.play_car_effect(slot, e, pos);
        }
    }

    /// The `p2` of a car (`FUN_0047d270`, with the `car+0x54c` in [`Sound::distance_54c`]).
    pub fn car_p2(
        &mut self,
        slot: usize,
        dist: i32,
        dat_6fd414_zero: bool,
        player_outside_pit: bool,
        previous_dist_to_listener: i32,
    ) -> i32 {
        let c54c = self.distance_54c.get(&slot).copied().unwrap_or(0);
        let (p2, _) = doppler_p2(
            dist,
            c54c,
            dat_6fd414_zero,
            player_outside_pit,
            previous_dist_to_listener,
        );
        self.distance_54c.insert(slot, dist);
        p2
    }

    /// The end of `FUN_0047dc70`: `car+0x54c = dist` in every car of the table, whether it asked
    /// for sound or not.
    pub fn keep_54c(&mut self, slot: usize, dist: i32) {
        self.distance_54c.insert(slot, dist);
    }

    /// The `p2` of `sound_SetSoundPos` (`DAT_10019248`) that the next requests use.
    pub fn position(&mut self, p2: i32) {
        self.scene.p2 = p2;
    }

    /// The sound of gate 3 with Pits On (`CarGateHit` `0x47cb93..0x47cbbd`):
    /// `SoundSetSoundPos(car+0x668, 0)` and `PlaySample` with the volume [`VOLUME_GATE_3`] and the
    /// pitch of the gate.
    pub fn pit_gate(&mut self, pos_u: [i32; 3]) -> bool {
        if self.paused {
            return false;
        }
        let id = lm24_data::car_race::PIT_GATE_SOUND;
        self.position(0);
        self.scene.play_effect(
            0,
            id,
            PIT_GATE_VOLUME,
            PIT_GATE_PITCH,
            pos_u.map(|v| v as f32),
            audio_effects::restart_buffer(id),
        )
    }

    /// A track emitter (`FUN_00429990` `0x429a1a..0x429a31`): `SoundSetSoundPos(&record, delta)`
    /// and `PlaySample`. Frequency 0 means "leave it", so the `delta` does not change the emitter,
    /// but it stays in `p2` (`DAT_10019248`) for the next request, as in the original.
    pub fn play_emitter(
        &mut self,
        i: usize,
        sample: u32,
        volume: i32,
        pos_u: [i32; 3],
        delta: i32,
    ) -> bool {
        self.position(delta);
        if self.paused {
            return false;
        }
        self.scene.play_effect(
            emitter_handle(i),
            sample,
            volume,
            0,
            pos_u.map(|v| v as f32),
            audio_effects::restart_buffer(sample),
        )
    }

    /// The sound of a firework (`FUN_00411340`): the handle is the literal `0`.
    pub fn play_fire(&mut self, s: &crate::fireworks::FireSound) -> bool {
        if self.paused {
            return false;
        }
        self.position(0);
        self.scene.play_effect(
            0,
            s.id,
            crate::fireworks::VOLUME,
            s.pitch,
            s.pos_u.map(|v| v as f32),
            audio_effects::restart_buffer(s.id),
        )
    }

    /// The sound of the rain (`RaceRender` `0x4593e6..0x459436`): in each frame, at the camera,
    /// `0x23` or `0x29`.
    pub fn rain(&mut self, storm: bool, camera_u: [i32; 3]) -> bool {
        let id = if storm {
            crate::race_drawing::STORM_SOUND
        } else {
            crate::race_drawing::RAIN_SOUND
        };
        self.play_from_pit(id, camera_u)
    }

    /// A sound of the pit menu (`FUN_004842c0` `0x4842e6..0x48444a`, `0x33..0x37`): at the camera
    /// (`0x6fd418`).
    pub fn play_from_pit(&mut self, id: u32, camera_u: [i32; 3]) -> bool {
        let Some(e) = self.effects.sounds.as_ref().and_then(|t| t.input(id as i32)) else {
            return false;
        };
        if self.paused {
            return false;
        }
        self.position(0);
        self.scene.play_effect(
            0,
            id,
            e.a,
            e.b,
            camera_u.map(|v| v as f32),
            audio_effects::restart_buffer(id),
        )
    }

    /// The sound of an impact with the track (`FUN_0047b980` `0x47bbcb..0x47bc08`): `SetSoundPos`
    /// at the position of the car.
    pub fn play_impact(&mut self, s: &crate::race::ImpactSound) -> bool {
        if self.paused {
            return false;
        }
        let e = s.effect;
        // `0x47bbcb`: `SetSoundPos(pos, 0)`.
        self.position(0);
        self.scene.play_effect(
            handle_5b4(s.id_5b4),
            e.id,
            e.volume,
            e.pitch,
            s.position_u.map(|v| v as f32),
            audio_effects::restart_buffer(e.id),
        )
    }

    /// Plays an effect of car `id` (handle `car+0x14`) at `pos` (sound units).
    fn play_car_effect(&mut self, id: usize, e: Effect, pos: [f32; 3]) -> bool {
        // `sound_PlaySample` (0x10002d71) leaves at once if `DAT_100193e0` (pause) != 0.
        if self.paused {
            return false;
        }
        self.scene.play_effect(
            effect_handle(id),
            e.id,
            e.volume,
            e.pitch,
            pos,
            audio_effects::restart_buffer(e.id),
        )
    }

    /// The effects of the player, in the order of `0x47d270`: the impact `0x31`, the gear change
    /// `0x2e`, the standing car `0x2f` and the landing wheel `0x20`.
    fn player_effects(&mut self, state: &mut RaceState) {
        let pos = sound_position(state.world_position(), SOUND_UNITS_PER_WORLD_UNIT);
        self.player_surface(state, pos);
        // (A) `0x2f`: the crack that the original plays with the car standing still.
        self.player_effect_2f(state);
        // (B) `0x20`: the impact when a wheel lands (`car+0x25e7 != 0`).
        if state.body_car_25e7 == Some(true) {
            let sum = state.car.engine_force.wrapping_add(state.car.vel[1]);
            self.play_car_effect(0, audio_effects::impact_0x20(sum), pos);
        }
        if let Some(e) = audio_effects::impact_31(state.car.tyre_flat_edge) {
            self.play_car_effect(0, e, pos);
        }
        if let Some(e) = audio_effects::impact_30(state.car.tyre_flat) {
            self.play_car_effect(0, e, pos);
        }
        let car_26e5 = state.car_26e5();
        if let Some(e) =
            audio_effects::swap_crack(&mut state.input.box_.swap_crack, true, car_26e5)
        {
            self.play_car_effect(0, e, pos);
        }
    }

    /// Rolling/skidding, generic sound per material and roughness `0x20` of the player
    /// ([`audio_effects::surface`]).
    pub fn player_surface(
        &mut self,
        state: &RaceState,
        pos: [f32; 3],
    ) -> audio_effects::SurfaceOutput {
        let mut indices = [-1i32; 4];
        if let Some(pose) = state.pose.as_ref() {
            for (i, r) in pose.wheels.iter().enumerate() {
                if r.found {
                    indices[i] = i32::from(r.material_code);
                }
            }
        }
        let active = state.flag_511();
        let speed = car_regime(&state.car);
        let input = SurfaceInput {
            active,
            indices,
            material_sound: state.material_sound,
            forces: state.wheel_forces,
            speed,
        };
        self.surface_with_input(&input, pos)
    }

    /// The pure part of [`Sound::player_surface`]: runs [`audio_effects::surface`] on `input` and
    /// plays the result.
    pub fn surface_with_input(
        &mut self,
        input: &SurfaceInput,
        pos: [f32; 3],
    ) -> audio_effects::SurfaceOutput {
        let Some(sounds) = self.effects.sounds.as_ref() else {
            return audio_effects::SurfaceOutput::default();
        };
        let output = audio_effects::surface(&mut self.effects.surface, input, sounds);
        if let Some(e) = output.roughness {
            self.play_car_effect(0, e, pos);
        }
        if let Some(e) = output.scroll {
            self.play_car_effect(0, e, pos);
        }
        output
    }

    /// Drawing frame of the car of the player: the `DEC [car+0x21c0]` (if `> 0`) of `FUN_004044c0`.
    pub fn player_drawing(&mut self) {
        self.effects.e2f.drawing_frame();
    }

    /// The same decrement of `+0x21c0` (`FUN_004044c0`) in an opponent (`slot`): only for the cars
    /// in the visible list.
    pub fn ai_drawing(&mut self, slot: usize) {
        if let Some(e) = self.effects_ai.get_mut(&slot) {
            e.e2f.drawing_frame();
        }
    }

    /// Effect `0x2f` of the player (the crack with the car standing still). Returns `true` if it
    /// fired.
    ///
    /// Two states take part: the cooldown `+0x21c0` and the random draw of `RandModulo`.
    pub fn player_effect_2f(&mut self, state: &RaceState) -> bool {
        let e = &mut self.effects.e2f;
        e.live_engine = state.car.fuel > 0;
        e.current_rpm = state.engine.current;
        e.previous_rpm = state.engine.previous;
        e.brake = state.car.brake;
        e.cut = state.engine.was_cut;
        e.speed = car_regime(&state.car);
        e.pause = self.paused;
        let rng = &mut self.effects.rng;
        let r = audio_effects::effect_2f(&mut self.effects.e2f, &mut |n| rng.rand_module(n));
        let Some(effect) = r else {
            return false;
        };
        let pos = sound_position(state.world_position(), SOUND_UNITS_PER_WORLD_UNIT);
        self.play_car_effect(0, effect, pos);
        true
    }

    fn log_regime(&mut self, regime: i32) {
        self.regime_steps += 1;
        if self.regime_steps == 1 {
            self.regime_min = regime;
            self.regime_max = regime;
        } else {
            self.regime_min = self.regime_min.min(regime);
            self.regime_max = self.regime_max.max(regime);
        }
    }

    /// The volumes of screen 2 in the race. `RaceFrame` calls `sound_SetVolume([0x6eac10])`.
    pub fn apply_volumes(&mut self, options: &RaceSoundOptions) {
        self.screen_2_volume = options.sound_volume.clamp(0.0, 1.0);
        self.scene.master_volume = self.screen_2_volume;
        self.set_commentator_volume(options.commentary_volume);
    }

    /// The variants 3/4/5 (`FUN_00426ad0` `0x426ae9`, `FUN_00426fa0` `0x426fb9`,
    /// `FUN_00426d20` `0x426d39`) call `SoundSetVolume(0.5)` when the *Sound Vol* `[0x6eac10]`
    /// is above `[0x49acfc]` = 0.5 (`FCOMP`, `AND AH,0x41`: strictly greater).
    pub fn half_in_opening(&mut self) {
        if self.screen_2_volume > 0.5 {
            self.scene.master_volume = 0.5;
        }
    }

    /// `SoundSetVolume([0x6eac10])`: the Esc of the opening (`0x45113c`) and its end on its own
    /// (`FUN_0040ddc0` `0x40dff9`).
    pub fn restore_screen_2_volume(&mut self) {
        self.scene.master_volume = self.screen_2_volume;
    }

    /// `com_SetVolume(v)`: in `com_Open` with the *Commentary Vol* (`base+0x20c60`, `0x100018bf`)
    /// and in the pause menu.
    pub fn set_commentator_volume(&mut self, v: f32) {
        self.scene.gain_in_heard =
            lm24_data::audio_race::commentator_gain(v.clamp(0.0, 1.0));
    }

    /// The master volume changed in the pause menu (`sound_SetVolume(v/100)`,
    /// `0x4726d0`/`0x472740`).
    pub fn set_volume_master(&mut self, v: f32) {
        // The pause menu writes `[0x6eac10]` and calls `SoundSetVolume` with it.
        self.screen_2_volume = v.clamp(0.0, 1.0);
        self.scene.master_volume = self.screen_2_volume;
    }

    /// `SoundPause(pause)` (`P::PauseSound`). Pauses/resumes every channel of the race.
    pub fn pause(&mut self, pause: bool) {
        // `sound_Pause` (`sound.dll` 0x10003590) acts only on the transition. Pause = `Stop` in
        // every active voice; resuming does not bring them back.
        if pause && !self.paused {
            self.paused = true;
            self.scene.voices.clear();
            self.scene.slots.stop_everything();
        } else if !pause {
            self.paused = false;
        }
    }

    /// Puts the listener at the camera and the car in the world (world units -> sound units).
    pub fn listener_and_car(
        &mut self,
        camera_position: [f32; 3],
        camera_right: [f32; 3],
        front_camera: [f32; 3],
        car_position: [f32; 3],
    ) {
        let scale = SOUND_UNITS_PER_WORLD_UNIT;
        self.scene.listener = camera_listener(
            sound_position(camera_position, scale),
            camera_right,
            front_camera,
        );
        self.scene.car_position = sound_position(car_position, scale);
    }

    /// The sound frame: produces the frames that `dt` asks for and hands them to the card. Returns
    /// how many samples it accepted.
    pub fn by_frame(&mut self, dt_s: f32) -> usize {
        // `SoundPause(1)`: in pause nothing is produced or handed over (silence).
        if self.paused {
            self.blocks_in_pause += 1;
            return 0;
        }
        let Some(output) = self.output.as_mut() else {
            return 0;
        };
        let frames = frame_frames(dt_s, self.scene.format.rate);
        let samples = self.scene.play(output, frames, 1);
        self.blocks += 1;
        self.samples += samples as u64;
        samples
    }

    /// The name of the output: `"device 'X'"` or `"SILENT GAME"` (for the log).
    pub fn output_name(&self) -> String {
        match &self.output {
            Some(s) => format!("device '{}'", s.name()),
            None => "SILENT GAME (no device)".to_string(),
        }
    }
}

/// Opens the card chosen in screen 2 (`name`; `None` = the default one). If it no longer exists,
/// says so and opens the default one.
pub(crate) fn open_sign_node(
    scene: &mut Scene,
    name: Option<&str>,
) -> Option<lm24_audio_cpal::CpalOutput> {
    for candidate in [Format::FROM_ORIGINAL, Format::CD] {
        match lm24_audio_cpal::CpalOutput::open_node(name, candidate) {
            Ok(s) => {
                let f = s.format();
                scene.format = f;
                println!(
                    "sound: device '{}' at {} Hz, {} channels (the scene now mixes in this format{})",
                    s.name(),
                    f.rate,
                    f.channels,
                    if f == Format::FROM_ORIGINAL {
                        ""
                    } else {
                        "; o original e 44100/2"
                    },
                );
                return Some(s);
            }
            Err(lm24_audio_cpal::OutputError::NotFound(n)) => {
                println!("sound: the device '{n}' no longer exists: opening the default one");
                return open_sign_node(scene, None);
            }
            Err(e) => println!(
                "sound: could not open the device at {} Hz/{} channels: {e}",
                candidate.rate, candidate.channels
            ),
        }
    }
    println!("sound: SILENT GAME: no device accepted the format (the game runs anyway, without sound)");
    None
}

/// The sound chosen in screen 2, for the race (written when the menu opens the door).
#[derive(bevy::prelude::Resource, Debug, Clone, PartialEq)]
pub struct RaceSoundOptions {
    /// The name of the chosen device (`None` = the system default).
    pub device: Option<String>,
    /// *Sound Vol* (`+0x20c5c`).
    pub sound_volume: f32,
    /// *Music Vol* (`+0x20c64`).
    pub music_volume: f32,
    /// *Commentary Vol* (`+0x20c60`).
    pub commentary_volume: f32,
    /// *Channels* (`+0x20c68`): the number of voices of `sound.dll` (`DAT_100193f0`).
    pub channels: u32,
    /// *Music Source* (improvement): where the race music comes from (`crate::music`).
    pub music_origin: lm24_engine::frontend::MusicOrigin,
    /// *CD Drive* (improvement): the chosen drive; `None` = *Automatic*.
    pub cd_reader: Option<String>,
    /// *Pause Music* (improvement): the pause menu pauses the music.
    pub music_pause: bool,
}

impl Default for RaceSoundOptions {
    fn default() -> Self {
        RaceSoundOptions {
            device: None,
            sound_volume: 1.0,
            music_volume: 1.0,
            commentary_volume: 1.0,
            channels: SoundOptions::default().channels,
            music_origin: SoundOptions::default().music_origin,
            cd_reader: None,
            music_pause: SoundOptions::default().music_pause,
        }
    }
}

impl RaceSoundOptions {
    /// What screen 2 chose.
    pub fn from_options(o: &SoundOptions) -> Self {
        RaceSoundOptions {
            device: o.device().map(|d| d.name.clone()),
            sound_volume: o.sound_volume,
            music_volume: o.music_volume,
            commentary_volume: o.commentary_volume,
            channels: o.channels,
            music_origin: o.music_origin,
            cd_reader: o.cd_reader.clone(),
            music_pause: o.music_pause,
        }
    }
}

/// The `cpal` outputs as the devices of screen 2 (up to 16, `min(+0x20c54, 16)`). Returns the list
/// and the index of the default one.
pub fn sound_devices(outputs: &[lm24_audio_cpal::OutputInfo]) -> (Vec<SoundDevice>, usize) {
    let list: Vec<SoundDevice> = outputs
        .iter()
        .take(frontend::DEVICE_MAXIMUM)
        .map(|s| SoundDevice {
            name: s.name.clone(),
            has_3d: false,
            som3d: false,
            speakers: match s.channels {
                1 => 2,
                4 => 3,
                6 | 8 => 5,
                _ => 4,
            },
        })
        .collect();
    let standard = outputs
        .iter()
        .take(list.len())
        .position(|s| s.by_default)
        .unwrap_or(0);
    (list, standard)
}

// ---- The headless mode (`LM24_SOUND`) ----

/// What the headless mode measures (plain numbers: tested without an installation).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Measurement {
    /// How many simulation steps ran with sound.
    pub steps: u64,
    /// How many frames (samples per channel) were asked for in total.
    pub frames: u64,
    /// Samples (all channels) handed to the output.
    pub requested_samples: u64,
    /// Samples that the output accepted (in a `WavOutput`, all of them).
    pub accepted_samples: u64,
    /// The lowest engine speed.
    pub regime_min: i32,
    /// The highest engine speed.
    pub regime_max: i32,
    /// The engine speed at the end.
    pub regime_final: i32,
}

impl Measurement {
    /// The samples that the output dropped (only happens with a card, not with `WavOutput`).
    pub fn discarded(&self) -> u64 {
        self.requested_samples.saturating_sub(self.accepted_samples)
    }
}

/// One sound step: sets the engine speed, the listener and the car, and hands `frames` to `output`.
#[allow(clippy::too_many_arguments)]
pub fn play_one_step(
    scene: &mut Scene,
    output: &mut dyn Output,
    frames: usize,
    regime: i32,
    car_position: [f32; 3],
    listener_right: [f32; 3],
    measurement: &mut Measurement,
) -> usize {
    scene.set_regime(regime);
    measurement.steps += 1;
    measurement.regime_final = regime;
    if measurement.steps == 1 {
        measurement.regime_min = regime;
        measurement.regime_max = regime;
    } else {
        measurement.regime_min = measurement.regime_min.min(regime);
        measurement.regime_max = measurement.regime_max.max(regime);
    }
    let scale = SOUND_UNITS_PER_WORLD_UNIT;
    let in_heard = sound_position(car_position, scale);
    // The front is the right turned a quarter of a turn on the plane (the distance is 0).
    let front = [listener_right[2], 0.0, -listener_right[0]];
    scene.listener = camera_listener(in_heard, listener_right, front);
    scene.car_position = in_heard;
    let samples = scene.play(output, frames, 1);
    measurement.frames += frames as u64;
    measurement.requested_samples += (frames * scene.format.channels.max(1) as usize) as u64;
    measurement.accepted_samples += samples as u64;
    samples
}

/// Like [`play_one_step`], but with the engine per car (id 0): gives it the rpm and the throttle.
#[allow(clippy::too_many_arguments)]
pub fn play_one_car_step(
    scene: &mut Scene,
    output: &mut dyn Output,
    frames: usize,
    rpm: i32,
    throttle: i32,
    car_position: [f32; 3],
    listener_right: [f32; 3],
    measurement: &mut Measurement,
) -> usize {
    let scale = SOUND_UNITS_PER_WORLD_UNIT;
    if let Some(c) = scene.mut_car(0) {
        c.set(rpm, throttle, sound_position(car_position, scale));
    }
    play_one_step(
        scene,
        output,
        frames,
        rpm,
        car_position,
        listener_right,
        measurement,
    )
}

/// The path of the `.wav` of the headless mode: `%TEMP%\lm24-sound.wav`, or what `LM24_SOUND_WAV`
/// asks for.
pub fn wav_destination() -> PathBuf {
    match std::env::var("LM24_SOUND_WAV") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
        _ => std::env::temp_dir().join(WAV_NAME_PER_DEFAULT),
    }
}

/// `LM24_SOUND=<seconds>`: runs the loop without a window for that many seconds of simulated time,
/// writes the `.wav` and prints the numbers.
pub fn run_smoke_sound(seconds: f32) -> i32 {
    let root = game_dir::root();
    if !game_dir::exists(&root) {
        println!("[skip] no game installation in {}", root.display());
        return 0;
    }
    let number: Option<u32> = std::env::var("LM24_TRACK")
        .ok()
        .and_then(|v| v.trim().parse().ok());
    let car_name = std::env::var("LM24_CAR").unwrap_or_else(|_| "LMCAR01".to_string());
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
    let throttle = KEYBOARD_DEFAULTS[0];
    let brake = KEYBOARD_DEFAULTS[1];
    let freia: Option<f32> = std::env::var("LM24_SOUND_BRAKE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok());
    let input = |background: bool| {
        let mut d = Device::new();
        d.load_key(if background { throttle } else { brake });
        d
    };
    state.input.device = input(true);

    // The scene, connected to a `WavOutput` (not to the card).
    let format = Format::FROM_ORIGINAL;
    let mut scene = Scene::new(format);
    // The engine of the car (`SAMPLESET` -> 3 voices).
    if let Some(m) = EngineSources::open(&root)
        .and_then(|f| f.car_engine(0, &car_name, state.engine.rpm_max))
    {
        println!(
            "sound: car {car_name}: SAMPLESET {} (L_d/L_c/L_b/L_a = {}/{}/{}/{}; reference rpm {})",
            m.set,
            m.thresholds.l_d,
            m.thresholds.l_c,
            m.thresholds.l_b,
            m.thresholds.l_a,
            m.rpm_reference
        );
        scene.cars.push(m);
    }
    let mut output = WavOutput::new(format);

    let destination = wav_destination();
    let frames = (format.rate as usize / SIM_HZ as usize).max(1); // 44 100/30 = 1470
    let target = (seconds.max(0.0) * SIM_HZ as f32).round() as u64;

    println!("== LM24_SOUND ==");
    println!("installation: {}", root.display());
    println!("track: {} ({:?})", world.track.name, world.track.dims);
    println!(
        "{}",
        simulation::session_line(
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
    println!(
        "input: full throttle (key {throttle:#x}); {}",
        match freia {
            Some(s) => format!("from {s} s it lifts off and BRAKES (the engine speed goes down)"),
            None => "without braking (LM24_SOUND_BRAKE=<s> makes the engine speed go down)".to_string(),
        }
    );
    println!(
        "output: WavOutput (NOT the card) -> {} | format {} Hz, {} channels, {frames} frames/step",
        destination.display(),
        format.rate,
        format.channels,
    );
    println!(
        "listener: the CAR itself (distance 0 -> no attenuation, centred pan); in the game with a window the listener is the CAMERA"
    );

    let right = direction_right(state.initial_direction);
    let mut measurement = Measurement::default();
    let mut next = SIM_HZ as u64;
    while state.steps < target {
        // The optional braking (only to make the engine speed go down).
        if let Some(s) = freia {
            let background = (state.steps as f32 * SIM_STEP) < s;
            if state.input.device != input(background) {
                state.input.device = input(background);
            }
        }
        simulation::simulation_step(&mut state, SIM_STEP);
        // The engine speed is the rpm `+0x2524`.
        let regime = state.engine.rpm;
        let p = state.world_position();
        play_one_car_step(
            &mut scene,
            &mut output,
            frames,
            regime,
            player_throttle(&state),
            p,
            right,
            &mut measurement,
        );
        if state.steps >= next {
            next += SIM_HZ as u64;
            let hz: String = match (scene.cars.first(), scene.engine.as_ref()) {
                (Some(c), _) => format!("{:?}", c.frequencies()),
                (None, Some(m)) => m.frequency(1.0, 0).to_string(),
                _ => "0".to_string(),
            };
            println!(
                "  t={:>4.2} s: speed {:>6} -> pitch {:>6} Hz | {:>6.3} E | wheels {}/4 | HUD {:>4} u/step",
                state.steps as f32 * SIM_STEP,
                regime,
                hz,
                state.walked_distance(),
                state.pose.as_ref().map(|q| q.wheels_in_ground).unwrap_or(0),
                state.car.speed_mag,
            );
        }
    }

    // The test `.wav` (outside the repository, in `%TEMP%` by default).
    let written = output.write_file(&destination);
    let bytes = std::fs::metadata(&destination).map(|m| m.len()).unwrap_or(0);

    let peak = output.peak();
    let rms = output.rms();
    let sound_seconds =
        output.len() as f64 / format.channels.max(1) as f64 / format.rate.max(1) as f64;
    let pitch_in = |regime: i32| -> String {
        match (scene.cars.first(), scene.engine.as_ref()) {
            (Some(c), _) => {
                let f = |k: usize| {
                    let v = &c.voices[k];
                    audio::engine_frequency(v.gain, v.stop, regime, v.maximum, 1.0, 0)
                };
                format!("[{}, {}, {}]", f(0), f(1), f(2))
            }
            (None, Some(m)) => {
                audio::engine_frequency(m.gain, m.stop, regime, m.maximum, 1.0, 0).to_string()
            }
            _ => "0".to_string(),
        }
    };
    let (hz_min, hz_max) = (pitch_in(measurement.regime_min), pitch_in(measurement.regime_max));

    println!("\n== the result ==");
    println!(
        "format: {} Hz, {} channels, 16 bits",
        format.rate, format.channels
    );
    println!(
        "steps: {} ({} per simulated second)",
        measurement.steps, SIM_HZ
    );
    println!("frames: {} ({frames} per step)", measurement.frames);
    println!(
        "samples: {} requested / {} accepted | dropped: {} (WavOutput accepts everything; only the card drops)",
        measurement.requested_samples,
        measurement.accepted_samples,
        measurement.discarded(),
    );
    println!("peak: {peak}   RMS: {rms:.1}");
    println!(
        "engine speed (+0x2524, rpm): min {}, max {}, final {}",
        measurement.regime_min,
        measurement.regime_max,
        measurement.regime_final
    );
    println!(
        "pitch: lowest speed -> {hz_min} Hz, highest speed -> {hz_max} Hz{}",
        if scene.engine.is_none() && scene.cars.is_empty() {
            "  (NO ENGINE: no SAMPLESET/table/LeMans.sam)"
        } else {
            ""
        }
    );
    match &written {
        Ok(()) => println!(
            "wav: {} ({} bytes = {sound_seconds:.2} s of sound)",
            destination.display(),
            bytes
        ),
        Err(e) => println!("wav: could NOT write {}: {e}", destination.display()),
    }

    let ok = (scene.engine.is_some() || !scene.cars.is_empty())
        && peak > 0
        && rms > 0.0
        && measurement.regime_max > measurement.regime_min
        && written.is_ok();
    if ok {
        println!(
            "result: OK (peak {peak} > 0, RMS {rms:.1} > 0 and the engine speed went from {} to {})",
            measurement.regime_min, measurement.regime_max
        );
        0
    } else {
        println!(
            "result: FAILED (engine {}, peak {peak}, RMS {rms:.1}, speed {}..{}, wav {})",
            if scene.engine.is_some() || !scene.cars.is_empty() {
                "yes"
            } else {
                "no"
            },
            measurement.regime_min,
            measurement.regime_max,
            if written.is_ok() {
                "written"
            } else {
                "not written"
            },
        );
        1
    }
}

// ---- Tests ----

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::audio::{Engine, REGIME_IN_MEASURED_TOP};

    #[test]
    fn doppler_p2_without_camera_swap_is_dist_minus_54c() {
        assert_eq!(doppler_p2(1000, 0, true, false, 7), (0, 1000));
        assert_eq!(doppler_p2(1000, 1300, true, false, 7), (-300, 1300));
        assert_eq!(doppler_p2(1500, 1300, true, true, 7), (200, 1300));
    }

    #[test]
    fn doppler_p2_in_camera_swap() {
        assert_eq!(doppler_p2(900, 1300, false, true, 5000).0, 0);
        assert_eq!(doppler_p2(900, 1300, false, false, 1200).0, -300);
    }

    #[test]
    fn previous_frame_car_guard_distance_p2() {
        let mut sound = test_sound();
        assert_eq!(sound.car_p2(3, 800, true, false, 0), 0);
        assert_eq!(sound.car_p2(3, 750, true, false, 0), -50);
        assert_eq!(sound.car_p2(4, 750, true, false, 0), 0);
        assert_eq!(sound.distance_54c.get(&3), Some(&750));
        sound.keep_54c(5, DISTANCE_OUTSIDE_SOUND);
        let p2 = sound.car_p2(5, 900, true, false, 0);
        assert_eq!(lm24_engine::audio::request_adjustment(true, p2), 1.0);
        let a = lm24_engine::audio::request_adjustment(true, -50);
        assert!((a - 1.010_284).abs() < 1e-5, "{a}");
        assert_eq!(lm24_engine::audio::request_adjustment(false, -50), 1.0);
    }
    use lm24_data::car_sim::CarConfig;
    use lm24_data::cos::{self, CosFile, ENTRIES};
    use lm24_engine::car::PoseParameters;
    use lm24_engine::ground::{Plane, GroundTriangle};

    #[test]
    fn cpal_outputs_are_screen_2_devices() {
        let output = |name: &str, channels, by_default| lm24_audio_cpal::OutputInfo {
            name: name.to_string(),
            channels,
            by_default,
        };
        let (list, standard) = sound_devices(&[
            output("Mono", 1, false),
            output("Speakers", 2, false),
            output("Quad", 4, false),
            output("Cinema", 6, true),
            output("Odd", 3, false),
        ]);
        assert_eq!(standard, 3, "the system default");
        let alt: Vec<u8> = list.iter().map(|d| d.speakers).collect();
        assert_eq!(
            alt,
            [2, 4, 3, 5, 4],
            "Mono, Stereo, Quadraphonic, Surround, Stereo"
        );
        assert!(
            list.iter().all(|d| !d.has_3d && !d.som3d),
            "without 3D (our adaptation)"
        );
        assert_eq!(list[1].name, "Speakers");

        let many: Vec<_> = (0..20)
            .map(|i| output(&format!("s{i}"), 2, i == 18))
            .collect();
        let (list, standard) = sound_devices(&many);
        assert_eq!(list.len(), frontend::DEVICE_MAXIMUM);
        assert_eq!(standard, 0, "the default one was outside the 16: the 1st");
        assert_eq!(
            sound_devices(&[]),
            (Vec::new(), 0),
            "no outputs: screen 2 unavailable"
        );
    }

    #[test]
    fn sound_vol_and_race_volume_master() {
        let mut o = SoundOptions::default();
        o.sound_volume = 0.25;
        o.music_volume = 0.5;
        o.devices = sound_devices(&[lm24_audio_cpal::OutputInfo {
            name: "Speakers".into(),
            channels: 2,
            by_default: true,
        }])
        .0;
        let choice = RaceSoundOptions::from_options(&o);
        assert_eq!(choice.device.as_deref(), Some("Speakers"));
        assert_eq!((choice.sound_volume, choice.music_volume), (0.25, 0.5));
        let mut sound = Sound {
            scene: Scene::new(Format::FROM_ORIGINAL),
            output: None,
            has_engine: false,
            regime_min: 0,
            regime_max: 0,
            regime_steps: 0,
            blocks: 0,
            samples: 0,
            paused: false,
            blocks_in_pause: 0,
            fonts: None,
            tried_cars: Vec::new(),
            effects: EffectState::default(),
            distance_54c: BTreeMap::new(),
            effects_ai: BTreeMap::new(),
            channels: SoundOptions::default().channels,
            player_model: None,
            screen_2_volume: 1.0,
        };
        sound.apply_volumes(&choice);
        assert_eq!(sound.scene.master_volume, 0.25);
        sound.set_commentator_volume(0.0);
        assert_eq!((sound.scene.master_volume, sound.scene.gain_in_heard), (0.25, 0.0));

        sound.pause(true);
        assert_eq!(sound.by_frame(0.033), 0);
        assert_eq!(sound.blocks_in_pause, 1);
        assert_eq!(sound.blocks, 0);
        sound.pause(false);
        sound.by_frame(0.033);
        assert_eq!(sound.blocks_in_pause, 1, "outside the pause it does not count");
        sound.apply_volumes(&RaceSoundOptions::default());
        assert_eq!(sound.scene.master_volume, 1.0, "without menus: full, as before");
    }

    #[test]
    fn engine_key_and_lmcar_nn() {
        assert_eq!(engine_key("LMCAR07"), Some(7));
        assert_eq!(engine_key("lmcar41"), Some(41));
        assert_eq!(engine_key("LMCAR00"), None);
        assert_eq!(engine_key("OUTRO"), None);
    }

    #[test]
    fn only_4_more_camera_next_request_sound() {
        assert_eq!(sound_four(&[9, 1, 5, 2, 3]), vec![1, 3, 4, 2]);
        assert_eq!(sound_four(&[4, 2, 2, 7]), vec![1, 2, 0, 3]);
        let f = DISTANCE_OUTSIDE_SOUND;
        assert_eq!(sound_four(&[f, 10, f]), vec![1]);
        let d = camera_distance([64 * 310, 64 * 5, 0], [10, 5, 0]);
        assert_eq!(d, lm24_data::car_sim::normalize([300, 0, 0]).0);
    }

    #[test]
    fn ai_plays_impacts_in_slot_and_without_rpm_does_not_open_engine() {
        let mut sound = Sound {
            scene: Scene::new(Format::FROM_ORIGINAL),
            output: None,
            has_engine: false,
            regime_min: 0,
            regime_max: 0,
            regime_steps: 0,
            blocks: 0,
            samples: 0,
            paused: false,
            blocks_in_pause: 0,
            fonts: None,
            tried_cars: Vec::new(),
            effects: EffectState::default(),
            distance_54c: BTreeMap::new(),
            effects_ai: BTreeMap::new(),
            channels: SoundOptions::default().channels,
            player_model: None,
            screen_2_volume: 1.0,
        };
        sound.scene.log_effect(0x30, vec![100; 64], 22_050);
        let mut car = lm24_data::car_sim::CarState::at_rest();
        car.tyre_flat = true;
        sound.update_ai(
            3,
            "LMCAR07",
            None,
            &car,
            false,
            [0.0; 3],
            None,
            &[0; audio_effects::MATERIALS_WITH_SOUND],
        );
        assert_eq!(sound.scene.voices.len(), 1);
        assert!(
            sound.tried_cars.is_empty(),
            "without rpm the engine is not connected"
        );
    }

    #[test]
    fn pause_cuts_voices_resumes_is_not_play_sample_ignores_in_pause() {
        let mut sound = Sound {
            scene: Scene::new(Format::FROM_ORIGINAL),
            output: None,
            has_engine: false,
            regime_min: 0,
            regime_max: 0,
            regime_steps: 0,
            blocks: 0,
            samples: 0,
            paused: false,
            blocks_in_pause: 0,
            fonts: None,
            tried_cars: Vec::new(),
            effects: EffectState::default(),
            distance_54c: BTreeMap::new(),
            effects_ai: BTreeMap::new(),
            channels: SoundOptions::default().channels,
            player_model: None,
            screen_2_volume: 1.0,
        };
        sound.scene.log_effect(0x30, vec![100; 64], 22_050);
        let e = Effect {
            id: 0x30,
            volume: 0x4000,
            pitch: 22_050,
        };
        assert!(sound.play_car_effect(0, e, [0.0; 3]));
        assert_eq!(sound.scene.voices.len(), 1);

        sound.pause(true);
        assert!(sound.scene.voices.is_empty(), "the pause cuts the one-shot voice");
        assert!(
            !sound.play_car_effect(0, e, [0.0; 3]),
            "PlaySample ignored"
        );
        assert!(sound.scene.voices.is_empty());
        sound.pause(true);
        assert!(sound.paused, "pausing twice is idempotent");

        sound.pause(false);
        assert!(!sound.paused);
        assert!(sound.scene.voices.is_empty(), "resuming does not bring voices back");
        assert!(
            sound.play_car_effect(0, e, [0.0; 3]),
            "after resuming it plays"
        );
    }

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

    fn synthetic_trig() -> CosFile {
        CosFile {
            sin: (0..ENTRIES).map(cos::sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos::cos_of_sin_exact).collect(),
        }
    }

    fn synthetic_state() -> RaceState {
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        RaceState::from_pieces(
            synthetic_ground(),
            synthetic_wheels(),
            PoseParameters::default(),
            cfg,
            synthetic_trig(),
            [0.0, 0.0, 0.0],
            [0.0, 1.0],
        )
    }

    fn synthetic_engine() -> Engine {
        let rate = 44_100u32;
        let n = rate as usize * 3;
        let samples = (0..n)
            .map(|i| {
                ((i as f32 * 220.0 * std::f32::consts::TAU / rate as f32).sin() * 8_000.0) as i16
            })
            .collect();
        Engine::new(samples, rate, audio::ENGINE_PER_DEFAULT, REGIME_IN_MEASURED_TOP)
    }

    #[test]
    fn frames_per_frame_follow_real_time() {
        // 60 fps a 44 100 Hz: 16,7 ms ≈ 735 frames.
        assert_eq!(frame_frames(1.0 / 60.0, 44_100), 735);
        assert_eq!(frame_frames(2.0, 44_100), 11_025);
        assert_eq!(frame_frames(0.0, 44_100), 44);
        assert_eq!(frame_frames(f32::NAN, 44_100), 44);
        assert_eq!(frame_frames(1.0, 0), 0);
    }

    #[test]
    fn car_right_is_perpendicular_direction() {
        let d = direction_right([0.0, 1.0]);
        assert!(
            (d[0] - 1.0).abs() < 1e-6 && d[1] == 0.0 && d[2].abs() < 1e-6,
            "{d:?}"
        );
        let d = direction_right([1.0, 0.0]);
        assert!(d[0].abs() < 1e-6 && (d[2] + 1.0).abs() < 1e-6, "{d:?}");
        for (dx, dz) in [(0.374f32, -0.928), (0.6, 0.8), (-1.0, 2.0)] {
            let d = direction_right([dx, dz]);
            let dot = d[0] * dx + d[2] * dz;
            assert!(
                dot.abs() < 1e-4,
                "not perpendicular: {d:?} vs ({dx}, {dz})"
            );
            let n = (d[0] * d[0] + d[2] * d[2]).sqrt();
            assert!((n - 1.0).abs() < 1e-4, "not unitary: {n}");
        }
        let d = direction_right([0.0, 0.0]);
        assert!((d[0] - 1.0).abs() < 1e-6, "{d:?}");
    }

    #[test]
    fn regime_goes_up_with_car_and_output_wav_carries_samples() {
        let Some(mut state) = crate::simulation::test_real_state() else {
            return;
        };
        state.input.device = Device::new();
        state
            .input
            .device
            .load_key(KEYBOARD_DEFAULTS[0]);

        let format = Format::FROM_ORIGINAL;
        let mut scene = Scene::new(format);
        scene.engine = Some(synthetic_engine());
        let mut output = WavOutput::new(format);

        let frames = format.rate as usize / SIM_HZ as usize;
        let right = direction_right(state.initial_direction);
        let mut measurement = Measurement::default();
        for _ in 0..(2 * SIM_HZ) {
            simulation::simulation_step(&mut state, SIM_STEP);
            let regime = car_regime(&state.car);
            let p = state.world_position();
            super::play_one_step(
                &mut scene,
                &mut output,
                frames,
                regime,
                p,
                right,
                &mut measurement,
            );
        }

        assert_eq!(measurement.steps, 60, "2 s at 30 Hz are 60 steps");
        assert_eq!(measurement.frames, 60 * frames as u64);
        assert_eq!(measurement.accepted_samples, measurement.requested_samples);
        assert_eq!(measurement.discarded(), 0, "WavOutput does not drop");
        assert_eq!(output.len(), 60 * frames * format.channels as usize);
        assert!(state.walked_distance() > 0.0);
        assert!(
            measurement.regime_max > measurement.regime_min,
            "the engine speed did not go up: {}..{}",
            measurement.regime_min,
            measurement.regime_max
        );
        assert!(measurement.regime_max > 0, "the highest engine speed should be positive");
        assert_eq!(measurement.regime_final, car_regime(&state.car));
        assert!(
            output.peak() > 0,
            "the peak was {}: no sound came out",
            output.peak()
        );
        assert!(output.rms() > 0.0, "the RMS was {}", output.rms());
        let w = output.wav();
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(&w[8..12], b"WAVE");
        assert_eq!(w.len(), 44 + output.len() * 2);
    }

    #[test]
    fn sound_does_not_burst_when_sample_finishes() {
        let format = Format::FROM_ORIGINAL;
        let mut scene = Scene::new(format);
        let mut engine = Engine::new(
            vec![3_000; 44],
            44_100,
            audio::ENGINE_PER_DEFAULT,
            REGIME_IN_MEASURED_TOP,
        );
        engine.repeat = false;
        scene.engine = Some(engine);
        let mut output = WavOutput::new(format);
        let mut measurement = Measurement::default();
        for _ in 0..3 {
            play_one_step(
                &mut scene,
                &mut output,
                1_470,
                5_000,
                [0.0; 3],
                [1.0, 0.0, 0.0],
                &mut measurement,
            );
        }
        assert_eq!(measurement.requested_samples, 3 * 1_470 * 2);
        assert_eq!(measurement.accepted_samples, measurement.requested_samples);
        assert!(output.peak() > 0);
    }


    /// The opening of 3/4/5 lowers the volume to 0.5 only above 0.5; the Esc and the end
    /// on its own restore the *Sound Vol*; the pause menu changes it and that becomes the restored one.
    #[test]
    fn the_opening_lowers_the_volume_to_half_and_restores_sound_vol() {
        let mut sound = test_sound();
        sound.apply_volumes(&RaceSoundOptions { sound_volume: 0.8, ..Default::default() });
        sound.half_in_opening();
        assert_eq!(sound.scene.master_volume, 0.5);
        sound.restore_screen_2_volume();
        assert_eq!(sound.scene.master_volume, 0.8);
        sound.apply_volumes(&RaceSoundOptions { sound_volume: 0.5, ..Default::default() });
        sound.half_in_opening();
        assert_eq!(sound.scene.master_volume, 0.5, "0.5 is not above 0.5");
        sound.apply_volumes(&RaceSoundOptions { sound_volume: 0.3, ..Default::default() });
        sound.half_in_opening();
        assert_eq!(sound.scene.master_volume, 0.3, "below half it stays");
        sound.set_volume_master(0.9);
        sound.half_in_opening();
        sound.restore_screen_2_volume();
        assert_eq!(sound.scene.master_volume, 0.9);
    }

    fn test_sound() -> Sound {
        Sound {
            scene: Scene::new(Format::FROM_ORIGINAL),
            output: None,
            has_engine: false,
            regime_min: 0,
            regime_max: 0,
            regime_steps: 0,
            blocks: 0,
            samples: 0,
            paused: false,
            blocks_in_pause: 0,
            fonts: None,
            tried_cars: Vec::new(),
            effects: EffectState::default(),
            distance_54c: BTreeMap::new(),
            effects_ai: BTreeMap::new(),
            channels: SoundOptions::default().channels,
            player_model: None,
            screen_2_volume: 1.0,
        }
    }

    #[test]
    fn opponent_0x2f_has_own_state() {
        let mut sound = test_sound();
        let car = lm24_data::car_sim::CarState::at_rest();
        assert!(car.fuel > 0);
        let body = SoundBody {
            c511: false,
            materials: [-1; 4],
            forces: [0; 4],
            v262c: 0,
            c2528: 0,
            c252c: 0,
            c20a0: false,
        };
        let mut fired = false;
        for _ in 0..200 {
            sound.update_ai(
                2,
                "LMCAR07",
                None,
                &car,
                false,
                [0.0; 3],
                Some(body),
                &[0; audio_effects::MATERIALS_WITH_SOUND],
            );
            if sound.effects_ai[&2].e2f.cooldown > 0 {
                fired = true;
                break;
            }
        }
        assert!(fired, "standing still, 0x2f fires");
        assert_eq!(sound.effects.e2f.cooldown, 0, "that of the player does not move");
        let before = sound.effects_ai[&2].e2f.cooldown;
        assert!(matches!(before, 12 | 6 | 2));
        sound.ai_drawing(3);
        assert_eq!(sound.effects_ai[&2].e2f.cooldown, before, "car 3 does not touch 2");
        sound.ai_drawing(2);
        assert_eq!(sound.effects_ai[&2].e2f.cooldown, before - 1);
        assert!(!sound.effects_ai.contains_key(&3));
    }

    fn synthetic_car() -> CarEngine {
        let voice = |id: usize, slope: i32, base: i32| {
            let mut m = Engine::new(vec![4_000; 4_000], 22_050, id, 7_000);
            m.gain = slope;
            m.stop = base;
            m
        };
        CarEngine::new(
            0,
            0,
            [
                voice(0, 22_050, 26_050),
                voice(1, 13_050, 19_000),
                voice(2, 16_050, 15_000),
            ],
            [8_000, 8_192, 8_192],
            RegimeThresholds::default(),
            7_000,
        )
    }

    #[test]
    fn engine_tone_falls_in_gear_swap() {
        let Some(mut e) = crate::simulation::test_real_state() else {
            return;
        };
        e.input.automatic = true;
        e.input.device = Device::new();
        e.input.device.load_key(KEYBOARD_DEFAULTS[0]);

        let mut sound = test_sound();
        sound.scene.cars.push(synthetic_car());
        sound.tried_cars.push((0, "LMCAR01".to_string()));
        sound.scene
            .log_effect(audio_effects::ID_SWAP_CRACK, vec![5_000; 4_000], 22_050);

        let mut series: Vec<(i32, i32, u32, i32)> = Vec::new();
        for _ in 0..600 {
            e.one_step();
            let before = sound.scene.voices.len();
            sound.update_player(&mut e, "LMCAR01");
            let c = &sound.scene.cars[0];
            series.push((e.car.gear, c.rpm, c.frequencies()[1], c.throttle));
            if series.len() >= 2 && series[series.len() - 1].0 != series[series.len() - 2].0 {
                assert_eq!(sound.scene.voices.len(), before + 1, "crack 0x2e in the gear change");
                assert!(!e.input.box_.swap_crack);
            }
            if e.car.gear >= 2 {
                break;
            }
        }
        let crack = &sound.scene.voices[0];
        assert_eq!(crack.key, Some((effect_handle(0), 0x2e)));
        assert_eq!(
            crack.sample_volume, 10_924,
            "0x4000*0xaab>>12 (+0x26e5 = 0)"
        );
        assert_eq!(crack.frequency, 22_050);
        let i = series
            .windows(2)
            .position(|w| w[1].0 > w[0].0)
            .map(|p| p + 1)
            .unwrap_or_else(|| panic!("the gearbox never left 1st: {:?}", series.last()));
        let (before, after) = (series[i - 1], series[i]);
        assert!(series[..i].windows(2).any(|w| w[1].1 > w[0].1), "{series:?}");
        assert!(
            after.1 < before.1,
            "the rpm should drop in the gear change: {before:?} -> {after:?}"
        );
        assert!(
            after.2 < before.2,
            "the pitch should drop in the gear change: {before:?} -> {after:?}"
        );
        assert_eq!(after.3, 0, "throttle cut during the gear change (+0x25d0)");
        for _ in 0..10 {
            e.one_step();
            sound.update_player(&mut e, "LMCAR01");
        }
        assert!(
            sound.scene.cars[0].throttle > 0,
            "the throttle comes back after the gear change"
        );
    }

    #[test]
    fn reference_rpm_comes_from_car() {
        let mut fields = [0i32; 27];
        fields[22] = 8600 << 12;
        let m = lm24_engine::sim::PlayerEngine::from_tuning(&fields, 345);
        assert_eq!(m.rpm_max, 8600);
        let mut e = synthetic_state();
        e.engine = m;
        let mut sound = test_sound();
        sound.scene.cars.push(synthetic_car());
        sound.tried_cars.push((0, "LMCAR01".to_string()));
        sound.update_player(&mut e, "LMCAR01");
        assert_eq!(e.engine.rpm_max, 8600);
    }

    #[test]
    fn without_sources_the_car_is_silent_and_does_not_use_the_fixed_sample() {
        let mut sound = test_sound();
        assert!(!sound.turn_on_car(0, "LMCAR01", 7_000));
        assert!(sound.scene.cars.is_empty());
        assert!(
            sound.scene.engine.is_none(),
            "nothing from the default engine sample"
        );
        assert!(!sound.turn_on_car(0, "LMCAR01", 7_000));
        assert_eq!(sound.tried_cars.len(), 1);
    }

    #[test]
    fn two_real_cars_play_its_sample() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            eprintln!("NOTE: no game installation; test skipped.");
            return;
        }
        let Some(fonts) = EngineSources::open(&root) else {
            eprintln!("NOTE: the engine fonts did not open; test skipped.");
            return;
        };
        assert_eq!(fonts.model_set("LMCAR01"), Some(0));
        assert_eq!(fonts.model_set("lmcar32"), Some(4));
        let a = fonts.car_engine(0, "LMCAR01", 7_000).expect("LMCAR01");
        let b = fonts.car_engine(1, "LMCAR32", 7_000).expect("LMCAR32");
        assert_ne!(a.voices[1].samples, b.voices[1].samples);
        assert_ne!(a.set, b.set);
        assert!(fonts.car_engine(2, "LMCAR99", 7_000).is_none());
        assert_ne!(a.voices[0].gain, a.voices[1].gain);
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        assert_eq!(
            fonts.log_effects(&mut scene),
            6,
            "0x2e/0x2f/0x20/0x30/0x31/0x1e"
        );
        fonts.log_surfaces(&mut scene);
        for id in [0x2eu32, 0x2f, 0x20, 0x30, 0x31, 0x24, 0x25, 0x26, 0x27] {
            assert!(!scene.effect_samples[&id].0.is_empty(), "id {id:#x}");
        }
    }

    #[test]
    fn with_minus_32_channels_ai_uses_player_samplset() {
        let root = game_dir::root();
        if !game_dir::exists(&root) {
            eprintln!("NOTE: no game installation; test skipped.");
            return;
        }
        let Some(fonts) = EngineSources::open(&root) else {
            eprintln!("NOTE: the engine fonts did not open; test skipped.");
            return;
        };
        let player = fonts.model_set("LMCAR02").expect("LMCAR02");
        let own = fonts.model_set("LMCAR32").expect("LMCAR32");
        assert_ne!(player, own, "the test needs two different sets");
        for (channels, expected) in [(16, player), (8, player), (32, own), (64, own)] {
            let mut sound = test_sound();
            sound.fonts = EngineSources::open(&root);
            sound.channels = channels;
            sound.player_model = Some("LMCAR02".to_string());
            assert!(sound.turn_on_car(32, "LMCAR32", 7_000));
            let c = sound.scene.cars.iter().find(|c| c.id == 32).expect("motor");
            assert_eq!(c.set, expected, "{channels} channels");
        }
        let mut sound = test_sound();
        sound.fonts = EngineSources::open(&root);
        sound.channels = 16;
        assert!(sound.turn_on_car(32, "LMCAR32", 7_000));
        assert_eq!(sound.scene.cars[0].set, own);
        sound.player_model = Some("LMCAR32".to_string());
        assert_eq!(sound.shared_set(0), None);
    }

    #[test]
    fn crowd_plays_sample_50_in_emitter() {
        let mut sound = test_sound();
        sound.scene.log_effect(50, vec![5_000; 4_000], 22_050);
        assert!(sound.play_emitter(3, 50, crate::frame::EMITTER_VOLUME, [10, 20, 30], -7));
        // The emitter's `SetSoundPos` leaves the `delta` in `p2` for the next request.
        assert_eq!(sound.scene.p2, -7);
        let key = Some((emitter_handle(3), 50));
        let v = sound.scene.voices.iter().find(|v| v.key == key).expect("the voice of the crowd");
        assert_eq!(v.sample_volume, 0x3e80);
        assert_eq!(v.frequency, 0);
        assert_eq!(v.position, [10.0, 20.0, 30.0]);
        assert!(v.repeat);
        assert_ne!(emitter_handle(0), effect_handle(0));
        assert_ne!(emitter_handle(0), handle_5b4(0));
        for _ in 0..3 {
            sound.scene.do_sound();
        }
        let v = sound.scene.voices.iter().find(|v| v.key == key).unwrap();
        assert!(v.stop(), "stopped (the `Stop`), waiting for the next request");
    }

    #[test]
    fn impact_with_track_plays_in_model_id() {
        let mut sound = test_sound();
        sound.scene.log_effect(0x1e, vec![5_000; 4_000], 22_050);
        let request = crate::race::ImpactSound {
            id_5b4: 2,
            effect: audio_effects::Effect {
                id: 0x1e,
                volume: 1982,
                pitch: 22_050,
            },
            position_u: [100, 200, 300],
        };
        assert!(sound.play_impact(&request));
        let v = sound
            .scene
            .voices
            .iter()
            .find(|v| v.key == Some((handle_5b4(2), 0x1e)))
            .expect("the voice of the impact");
        assert_eq!(v.sample_volume, 1982);
        assert_eq!(v.position, [100.0, 200.0, 300.0]);
        assert_ne!(handle_5b4(2), effect_handle(1));
    }


    fn sound_with_effects() -> Sound {
        let mut sound = test_sound();
        sound.scene.cars.push(synthetic_car());
        sound.tried_cars.push((0, "LMCAR01".to_string()));
        for id in [0x2eu32, 0x2f, 0x20, 0x30, 0x31] {
            sound.scene.log_effect(id, vec![5_000; 4_000], 22_050);
        }
        sound
    }

    #[test]
    fn effect_2f_stopped_fires_to_one_sixth_per_tick() {
        let mut sound = sound_with_effects();
        let e = synthetic_state();
        assert_eq!(car_regime(&e.car), 0);
        let (mut shots, ticks) = (0u32, 60_000u32);
        let mut cooldowns = [0u32; 13];
        for _ in 0..ticks {
            sound.effects.e2f.cooldown = 0;
            if sound.player_effect_2f(&e) {
                shots += 1;
                cooldowns[sound.effects.e2f.cooldown as usize] += 1;
            }
        }
        let rate = shots as f64 / ticks as f64;
        assert!((rate - 1.0 / 6.0).abs() < 0.01, "rate {rate}");
        let (c12, c6, c2) = (
            cooldowns[12] as f64,
            cooldowns[6] as f64,
            cooldowns[2] as f64,
        );
        let n = shots as f64;
        assert!(
            (c12 / n - 0.25).abs() < 0.03
                && (c6 / n - 0.5).abs() < 0.03
                && (c2 / n - 0.25).abs() < 0.03
        );
        let v = sound
            .scene
            .voices
            .iter()
            .find(|v| v.key == Some((effect_handle(0), 0x2f)));
        assert!(v.is_some_and(|v| v.frequency == 22_050));
    }

    #[test]
    fn effect_2f_in_fast_motion_or_in_cooldown_does_not_fire() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        e.car.vel = [4_000, 0, 4_000];
        assert!(car_regime(&e.car).abs() >= 10);
        for _ in 0..5_000 {
            assert!(!sound.player_effect_2f(&e));
        }
        let e = synthetic_state();
        sound.effects.e2f.cooldown = 5;
        for _ in 0..5_000 {
            assert!(!sound.player_effect_2f(&e));
        }
        assert_eq!(
            sound.effects.e2f.cooldown, 5,
            "nothing decrements the cooldown here"
        );
    }

    #[test]
    fn effect_2f_stopped_decremented_cooldown_in_original_rate_drawing() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        assert_eq!(car_regime(&e.car), 0);
        let n = 200_000u32;
        let (mut shots, mut minimum_between) = (0u32, u32::MAX);
        let mut last: Option<u32> = None;
        for f in 0..n {
            sound.player_drawing();
            let before = sound.effects.e2f.cooldown;
            sound.update_player(&mut e, "LMCAR01");
            sound.scene.voices.clear();
            if before == 0 && sound.effects.e2f.cooldown > 0 {
                if let Some(u) = last {
                    minimum_between = minimum_between.min(f - u);
                }
                last = Some(f);
                shots += 1;
            }
        }
        assert!(minimum_between >= 2, "smallest interval {minimum_between}");
        let rate = shots as f64 / n as f64;
        assert!(
            (rate - 1.0 / 11.5).abs() < 0.006,
            "rate {rate} (expected ~{})",
            1.0 / 11.5
        );
    }

    #[test]
    fn cooldown_only_goes_down_in_drawing() {
        let mut sound = sound_with_effects();
        sound.effects.e2f.cooldown = 3;
        let mut e = synthetic_state();
        for _ in 0..50 {
            sound.update_player(&mut e, "LMCAR01");
        }
        assert_eq!(sound.effects.e2f.cooldown, 3);
        sound.player_drawing();
        assert_eq!(sound.effects.e2f.cooldown, 2);
        sound.effects.e2f.cooldown = 0;
        sound.player_drawing();
        assert_eq!(sound.effects.e2f.cooldown, 0, "never below 0");
    }

    #[test]
    fn impact_0x20_plays_only_with_body_25e7() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        e.car.fuel = 0;
        e.car.engine_force = 0;
        e.car.vel[1] = -1000;
        let h = effect_handle(0);
        for without in [None, Some(false)] {
            e.body_car_25e7 = without;
            sound.update_player(&mut e, "LMCAR01");
            assert!(
                !sound.scene.voices.iter().any(|v| v.key == Some((h, 0x20))),
                "{without:?}: without 25e7 there is no impact"
            );
        }
        e.body_car_25e7 = Some(true);
        sound.update_player(&mut e, "LMCAR01");
        let expected = audio_effects::impact_0x20(-1000);
        let v = sound
            .scene
            .voices
            .iter()
            .find(|v| v.key == Some((h, 0x20)))
            .expect("0x20");
        assert_eq!((v.sample_volume, v.frequency), (expected.volume, expected.pitch as u32));
    }

    #[test]
    fn impacts_0x30_and_0x31_play_with_flags() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        e.car.fuel = 0;
        sound.update_player(&mut e, "LMCAR01");
        assert!(sound.scene.voices.is_empty(), "without flags there are no impacts");
        e.car.tyre_flat_edge = true;
        sound.update_player(&mut e, "LMCAR01");
        e.car.tyre_flat = true;
        sound.update_player(&mut e, "LMCAR01");
        let h = effect_handle(0);
        let v31 = sound
            .scene
            .voices
            .iter()
            .find(|v| v.key == Some((h, 0x31)))
            .expect("0x31");
        let v30 = sound
            .scene
            .voices
            .iter()
            .find(|v| v.key == Some((h, 0x30)))
            .expect("0x30");
        for v in [v30, v31] {
            assert_eq!((v.sample_volume, v.frequency), (0x4000, 22_050));
        }
        let r31 = lm24_data::audio_race::sample(0x31)
            .unwrap()
            .reference_distance;
        assert_eq!(
            v31.reference_distance, r31,
            "1/d attenuation of the table of the id"
        );
        sound.update_player(&mut e, "LMCAR01");
        assert_eq!(sound.scene.voices.len(), 2);
    }

    #[test]
    fn swap_crack_consumes_box_flag() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        e.car.fuel = 0;
        e.input.box_.swap_crack = true;
        sound.update_player(&mut e, "LMCAR01");
        assert!(!e.input.box_.swap_crack);
        assert_eq!(sound.scene.voices.len(), 1);
        sound.scene.voices.clear();
        sound.update_player(&mut e, "LMCAR01");
        assert!(sound.scene.voices.is_empty(), "without a new gear change there is no crack");
    }

    #[test]
    fn live_engine_follows_car_2090() {
        let mut sound = sound_with_effects();
        let mut e = synthetic_state();
        e.engine.rpm = 3_000;
        e.car.throttle = 0x800;
        sound.update_player(&mut e, "LMCAR01");
        assert!(sound.scene.cars[0].live);
        assert!(sound.scene.cars[0].mix.volumes.iter().any(|&v| v > 0));
        e.car.fuel = 0;
        sound.update_player(&mut e, "LMCAR01");
        assert!(!sound.scene.cars[0].live);
        assert_eq!(sound.scene.cars[0].mix.volumes, [0, 0, 0]);
    }


    fn sound_with_surfaces() -> Sound {
        use lm24_data::audio_effects::SoundInput;
        let mut sound = sound_with_effects();
        let mut v = vec![SoundInput::default(); 0x38];
        v[0x20] = SoundInput {
            a: 0x36b0,
            b: 22_050,
            c: 22_050,
        };
        v[0x22] = SoundInput {
            a: 0x36b0,
            b: 0x5622,
            c: 0x5622,
        };
        sound.effects.sounds = Some(SoundsTable::from_inputs(v));
        sound.scene.log_effect(0x22, vec![5_000; 4_000], 22_050);
        sound
    }

    fn surface_input(kind: i32, force: i32, v: i32) -> SurfaceInput {
        let mut sounds = [0; audio_effects::MATERIALS_WITH_SOUND];
        sounds[2] = kind;
        SurfaceInput {
            active: true,
            indices: [2, -1, -1, -1],
            material_sound: sounds,
            forces: [force, 0, 0, 0],
            speed: v,
        }
    }

    #[test]
    fn scroll_0x22_plays_and_volume_goes_up_0x800_per_call() {
        let mut sound = sound_with_surfaces();
        let h = effect_handle(0);
        let ent = surface_input(0x22, 0x1121, 0x8000);
        let s = sound.surface_with_input(&ent, [0.0; 3]);
        assert_eq!(s.scroll.map(|e| (e.id, e.volume)), Some((0x22, 0x800)));
        assert!(sound.scene.voices.iter().any(|v| v.key == Some((h, 0x22))));
        let s = sound.surface_with_input(&ent, [0.0; 3]);
        assert_eq!(s.scroll.map(|e| e.volume), Some(0x1000));
        assert_eq!(sound.effects.surface.soft_volume, 0x1000);
    }

    #[test]
    fn without_material_sound_or_inactive_nothing_plays() {
        let mut sound = sound_with_surfaces();
        let s = sound.surface_with_input(&surface_input(0, 0x1121, 0x8000), [0.0; 3]);
        assert_eq!(s, audio_effects::SurfaceOutput::default());
        let mut ent = surface_input(0x22, 0x1121, 0x8000);
        ent.active = false;
        sound.surface_with_input(&ent, [0.0; 3]);
        assert!(sound.scene.voices.is_empty());
        assert_eq!(sound.effects.surface.soft_volume, 0);
    }

    #[test]
    fn roughness_0x20_plays_to_pass_accumulator() {
        let mut sound = sound_with_surfaces();
        let ent = surface_input(0x20, 0, 0x2000);
        assert_eq!(sound.surface_with_input(&ent, [0.0; 3]).roughness, None);
        let s = sound.surface_with_input(&ent, [0.0; 3]);
        assert_eq!(s.roughness.map(|e| (e.id, e.pitch)), Some((0x20, 22_050)));
        let h = effect_handle(0);
        assert!(sound.scene.voices.iter().any(|v| v.key == Some((h, 0x20))));
    }

    #[test]
    fn player_without_pose_does_not_play_surface() {
        let mut sound = sound_with_surfaces();
        let mut e = synthetic_state();
        e.car.fuel = 0;
        e.material_sound = [0x22; audio_effects::MATERIALS_WITH_SOUND];
        sound.update_player(&mut e, "LMCAR01");
        assert!(sound.scene.voices.is_empty());
    }

    #[test]
    fn pits_menu_sounds_open() {
        let root = lm24_core::game_dir::root();
        let Some(f) = EngineSources::open(&root) else {
            return;
        };
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        f.log_surfaces(&mut scene);
        for id in 0x33u32..=0x37 {
            let e = f.sounds.input(id as i32).unwrap();
            println!("sound {id:#x}: volume {} pitch {}", e.a, e.b);
            assert!(scene.effect_samples.contains_key(&id), "{id:#x}");
            assert!(e.a > 0 && e.b > 0, "{id:#x}: {e:?}");
        }
    }
}
