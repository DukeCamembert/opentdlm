//! Connects the frame (clock, weather, camera, restart, presentation, debug overlay, positional
//! sound) of `frame.rs` to the real engine. There is no new logic here: calls are only translated.
//! The outputs that have no target in the engine are recorded in lists.


use crate::start;
use crate::race::Race;
use crate::frame::{
    update_samples, update_camera, present, draw_debug, restart, Random,
    PositionalSample, Intro, Presenter, Camera, ExternalCameras, CarInCamera, Weather,
    Condition, Debug, FogDistance, ClockInput, CameraState, Interpolation,
    RestartEngine, Restart, Clock, ClockOutput, ClockSound, PositionalSound,
    DebugText, PlayingVoice,
};
use crate::simulation::{
    road_height_in_ground, pos_world_position, WORLD_UNITS_PER_POS,
};
use lm24_data::weather_24h::SkyPalette;
use lm24_data::race_24h as c24;
use lm24_data::ws::WeatherScript;
use lm24_engine::particles::{Random as RandomEngine, Generator};


/// The minimum clearance of the camera above the road, in `E`. Ours, not the original's.
pub const MARGIN_TO_GROUND_E: f32 = 0.02;

/// The parts of the frame, in the order the adapter calls them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Piece {
    Clock,
    Weather,
    Camera,
    PositionalSound,
    Debug,
    Present,
    Restart,
}

/// What the original would call in the outputs without a target in the engine.
#[derive(Debug, Clone, Default)]
pub struct Record {
    pub pos_camera: u32,
    pub clock_samples: Vec<u8>,
    pub notices: Vec<String>,
    pub with_play: Vec<u8>,
    pub fog_mode: Vec<bool>,
    pub fog_distances: Vec<f32>,
    pub buffer_swaps: Vec<u32>,
    pub position: Vec<(usize, [i32; 3], i32)>,
    pub play: Vec<(usize, u32, i32)>,
}

impl ClockSound for Record {
    fn pos_camera(&mut self) {
        self.pos_camera += 1;
    }
    fn sample(&mut self, id: u8) {
        self.clock_samples.push(id);
    }
}
impl PlayingVoice for Record {
    fn notice(&mut self, text: &str) {
        self.notices.push(text.to_string());
    }
    fn with_play(&mut self, code: u8) {
        self.with_play.push(code);
    }
    fn fog_mode(&mut self, on: bool) {
        self.fog_mode.push(on);
    }
    fn fog_distance(&mut self, d: f32) {
        self.fog_distances.push(d);
    }
}
impl FogDistance for Record {
    fn set_distance(&mut self, d: f32) {
        self.fog_distances.push(d);
    }
}
impl Presenter for Record {
    fn swap(&mut self, mode: u32) {
        self.buffer_swaps.push(mode);
    }
}
impl PositionalSound for Record {
    fn position(&mut self, voice: usize, pos: [i32; 3], delta: i32) {
        self.position.push((voice, pos, delta));
    }
    fn play(&mut self, voice: usize, id: u32, volume: i32) {
        self.play.push((voice, id, volume));
    }
}

/// The sound listener in `u` (`0x4b070c..0x4b0714`): the world position `>> 6`, as `RaceFrame`
/// writes it.
pub fn listener_in_u(world: [f32; 3]) -> [i32; 3] {
    crate::simulation::world_position(world).map(|v| v >> 6)
}

/// `RandBelow(n)` (0..n-1) over the engine's Park-Miller (`Generator::rand_module`).
pub struct FrameRandom<'a>(pub &'a mut Generator);
impl Random for FrameRandom<'_> {
    fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            self.0.rand_module(n as i32) as u32
        }
    }
}

/// The real `RestartEngine`: seed = `start::seed`; `initialize_engine` does nothing (it does not
/// reload the track).
pub struct RealEngine<'a> {
    pub race: &'a mut Race,
    pub states: &'a mut (i32, i32),
    pub calls: Vec<&'static str>,
}
impl RestartEngine for RealEngine<'_> {
    fn seed(&mut self) {
        self.calls.push("seed");
        *self.states = start::seed(start::DEFAULT_STEPS);
        // `FUN_004668a0`: `FUN_00452cd0` runs before the rest of the restart (`FUN_00420b70`).
        self.race.smoke.rng = Generator::with_state(self.states.1);
        self.race.smoke.rand_below = lm24_engine::ai::Draw::from_state(self.states.0);
    }
    fn initialize_engine(&mut self) {
        self.calls.push("initialize_engine");
    }
    fn clear_state(&mut self) {
        self.calls.push("clear_state");
        self.race.restart();
    }
    fn player_car(&self) -> usize {
        0
    }
}

/// `ViewCarCamera` (`0x40f360`) for the chase camera: behind the nose of the car.
pub struct Chase {
    pub car_pos: [i32; 3],
    pub orient: [i16; 9],
    /// Radians.
    pub elevation: f32,
    /// Look back (`car+0x2650`, action 8). `ViewCarCamera` (`0x40f360`) mirrors the orbit angle
    /// around the car.
    pub behind: bool,
}
impl ExternalCameras for Chase {
    fn pull(&mut self) -> ([i32; 3], [i16; 9]) {
        (self.car_pos, self.orient)
    }
    fn wait(&mut self, distance: f32) -> ([i32; 3], [i16; 9]) {
        let (nx, nz) = (self.orient[2] as f32, self.orient[8] as f32);
        let n = (nx * nx + nz * nz).sqrt();
        let (nx, nz) = if n > 0.0 {
            (nx / n, nz / n)
        } else {
            (0.0, 1.0)
        };
        let (c, s) = (self.elevation.cos(), self.elevation.sin());
        let p = self.car_pos;
        let side = if self.behind { 1.0 } else { -1.0 };
        let pos = [
            p[0] + (side * nx * distance * c) as i32,
            p[1] + (distance * s) as i32,
            p[2] + (side * nz * distance * c) as i32,
        ];
        let mut axes = chase_axes(&self.orient);
        if self.behind {
            // The 2nd negation of rows 0 and 2 (`0x40f360`): turns the camera by 180°.
            for k in [0usize, 1, 2, 6, 7, 8] {
                axes[k] = axes[k].wrapping_neg();
            }
        }
        (pos, axes)
    }
}

/// The basis of the chase camera from the car matrix, like the `state == 1` branch of
/// `FUN_0040ee90`.
pub fn chase_axes(m: &[i16; 9]) -> [i16; 9] {
    let mut ev = [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]];
    for k in [0usize, 1, 2, 6, 7, 8] {
        ev[k] = ev[k].wrapping_neg();
    }
    ev
}

/// The computed camera, in `u` (the physics) and in `E` (the world, after the ground clearance).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FrameCamera {
    pub camera: Camera,
    pub world: [f32; 3],
    /// The ground clearance had to raise the camera.
    pub raised: bool,
    /// Where the view looks (the chase with lag, game axes); `None` in the other branches.
    pub direction: Option<[f32; 3]>,
    /// The «up» of the view (row 1 of the axes `0x6fd428`) when it turns with the car: views 1 and
    /// 2.
    pub top: Option<[f32; 3]>,
}

/// `0x4bc638`: the base of the chase camera radius (630 u).
pub const CHASE_RADIUS_4BC638: i32 = 0x276;

/// `CameraState` from the `Race` (the waiting/chase camera).
pub fn camera_state(c: &Race, distance: f32) -> CameraState {
    let car = &c.player.car;
    CameraState {
        car_state: 0,
        flags: 0,
        open_menu: false,
        pull: 0,
        finished: false,
        kind: c24::SESSION_24H,
        car: CarInCamera {
            index: 0,
            pos: car.pos,
            axes: car.orient,
            body: car.pos,
            wheels: (0, 0),
            off_a: c.player_fields2,
            off_b: c.player_fields3,
            variant: false,
        },
        distance,
    }
}

/// The frame configuration. The clock defaults are those of the original.
#[derive(Debug, Clone)]
pub struct FrameConfig {
    pub spawn: i32,
    pub per_: i32,
    pub base: i32,
    pub scale: i32,
    pub kind: i32,
    /// The camera distance in `E` (the `LM24_CAM_DIST` of the `View`).
    pub distance_e: f32,
    /// The camera elevation (rad) of [`Chase`].
    pub elevation: f32,
    /// `DAT_006eae00` with the time scale != 0: `+0x20e4c` of the frontend (the *Weather* option).
    pub weather_6eae00: u8,
    /// `DAT_006eae14` until the 1st weather change: `+0x20e60` of the frontend.
    pub rain_6eae14: Option<u8>,
}
impl Default for FrameConfig {
    fn default() -> Self {
        Self {
            spawn: c24::DEFAULT_SUNRISE,
            per_: c24::DEFAULT_SUNSET,
            base: c24::DEFAULT_START_SECONDS,
            scale: 0,
            kind: c24::SESSION_24H,
            distance_e: 0.6,
            elevation: 0.2317,
            weather_6eae00: 0,
            rain_6eae14: None,
        }
    }
}

/// The weather of a `.ws` (`WCOND`/`WCONDTABLE`) in the format of `frame::Weather`.
pub fn ws_weather(ws: &WeatherScript) -> Weather {
    Weather {
        conditions: ws
            .conditions
            .iter()
            .map(|w| Condition {
                rain: w.rain != 0,
                fog: w.fog != 0,
                lightning: w.lightning != 0,
                distance: w.fog_distance,
                color: [w.fog_r, w.fog_g, w.fog_b],
                density: w.rain_density as i32,
            })
            .collect(),
        weights: ws.transition.clone(),
        ..Weather::default()
    }
}

#[derive(Debug, Clone)]
pub struct FrameOutput {
    pub clock: ClockOutput,
    #[cfg(test)]
    pub swapped_weather: bool,
}

/// The `HH:MM:SS` of a time in seconds.
pub fn hour_in_text(h: i32) -> String {
    format!("{:02}:{:02}:{:02}", h / 3600, (h / 60) % 60, h % 60)
}

/// The `Debug` overlay (F1) as text lines, to join to the overlay of `hud.rs`.
#[derive(Debug, Clone, Default)]
pub struct DebugInText {
    pub lines: Vec<String>,
}
impl Debug for DebugInText {
    fn zbuffer(&mut self, mode: u32) {
        self.lines.push(format!("zbuffer {mode}"));
    }
    fn panel(&mut self, id: u16, x: i32, y: i32, w: i32, h: i32) {
        self.lines.push(format!("panel {id:#x} {x},{y} {w}x{h}"));
    }
    fn text(&mut self, center: Option<i32>, y: i32, s: &str) {
        self.lines.push(format!("text {center:?} y={y}: {s}"));
    }
}

/// The adapter: one method per part of the frame.
pub struct FrameBinding {
    pub cfg: FrameConfig,
    pub clock: Clock,
    pub weather: Weather,
    /// The Park-Miller of the clock (`0x6f239c`, `states.1`).
    pub rng: Generator,
    /// The Park-Miller of the weather (`0x6f23a0`, `states.0`).
    pub rng_weather: Generator,
    /// The generators have not gone through the race yet: at the 1st loan they inherit those of the
    /// race.
    pub inherit_from_mounting: bool,
    /// The frame counter of the clock (`0x4bcf64`): +1 per `RaceFrame`, zeroed on restart.
    pub frames: i32,
    /// Pause (`0x706255 != 0`): `RaceFrame` skips the `INC [0x4bcf64]` (`0x450ec9`).
    pub pause: bool,
    pub states: (i32, i32),
    pub restart: Restart,
    pub intro: Intro,
    pub input: ClockInput,
    pub record: Record,
    pub samples: Vec<PositionalSample>,
    pub order: Vec<Piece>,
    pub debug: bool,
    /// The index `N` of the loaded `track.coN` (the `code` of `FUN_00465710`); `None` without a
    /// palette.
    pub code_co: Option<i32>,
    /// `0x6fd8e8`: `slot 1` of the `.coN`, the base of the glare (65 with an overcast sky, 0 in the
    /// others).
    pub level_6fd8e8: i32,
    /// The angles of the chase with lag (`0x4a8084/88/90/94`) and the race step of the last tick;
    /// `None` = not settled yet.
    pub chase: Option<(crate::chase_camera::ChaseState, u64)>,
    /// The `car+0x2650` that the camera uses (look back): it only changes in a tick, like
    /// `PlayerDrive` (`0x43a1b1`).
    pub chase_behind: bool,
    /// `DAT_006fd414`, the camera cut: set by whatever moves the camera at once, cleared at the end
    /// of the drawing.
    pub cut_6fd414: bool,
    /// The `RaceState::view_swaps` already seen: a new swap is a cut and settles the chase again.
    pub seen_view_swaps: u32,
    /// What `FUN_0048f9c0` left in this frame (`0x706260`, the colour and distance of the fog).
    pub interpolated_time: Option<Interpolation>,
    /// The weather the previous race left in the globals (`crate::program_weather`): applies with
    /// scale 0 and a `.coN` code outside `1..=0x21`, which `FUN_00465710` does not write.
    pub previous_weather: crate::program_weather::ProgramWeather,
}

impl FrameBinding {
    pub fn new(cfg: FrameConfig, mut weather: Weather) -> Self {
        let states = start::seed(start::DEFAULT_STEPS);
        // The mark starts at the base time (`0x465a4d`), duration = scale x 900.
        weather.mark = cfg.base;
        weather.clock = cfg.scale * 900;
        Self {
            rng_weather: Generator::with_state(states.0),
            inherit_from_mounting: true,
            frames: 0,
            pause: false,
            clock: Clock::new(cfg.spawn, cfg.per_, cfg.base, cfg.scale),
            rng: Generator::with_state(states.1),
            states,
            restart: Restart {
                drawing_frames: 0,
                force_light: false,
                force_colors: false,
                camera_car: 0,
                last_a: 0x7fff_ffff,
                last_b: 0x7fff_ffff,
            },
            intro: Intro { mode: 0, flag: 1 },
            // The `.coN` bases (slots 5, 7-9, 28-33, 49-51) come in through `with_palette`.
            input: ClockInput {
                kind: cfg.kind,
                ..ClockInput::default()
            },
            record: Record::default(),
            samples: Vec::new(),
            order: Vec::new(),
            debug: false,
            code_co: None,
            level_6fd8e8: 0,
            chase: None,
            chase_behind: false,
            // `RaceLoadTrackAndCars` `0x422ddb`: the 1st frame is a cut.
            cut_6fd414: true,
            seen_view_swaps: 0,
            interpolated_time: None,
            previous_weather: Default::default(),
            weather,
            cfg,
        }
    }

    fn mark(&mut self, p: Piece) {
        self.order.push(p);
    }

    /// The clock of the session (`RaceLoadPeripherals` `0x45213f..0x45214f`): the type, the base
    /// time (`0x70625c`) and the scale.
    pub fn with_session_clock(&mut self, kind: i32, base: i32, scale: i32) {
        self.cfg.kind = kind;
        self.cfg.base = base;
        self.cfg.scale = scale;
        self.input.kind = kind;
        self.clock = Clock::new(self.cfg.spawn, self.cfg.per_, base, scale);
        self.weather.mark = base;
        self.weather.clock = scale * 900;
    }

    /// The weather list (`june.ws`), with the condition `initial` (`+0x20e58`) as the current and
    /// the next one.
    pub fn with_weather_list(&mut self, ws: &WeatherScript, initial: usize) {
        let mut c = ws_weather(ws);
        let i = initial.min(c.conditions.len().saturating_sub(1));
        (c.current, c.next) = (i, Some(i));
        c.initial_color = c.conditions.get(i).map_or([0; 3], |k| k.color);
        (c.mark, c.clock) = (self.weather.mark, self.weather.clock);
        self.weather = c;
    }

    /// Reads the `.coN` bases (slots 5, 7-9, 28-33, 49-51).
    pub fn with_palette(&mut self, pal: &SkyPalette) {
        let w = |s: usize| pal.word(s).unwrap_or(0) as i32;
        self.code_co = Some(pal.index as i32);
        self.level_6fd8e8 = w(1);
        self.input.slot5 = w(5);
        self.input.base_sky = [w(7), w(8), w(9)];
        self.input.base_quad = [w(28), w(29), w(30)];
        self.input.base_clear = [w(31), w(32), w(33)];
        self.input.base_fog = [w(49), w(50), w(51)];
    }

    /// The 24 h clock. `counter` = frames (`0x4bcf64`, +1 per `RaceFrame`).
    pub fn clock_step(&mut self, counter: i32, has_car: bool) -> ClockOutput {
        self.mark(Piece::Clock);
        let cond = self.weather.conditions.get(self.weather.current);
        // The flicker depends on the lightning (`0x6fe1de`), not on the rain.
        let rain = cond.map(|c| c.lightning).unwrap_or(false);
        let fog_on = cond.map(|c| c.fog).unwrap_or(false); // 0x6fd856 (s6b)
        let visible_fog = (self.clock.dark as i32) * 4 < 255; // 0x6fd954 (s6c)
        // 0x6eae00 (1 rain, 3 storm): with the weather list, it comes from the current condition.
        let weather = self.cfg.weather_6eae00;
        // With the scale at 0 the weather is that of the `.coN` code (`FUN_00465710`).
        let code = self
            .code_co
            .filter(|_| self.cfg.scale == 0)
            .and_then(crate::branch_binding::code_weather);
        let (weather, rain, fog_on) = code.map_or((weather, rain, fog_on), |k| {
            (k.v6eae00 as u8, k.v6eae00 == 3, k.v6fd856 != 0)
        });
        // Outside `1..=0x21` `FUN_00465710` does not write them: the previous race's (`0x6eae00`
        // is the frontend's).
        let (rain, fog_on) = if crate::program_weather::not_written(self) {
            (self.previous_weather.v6fe1de, self.previous_weather.v6fd856)
        } else {
            (rain, fog_on)
        };
        let e = ClockInput {
            kind: self.cfg.kind,
            counter,
            weather,
            rain,
            fog_on,
            visible_fog,
            has_car,
            // `frame` = `0x6fd860` (`0x466d05`), which the caller puts in `self.input.frame`.
            ..self.input
        };
        self.clock
            .run_step(&e, &mut FrameRandom(&mut self.rng), &mut self.record)
    }

    /// The weather change (only when `elapsed > 900 x scale`, strict, and with a scale != 0).
    pub fn weather_step(&mut self, hour: i32) -> bool {
        self.mark(Piece::Weather);
        let n = self.weather.conditions.len();
        if n == 0 || self.weather.weights.len() < n || self.weather.current >= n {
            return false;
        }
        // `RaceFrame`: at midnight `0x6fe180` goes back one day; the subtraction is signed.
        if hour == 0 {
            self.weather.mark -= c24::DAY_SECONDS;
        }
        let elapsed = hour - self.weather.mark;
        let mut swapped = false;
        self.weather.clock = self.cfg.scale * 900;
        if self.cfg.scale != 0 && self.weather.clock < elapsed {
            self.weather.swap(
                &mut FrameRandom(&mut self.rng_weather),
                &mut self.record,
            );
            swapped = true;
            self.cfg.rain_6eae14 = None;
            self.weather.mark = hour;
        }
        // Only the distance of this frame matters; without this the list would always grow.
        self.record.fog_distances.clear();
        let i = self.weather.interpolate_with(hour, &mut self.record);
        self.interpolated_time = Some(i);
        swapped
    }

    /// The camera (chase). The ground clearance is ours (not the original's).
    pub fn camera_step(&mut self, c: &Race) -> FrameCamera {
        self.mark(Piece::Camera);
        if c.player.view_swaps != self.seen_view_swaps {
            self.seen_view_swaps = c.player.view_swaps;
            self.cut_6fd414 = true;
            self.chase = None;
        }
        self.advance_chase(c);
        self.chase_camera(c)
    }

    /// The lag of the chase (`FUN_0040f360`) advances one tick per simulation step (30 Hz).
    fn advance_chase(&mut self, c: &Race) {
        use crate::chase_camera::ChaseState;
        let behind = c.player.input.loaded_action(8);
        // `PlayerDrive` `0x43a1cc`: the look-back swap sets `0x6fd414`.
        if behind != self.chase_behind {
            self.cut_6fd414 = true;
        }
        // `0x40f3c0`: with `0x6fd414` the tick sets `0x4ad83d` (no lag).
        let cut = self.cut_6fd414;
        let e = crate::chase_camera::ChaseInput {
            behind,
            base_radius: self.chase_radius(c, behind),
            ..self.chase_input(c)
        };
        match self.chase.as_mut() {
            Some((s, last)) if c.steps >= *last => {
                // At most 8 ticks per frame (a slow frame does not turn the camera at once).
                let n = (c.steps - *last).min(8);
                for k in 0..n {
                    s.run_step(&e, cut && k == 0);
                }
                if n > 0 {
                    self.chase_behind = behind;
                }
                *last = c.steps;
            }
            _ => {
                let mut s = ChaseState::settled(&e);
                s.run_step(&e, true);
                self.chase = Some((s, c.steps));
                self.chase_behind = behind;
            }
        }
    }

    /// What the chase reads from the car and the track (`FUN_0040f360`).
    pub fn chase_input(&self, c: &Race) -> crate::chase_camera::ChaseInput {
        use crate::chase_camera::{TrackSlope, ChaseInput};
        let car = &c.player.car;
        let tau = std::f32::consts::TAU;
        let vehicle = car.pos.map(|v| v >> 6);
        let track = c.path.node_track.as_ref();
        let slope = track.and_then(|p| TrackSlope::from_node(p, car.node, vehicle));
        ChaseInput {
            car: vehicle,
            nose: [i32::from(car.orient[2]), i32::from(car.orient[8])],
            // `0x4bc638 − body+0xd4` = the distance of the `View` (949 u = 0.2317 E by default);
            // looking back, `0x4bc638 + body+0xd6`.
            base_radius: self.chase_radius(c, self.chase_behind),
            base_pitch: (self.cfg.elevation / tau * 4096.0).round() as i32,
            speed: car.ai_speed,
            slope,
            behind: self.chase_behind,
            zoom: c.player.zoom_4bc818,
        }
    }

    /// The base radius: `0x4bc638 − body+0xd4` forwards and `0x4bc638 + body+0xd6` backwards, with
    /// the `+0xd4`/`+0xd6` of **this** car's body (LMCAR45 `+0xd4 = −278` ⇒ 908). Without the body
    /// box both use the `distance_e` of the `View` (949, the LMCAR02 one).
    fn chase_radius(&self, c: &Race, behind: bool) -> i32 {
        match (behind, c.shadow_box) {
            (false, Some(b)) => CHASE_RADIUS_4BC638 - i32::from(b[4]),
            (true, Some(b)) => CHASE_RADIUS_4BC638 + i32::from(b[5]),
            _ => (self.cfg.distance_e * 4096.0).round() as i32,
        }
    }

    /// The chase camera (`FUN_0040f360`) without marking the part: what [`Self::camera_step`]
    /// computes.
    pub fn chase_camera(&self, c: &Race) -> FrameCamera {
        // Views 1 and 2 of the player (`car+0x26e4`, `FUN_0040ee90`). No ground clearance: the eye
        // is on the car.
        let car = &c.player.car;
        let view = match c.player.view_26e4 {
            1 => Some(crate::frame::view_1_camera(
                &car.orient,
                car.pos,
                c.player_fields2,
                c.player_fields3,
                self.chase_behind,
            )),
            // `bVar5` of `FUN_0040f360`: view 2 only with `DAT_004bc818 < 1`.
            2 if c.player.zoom_4bc818 < 1 => c.model_114.map(|cab| {
                let e = self.chase_input(c);
                crate::frame::view_2_camera(
                    &car.orient,
                    car.pos,
                    cab,
                    e.base_pitch,
                    self.chase_behind,
                )
            }),
            _ => None,
        };
        if let Some((eye, axes)) = view {
            let pos = eye.map(|v| v << 6);
            return FrameCamera {
                camera: crate::frame::Camera {
                    pos,
                    axes,
                    published: pos,
                    pull_index: None,
                    distance: None,
                },
                world: pos_world_position(pos),
                raised: false,
                direction: Some([-f32::from(axes[6]), -f32::from(axes[7]), -f32::from(axes[8])]),
                top: Some([f32::from(axes[3]), f32::from(axes[4]), f32::from(axes[5])]),
            };
        }
        let dist_u = self.cfg.distance_e * WORLD_UNITS_PER_POS;
        let state = camera_state(c, dist_u);
        let mut ext = Chase {
            car_pos: c.player.car.pos,
            orient: c.player.car.orient,
            elevation: self.cfg.elevation,
            behind: self.chase_behind,
        };
        let mut camera = update_camera(&state, &mut ext);
        let mut direction = None;
        if camera.distance.is_some() {
            // The chase with lag (`FUN_0040f360`): the eye and the view come from the state; before
            // the 1st tick, the settled state.
            let e = self.chase_input(c);
            let s = match &self.chase {
                Some((s, _)) => *s,
                None => crate::chase_camera::ChaseState::settled(&e),
            };
            let o = s.output_without_advance(&e);
            camera.pos = o.eye.map(|v| v << 6);
            camera.axes = o.axes;
            camera.published = camera.pos;
            direction = Some(o.direction);
        }
        let mut world = pos_world_position(camera.pos);
        let mut raised = false;
        // The ground clearance is ours (not the original's).
        let ground = if direction.is_some() {
            None
        } else {
            road_height_in_ground(&c.player.ground, world[0], world[2])
        };
        if let Some(ground) = ground {
            let minimum = ground + MARGIN_TO_GROUND_E;
            if world[1] < minimum {
                world[1] = minimum;
                camera.pos[1] = (minimum * WORLD_UNITS_PER_POS) as i32;
                raised = true;
            }
        }
        FrameCamera {
            camera,
            world,
            raised,
            direction,
            top: None,
        }
    }

    /// The positional sound (`FUN_00429990`) over `self.samples`; `listener` in `u` (`0x4b070c`);
    /// `cut_4b0708` is the camera cut copied into `0x4b0708`.
    pub fn sound_step(&mut self, listener: [i32; 3], cut_4b0708: bool) {
        self.mark(Piece::PositionalSound);
        update_samples(
            &mut self.samples,
            listener,
            cut_4b0708,
            &mut self.record,
        );
    }

    /// The debug overlay (F1) as text lines.
    pub fn debug_step(
        &mut self,
        r: &ClockOutput,
        cam: Option<&FrameCamera>,
        center: i32,
    ) -> Vec<String> {
        self.mark(Piece::Debug);
        let cam_txt = cam
            .map(|c| format!("cam {:.3} {:.3} {:.3}", c.world[0], c.world[1], c.world[2]))
            .unwrap_or_else(|| "cam -".to_string());
        let t = DebugText {
            lines: [
                format!("time {}", hour_in_text(r.hour)),
                format!(
                    "light factor {:.3} dark {} sun {:?}",
                    r.factor, r.dark, r.sun
                ),
                cam_txt,
            ],
            page: 0,
        };
        let mut output = DebugInText::default();
        draw_debug(&t, center, &mut output);
        output.lines
    }

    /// The presentation (`BufferSwap`): records it and clears the flag.
    pub fn step_of_present(&mut self) {
        self.mark(Piece::Present);
        present(&mut self.intro, &mut self.record);
    }

    /// The restart (end of the session): `frame::restart` with the `RealEngine`. It does not reload
    /// the track.
    pub fn restart_step(&mut self, c: &mut Race) -> Vec<&'static str> {
        self.mark(Piece::Restart);
        let mut m = RealEngine {
            race: c,
            states: &mut self.states,
            calls: Vec::new(),
        };
        restart(&mut m, &mut self.restart);
        let calls = m.calls;
        // The restart is a camera cut (`RaceFrame` `0x451b8f`: `0x6fd414 = 1` → `0x4ad83d`).
        self.chase = None;
        self.cut_6fd414 = true;
        // The game's generators stay where the draws of the restart left them.
        self.rng = c.smoke.rng;
        self.rng_weather = Generator::with_state(c.smoke.rand_below.state());
        // `0x4bcf64 = 0`; the weather is not touched.
        self.frames = 0;
        // `frame::restart` makes both sky indices invalid and forces light/colours.
        self.clock.last_a = self.restart.last_a;
        self.clock.last_b = self.restart.last_b;
        self.clock.force = self.restart.force_light;
        self.clock.force_colors = self.restart.force_colors;
        calls
    }

    /// `INC dword [0x4bcf64]` (`0x450ec9`): +1 per `RaceFrame`, skipped while paused.
    pub fn advance_counter(&mut self) {
        if !self.pause {
            self.frames += 1;
        }
    }

    /// One frame, in the order of `RaceFrame`. The clock uses its own frame counter
    /// (`self.frames`).
    pub fn frame(&mut self, _steps: i32, race: Option<&Race>) -> FrameOutput {
        self.order.clear();
        if let Some(c) = race {
            self.pause = c.pause;
        }
        let clock = self.clock_step(self.frames, race.is_some());
        self.advance_counter();
        let _swapped_weather = self.weather_step(clock.hour);
        let camera = race.map(|c| self.camera_step(c));
        let listener = camera.map_or([0; 3], |c| listener_in_u(c.world));
        // `0x4b0708` is the camera cut (`0x45167d`).
        self.sound_step(listener, self.cut_6fd414);
        if self.debug {
            self.debug_step(&clock, camera.as_ref(), 320);
        }
        self.step_of_present();
        FrameOutput {
            clock,
            #[cfg(test)]
            swapped_weather: _swapped_weather,
        }
    }
}

/// `LM24_SMOKE=<s>`: runs the clock at 60 fps for `s` seconds and prints the time and the light.
pub fn smoke(seconds: f32) -> i32 {
    let scale = std::env::var("LM24_SCALE")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(0);
    let mut link = FrameBinding::new(
        FrameConfig {
            scale,
            ..Default::default()
        },
        Weather::default(),
    );
    let mut this_step = lm24_core::fixed_timestep::FixedStepper::new();
    let frames = (seconds.max(0.0) * 60.0) as u32;
    let mut counter = 0i32;
    let mut last = None;
    println!("== clock scale={scale} ==");
    for f in 0..frames {
        counter += this_step.advance(1.0 / 60.0) as i32;
        let s = link.frame(counter, None);
        if f % 60 == 0 {
            println!(
                "t={:>3}s steps={counter} time={} factor={:.3} dark={} sun={:?}",
                f / 60,
                hour_in_text(s.clock.hour),
                s.clock.factor,
                s.clock.dark,
                s.clock.sun
            );
        }
        last = Some(s);
    }
    if let Some(s) = last {
        println!(
            "FRAME OK steps={counter} time={} factor={:.3} dark={} buffer_swaps={}",
            hour_in_text(s.clock.hour),
            s.clock.factor,
            s.clock.dark,
            link.record.buffer_swaps.len()
        );
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race::TrackPath;
    use crate::simulation_binding::new_step;
    use lm24_data::car_sim::CarConfig;
    use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, CosFile, ENTRIES};
    use lm24_engine::car::PoseParameters;
    use lm24_engine::ai::{No, NODE_WITHOUT_LIMIT};
    use lm24_engine::ground::{Plane, GroundTriangle};

    fn ground() -> Vec<GroundTriangle> {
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

    pub(super) fn race(how_many: usize) -> Race {
        let u = crate::simulation::WORLD_UNITS_PER_POS;
        let radius = 12.0f32;
        let point = |i: usize| {
            let a = 2.0 * std::f32::consts::PI * i as f32 / 24.0;
            [radius * a.cos(), 0.0, radius * a.sin()]
        };
        let nodes: Vec<No> = (0..24)
            .map(|i| {
                let (p, q) = (point(i), point((i + 1) % 24));
                let ang =
                    lm24_engine::ai::heading(((q[0] - p[0]) * u) as i32, ((q[2] - p[2]) * u) as i32);
                No::simple(
                    [(p[0] * u) as i32, 0, (p[2] * u) as i32],
                    ang,
                    NODE_WITHOUT_LIMIT,
                )
            })
            .collect();
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let trig = CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        };
        let mut c = Race::from_pieces(
            ground(),
            vec![
                [-26, 55, 150],
                [26, 55, 150],
                [-26, 55, -150],
                [26, 55, -150],
            ],
            PoseParameters::default(),
            cfg,
            trig,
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
        c.release_start();
        c
    }

    fn weather_2() -> Weather {
        let c = |rain, dens| Condition {
            rain,
            fog: false,
            lightning: false,
            distance: 0.0,
            color: [0; 3],
            density: dens,
        };
        Weather {
            conditions: vec![c(false, 0), c(true, 300)],
            weights: vec![vec![50, 50], vec![50, 50]],
            ..Weather::default()
        }
    }

    #[test]
    fn race_frame_int02_order_with_real_race() {
        let mut c = race(2);
        new_step(&mut c, 0.2);
        let mut l = FrameBinding::new(FrameConfig::default(), weather_2());
        l.frame(0, Some(&c));
        assert_eq!(
            l.order,
            vec![
                Piece::Clock,
                Piece::Weather,
                Piece::Camera,
                Piece::PositionalSound,
                Piece::Present
            ]
        );
        l.debug = true;
        l.frame(0, Some(&c));
        assert_eq!(l.order[4], Piece::Debug);
        assert_eq!(*l.order.last().unwrap(), Piece::Present);
        assert_eq!(l.record.buffer_swaps, vec![0, 0]);
        assert_eq!(l.intro.flag, 0);
    }

    #[test]
    fn int02_clock_advances_with_frames_and_not_with_steps() {
        let mut c = race(1);
        let cfg = FrameConfig {
            scale: 30,
            ..Default::default()
        };
        let mut l = FrameBinding::new(cfg.clone(), Weather::default());
        let h0 = l.frame(0, Some(&c)).clock.hour;
        assert_eq!(h0, cfg.base);
        for _ in 0..10 {
            new_step(&mut c, 0.1);
        }
        assert!(c.steps >= 20);
        let h1 = l.frame(0, Some(&c)).clock.hour;
        assert_eq!(h1, cfg.base + 1);
        let h2 = l.frame(0, Some(&c)).clock.hour;
        assert_eq!(h2, cfg.base + 2);
    }

    #[test]
    fn int02_counter_4bcf64_does_not_advance_in_pause() {
        let mut c = race(1);
        let cfg = FrameConfig {
            scale: 30,
            ..Default::default()
        };
        let mut l = FrameBinding::new(cfg.clone(), Weather::default());
        l.frame(0, Some(&c));
        l.frame(0, Some(&c));
        assert_eq!(l.frames, 2); // 1 per RaceFrame
        c.pause = true;
        let h = l.frame(0, Some(&c)).clock.hour;
        l.frame(0, Some(&c));
        assert_eq!(l.frames, 2, "while paused the counter does not advance");
        assert_eq!(h, cfg.base + 2);
        c.pause = false;
        l.frame(0, Some(&c));
        assert_eq!(l.frames, 3);
    }

    #[test]
    fn int02_race_in_pause_not_count_steps() {
        let mut c = race(1);
        c.pause = true;
        new_step(&mut c, 0.5);
        assert_eq!(c.steps, 0);
        c.pause = false;
        let n = new_step(&mut c, 0.5);
        assert_eq!(c.steps, n as u64);
    }

    #[test]
    fn day_int02_light_is_from_night() {
        let day_middle = c24::midday(c24::DEFAULT_SUNRISE, c24::DEFAULT_SUNSET);
        let day = FrameConfig {
            base: day_middle,
            ..Default::default()
        };
        let mut l = FrameBinding::new(day, Weather::default());
        let d = l.frame(0, None).clock;
        assert_eq!(d.dark, 255);
        assert!(!d.is_night);
        let night = FrameConfig {
            base: 2 * 3600,
            ..Default::default()
        };
        let mut l = FrameBinding::new(night, Weather::default());
        let n = l.frame(0, None).clock;
        assert_eq!(n.dark, 4);
        assert!(n.is_night);
        assert!(d.factor > n.factor);
    }

    #[test]
    fn int02_weather_only_swap_with_elapsed_largest_that_900_scale() {
        let cfg = FrameConfig {
            scale: 30,
            ..Default::default()
        };
        let mut l = FrameBinding::new(cfg, weather_2());
        assert_eq!((l.weather.mark, l.weather.clock), (50400, 27000));
        let a = l.frame(0, None);
        assert!(!a.swapped_weather && l.interpolated_time.is_some());
        for _ in 0..27000 {
            assert!(!l.frame(0, None).swapped_weather);
        }
        assert!(l.record.notices.is_empty());
        let c = l.frame(0, None);
        assert!(c.swapped_weather);
        assert_eq!(l.record.notices.len(), 1);
        assert_eq!(l.weather.mark, c.clock.hour);
    }

    #[test]
    fn int02_weather_with_scale_zero_never_swap() {
        let mut l = FrameBinding::new(FrameConfig::default(), weather_2());
        for _ in 0..100 {
            assert!(!l.frame(0, None).swapped_weather);
        }
    }

    #[test]
    fn int02_weather_uses_second_state_and_first_clock() {
        let l = FrameBinding::new(FrameConfig::default(), Weather::default());
        assert_eq!(l.states, (0x783b_9e4bu32 as i32, 0x18d8_faf5u32 as i32));
        let mut a = Generator::with_state(l.states.0);
        let mut b = l.rng_weather.clone();
        assert_eq!(a.rand_module(100), b.rand_module(100));
        assert_ne!(l.rng_weather, l.rng);
    }

    #[test]
    fn int02_clock_reads_fog_and_condition_lightning() {
        let c = |nev, rel| Condition {
            rain: true,
            fog: nev,
            lightning: rel,
            distance: 0.0,
            color: [0; 3],
            density: 0,
        };
        let cl = Weather {
            conditions: vec![c(true, false)],
            weights: vec![vec![100]],
            ..Weather::default()
        };
        let mut l = FrameBinding::new(FrameConfig::default(), cl);
        l.frame(0, None);
        assert!((l.clock.dark as i32) * 4 >= 255);
    }

    #[test]
    fn int02_palette_co_fills_bases() {
        let mut words = [0u32; lm24_data::colour::WORDS_PER_FILE];
        words[5] = 9;
        words[7] = 70;
        words[31] = 31;
        words[49] = 49;
        words[30] = 30;
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.with_palette(&SkyPalette { index: 0, words });
        assert_eq!(l.input.slot5, 9);
        assert_eq!(l.input.base_sky[0], 70);
        assert_eq!(l.input.base_clear[0], 31);
        assert_eq!(l.input.base_fog[0], 49);
        assert_eq!(l.input.base_quad[2], 30);
    }

    #[test]
    fn session_clock_follows_co_or_frontend() {
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.with_session_clock(0, 38_964, 0);
        l.with_palette(&SkyPalette { index: 4, words: [0; lm24_data::colour::WORDS_PER_FILE] });
        let s = l.frame(0, None).clock;
        assert_eq!((s.hour, s.index_a), (38_964, 0));
        let dry = s.dark;
        l.with_session_clock(2, 86_400, 0);
        let s = l.frame(0, None).clock;
        assert_eq!((s.hour, s.dark), (0, 4));
        for (code, part) in [(0x0d, dry >> 1), (0x1b, dry >> 2)] {
            l.with_session_clock(2, 38_964, 0);
            l.code_co = Some(code);
            let e = l.frame(0, None).clock.dark;
            assert!(e == part || (code == 0x1b && e > part), "{code:#x} {e} {part}");
        }
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.with_session_clock(5, 0xc4e0, 120);
        l.frames = 30;
        assert_eq!(l.clock_step(30, true).hour, 0xc4e0 + 120);
        assert_eq!(l.clock_step(21_600 / 2, true).hour, 2 * 3600);
    }

    #[test]
    fn with_scale_time_and_from_frontend() {
        let ws = WeatherScript::parse(
            "WCONDNUM 1\nWCOND 1 1 0 0 0 0 0 300 40 ;Rain\nWCONDTABLE 0 100\n",
        );
        let mut dry = FrameBinding::new(FrameConfig::default(), Weather::default());
        dry.with_session_clock(5, 0xc4e0, 120);
        dry.with_weather_list(&ws, 0);
        let light = dry.clock_step(0, true).dark;
        assert!(!crate::branch_binding::has_storm(&dry));
        let mut storm = FrameBinding::new(FrameConfig::default(), Weather::default());
        storm.with_session_clock(5, 0xc4e0, 120);
        storm.with_weather_list(&ws, 0);
        storm.cfg.weather_6eae00 = 3;
        assert_eq!(storm.clock_step(0, true).dark, (light >> 2).max(4));
        assert!(crate::branch_binding::has_storm(&storm));
        dry.cfg.rain_6eae14 = Some(2);
        dry.weather_step(0xc4e0 + 120 * 900);
        assert_eq!(dry.cfg.rain_6eae14, Some(2));
        dry.weather_step(0xc4e0 + 120 * 900 + 1);
        assert_eq!(dry.cfg.rain_6eae14, None);
    }

    #[test]
    fn ws_int02_weather_converts_wcond() {
        let ws = WeatherScript::parse(
            "WCONDNUM 2\nWCOND 0 0 0 0 0 0 0 100 60 ;Sunny\nWCOND 1 1 0 0 0 0 0 300 40 ;Rain\n\
             WCONDTABLE 0 50 50\nWCONDTABLE 1 50 50\n",
        );
        let c = ws_weather(&ws);
        assert_eq!(c.conditions.len(), 2);
        assert!(!c.conditions[0].rain && c.conditions[1].rain);
        assert_eq!(c.conditions[1].density, 300);
        assert_eq!(c.weights, vec![vec![50, 50], vec![50, 50]]);
    }

    #[test]
    fn int02_camera_chases_car_and_does_not_cross_ground() {
        let mut c = race(1);
        for _ in 0..20 {
            new_step(&mut c, 0.1);
        }
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        let cam = l.camera_step(&c);
        let car = c.player.world_position();
        let o = c.player.car.orient;
        let (nx, nz) = (o[2] as f32, o[8] as f32);
        let n = (nx * nx + nz * nz).sqrt();
        let d = [cam.world[0] - car[0], cam.world[2] - car[2]];
        assert!(d[0] * nx / n + d[1] * nz / n < 0.0);
        let plane = (d[0] * d[0] + d[1] * d[1]).sqrt();
        let expected = 0.6 * 0.2317f32.cos();
        assert!((plane - expected).abs() < 0.01, "{plane} vs {expected}");
        let mut l = FrameBinding::new(
            FrameConfig {
                elevation: -1.2,
                ..Default::default()
            },
            Weather::default(),
        );
        let b = l.camera_step(&c);
        assert!(!b.raised);
        assert!(b.direction.is_some());
        assert!(b.world[1] < car[1], "{} vs {}", b.world[1], car[1]);
    }

    #[test]
    fn chase_axes_put_frustum_front_nose() {
        let (s, c) = (4096i16, 0i16);
        let orient = [c, 0, s, 0, 4096, 0, -s, 0, c];
        let e = chase_axes(&orient);
        let m = [[e[0], e[1], e[2]], [e[3], e[4], e[5]], [e[6], e[7], e[8]]];
        let o = 20 * 0x2000;
        let q = crate::race_drawing::frustum_quad(0x55, [o, o], [0, 0], m, 320, 512);
        assert_eq!(q[1][0], 20 + 17);
        assert_eq!(q[2][0], 20 + 17);
    }

    #[test]
    fn restart_seeds_before_race_draws() {
        let end = |seed: i32| {
            let mut c = race(2);
            c.smoke.rng = Generator::with_state(seed);
            c.smoke.rand_below = lm24_engine::ai::Draw::from_state(seed);
            let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
            l.restart_step(&mut c);
            (l.rng, l.rng_weather)
        };
        assert_eq!(end(7), end(9_999));
    }

    #[test]
    fn int02_real_restart_restores_race_without_reload() {
        let mut c = race(2);
        for _ in 0..10 {
            new_step(&mut c, 0.1);
        }
        assert!(c.steps > 0);
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.frame(0, Some(&c));
        let ch = l.restart_step(&mut c);
        assert_eq!(ch, vec!["seed", "initialize_engine", "clear_state"]);
        assert_eq!(c.steps, 0);
        assert_eq!(c.ai.len(), 1);
        assert_eq!(l.states, start::seed(start::DEFAULT_STEPS));
        assert_eq!(
            (l.restart.last_a, l.restart.last_b),
            (0x7fff_ffff, 0x7fff_ffff)
        );
        assert!(l.clock.force && l.clock.force_colors);
        assert_eq!(l.frames, 0); // 0x4bcf64 = 0
        assert_eq!(l.rng, c.smoke.rng);
        assert_eq!(l.rng_weather.state, c.smoke.rand_below.state());
        assert_eq!(l.restart.camera_car, 0);
        assert!(l.frame(0, Some(&c)).clock.recomputed);
    }

    #[test]
    fn int07_new_restart_leaves_equal_race_to_old() {
        let (mut a, mut b) = (race(3), race(3));
        for _ in 0..30 {
            new_step(&mut a, 0.1);
            new_step(&mut b, 0.1);
        }
        a.restart();
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.restart_step(&mut b);
        assert_eq!(a.steps, b.steps);
        assert_eq!(a.grid_steps, b.grid_steps);
        assert_eq!(a.player.released_start, b.player.released_start);
        assert_eq!(a.player.car.pos, b.player.car.pos);
        assert_eq!(a.player.car.vel, b.player.car.vel);
        assert_eq!(a.ai.len(), b.ai.len());
        for (x, y) in a.ai.iter().zip(&b.ai) {
            assert_eq!(x.car.pos, y.car.pos);
            assert_eq!(x.car.node, y.car.node);
        }
    }

    #[test]
    fn int02_positional_sound_only_inside_range() {
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.samples = vec![
            PositionalSample {
                pos: [100, 0, 0],
                id: 7,
                last: 0,
            },
            PositionalSample {
                pos: [50_000, 0, 0],
                id: 8,
                last: 0,
            },
        ];
        l.sound_step([0; 3], false);
        assert_eq!(l.record.position.len(), 1);
        assert_eq!(l.record.play, vec![(0, 7, 0x3e80)]);
    }

    #[test]
    fn int02_debug_three_lines_is_three_panels() {
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        let r = l.frame(0, None).clock;
        let t = l.debug_step(&r, None, 320);
        assert_eq!(t.iter().filter(|s| s.starts_with("panel")).count(), 3);
        assert!(t.iter().any(|s| s.contains("time 14:00:00")));
    }

    #[test]
    fn int02_random_and_start_park_miller() {
        let (_, b) = start::seed(start::DEFAULT_STEPS);
        let mut g = Generator::with_state(b);
        let mut h = Generator::with_state(b);
        let mut a = FrameRandom(&mut g);
        for _ in 0..50 {
            let x = a.below(10);
            assert!(x < 10);
            assert_eq!(x as i32, h.rand_module(10));
        }
        assert_eq!(FrameRandom(&mut g).below(0), 0);
    }
}

#[cfg(test)]
mod fields2_test_and_fields3 {
    use super::*;

    #[test]
    fn view_2_looks_to_front_and_tilts_with_car() {
        let mut c = super::tests::race(1);
        let (s, k) = (2048i16, 3547i16);
        c.player.car.orient = [k, -s, 0, s, k, 0, 0, 0, 0x1000];
        c.player.view_26e4 = 2;
        c.model_114 = Some([0, 200, 0]);
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.cfg.elevation = 0.0;
        let cam = l.chase_camera(&c);
        let d = cam.direction.unwrap();
        let top = cam.top.unwrap();
        assert_eq!(d, [0.0, 0.0, 4096.0]);
        assert_eq!(top, [f32::from(-s), f32::from(k), 0.0]);
        let o = cam.camera.pos.map(|v| v >> 6);
        let p = c.player.car.pos.map(|v| v >> 6);
        assert_eq!([o[0] - p[0], o[1] - p[1], o[2] - p[2]], [-50, 86, 0]);
        c.player.view_26e4 = 0;
        assert_eq!(l.chase_camera(&c).top, None);
    }

    #[test]
    fn camera_reads_fields2_and_player_fields3() {
        let mut c = super::tests::race(1);
        c.player_fields2 = [-100, 100, 30];
        c.player_fields3 = [100, 0, 10];
        let e = camera_state(&c, 0.0);
        assert_eq!(e.car.off_a, [-100, 100, 30]);
        assert_eq!(e.car.off_b, [100, 0, 10]);
    }

    #[test]
    fn lmcar02_fields2_comes_from_car_block() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(car) = lm24_engine::car::Car::from_install(&root, "LMCAR02") else {
            return;
        };
        let r = crate::simulation::recenter_from_drawing(&root, "LMCAR02", &car).unwrap();
        let b = car.mesh.bounds;
        let c2 = crate::ai_model::lmcar_trio(&root, "LMCAR02", "CAMPOS2", b, r);
        let c3 = crate::ai_model::lmcar_trio(&root, "LMCAR02", "CAMPOS3", b, r);
        assert_eq!(c2, crate::ai_model::interpolated_fields([50, 127, 42], b, r));
        assert_eq!(c3, crate::ai_model::interpolated_fields([50, 128, 40], b, r));
        assert_ne!(c2, [0; 3]);
        eprintln!(
            "LMCAR02 CAMPOS2 = {c2:?}, CAMPOS3 = {c3:?}, box = {b:?}, recenter = {r:?}, model+0x114 = {:?}",
            car.header
        );
    }
}

#[cfg(test)]
mod test_look_to_behind {
    use super::*;

    #[test]
    fn chase_radius_is_the_car_one() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let l = FrameBinding::new(FrameConfig::default(), Weather::default());
        for (name, d4, d6) in [("LMCAR45", -278, 399), ("LMCAR02", -318, 439)] {
            let c = Race::from_world(
                &world,
                &root,
                name,
                1,
                lm24_engine::frontend::RaceDuration::WithoutLimit,
            );
            assert_eq!(c.shadow_box.map(|b| (b[4], b[5])), Some((d4, d6)), "{name}");
            assert_eq!(l.chase_radius(&c, false), 630 - i32::from(d4), "{name}");
            assert_eq!(l.chase_radius(&c, true), 630 + i32::from(d6), "{name}");
        }
    }

    #[test]
    fn look_to_behind_and_original_chase_with_cut() {
        use lm24_engine::input::{Device, InputState, Mapping};
        let root = lm24_core::game_dir::root();
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        assert_eq!(c.shadow_box.map(|b| (b[4], b[5])), Some((-318, 439)));
        c.player.input = InputState::new(Mapping::keyboard());
        let mut l = FrameBinding::new(FrameConfig::default(), Weather::default());
        l.cfg.distance_e = 0.2317;
        let measure = |c: &Race, cam: &FrameCamera| {
            let o = c.player.car.orient;
            let n = [f64::from(o[2]), f64::from(o[8])];
            let nn = (n[0] * n[0] + n[1] * n[1]).sqrt();
            let car = c.player.car.pos.map(|v| v >> 6);
            let d: [f64; 3] = std::array::from_fn(|i| f64::from(cam.camera.pos[i] >> 6) - f64::from(car[i]));
            let horizontal = (d[0] * d[0] + d[2] * d[2]).sqrt();
            let front = (d[0] * n[0] + d[2] * n[1]) / nn / horizontal;
            let view = cam
                .direction
                .map(|v| (f64::from(v[0]) * n[0] + f64::from(v[2]) * n[1]) / nn);
            (front, horizontal, view)
        };
        let cam = l.camera_step(&c);
        let (front, _, view) = measure(&c, &cam);
        assert!(front < -0.95 && view.unwrap() > 0.9, "forwards: {front} {view:?}");
        let mut d = Device::new();
        d.load_key(0xd0);
        c.player.input.device = d;
        assert!(c.player.input.loaded_action(8));
        c.steps += 1;
        let cam = l.camera_step(&c);
        let (front, horizontal, view) = measure(&c, &cam);
        let base = f64::from(l.chase_input(&c).base_pitch) * std::f64::consts::TAU / 4096.0;
        println!("backwards: front {front:.3}, horizontal {horizontal:.0} u, view {view:?}");
        assert!(front > 0.95, "the eye did not go to the front: {front}");
        assert!((horizontal - 1070.0 * base.cos()).abs() < 30.0, "{horizontal}");
        assert!(view.unwrap() < -0.9, "the view does not look back: {view:?}");
        c.player.input.device = Device::new();
        c.steps += 1;
        let cam = l.camera_step(&c);
        let (front, _, view) = measure(&c, &cam);
        assert!(front < -0.95 && view.unwrap() > 0.9, "forwards again: {front} {view:?}");
    }

    #[test]
    fn look_to_behind_puts_camera_front_and_lap_axes() {
        let mut orient = [0i16; 9];
        orient[0] = 4096;
        orient[4] = 4096;
        orient[8] = 4096;
        let mk = |behind| Chase {
            car_pos: [0, 0, 0],
            orient,
            elevation: 0.0,
            behind,
        };
        let (p0, e0) = mk(false).wait(1000.0);
        let (p1, e1) = mk(true).wait(1000.0);
        assert_eq!(p0[2], -p1[2], "front and back are symmetric");
        assert!(p0[2] != 0);
        for k in [0usize, 1, 2, 6, 7, 8] {
            assert_eq!(e1[k], e0[k].wrapping_neg());
        }
        for k in [3usize, 4, 5] {
            assert_eq!(e1[k], e0[k]);
        }
    }
}
