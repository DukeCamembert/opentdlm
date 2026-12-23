//! The per-frame redraw in Bevy.
//!
//! The Bevy scene (`render-bevy::draw`) is built once (the track is baked into meshes by texture);
//! what changes per frame is decided here, from the [`Primitive`]s of `RaceRender` with the current
//! camera and clock: the visibility of the trackside panels, cars and cells, the clear colour and
//! the fog.


use bevy::prelude::*;
use lm24_data::weather_24h::SkyPalette;
use lm24_engine::render::Scene;
use lm24_engine::world::Track;
use lm24_render_bevy::{TrackCell, SkyScale, SkyBackground, EdgePanel};

use crate::race_drawing::Rain;
use crate::frame::{Camera, ClockOutput};
use crate::drawing_binding::{
    basic_state, car_visible, Environment, DrawingConfig, TrackData,
    DrawingBinding, ObjectStep, Primitive, LOD_OMISSO,
};
use crate::frame_link::{FrameConfig, FrameBinding};
use crate::DrawnCarOf;

/// What one frame of the drawing produced (for the log, the tests and Bevy).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameSummary {
    /// `0x6fd860` after the frame.
    pub frame: i64,
    pub primitives: usize,
    /// Cells that `DrawTrackTiles` drew in this frame.
    pub cells: usize,
    /// Indices (in the stream) of the cells drawn in this frame; `None` before the 1st frame.
    pub visible_cells: Option<std::collections::HashSet<usize>>,
    /// There was an `Objects` pass (the trackside panels are drawn).
    pub visible_panels: bool,
    /// Cars (indices of the `Scene`) with a model drawn.
    pub visible_cars: Vec<usize>,
    /// Objects of the visible list that went through `SetupObjectRender`.
    pub objects_with_setup: usize,
    /// The cars (`Scene` indices) whose object did `SetupObjectRender` this frame (the body light):
    /// the object loop of `RaceRender` (`0x458b66..0x458ca6`) only calls it with the `+0x44` stamp
    /// older than `0x6fe17c` (the clock light changed) or, at LOD 0, on the camera car and 1 frame
    /// in 4 on the others ([`crate::race_drawing::draw_objects`]).
    pub light_cars: Vec<usize>,
    /// The cars whose object recomputed the glow (`IRenderer_CalculateSpecularReflections`, only at
    /// LOD 0, on the camera car and 1 frame in 4 on the others).
    pub glow_cars: Vec<usize>,
    pub streak_rain: usize,
    pub splash_rain: usize,
    pub effects: usize,
    pub environment: Option<Environment>,
}

/// The state of the redraw: the drawing adapter, the frame one (clock/camera/weather) and the built
/// `Scene`.
#[derive(Resource)]
pub struct FrameDrawing {
    /// The demo camera (`FUN_00402850`, type 8) and its last output.
    pub demo: crate::demo_camera::DemoCameraState,
    pub demo_output: Option<crate::demo_camera::DemoCameraOutput>,
    /// The cars that `RaceRender` does not draw in this frame (`FUN_004135f0`; `0` = the player,
    /// `k` = opponent `k − 1`).
    pub hidden_cars: Vec<usize>,
    /// The opponents left out of the visible list `0x6fd44c` of this frame (mesh box off screen).
    pub outside_view: Vec<usize>,
    /// The visible list `0x6fd44c` of this frame (the cars `PrepareObjectModel` added, in the order
    /// of the table `DAT_004bd410`; `0` = the player, `k` = opponent `k − 1`): each one's position
    /// is the `i` of the 1-in-4 of the object loop. `None` = no race frame (tests, the name screen)
    /// or with the debug camera: every `Scene` car stays.
    pub visible_list: Option<Vec<usize>>,
    /// The debug camera (`LM24_CAM_FREE`, the pack) is on: the view is not the frame's and nothing
    /// is cut.
    pub view_without_cut: bool,
    /// The camera car (`DAT_004bc634`; `0` = the player, `k` = opponent `k − 1`): `RaceFrame` sets
    /// `0x6fd778 = *(DAT_004bc634 + 0x554)` before each `RaceRender` (`0x451467..0x451472`,
    /// `0x451a6d..0x451a78`), and the object loop (`0x458bc0`, `0x458c8d`, `FUN_00459550`
    /// `0x459860`) and the particle step compare against it.
    pub camera_car: usize,
    pub link: DrawingBinding,
    pub frame_link: FrameBinding,
    pub scene: Scene,
    pub regions: Vec<Vec<[i32; 4]>>,
    /// `0x6fd860`.
    pub frame: i64,
    pub last: FrameSummary,
    /// `true` only after [`FrameDrawing::with_palette`]: without a palette the clock does not know
    /// the `.coN` colours.
    pub clock_environment: bool,
    /// The last output of the clock (`0x4669e0`) of `RaceFrame`; the drawing reuses it while
    /// paused.
    pub clock: Option<ClockOutput>,
    /// The last camera computed by `RaceFrame` (physics unit).
    pub camera: Option<crate::frame_link::FrameCamera>,
    /// The particles ready to draw, per car (0 = player).
    pub smoke: Vec<Vec<lm24_engine::particles::Drawing>>,
    /// The headlights per car: pose (Q6), orientation (Q12) and intensity (200/0).
    pub headlights: Vec<HeadlightToDraw>,
    /// The lights (`GLARE` of the `.ls`) of the car model.
    pub lights: Vec<crate::car_lights::CarLight>,
    /// The lights of each opponent (car `k + 1`), from its own model; `None` = no pieces (the
    /// player's mesh and lights).
    pub ai_lights: Vec<Option<Vec<crate::car_lights::CarLight>>>,
    /// The collision sparks (`FUN_004031c0`): one line per live spark, in u.
    pub sparks: Vec<lm24_engine::sparks::SparkLine>,
    /// The camera cut in this frame (`DAT_006fd414`, before `RaceRender` clears it).
    pub cut_in_this_frame: bool,
    /// The boxes of regions 14 and 15 of the `.trk` (`[x0, x1, z0, z1]`, u): it does not rain under
    /// them.
    pub covered: Vec<[i32; 4]>,
    /// The centre of the rain (`0x70626c`/`0x706274`, u) when it is not the eye (in the tunnels,
    /// `FUN_004129f0`).
    pub rain_center: Option<[i32; 2]>,
    /// The sun glare on the image (`0x6c9b70`), advanced once per game frame.
    pub dazzle: crate::sun::Dazzle,
    /// The LOD of each car (`model+0xe0`; `0` = the player, `k` = opponent `k − 1`): starts at 0
    /// (the model object is born zeroed) and `PrepareObjectModel` changes it on the cars of the
    /// visible list ([`crate::object_visibility::lod_level`]). See [`Self::lod_level`].
    pub lod_levels: Vec<u32>,
    /// The Car Detail thresholds of screen 8 (`lm24_engine::car::thresholds_for_detail`); `None` =
    /// Max (improvement): the cars always stay at LOD 0.
    pub lod_thresholds: Option<[f32; 3]>,
    /// How many drawings have run (`execute_with`): whoever reads the [`FrameSummary`] knows if it
    /// belongs to this Bevy frame.
    pub drawings: u64,
}

/// A headlight of a car: what the drawing needs from `VisualCar`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct HeadlightToDraw {
    pub on: bool,
    /// `car[+0x554]+0x100`: 200 on / 0 off.
    pub intensity: i32,
    pub pos: [i32; 3],
    pub orient: [i16; 9],
    /// `+0x2654`: the smoothed value (`CarState::smooth_value`) that turns on the rear light.
    pub brake: i32,
    /// `car+0x5b4`: the model number; `0x1f..=0x3b` = yellow headlight (`FUN_004044c0`).
    pub number_5b4: i32,
    /// `car[+0x554]+0x1fc..+0x228`: the 12 damage values that turn off headlights and rear lights.
    pub body_damage: [i32; 12],
    /// `DAT_006eac28 != 0 && DAT_006eae10 != 0`: only then does damage turn off the lights.
    pub damage_on: bool,
    /// `(car+0x21bc, car+0x21c0)`: the variant and the counter of the exhaust flame (light types
    /// 2/3/4).
    pub flame: Option<(i32, i32)>,
    /// The car is outside the visible list ([`FrameDrawing::hidden_cars`]): `FUN_004044c0` does not
    /// run for it.
    pub hidden: bool,
}

impl FrameDrawing {
    /// Writes [`Self::hidden_cars`] and the mark on their lights.
    pub fn hide_cars(&mut self, cars: Vec<usize>) {
        for (i, f) in self.headlights.iter_mut().enumerate() {
            f.hidden = cars.contains(&i) || self.outside_view.contains(&i);
        }
        self.hidden_cars = cars;
    }

    /// Car `n` (`0` = the player) is in [`Self::hidden_cars`].
    /// The lights of car `n` (`0` = the player, `k + 1` = opponent `k`).
    pub fn car_lights(&self, n: usize) -> &[crate::car_lights::CarLight] {
        match n.checked_sub(1).and_then(|k| self.ai_lights.get(k)) {
            Some(Some(l)) => l,
            _ => &self.lights,
        }
    }

    pub fn this_hidden(&self, n: usize) -> bool {
        self.hidden_cars.contains(&n)
    }

    /// Car `n` is not drawn in this frame: hidden or outside the visible list.
    pub fn not_if_draws(&self, n: usize) -> bool {
        self.this_hidden(n) || self.outside_view.contains(&n)
    }

    /// Connects the visual state of the cars to the drawing: list of particles and headlights per
    /// car. The step through the particle entries comes from the car LOD ([`Self::lod_level`]):
    /// `+0xe0 + 2`, plus 1 off the camera car, and with 5 the car draws no particles
    /// (`FUN_004062d0` `0x4063be..0x4063de`; `lm24_data::race_drawing::effect_step`). The camera car
    /// is [`Self::camera_car`].
    pub fn turn_on_cars(
        &mut self,
        cars: &[Option<crate::branches::VisualCar>],
        smoke: &crate::race::RaceSmoke,
        day_factor: f32,
    ) {
        let clock = self.frame as i32;
        self.sparks = smoke.sparks.lines();
        let levels = &self.lod_levels;
        self.smoke = cars
            .iter()
            .enumerate()
            .map(|(n, c)| {
                let level = levels.get(n).copied().unwrap_or(0) as i32;
                let step = lm24_data::race_drawing::effect_step(level, n == self.camera_car);
                match (c.as_ref(), step) {
                    (Some(c), Some(step)) => lm24_engine::particles::drawings(
                        &c.smoke,
                        &smoke.clouds,
                        &smoke.spray,
                        step,
                        clock,
                        day_factor,
                    ),
                    _ => Vec::new(),
                }
            })
            .collect();
        self.headlights = cars
            .iter()
            .map(|c| {
                c.as_ref()
                    .map_or_else(HeadlightToDraw::default, |c| HeadlightToDraw {
                        on: c.headlight_on,
                        intensity: c.intensity_headlight,
                        pos: c.pos,
                        orient: c.orient,
                        brake: c.soft_brake,
                        number_5b4: c.number_5b4,
                        body_damage: c.body_damage,
                        damage_on: c.damage_on,
                        flame: None,
                        hidden: false,
                    })
            })
            .collect();
    }

    pub fn new(scene: Scene, track: &Track) -> Self {
        Self::with_data(scene, TrackData::from_track(track, LOD_OMISSO))
    }

    pub fn with_data(scene: Scene, data: TrackData) -> Self {
        let mut link = DrawingBinding::new(DrawingConfig::default(), data);
        link.fill_cars(car_visible(&scene));
        Self {
            demo: Default::default(),
            demo_output: None,
            hidden_cars: Vec::new(),
            outside_view: Vec::new(),
            visible_list: None,
            view_without_cut: false,
            camera_car: 0,
            link,
            frame_link: {
                // The weather the previous race left (the original's globals are not reset).
                let mut f = FrameBinding::new(FrameConfig::default(), Default::default());
                f.previous_weather = crate::program_weather::kept();
                f
            },
            scene,
            regions: Vec::new(),
            frame: 0,
            last: FrameSummary::default(),
            clock_environment: false,
            clock: None,
            camera: None,
            smoke: Vec::new(),
            headlights: Vec::new(),
            lights: Vec::new(),
            ai_lights: Vec::new(),
            sparks: Vec::new(),
            cut_in_this_frame: false,
            covered: Vec::new(),
            rain_center: None,
            dazzle: Default::default(),
            lod_levels: Vec::new(),
            lod_thresholds: Some(lm24_engine::car::LOD_THRESHOLDS),
            drawings: 0,
        }
    }

    /// The LOD of car `n` (`0` = the player): `0` = the finest mesh, with shadow and glow.
    pub fn lod_level(&self, n: usize) -> u32 {
        self.lod_levels.get(n).copied().unwrap_or(0)
    }

    /// Stores the LOD levels (one per car) and puts them in the `model+0xe0` of the visible list
    /// (the object loop of `RaceRender` reads it for the shadow, the overlay and the sprites).
    pub fn set_lod_levels(&mut self, levels: Vec<u32>) {
        for (o, car) in self.link.visible.iter_mut().zip(&self.link.object_car) {
            o.model_e0 = car.and_then(|c| levels.get(c)).copied().unwrap_or(0);
        }
        self.lod_levels = levels;
    }

    /// The colour and distance of the fog of this frame ([`crate::branch_binding::frame_fog`]).
    pub fn frame_fog(&self) -> Option<([u8; 3], f32)> {
        let factor = self.clock.as_ref().map_or(1.0, |r| r.factor as f32);
        crate::branch_binding::frame_fog(&self.frame_link, factor)
    }

    /// Connects the `.coN` bases to the clock and starts applying the ambient of the clock.
    pub fn with_palette(&mut self, pal: &SkyPalette) {
        self.frame_link.with_palette(pal);
        self.clock_environment = true;
    }

    /// `0x6fd90a/0c/0e`: the direction of the clock light, which follows the time of day.
    pub fn sun_direction(&self) -> [i16; 3] {
        self.clock.as_ref().map_or([0; 3], |r| r.sun)
    }

    /// The cap of the glare (`0x6fe218`) and whether the weather has a sun (`0x6fd7d4`).
    pub fn sun_time(&self) -> (i32, bool) {
        crate::program_weather::sun_time(&self.frame_link)
    }

    /// One frame with the given camera and clock (pure: touches neither Bevy nor `Race`).
    pub fn execute_with(&mut self, cam: Camera, rel: &ClockOutput, rain: Option<Rain>) {
        self.link.rain = rain.map(|mut c| {
            let eye = [cam.pos[0], cam.pos[2]];
            // The 3rd row of the axes points from the target to the camera: the front is its
            // opposite.
            let front = [cam.axes[6], cam.axes[8]].map(|v| -f32::from(v) / 4096.0);
            c.box_ = crate::race_drawing::rain_box(
                self.rain_center.unwrap_or(eye),
                front,
                c.density,
            );
            c.camera_inside = self
                .covered
                .iter()
                .any(|q| eye[0] >= q[0] && eye[0] <= q[1] && eye[1] >= q[2] && eye[1] <= q[3]);
            c.camera_moved = self.frame_link.cut_6fd414;
            c.covered.clone_from(&self.covered);
            c
        });
        let (cap, _) = self.sun_time();
        self.dazzle.run_step(self.frame_link.level_6fd8e8, cap, self.frame_link.cut_6fd414);
        let regions = std::mem::take(&mut self.regions);
        {
            let mut e = basic_state(&cam, rel, &regions);
            // `0x458548`: the cut (`0x6fd414`) clears the glare; `RaceRender` clears the cut at the
            // end.
            e.camera_changed = self.frame_link.cut_6fd414;
            e.base_light[0] = self.dazzle.level;
            self.cut_in_this_frame = e.camera_changed;
            e.frame = self.frame;
            e.fog = crate::branch_binding::has_fog(&self.frame_link);
            e.pause = self.link.rain.as_ref().is_some_and(|c| c.pause);
            e.environment_sound = self.link.rain.is_some();
            e.kind_3_sound = self
                .link
                .rain
                .as_ref()
                .map(|c| c.storm)
                .unwrap_or(false);
            // The game's `RandModulo` for the flashes of `DrawTrackTile`.
            self.link.game_rng = Some(self.frame_link.rng);
            // `0x6fe17c`: the `0x6fd860` of the last recomputation of the clock colours
            // (`0x466d5d`/`0x466d88`).
            self.link.frame_light = self.frame_link.clock.last_frame;
            if let Some(list) = &self.visible_list {
                // The `PrepareObjectModel` list of this frame, in its order; the `model+0xe0` of
                // each object is the car's LOD.
                self.link.order_the_list(list);
                for (o, car) in self.link.visible.iter_mut().zip(&self.link.object_car) {
                    o.model_e0 = car.and_then(|c| self.lod_levels.get(c)).copied().unwrap_or(0);
                }
                self.link.outside_list.clear();
            } else {
                // Without the frame's list: every car stays, except those that do not enter (the
                // player is always lit, as in `car_light::relight_cars`).
                self.link.outside_list = self
                    .outside_view
                    .iter()
                    .chain(&self.hidden_cars)
                    .copied()
                    .filter(|&k| k != 0)
                    .collect();
            }
            // `obj == 0x6fd778`: the object of this frame's camera car.
            for (o, car) in self.link.visible.iter_mut().zip(&self.link.object_car) {
                o.is_camera = *car == Some(self.camera_car);
            }
            self.frame = self.link.frame(&mut e);
            if let Some(g) = self.link.game_rng.take() {
                self.frame_link.rng = g;
            }
            self.frame_link.cut_6fd414 = e.camera_changed;
        }
        self.regions = regions;
        self.last = self.summary();
        self.drawings += 1;
    }

    /// The drawing with the camera and clock already computed (`RaceFrame` calls both).
    pub fn draw_with(&mut self, mut cam: Camera, clock: &ClockOutput, pause: bool) {
        // The camera is in the physics unit (Q6, `E x 64 x 4096`); the grid and the drawing use u.
        cam.pos = cam.pos.map(|v| v >> 6);
        let current = self.link.rain.take();
        // `0x706268`, `0x706260`, `0x6eae14` and `0x6eae00 == 3`, from the `.coN` code or the
        // weather list.
        let e = crate::branch_binding::frame_inputs(&self.frame_link);
        let class =
            crate::branch_binding::severity_weather(&self.frame_link, self.rain_class()).0;
        let rain = (e.v706268 != 0).then(|| {
            let mut ch = current.unwrap_or_default();
            ch.on = true;
            ch.density = e.v706260;
            ch.class = class;
            ch.storm = crate::branch_binding::has_storm(&self.frame_link);
            ch.pause = pause;
            ch
        });
        let before = self.frame;
        self.execute_with(cam, clock, rain);
        // `0x6fd860` only goes up when not paused (`frame::draw`: `!pause && !stopped`).
        if pause {
            self.frame = before;
            self.last.frame = before;
        }
    }

    /// `DAT_006eae14`: the rain intensity class of the current condition, by the thresholds of
    /// `FUN_0048f5c0`.
    pub fn rain_class(&self) -> u8 {
        // Before the 1st change, `+0x20e60` of the frontend.
        if let Some(c) = self.frame_link.cfg.rain_6eae14 {
            return c;
        }
        self.frame_link
            .weather
            .conditions
            .get(self.frame_link.weather.current)
            .map_or(3, |k| {
                lm24_data::race_drawing::intensity_class(k.density.max(0) as u32)
            })
    }

    fn summary(&self) -> FrameSummary {
        let s = &self.link.output;
        let count = |f: &dyn Fn(&Primitive) -> bool| s.iter().filter(|p| f(p)).count();
        let with_model: std::collections::HashSet<usize> = s
            .iter()
            .filter_map(|p| match p {
                Primitive::FaceModel { car, .. } => *car,
                _ => None,
            })
            .collect();
        let mut cars = crate::drawing_binding::scene_cars(&self.scene);
        cars.retain(|c| with_model.contains(c));
        FrameSummary {
            frame: self.frame,
            primitives: s.len(),
            cells: count(&|p| matches!(p, Primitive::CellTrack { .. })),
            visible_cells: Some(
                s.iter()
                    .filter_map(|p| match p {
                        Primitive::CellTrack { x, z } => self
                            .link
                            .data_track
                            .stream_index
                            .get(x * crate::race_drawing::COLUMN_STEP + z)
                            .copied()
                            .flatten(),
                        _ => None,
                    })
                    .collect(),
            ),
            visible_panels: s.iter().any(|p| matches!(p, Primitive::Objects { .. })),
            visible_cars: cars,
            objects_with_setup: count(&|p| {
                matches!(
                    p,
                    Primitive::StepObject {
                        this_step: ObjectStep::Setup,
                        ..
                    }
                )
            }),
            light_cars: self.link.cars_with_step(ObjectStep::Setup),
            glow_cars: self.link.cars_in_glow_cadence(),
            streak_rain: count(&|p| matches!(p, Primitive::StreakRain { .. })),
            splash_rain: count(&|p| matches!(p, Primitive::SplashRain { .. })),
            effects: count(&|p| matches!(p, Primitive::QuadEffect { .. })),
            environment: self.clock_environment.then(|| self.link.environment()),
        }
    }
}

/// Applies the frame summary to Bevy: visibility of panels and cars, `ClearColor`.
pub fn apply_summary(
    drawing: Option<Res<FrameDrawing>>,
    clear: Option<ResMut<ClearColor>>,
    mut panels: Query<&mut Visibility, (With<EdgePanel>, Without<DrawnCarOf>)>,
    mut cars: Query<
        (&DrawnCarOf, Option<&lm24_render_bevy::BodyStrip>, &mut Visibility),
        Without<EdgePanel>,
    >,
    mut cells: Query<
        (&TrackCell, &mut Visibility),
        (Without<EdgePanel>, Without<DrawnCarOf>),
    >,
    sky: Query<(&MeshMaterial3d<StandardMaterial>, Has<SkyBackground>), With<SkyScale>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut previous_count: Local<Option<(usize, usize, usize)>>,
) {
    let _stopwatch = crate::fps_counter::stopwatch(crate::fps_counter::Part::Visibility);
    let Some(d) = drawing else {
        return;
    };
    let r = &d.last;
    crate::fps_counter::cells_in_view(r.visible_cells.as_ref().map_or(0, |v| v.len()));
    // Instrument (the race without cars after qualifying): says when the number of cars with a
    // model in the scene, of car entities or of hidden cars changes.
    let now = (r.visible_cars.len(), cars.iter().count(), d.hidden_cars.len());
    if *previous_count != Some(now) {
        println!(
            "drawing: {} cars with a model in the scene, {} car entities, {} hidden (frame {})",
            now.0, now.1, now.2, d.frame
        );
        *previous_count = Some(now);
    }
    // `DrawSky`: the bands multiplied by the clear colour (`0x6fd95f`), the background by
    // `0x6fd95c`.
    if let (Some(a), Some(mut materials)) = (r.environment, materials) {
        for (m, background) in &sky {
            let c = if background { a.sky } else { a.clear };
            let color = lm24_render_bevy::raw_color::rgb(
                c.r as f32 / 255.0,
                c.g as f32 / 255.0,
                c.b as f32 / 255.0,
            );
            if materials.get(&m.0).is_some_and(|x| x.base_color != color) {
                if let Some(mut x) = materials.get_mut(&m.0) {
                    x.base_color = color;
                }
            }
        }
    }
    let v = if r.visible_panels {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut x in &mut panels {
        x.set_if_neq(v);
    }
    if let Some(vis) = &r.visible_cells {
        for (c, mut x) in &mut cells {
            x.set_if_neq(if vis.contains(&c.0) {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
    for (from, strip, mut x) in &mut cars {
        // Of the 4 body meshes, only the one of the car's LOD strip (`DrawModelMeshDirect`
        // `0x449a70`).
        let in_strip = strip.is_none_or(|f| f.0 == d.lod_level(from.0));
        x.set_if_neq(if in_strip && r.visible_cars.contains(&from.0) && !d.not_if_draws(from.0) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    if let (Some(a), Some(mut c)) = (r.environment, clear) {
        // The clear colour stays in the normal form (Bevy encodes it; `raw_color`).
        c.0 = Color::srgb(
            a.clear.r as f32 / 255.0,
            a.clear.g as f32 / 255.0,
            a.clear.b as f32 / 255.0,
        );
    }
}

/// Whether the image of this Bevy update can differ from the previous one.
///
/// The original runs `RaceFrame` (step + drawing) once per frame; here the clock of the `Race`
/// takes steps at 30 Hz and Bevy draws more often. Between two steps the game state does not
/// change, and the drawing systems that only read that state and the camera would write the same.
/// `true` when there was a step, when the race started or ended (no `Race` or no `FrameDrawing`, so
/// the systems clean up) and when the field of view or the aspect ratio of the camera changed (the
/// window changed size).
#[derive(Resource, Default)]
pub struct NewImage(pub bool);

/// Writes the [`NewImage`] of this update, right after the frame system.
pub fn mark_the_new_image(
    race: Option<Res<crate::Race>>,
    drawing: Option<Res<FrameDrawing>>,
    projections: Query<&Projection, lm24_render_bevy::MainCamera>,
    mut new: ResMut<NewImage>,
    mut before: Local<(Option<u64>, Vec<[f32; 2]>)>,
) {
    let steps = race.as_deref().map(|r| r.0.clock.total_steps());
    // The value and not `Changed`: Bevy rewrites the projection when the camera target changes.
    let views: Vec<[f32; 2]> = projections
        .iter()
        .map(|p| match p {
            Projection::Perspective(p) => [p.fov, p.aspect_ratio],
            _ => [0.0; 2],
        })
        .collect();
    new.0 = steps.is_none()
        || drawing.is_none()
        || race.is_some_and(|r| r.is_added())
        || steps != before.0
        || views != before.1;
    *before = (steps, views);
}

/// The run condition of the drawing systems that only change with the step (see [`NewImage`]).
pub fn new_image(new: Res<NewImage>) -> bool {
    new.0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use lm24_engine::render::{
        Drawable, Phase, TextureSource, Geometry, Mode, Pass, IdRule, ResolvedTexture,
    };

    fn d(phase: Phase, geometry: Geometry) -> Drawable {
        Drawable {
            phase,
            pass: Pass::Base,
            geometry,
            material: ResolvedTexture::failed(TextureSource::Track, IdRule::Face),
            second_texture: None,
            mode: Mode::Opaque,
            billboard: false,
            color: [255; 3],
            transform: None,
        }
    }

    pub(crate) fn test_scene() -> Scene {
        let mut ds = vec![d(Phase::Objects, Geometry::Panel { index: 0 })];
        for c in 0..2 {
            ds.push(d(
                Phase::Objects,
                Geometry::CarBody {
                    car: c,
                    faces: vec![0, 1],
                    colors: None,
                },
            ));
        }
        Scene {
            sky: None,
            clear: None,
            fog: None,
            darkness: 0,
            drawables: ds,
            cell_colors: Vec::new(),
        }
    }

    fn cam() -> Camera {
        Camera {
            pos: [8192, 0, 8192],
            axes: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
            ..Default::default()
        }
    }

    /// Each car has its model's lights (`car+0x1fe8`); an opponent without pieces keeps the
    /// player's (it is drawn with that mesh) and a model without `GLARE` has none.
    #[test]
    fn the_lights_are_each_car_models() {
        use crate::car_lights::CarLight;
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let light = |x| CarLight { kind: 1, pos: [x, 0, 0], size: 1 };
        f.lights = vec![light(1)];
        f.ai_lights = vec![Some(vec![light(2), light(3)]), None, Some(Vec::new())];
        assert_eq!(f.car_lights(0), &[light(1)]);
        assert_eq!(f.car_lights(1), &[light(2), light(3)]);
        assert_eq!(f.car_lights(2), &[light(1)]);
        assert!(f.car_lights(3).is_empty());
        assert_eq!(f.car_lights(9), &[light(1)]);
    }

    #[test]
    fn smoke_per_car_and_headlights_arrive_to_drawing() {
        use crate::branches::VisualCar;
        use lm24_data::race_drawing::SMOKE_KIND;
        use lm24_engine::particles::{Effect, EffectList};
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let mut smoke = crate::race::RaceSmoke::new(2);
        let mut list = EffectList::new();
        list.effects[3] = Effect {
            kind: SMOKE_KIND,
            life: 10,
            counter: 2,
            ..Effect::free()
        };
        smoke.lists[1] = list;
        let c0 = VisualCar {
            headlight_on: true,
            intensity_headlight: 200,
            ..Default::default()
        };
        let c1 = VisualCar {
            smoke: list,
            ..Default::default()
        };
        f.turn_on_cars(&[Some(c0), Some(c1), None], &smoke, 1.0);
        assert_eq!(f.smoke.len(), 3);
        assert!(f.smoke[0].is_empty());
        assert_eq!(f.smoke[1].len(), 1);
        assert_eq!(f.smoke[1][0].kind, SMOKE_KIND);
        assert!(f.smoke[2].is_empty());
        assert!(f.headlights[0].on && f.headlights[0].intensity == 200);
        assert!(!f.headlights[1].on && f.headlights[1].intensity == 0);
    }

    /// `obj == 0x6fd778`: the camera object in the list is the one of the frame's camera car (in
    /// the demo it can be an opponent), not always the player's.
    #[test]
    fn the_camera_object_is_the_camera_car_one() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        f.visible_list = Some(vec![0, 1]);
        f.camera_car = 1;
        f.execute_with(cam(), &ClockOutput::default(), None);
        let camera: Vec<_> = f.link.visible.iter().map(|o| o.is_camera).collect();
        assert_eq!(f.link.object_car, vec![Some(0), Some(1)]);
        assert_eq!(camera, vec![false, true]);
        f.camera_car = 0;
        f.execute_with(cam(), &ClockOutput::default(), None);
        let camera: Vec<_> = f.link.visible.iter().map(|o| o.is_camera).collect();
        assert_eq!(camera, vec![true, false]);
    }

    #[test]
    fn int05_frame_with_rain_effects_is_models() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let rain = Rain {
            on: true,
            density: 300,
            ..Default::default()
        };
        f.execute_with(cam(), &ClockOutput::default(), Some(rain));
        let r = &f.last;
        assert!(r.visible_panels);
        assert_eq!(r.visible_cars, vec![0, 1]);
        assert!(r.objects_with_setup >= 2, "{r:?}");
        assert!(r.streak_rain > 0, "{r:?}");
        assert_eq!(r.effects, 0);
        assert_eq!(r.frame, 1);
    }

    #[test]
    fn rain_and_fog_comes_from_code_or_from_list() {
        let rel = ClockOutput::default();
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let draw = |f: &mut FrameDrawing| {
            let mut c = cam();
            c.pos = c.pos.map(|v| v << 6);
            f.draw_with(c, &rel, false);
        };
        f.frame_link.code_co = Some(1);
        draw(&mut f);
        assert!(f.link.rain.is_none() && f.frame_fog().is_none());
        f.frame_link.code_co = Some(0x1b);
        draw(&mut f);
        let c = f.link.rain.as_ref().unwrap();
        assert_eq!((c.density, c.class, c.storm), (200, 0, true));
        assert!(f.last.streak_rain > 0);
        f.covered = vec![[-1_000_000, 1_000_000, -1_000_000, 1_000_000]];
        draw(&mut f);
        assert_eq!(f.last.streak_rain, 0);
        f.covered.clear();
        f.frame_link.code_co = Some(0x0c);
        draw(&mut f);
        assert!(f.link.rain.is_none());
        assert_eq!(f.frame_fog(), Some(([200, 200, 210], 0.15)));

        let cond = |rain, color: u8, density| crate::frame::Condition {
            rain,
            fog: rain,
            lightning: false,
            distance: 0.5,
            color: [color; 3],
            density,
        };
        f.frame_link.with_session_clock(5, 0xc4e0, 30);
        f.frame_link.weather.conditions = vec![cond(false, 0, 1200), cond(true, 128, 250)];
        f.frame_link.weather.weights = vec![vec![50, 50]; 2];
        (f.frame_link.weather.current, f.frame_link.weather.next) = (1, Some(1));
        f.frame_link.weather.initial_color = [128; 3];
        f.frame_link.weather_step(0xc4e0 + 10);
        draw(&mut f);
        assert_eq!(f.link.rain.as_ref().map(|c| (c.density, c.class)), Some((250, 1)));
        let lr = crate::branch_binding::frame_fog;
        assert_eq!(lr(&f.frame_link, 1.0), Some(([128; 3], 0.5)));
        assert_eq!(lr(&f.frame_link, 0.0), Some(([16; 3], 0.5)));
        f.frame_link.weather.current = 0;
        draw(&mut f);
        assert!(f.link.rain.is_none() && f.frame_fog().is_none());
    }

    #[test]
    fn cut_6fd414_holds_in_a_drawing_and_race_render_clears() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        assert!(f.frame_link.cut_6fd414);
        f.execute_with(cam(), &ClockOutput::default(), None);
        assert!(!f.frame_link.cut_6fd414);
        f.frame_link.cut_6fd414 = true;
        f.execute_with(cam(), &ClockOutput::default(), None);
        assert!(!f.frame_link.cut_6fd414);
        f.execute_with(cam(), &ClockOutput::default(), None);
        assert!(!f.frame_link.cut_6fd414);
    }

    #[test]
    fn int05_without_rain_has_no_primitives_its() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        f.execute_with(cam(), &ClockOutput::default(), None);
        let r = &f.last;
        assert_eq!((r.streak_rain, r.splash_rain), (0, 0));
    }

    #[test]
    fn int05_visible_list_has_cap_32() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let n = f
            .link
            .fill_cars((0..40).map(|_| (None, crate::branches::VisibleObject {
                common_class: true,
                ..Default::default()
            })));
        assert_eq!(n, 32);
        let n = f
            .link
            .fill_cars((0..3).map(|i| (None, crate::branches::VisibleObject {
                common_class: i != 1,
                ..Default::default()
            })));
        assert_eq!(n, 2);
    }

    /// The image is only new when the race took a step (or started, or ended).
    #[test]
    fn the_image_is_only_new_with_a_race_step() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<NewImage>()
            .insert_resource(FrameDrawing::with_data(test_scene(), TrackData::default()))
            .insert_resource(crate::Race(crate::simulation_binding::tests::race(1)))
            .add_systems(Update, mark_the_new_image);
        let new = |app: &mut App| {
            app.update();
            app.world().resource::<NewImage>().0
        };
        assert!(new(&mut app), "the race just arrived");
        assert!(!new(&mut app), "no step");
        app.world_mut().resource_mut::<crate::Race>().0.clock.advance(1.0 / 29.0);
        assert!(new(&mut app), "with a step");
        assert!(!new(&mut app), "no step");
        app.world_mut().remove_resource::<crate::Race>();
        assert!(new(&mut app), "no race: the systems clean up");
    }

    /// The LOD of each car picks the body mesh that is shown (one per strip) and goes to the
    /// `model+0xe0` of the visible list; pieces without a strip (wheels, glow) do not depend on it.
    #[test]
    fn the_car_lod_shows_only_the_mesh_of_its_strip() {
        use lm24_render_bevy::BodyStrip;
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        f.execute_with(cam(), &ClockOutput::default(), None);
        assert_eq!(f.lod_level(0), 0, "the model object is born zeroed");
        f.set_lod_levels(vec![2, 0]);
        assert_eq!(f.link.visible[0].model_e0, 2);
        assert_eq!(f.lod_level(1), 0);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(f)
            .add_systems(Update, apply_summary);
        let strips: Vec<Entity> = (0..4)
            .map(|k| {
                app.world_mut()
                    .spawn((DrawnCarOf(0), BodyStrip(k), Visibility::Hidden))
                    .id()
            })
            .collect();
        let wheel = app
            .world_mut()
            .spawn((DrawnCarOf(0), Visibility::Hidden))
            .id();
        app.update();
        let w = app.world();
        let vis = |e| w.get::<Visibility>(e).copied();
        assert_eq!(
            strips.iter().map(|&e| vis(e)).collect::<Vec<_>>(),
            [
                Some(Visibility::Hidden),
                Some(Visibility::Hidden),
                Some(Visibility::Inherited),
                Some(Visibility::Hidden)
            ]
        );
        assert_eq!(vis(wheel), Some(Visibility::Inherited));
    }

    #[test]
    fn int05_app_without_window_applies_summary_entities() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        let only_first: Vec<_> = car_visible(&f.scene).into_iter().take(1).collect();
        f.link.fill_cars(only_first);
        f.clock_environment = true;
        f.execute_with(
            cam(),
            &ClockOutput {
                clear: [10, 20, 30],
                ..Default::default()
            },
            None,
        );
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ClearColor(Color::BLACK))
            .insert_resource(f)
            .init_resource::<Assets<StandardMaterial>>()
            .add_systems(Update, apply_summary);
        let white = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default());
        app.world_mut().spawn((
            MeshMaterial3d(white.clone()),
            SkyScale { k: 1.0, d: 0 },
        ));
        let panel = app
            .world_mut()
            .spawn((EdgePanel, Visibility::Hidden))
            .id();
        let c0 = app
            .world_mut()
            .spawn((DrawnCarOf(0), Visibility::Hidden))
            .id();
        let c1 = app
            .world_mut()
            .spawn((DrawnCarOf(1), Visibility::Inherited))
            .id();
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Visibility>(panel), Some(&Visibility::Inherited));
        assert_eq!(w.get::<Visibility>(c0), Some(&Visibility::Inherited));
        assert_eq!(w.get::<Visibility>(c1), Some(&Visibility::Hidden));
        app.world_mut().resource_mut::<FrameDrawing>().hide_cars(vec![0]);
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Visibility>(c0), Some(&Visibility::Hidden));
        assert_eq!(
            w.resource::<ClearColor>().0,
            Color::srgb(10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0)
        );
        assert_eq!(
            w.resource::<Assets<StandardMaterial>>().get(&white).unwrap().base_color,
            lm24_render_bevy::raw_color::rgb(10.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0)
        );
    }

    #[test]
    fn cell_int05_crop_arrives_entities() {
        let mut f = FrameDrawing::with_data(test_scene(), TrackData::default());
        f.last.visible_cells = Some([3usize, 5].into_iter().collect());
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(ClearColor(Color::BLACK))
            .insert_resource(f)
            .add_systems(Update, apply_summary);
        let mut ids = Vec::new();
        for i in [3usize, 4, 5] {
            ids.push(
                app.world_mut()
                    .spawn((TrackCell(i), Visibility::Inherited))
                    .id(),
            );
        }
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Visibility>(ids[0]), Some(&Visibility::Inherited));
        assert_eq!(w.get::<Visibility>(ids[1]), Some(&Visibility::Hidden));
        assert_eq!(w.get::<Visibility>(ids[2]), Some(&Visibility::Inherited));
    }
}
