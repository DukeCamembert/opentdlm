//! Connects the drawing (`RaceRender`) to the engine's renderer and to Bevy.
//!
//! Each frame accumulates an ordered list of [`Primitive`]s (what the original would submit to
//! `g_dwGfx*`); nothing is emitted directly. The conversion to the `Scene` of `lm24-engine::render`
//! covers the environment (sky, clear, darkness) and filters the cells and cars.


use crate::race_drawing::{
    draw_detailed_cell, draw_sky_box, draw_grid, draw_transparencies,
    sky_matrix, frustum_quad, SkyBox, DrawingCamera, Cell, DetailedCell,
    Sky, CellDrawer, TrackDrawer, AlphaDrawer, SkyDrawer, CellFace,
    Grid, Panel, Transparencies, SKY_FAR, COLUMN_STEP,
};
use crate::race_drawing::{
    draw_rain, draw_effects, draw_model_in_passes, draw_objects, Rain, RainDrawer, EffectDrawer, ModelDrawer, ObjectDrawer,
    Effect, ProjectedEffect, ModelFace, Drop, Model, WorldObject,
    RainSound, ModelSubmission, EffectView,
};
use crate::frame::{
    draw, Bases, Camera, Colors, Drawer, DrawingState, Matrices, ClockOutput,
};
use crate::branches::VisibleObject;
use lm24_data::colour::Rgb;
use lm24_data::race_drawing::Routine;
use lm24_engine::render::Scene;
use lm24_engine::world::{face_texture, Track};

/// World units per `E` (the cell has 0x2000 = 2.0 E).
pub const UNITS_PER_E: f32 = 4096.0;
/// The default of `0x6fd7b8` (`Grid::lod`).
pub const LOD_OMISSO: i32 = 0x55;

/// The screen parameters, with the original's defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingConfig {
    /// `ftol(0x6c9f58)`: the X centre of the screen; 320 at 640.
    pub center_x: i32,
    /// `0x6c9f5c`: the Y centre; 240 at 480.
    pub center_y: i32,
    /// `ftol(0x6ee074)`: the focal length in pixels; 512.0 in the race (`0x40ba91`).
    pub focal: i32,
    /// The X centre and the focal length of this frame's view for the clipping of the grid
    /// (`DrawTrackTiles` reads the `0x6c9f58` of the window).
    pub grid_view: Option<[i32; 2]>,
    /// `0x6fd7b8` (0x55 is the default).
    pub lod: i32,
    /// `0x6fd859`: the gate of the sky (`DrawSky`). `None` = the same as `fog` (`0x6fd856`).
    pub sky_with_fog: Option<bool>,
}
impl Default for DrawingConfig {
    fn default() -> Self {
        Self {
            center_x: 320,
            center_y: 240,
            focal: 512,
            grid_view: None,
            lod: LOD_OMISSO,
            sky_with_fog: None,
        }
    }
}

/// Entries of the visible list `0x6fd44c` (8 B each: `{object, 0xffff, 0xffff}`).
pub const VISIBLE_MAX_LIST: usize = 32;

/// What the original would submit to the renderer, in order.
#[derive(Debug, Clone, PartialEq)]
pub enum Primitive {
    Camera,
    StateSky {
        fog_off: bool,
    },
    ClearSky {
        color: [u8; 3],
    },
    BandSky {
        texture: u32,
        corners: [[f32; 3]; 4],
    },
    BackgroundSky {
        color: [u8; 3],
        corners: [[f32; 3]; 4],
    },
    Regions {
        mask: u32,
        environment: bool,
    },
    Publish {
        color_a: [u8; 4],
        color_b: [u8; 4],
    },
    Track {
        mask: u32,
    },
    CellTrack {
        x: usize,
        z: usize,
    },
    /// `SetTexSource(material + 8)`; `material` is the index of the record.
    FaceTrack {
        material: i32,
    },
    /// A triangle of the fan, in world space (E); `texture` = index in the `.tex` if resolved.
    TriangleTrack {
        texture: Option<usize>,
        v: [[f32; 3]; 3],
    },
    Objects {
        frame: i64,
    },
    /// A pass of `draw_objects` over object `i` of the visible list.
    StepObject {
        i: usize,
        this_step: ObjectStep,
    },
    /// The `SetAlpha` of the drawing of a model.
    AlphaModel {
        mode: u32,
        value: u8,
    },
    /// A triangle of a model of the object `object` (position in the visible list).
    FaceModel {
        object: usize,
        /// The car of the `Scene` that the object matches, if any.
        car: Option<usize>,
        s: ModelSubmission,
    },
    /// `DrawAmbientLayer`: the rain class (`0x6eae14`, 0..3).
    ClassRain {
        class: u8,
    },
    /// A vertical rain streak at the grid point `(x, z)` (u), ends `h` and `h+500`.
    StreakRain {
        x: i32,
        z: i32,
        h: i32,
    },
    /// A screen splash (px at 640x480): centre, half diagonal and grey.
    SplashRain {
        x: i32,
        y: i32,
        deviation: i32,
        color: u8,
    },
    /// A crowd flash (`FUN_0045d380`) already projected, with the world point (`u`).
    QuadEffect {
        e: Effect,
        p: ProjectedEffect,
    },
    Alpha {
        op: &'static str,
        a: u32,
        b: u32,
    },
    Transparencies,
    RestoredAlpha,
    Count,
    Effects,
    EnvironmentSound {
        sample: u8,
        volume: i32,
        hz: i32,
    },
    Close,
    KeepCamera,
    KindFinal {
        tipo5: bool,
    },
}

/// What `draw_objects` calls on an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectStep {
    Setup,
    State,
    Sprites,
    Shadow,
    Overlay,
    Quads(u32),
}

/// The step of `RaceRender` the primitive belongs to (for the order tests).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Camera,
    Sky,
    Regions,
    Publish,
    Track,
    Objects,
    Transparencies,
    Count,
    Effects,
    Sound,
    Close,
    KeepCamera,
    Final,
}

impl Primitive {
    pub fn run_step(&self) -> Step {
        use Primitive::*;
        match self {
            Camera => Step::Camera,
            StateSky { .. } | ClearSky { .. } | BandSky { .. } | BackgroundSky { .. } => Step::Sky,
            Regions { .. } => Step::Regions,
            Publish { .. } => Step::Publish,
            Track { .. } | CellTrack { .. } | FaceTrack { .. } | TriangleTrack { .. } => {
                Step::Track
            }
            Objects { .. } | StepObject { .. } | AlphaModel { .. } | FaceModel { .. } => {
                Step::Objects
            }
            // The rain is `DrawAmbientLayer`, in the same step (12) as the ambient sound.
            ClassRain { .. } | StreakRain { .. } | SplashRain { .. } => Step::Sound,
            QuadEffect { .. } => Step::Effects,
            Alpha { .. } | Transparencies | RestoredAlpha => Step::Transparencies,
            Count => Step::Count,
            Effects => Step::Effects,
            EnvironmentSound { .. } => Step::Sound,
            Close => Step::Close,
            KeepCamera => Step::KeepCamera,
            KindFinal { .. } => Step::Final,
        }
    }
}

/// The track of `lm24-data`/`world` in the format that `draw_grid` expects.
#[derive(Debug, Clone, Default)]
pub struct TrackData {
    pub grid: Grid,
    /// The same index as the grid cells (`x * COLUMN_STEP + z`).
    pub details: Vec<DetailedCell>,
    /// Vertices per cell (3 per face).
    pub vertices: Vec<Vec<[f32; 3]>>,
    /// The `.tex` texture per material record index.
    pub textures: Vec<Option<usize>>,
    /// The index in the stream (`Track::cells[k]`) by `x * COLUMN_STEP + z`.
    pub stream_index: Vec<Option<usize>>,
    /// The crowd triangles of each cell (`mesh+0x13c..`, up to 20, count at `+0x40c`), by the same
    /// index.
    pub crowd: Vec<Vec<CrowdTriangle>>,
}

/// A triangle where a flash is born (`CameraFlashPolyDesc`, 0x24 B at `mesh+0x13c`): the 1st vertex
/// and the two sides.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CrowdTriangle {
    pub origin: [i32; 3],
    pub side1: [i32; 3],
    pub side2: [i32; 3],
}

/// The maximum of crowd triangles per cell (`local_24 < 0x14`, `FUN_00429340`).
pub const MAX_CROWD_TRIANGLES: usize = 0x14;
/// The chance of a flash per drawn cell: `RandModulo(100) > 0x5d` (`0x461a0f..`).
pub const FLASH_LUCK: i32 = 0x5d;

/// `g_dwGfxFindTextureSource` (`d3ddll` `0x10008880`) for each `CROWDNAME` (`0x70635c`, up to 4):
/// the 1st texture with that name.
pub fn crowd_ids(tex_names: &[String], crowdnames: &[String]) -> Vec<i32> {
    crowdnames
        .iter()
        .take(4)
        .map(|c| {
            tex_names
                .iter()
                .position(|n| !n.is_empty() && n.contains(c.as_str()))
                .map_or(-1, |i| i as i32 + 99)
        })
        .collect()
}

/// `FUN_00429340` (called by `RaceLoadTrackAndCars`): in each cell with a mesh, in face order,
/// keeps the triangles with a crowd texture.
pub fn crowd_triangles(p: &Track, ids: &[i32]) -> Vec<Vec<CrowdTriangle>> {
    let (n, m) = (p.dims.0 as usize, (p.dims.1 as usize).min(COLUMN_STEP));
    let mut out = vec![Vec::new(); n * COLUMN_STEP];
    if ids.is_empty() {
        return out;
    }
    for c in &p.cells {
        let (x, z) = (c.line as usize, c.column as usize);
        if x >= n || z >= m {
            continue;
        }
        let o = c.origin.map(|v| (v * UNITS_PER_E).round() as i32);
        let v = &mut out[x * COLUMN_STEP + z];
        for t in &c.triangles {
            if v.len() >= MAX_CROWD_TRIANGLES {
                break;
            }
            let id = p
                .materials
                .get(t.material.max(0) as usize)
                .map_or(-2, |mat| mat.texture_id());
            if !ids.contains(&id) {
                continue;
            }
            let Some(l) = t.local.as_ref() else { continue };
            let w = |k: usize| l.vertices[k].map(i32::from);
            let (a, b, cc) = (w(0), w(1), w(2));
            v.push(CrowdTriangle {
                origin: std::array::from_fn(|i| o[i] + a[i]),
                side1: std::array::from_fn(|i| b[i] - a[i]),
                side2: std::array::from_fn(|i| cc[i] - a[i]),
            });
        }
    }
    out
}

/// The end of `DrawTrackTile` (`0x4619c7..0x461abb`): with triangles, the list below 30 and the
/// draw of chance, a flash is born at a random point.
pub fn draw_flash(
    tri: &[CrowdTriangle],
    list: &mut Vec<Effect>,
    rng: &mut dyn lm24_engine::particles::Random,
) {
    if tri.is_empty() || list.len() == crate::race_drawing::MAX_EFFECTS {
        return;
    }
    if rng.rand_module(100) <= FLASH_LUCK {
        return;
    }
    let t = tri[rng.rand_module(tri.len() as i32) as usize];
    let a = rng.rand_module(0x1000);
    let b = rng.rand_module(0x1000 - a);
    let p: [i32; 3] = std::array::from_fn(|i| {
        t.origin[i]
            .wrapping_add(t.side1[i].wrapping_mul(a) >> 12)
            .wrapping_add(t.side2[i].wrapping_mul(b) >> 12)
    });
    list.push(Effect {
        x: p[0],
        y: p[1],
        z: p[2],
    });
}

impl TrackData {
    /// `x` = row, `z` = column. Columns above `COLUMN_STEP` (78) do not fit in the original's index
    /// and are left out.
    pub fn from_track(p: &Track, lod: i32) -> Self {
        let (n, m) = (p.dims.0 as usize, (p.dims.1 as usize).min(COLUMN_STEP));
        let total = n * COLUMN_STEP;
        let mut d = TrackData {
            grid: Grid {
                cells: vec![Cell::default(); total],
                width: n,
                height: m,
                // Half a cell before cell (0,0), in u, on both axes (0x456b9a..0x456bc2).
                origin: [
                    (p.displacement_x * UNITS_PER_E) as i32 - 0x1000,
                    (p.displacement_z * UNITS_PER_E) as i32 - 0x1000,
                ],
                lod,
            },
            details: vec![DetailedCell::default(); total],
            vertices: vec![Vec::new(); total],
            textures: (0..p.materials.len())
                .map(|i| face_texture(&p.materials, i as i32))
                .collect(),
            stream_index: vec![None; total],
            crowd: vec![Vec::new(); total],
        };
        for (k_stream, c) in p.cells.iter().enumerate() {
            let (x, z) = (c.line as usize, c.column as usize);
            if x >= n || z >= m {
                continue;
            }
            let i = x * COLUMN_STEP + z;
            d.stream_index[i] = Some(k_stream);
            d.grid.cells[i].region = c.regions;
            let mut faces = Vec::new();
            let mut vs = Vec::new();
            for (k, f) in c.faces.iter().enumerate() {
                vs.extend_from_slice(&f.vertices);
                faces.push(CellFace {
                    first: 3 * k,
                    next: 3 * k + 3,
                    material: f.material,
                });
            }
            d.details[i] = DetailedCell {
                // Draws with `AND == 0` (`+0x40` of the `.trk`).
                cell: Cell { region: c.regions },
                faces,
                objects: Vec::<Panel>::new(),
            };
            d.vertices[i] = vs;
        }
        d
    }
}


struct EmitterSky<'a>(&'a mut Vec<Primitive>);
impl SkyDrawer for EmitterSky<'_> {
    fn state(&mut self, fog_off: bool) {
        self.0.push(Primitive::StateSky { fog_off });
    }
    fn clear(&mut self, color: [u8; 3]) {
        self.0.push(Primitive::ClearSky { color });
    }
    fn band(&mut self, texture: u32, corners: [[f32; 3]; 4]) {
        self.0.push(Primitive::BandSky { texture, corners });
    }
}

struct EmitterAlpha<'a>(&'a mut Vec<Primitive>);
impl EmitterAlpha<'_> {
    fn op(&mut self, op: &'static str, a: u32, b: u32) {
        self.0.push(Primitive::Alpha { op, a, b });
    }
}
impl AlphaDrawer for EmitterAlpha<'_> {
    fn set_wrap(&mut self, mode: u32) {
        self.op("SetWrap", mode, 0);
    }
    fn set_alpha(&mut self, mode: u32, value: u8) {
        self.op("SetAlpha", mode, value as u32);
    }
    fn blend(&mut self, material: u32, _variant: Routine) {
        self.op("Blend", material, 0);
    }
    fn end_poly_count(&mut self) {
        self.op("EndPolyCount", 0, 0);
    }
    fn start_poly_count(&mut self) {
        self.op("StartPolyCount", 0, 0);
    }
    fn pointer_7b4(&mut self, object: usize) {
        self.op("7b4", object as u32, 0);
    }
    fn pointer_7ac(&mut self) {
        self.op("7ac", 0, 0);
    }
    fn draw_alphas(&mut self) {
        self.op("DrawAlphas", 0, 0);
    }
}

struct EmitterCell<'a> {
    vertices: &'a [[f32; 3]],
    textures: &'a [Option<usize>],
    material: i32,
    output: &'a mut Vec<Primitive>,
}
impl CellDrawer for EmitterCell<'_> {
    fn set_tex_source(&mut self, id: i32) {
        self.material = id - 8;
        self.output.push(Primitive::FaceTrack {
            material: self.material,
        });
    }
    fn triangle(&mut self, v: [usize; 3]) {
        let g = |i: usize| self.vertices.get(i).copied().unwrap_or([0.0; 3]);
        let texture = usize::try_from(self.material)
            .ok()
            .and_then(|i| self.textures.get(i).copied().flatten());
        self.output.push(Primitive::TriangleTrack {
            texture,
            v: [g(v[0]), g(v[1]), g(v[2])],
        });
    }
    fn sprite(&mut self, _texture: usize, _p: &Panel) {
    }
}

#[derive(Debug, Clone)]
pub struct FlashView {
    pub camera: Camera,
    pub screen: crate::object_visibility::DrawingScreen,
    pub meshes: std::sync::Arc<lm24_data::resource_wheel::GridMeshes>,
}

impl FlashView {
    fn visible_cell(&self, x: usize, z: usize) -> bool {
        self.meshes
            .cell_k(self.meshes.k(x as i32, z as i32))
            .is_some_and(|c| {
                crate::object_visibility::cell_arrives_to_flash(
                    &self.camera,
                    c.pos,
                    c.mesh,
                    &self.screen,
                )
            })
    }
}

struct EmitterTrack<'a> {
    data: &'a TrackData,
    output: &'a mut Vec<Primitive>,
    /// The flash list `0x706540` and the game's `RandModulo` (`None` = no generator connected: no
    /// flash is born).
    flashes: &'a mut Vec<Effect>,
    view: Option<&'a FlashView>,
    rng: Option<&'a mut lm24_engine::particles::Generator>,
}
impl TrackDrawer for EmitterTrack<'_> {
    fn draw_cell(&mut self, x: usize, y: usize, _c: &Cell, _lod: i32) {
        self.output.push(Primitive::CellTrack { x, z: y });
        let i = x * COLUMN_STEP + y;
        let (Some(det), Some(vs)) = (self.data.details.get(i), self.data.vertices.get(i)) else {
            return;
        };
        let mut ce = EmitterCell {
            vertices: vs,
            textures: &self.data.textures,
            material: 0,
            output: self.output,
        };
        draw_detailed_cell(det, u32::MAX, &mut ce);
        // The end of `DrawTrackTile`: the crowd flash, only in the visible cells.
        if let (Some(t), Some(r)) = (self.data.crowd.get(i), self.rng.as_deref_mut()) {
            if !t.is_empty() && self.view.is_none_or(|v| v.visible_cell(x, y)) {
                draw_flash(t, self.flashes, r);
            }
        }
    }
}

struct EmitterObject<'a>(&'a mut Vec<Primitive>);
impl EmitterObject<'_> {
    fn p(&mut self, i: usize, this_step: ObjectStep) {
        self.0.push(Primitive::StepObject { i, this_step });
    }
}
impl ObjectDrawer for EmitterObject<'_> {
    fn setup_object_render(&mut self, i: usize) {
        self.p(i, ObjectStep::Setup);
    }
    fn render_state(&mut self, i: usize) {
        self.p(i, ObjectStep::State);
    }
    fn draw_object_sprites(&mut self, i: usize) {
        self.p(i, ObjectStep::Sprites);
    }
    fn shadow(&mut self, i: usize) {
        self.p(i, ObjectStep::Shadow);
    }
    fn draw_object_overlay(&mut self, i: usize) {
        self.p(i, ObjectStep::Overlay);
    }
    fn draw_object_quads(&mut self, i: usize, offset: u32) {
        self.p(i, ObjectStep::Quads(offset));
    }
}

struct EmitterModel<'a> {
    object: usize,
    car: Option<usize>,
    output: &'a mut Vec<Primitive>,
}
impl ModelDrawer for EmitterModel<'_> {
    fn set_alpha(&mut self, mode: u32, value: u8) {
        self.output.push(Primitive::AlphaModel { mode, value });
    }
    fn submit(&mut self, s: &ModelSubmission) {
        self.output.push(Primitive::FaceModel {
            object: self.object,
            car: self.car,
            s: s.clone(),
        });
    }
}

struct EmitterRain<'a>(&'a mut Vec<Primitive>);
impl RainDrawer for EmitterRain<'_> {
    fn draw_line(&mut self, x: i32, z: i32, h: i32) {
        self.0.push(Primitive::StreakRain { x, z, h });
    }
    fn draw_clip_prim_t(&mut self, _n: u32, _texture: u32, g: &Drop) {
        self.0.push(Primitive::SplashRain {
            x: g.x,
            y: g.y,
            deviation: g.deviation,
            color: g.color,
        });
    }
    fn class(&mut self, class: u8) {
        self.0.push(Primitive::ClassRain { class });
    }
}
/// The rain sound is played by the `environment_sound` step (already recorded); there is no output
/// here.
struct WithoutRainSound;
impl RainSound for WithoutRainSound {
    fn play(&mut self, _sample: u32) {}
}

struct EmitterEffects<'a>(&'a mut Vec<Primitive>);
impl EffectDrawer for EmitterEffects<'_> {
    fn clip_prim_t(&mut self, e: &Effect, p: &ProjectedEffect) {
        self.0.push(Primitive::QuadEffect { e: *e, p: *p });
    }
}

/// The environment of the frame, in the vocabulary of the `Scene`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Environment {
    pub sky: Rgb,
    pub clear: Rgb,
    pub darkness: u8,
}

/// The adapter: implements [`Drawer`] accumulating [`Primitive`]s.
#[derive(Debug, Default)]
pub struct DrawingBinding {
    pub config: DrawingConfig,
    pub data_track: TrackData,
    pub output: Vec<Primitive>,
    camera: Camera,
    clock: ClockOutput,
    fog: bool,
    pause: bool,
    pub matrices: Matrices,
    /// The visible list `0x6fd44c` (<= 32).
    pub visible: Vec<VisibleObject>,
    /// The car of the `Scene` that each object of the list matches (`None` = none).
    pub object_car: Vec<Option<usize>>,
    /// Every object [`Self::fill_cars`] received (without the 32 limit): [`Self::order_the_list`]
    /// takes each frame's list from them.
    all: Vec<(Option<usize>, VisibleObject)>,
    /// `+0x44` of the list objects that are not cars, by position (stamp of the last
    /// `DrawObjectSprites`, `0x45faaf`/`0x45fac0`: `= 0x6fd860`; `−1` at restart).
    stamps: Vec<i32>,
    /// `+0x44` of the object of each `Scene` car (the stamp belongs to the object, not to the list
    /// position: a car that changes position carries it). No entry = `−1` (`FUN_00420b70` sets
    /// `+0x44 = −1` on every object, `0x420c20`/`0x420c64`).
    car_stamps: Vec<i32>,
    /// The `0x6fd860` the object loop ran with in the last frame.
    objects_frame: i64,
    /// The `Scene` cars that are not in the original's visible list this frame (out of view or
    /// hidden): the loop neither lights them nor stamps their `+0x44`.
    pub outside_list: Vec<usize>,
    /// `0x6fe17c`.
    pub frame_light: i32,
    /// `0x6c9f54 != 0`.
    pub blocked_overlay: bool,
    /// The rain (`None` = no ambient layer). It runs in the step of the ambient sound.
    pub rain: Option<Rain>,
    /// The list `0x706540` of the crowd's camera flashes (`CameraFlashDesc`, 0x10 B).
    pub list_effects: Vec<Effect>,
    /// The view of this frame for the flashes (`None` = no screen limits: only in the tests).
    pub flash_view: Option<FlashView>,
    /// The game's `RandModulo` (`0x6f239c`) during the drawing; lent by `FrameDrawing`.
    pub game_rng: Option<lm24_engine::particles::Generator>,
    /// The rain generator when there is no [`Self::game_rng`] (only in the tests).
    pub rng: u32,
    transp: bool,
}

impl DrawingBinding {
    pub fn new(config: DrawingConfig, track: TrackData) -> Self {
        Self {
            config,
            data_track: track,
            ..Default::default()
        }
    }

    /// One frame: clears the list, copies the camera/clock/guards and runs `frame::draw`. Returns
    /// the new `0x6fd860`.
    pub fn frame(&mut self, e: &mut DrawingState) -> i64 {
        self.output.clear();
        // `RaceRender` `0x45884e`: `0x706720 = 0` (the flashes last one frame).
        self.list_effects.clear();
        self.camera = *e.camera;
        self.clock = e.clock.clone();
        self.fog = e.fog;
        self.pause = e.pause;
        self.transp = e.transparencies;
        draw(e, self)
    }

    /// Fills the visible list (at most 32), saying which car of the `Scene` each object is.
    pub fn fill_cars(
        &mut self,
        items: impl IntoIterator<Item = (Option<usize>, VisibleObject)>,
    ) -> usize {
        self.all = items.into_iter().filter(|(_, o)| o.common_class).collect();
        self.visible.clear();
        self.object_car.clear();
        for (car, o) in self.all.iter().take(VISIBLE_MAX_LIST) {
            self.visible.push(o.clone());
            self.object_car.push(*car);
        }
        self.stamps.resize(self.visible.len(), -1);
        self.visible.len()
    }

    /// The visible list of this frame (`0x6fd44c`), in `RaceRender` order: only the objects of the
    /// given `cars` (the ones `PrepareObjectModel` added, [`crate::frame_binding`]), in that order,
    /// at most 32. Each one's position is the `i` of `(i + 0x6fd860) & 3` in the object loop. A car
    /// without an object in [`Self::fill_cars`] is skipped.
    pub fn order_the_list(&mut self, cars: &[usize]) {
        self.visible.clear();
        self.object_car.clear();
        for &c in cars {
            if self.visible.len() >= VISIBLE_MAX_LIST {
                break;
            }
            if let Some((car, o)) = self.all.iter().find(|(k, _)| *k == Some(c)) {
                self.visible.push(o.clone());
                self.object_car.push(*car);
            }
        }
        self.stamps.resize(self.visible.len(), -1);
    }

    /// `FUN_00420b70` at restart: `+0x44 = −1` on every object (`0x420c20`/`0x420c64`).
    pub fn reset_stamps(&mut self) {
        self.stamps.iter_mut().for_each(|c| *c = -1);
        self.car_stamps.clear();
    }

    /// The `Scene` cars of each list object that did step `step` this frame.
    pub fn cars_with_step(&self, step: ObjectStep) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .output
            .iter()
            .filter_map(|p| match p {
                Primitive::StepObject { i, this_step: q } if *q == step => self
                    .object_car
                    .get(*i)
                    .copied()
                    .flatten()
                    .filter(|c| !self.outside_list.contains(c)),
                _ => None,
            })
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The cars whose object passed the glow gate in the last object loop: LOD 0
    /// (`model+0xe0 == 0`) and the camera one or `(i + 0x6fd860) & 3 == 0` (`0x458ba1..0x458bc6`,
    /// `0x458c6e..0x458c93`). (The `model+0xb8` of the gate is left to the computation: a car
    /// without glow faces writes nothing.)
    pub fn cars_in_glow_cadence(&self) -> Vec<usize> {
        let f = self.objects_frame;
        let mut v: Vec<usize> = self
            .visible
            .iter()
            .zip(&self.object_car)
            .enumerate()
            .filter(|(i, (o, _))| {
                o.model_e0 == 0 && (o.is_camera || (*i as i64 + f) & 3 == 0)
            })
            .filter_map(|(_, (_, c))| *c)
            .filter(|c| !self.outside_list.contains(c))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The steps present, in order (without consecutive repetitions).
    pub fn steps(&self) -> Vec<Step> {
        let mut v: Vec<Step> = Vec::new();
        for p in &self.output {
            if v.last() != Some(&p.run_step()) {
                v.push(p.run_step());
            }
        }
        v
    }

    #[cfg(test)]
    pub fn from_step(&self, this_step: Step) -> impl Iterator<Item = &Primitive> {
        self.output.iter().filter(move |p| p.run_step() == this_step)
    }

    /// Sky, clear and darkness of the frame.
    pub fn environment(&self) -> Environment {
        let c = self.clock.by_hour;
        let b = |v: i32| v.clamp(0, 255) as u8;
        let k = self.clock.clear;
        Environment {
            sky: Rgb {
                r: b(c[0]),
                g: b(c[1]),
                b: b(c[2]),
            },
            clear: Rgb {
                r: k[0],
                g: k[1],
                b: k[2],
            },
            darkness: 255 - self.clock.dark,
        }
    }

    fn drawing_camera(&self) -> DrawingCamera {
        let m = self.camera.axes;
        let m3 = [[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]];
        let o = self.data_track.grid.origin;
        let p = self.camera.pos;
        let [center_x, focal] =
            self.config.grid_view.unwrap_or([self.config.center_x, self.config.focal]);
        let q = frustum_quad(
            self.data_track.grid.lod,
            [p[0], p[2]],
            o,
            m3,
            center_x,
            focal,
        );
        DrawingCamera {
            pitch: m[7] as i32,
            quad: q.map(|v| [v[0] as f64, v[1] as f64]),
            direction: [m[6], m[8]].map(|v| {
                -2 * i32::from(v) * crate::race_drawing::lod_in_cells(self.data_track.grid.lod)
            }),
            cell: [(p[0] - o[0]) >> 13, (p[2] - o[1]) >> 13],
        }
    }
}

impl Drawer for DrawingBinding {
    fn camera(&mut self, m: &Matrices) {
        self.matrices = *m;
        self.output.push(Primitive::Camera);
    }
    fn sky(&mut self, on: bool) {
        let c = Sky {
            color: self.clock.clear,
            // `0x6fd859` (DrawSky), not `0x6fd856`.
            fog: self.config.sky_with_fog.unwrap_or(self.fog),
            has_sky: on,
            far: SKY_FAR as f32,
        };
        let k = SkyBox {
            matrix: sky_matrix(self.camera.axes),
            d: self.camera.pos[1], // 0x6fd41c
            background_color: self.clock.by_hour.map(|v| v.clamp(0, 255) as u8),
        };
        let output = &mut self.output;
        let mut background_v = Vec::new();
        draw_sky_box(&c, &k, &mut EmitterSky(output), &mut |color, corners| {
            background_v.push(Primitive::BackgroundSky { color, corners })
        });
        output.extend(background_v);
    }
    fn regions(&mut self, mask: u32, environment: bool) {
        self.output.push(Primitive::Regions { mask, environment });
    }
    fn publish(&mut self, _colors: &Colors, bases: &Bases) {
        self.output.push(Primitive::Publish {
            color_a: bases.color_a,
            color_b: bases.color_b,
        });
    }
    fn track(&mut self, mask: u32) {
        self.output.push(Primitive::Track { mask });
        let cam = self.drawing_camera();
        let mut e = EmitterTrack {
            data: &self.data_track,
            output: &mut self.output,
            flashes: &mut self.list_effects,
            view: self.flash_view.as_ref(),
            rng: self.game_rng.as_mut(),
        };
        draw_grid(&self.data_track.grid, &cam, mask, &mut e);
    }
    fn objects(&mut self, frame: i64) {
        self.output.push(Primitive::Objects { frame });
        self.objects_frame = frame;
        // The visible list: the world objects and, per object, the models.
        self.stamps.resize(self.visible.len(), -1);
        let outside = |i: usize| {
            self.object_car
                .get(i)
                .copied()
                .flatten()
                .is_some_and(|c| self.outside_list.contains(&c))
        };
        let stamp = |i: usize, f: i32| match self.object_car.get(i).copied().flatten() {
            Some(c) => self.car_stamps.get(c).copied().unwrap_or(-1),
            None => f,
        };
        let mut world: Vec<WorldObject> = self
            .visible
            .iter()
            .zip(&self.stamps)
            .enumerate()
            .map(|(i, (o, &f))| WorldObject {
                is_camera: o.is_camera,
                model_e0: o.model_e0,
                lights: o.has_b8,
                frame: stamp(i, f),
                alpha: o.alpha_f8,
            })
            .collect();
        draw_objects(
            &mut world,
            frame,
            self.frame_light,
            self.blocked_overlay,
            &mut EmitterObject(&mut self.output),
        );
        let outside_list: Vec<bool> = (0..world.len()).map(outside).collect();
        for (i, (c, o)) in self.stamps.iter_mut().zip(&world).enumerate() {
            if outside_list[i] {
                continue;
            }
            match self.object_car.get(i).copied().flatten() {
                Some(k) => {
                    if self.car_stamps.len() <= k {
                        self.car_stamps.resize(k + 1, -1);
                    }
                    self.car_stamps[k] = o.frame;
                }
                None => *c = o.frame,
            }
        }
        for (i, o) in self.visible.iter().enumerate() {
            let mut m = EmitterModel {
                object: i,
                car: self.object_car.get(i).copied().flatten(),
                output: &mut self.output,
            };
            draw_model_in_passes(&o.model, o.model_d4, self.transp, &mut m);
        }
    }
    fn transparencies(&mut self) {
        self.output.push(Primitive::Transparencies);
        let t = Transparencies {
            on: true,
            objects: Vec::new(),
            pause: self.pause,
        };
        draw_transparencies(&t, &mut EmitterAlpha(&mut self.output));
    }
    fn restored_alpha(&mut self) {
        self.output.push(Primitive::RestoredAlpha);
    }
    fn count(&mut self) {
        self.output.push(Primitive::Count);
    }
    fn effects(&mut self) {
        self.output.push(Primitive::Effects);
        let m = self.camera.axes;
        let v = EffectView {
            camera: self.camera.pos,
            line1: [m[0], m[1], m[2]],
            line2: [m[3], m[4], m[5]],
            neg_line3: [
                m[6].wrapping_neg(),
                m[7].wrapping_neg(),
                m[8].wrapping_neg(),
            ],
            focal: self.config.focal as f32,
            center: [self.config.center_x as f32, self.config.center_y as f32],
        };
        draw_effects(
            self.fog,
            self.pause,
            &self.list_effects,
            &v,
            &mut EmitterEffects(&mut self.output),
        );
    }
    fn environment_sound(&mut self, sample: u8, volume: i32, hz: i32) {
        self.output.push(Primitive::EnvironmentSound {
            sample,
            volume,
            hz,
        });
        // `DrawAmbientLayer` runs in this step: rain and ambient sound together.
        if let Some(mut c) = self.rain.take() {
            c.pause = self.pause;
            let mut s = self.rng;
            // The game's `RandModulo` (`0x6f239c`); without it (the tests), its own generator.
            let mut game = self.game_rng.as_mut();
            let mut rand = |n: u32| match game.as_deref_mut() {
                Some(g) => lm24_engine::particles::Random::rand_module(g, n as i32) as u32,
                None => {
                    s = s.wrapping_mul(214013).wrapping_add(2531011);
                    ((s >> 16) & 0x7fff) % n.max(1)
                }
            };
            draw_rain(
                &mut c,
                &mut EmitterRain(&mut self.output),
                &mut WithoutRainSound,
                &mut rand,
            );
            self.rng = s;
            self.rain = Some(c);
        }
    }
    fn close(&mut self) {
        self.output.push(Primitive::Close);
    }
    fn keep_camera(&mut self) {
        self.output.push(Primitive::KeepCamera);
    }
    fn kind_final(&mut self, tipo5: bool) {
        self.output.push(Primitive::KindFinal { tipo5 });
    }
}

/// `Primitive` -> `Drawable`. The drawables stay those of the `Scene`; the primitives decide which
/// cells, cars and sky parts remain.
pub fn filter_scene(
    scene: &Scene,
    prims: &[Primitive],
    data: &TrackData,
    crop_cells: bool,
) -> Scene {
    use lm24_engine::render::{Phase, Geometry};
    let visible: std::collections::HashSet<usize> = prims
        .iter()
        .filter_map(|p| match p {
            Primitive::CellTrack { x, z } => data
                .stream_index
                .get(x * COLUMN_STEP + z)
                .copied()
                .flatten(),
            _ => None,
        })
        .collect();
    let bands = prims
        .iter()
        // 4 sides (`BandSky`) + the background (`BackgroundSky`) = the 5 bands of `DrawSky`.
        .filter(|p| matches!(p, Primitive::BandSky { .. } | Primitive::BackgroundSky { .. }))
        .count();
    let objects = prims.iter().any(|p| matches!(p, Primitive::Objects { .. }));
    // The cars are the models of the visible list: only those with a drawn model remain.
    let with_model: std::collections::HashSet<usize> = prims
        .iter()
        .filter_map(|p| match p {
            Primitive::FaceModel { car, .. } => *car,
            _ => None,
        })
        .collect();
    let transp = prims.iter().any(|p| matches!(p, Primitive::Transparencies));
    let mut out = scene.clone();
    out.drawables.retain(|d| match &d.geometry {
        Geometry::SkyBand { band } => *band < bands,
        Geometry::Cell { cell, .. } => {
            (d.phase != Phase::Transparencies || transp)
                && (!crop_cells || visible.contains(cell))
        }
        Geometry::Panel { .. } => {
            if d.phase == Phase::Transparencies {
                transp
            } else {
                objects
            }
        }
        Geometry::CarBody { car, .. } | Geometry::WheelSprite { car, .. } => {
            with_model.contains(car)
        }
        Geometry::Sun => false,
    });
    out
}

/// The car indices present in the `Scene`, in order and without repetitions.
pub fn scene_cars(scene: &Scene) -> Vec<usize> {
    use lm24_engine::render::Geometry;
    let mut v: Vec<usize> = scene
        .drawables
        .iter()
        .filter_map(|d| match d.geometry {
            Geometry::CarBody { car, .. } | Geometry::WheelSprite { car, .. } => {
                Some(car)
            }
            _ => None,
        })
        .collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// One `VisibleObject` per car of the `Scene` (what `PrepareObjectModel` would put in the list).
pub fn car_visible(scene: &Scene) -> Vec<(Option<usize>, VisibleObject)> {
    use lm24_engine::car::TextureResolution;
    use lm24_engine::render::{Geometry, Pass};
    scene_cars(scene)
        .into_iter()
        .map(|id| {
            let n: usize = scene
                .drawables
                .iter()
                .filter(|d| d.pass == Pass::Base)
                .map(|d| match &d.geometry {
                    Geometry::CarBody { car, faces, .. } if *car == id => faces.len(),
                    _ => 0,
                })
                .sum();
            let faces = (0..n)
                .map(|k| ModelFace {
                    corners: 3,
                    first: 3 * k,
                    code: 0,
                    texture: TextureResolution::Index {
                        material: 0,
                        texture: 0,
                    },
                    without_cull: false,
                    passed_cull: true,
                    partial_crop: false,
                })
                .collect();
            (
                Some(id),
                VisibleObject {
                    common_class: true,
                    is_camera: id == 0,
                    model: Model { faces },
                    ..Default::default()
                },
            )
        })
        .collect()
}

/// Runs one drawing frame with the camera at `pos_e` (E) and returns the `Scene` filtered by the
/// primitives.
pub fn scene_by_binding(scene: &Scene, track: &Track, pos_e: [f32; 3]) -> (Scene, usize) {
    let data = TrackData::from_track(track, LOD_OMISSO);
    let cam = Camera {
        pos: pos_e.map(|v| (v * UNITS_PER_E) as i32),
        axes: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
        ..Default::default()
    };
    let rel = ClockOutput::default();
    let regions: Vec<Vec<[i32; 4]>> = Vec::new();
    let mut e = basic_state(&cam, &rel, &regions);
    let mut link = DrawingBinding::new(DrawingConfig::default(), data);
    link.fill_cars(car_visible(scene));
    link.frame(&mut e);
    let n = link.output.len();
    (filter_scene(scene, &link.output, &link.data_track, false), n)
}

/// `LM24_SMOKE`: one drawing frame of the real `track02` (if installed), with the camera at the
/// start.
pub fn smoke() -> i32 {
    use lm24_engine::runtime::Runtime;
    use lm24_engine::world::World;
    let rt = Runtime::boot();
    let world = if rt.installed {
        World::from_install(&rt.root, 2).ok()
    } else {
        None
    };
    println!("== drawing ==");
    let Some(world) = world else {
        println!("DRAWING without installation/track02: nothing to draw");
        return 0;
    };
    let data = TrackData::from_track(&world.track, LOD_OMISSO);
    let p = world.start.map(|p| p.point).unwrap_or([0.0; 3]);
    let cam = Camera {
        pos: [
            (p[0] * UNITS_PER_E) as i32,
            (p[1] * UNITS_PER_E) as i32 + 2000,
            (p[2] * UNITS_PER_E) as i32,
        ],
        axes: [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000],
        ..Default::default()
    };
    let rel = ClockOutput::default();
    let regions: Vec<Vec<[i32; 4]>> = Vec::new();
    let mut e = basic_state(&cam, &rel, &regions);
    let mut link = DrawingBinding::new(DrawingConfig::default(), data);
    link.frame(&mut e);
    let tri = link
        .output
        .iter()
        .filter(|x| matches!(x, Primitive::TriangleTrack { .. }))
        .count();
    let cel = link
        .output
        .iter()
        .filter(|x| matches!(x, Primitive::CellTrack { .. }))
        .count();
    let bands = link
        .output
        .iter()
        .filter(|x| matches!(x, Primitive::BandSky { .. }))
        .count();
    println!(
        "DRAWING OK primitives={} steps={:?} cells={cel} triangles={tri} sky_bands={bands}",
        link.output.len(),
        link.steps().len()
    );
    0
}

/// An initial `DrawingState` (sky on, no fog/pause).
pub fn basic_state<'a>(
    camera: &'a Camera,
    clock: &'a ClockOutput,
    regions: &'a [Vec<[i32; 4]>],
) -> DrawingState<'a> {
    DrawingState {
        camera,
        clock,
        camera_changed: false,
        sky_on: true,
        transparencies: true,
        fog: false,
        environment_sound: false,
        kind_3_sound: false,
        pause: false,
        stopped: false,
        kind: 0,
        frame: 0,
        regions,
        without_regions: false,
        base_light: [255, 0, 0],
        m_cam: camera.axes,
        m_rot: [0; 9],
        base_sun: [0; 9],
        color_940: [0; 3],
        ang: [0; 2],
        vol_sound_hz: [0; 2],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::race_drawing::lod_in_cells;
    use lm24_engine::world::{Cell as WorldCell, CellFace as FaceWorld};

    #[test]
    fn crowd_ids_are_find_texture_source_strstr() {
        let tex: Vec<String> = ["", "CROWDTP.CEL", "CROWD.CEL", "OPIT2.CEL"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let crowd: Vec<String> = ["CROWD", "OPIT2", "NADA", "crowd", "X"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(crowd_ids(&tex, &crowd), vec![100, 102, -1, -1]);
    }

    struct Row(Vec<i32>);
    impl lm24_engine::particles::Random for Row {
        fn rand_module(&mut self, n: i32) -> i32 {
            self.0.remove(0).min(n - 1)
        }
    }

    #[test]
    fn flash_spawns_in_a_triangle_point_with_6_per_hundred() {
        let t = [
            CrowdTriangle::default(),
            CrowdTriangle {
                origin: [100, 200, 300],
                side1: [0x1000, 0, 0],
                side2: [0, 0x2000, 0],
            },
        ];
        let mut list = Vec::new();
        draw_flash(&t, &mut list, &mut Row(vec![0x5d]));
        assert!(list.is_empty(), "0x5d is not enough");
        draw_flash(&t, &mut list, &mut Row(vec![0x5e, 1, 0x800, 0x400]));
        assert_eq!(list, vec![Effect { x: 100 + 0x800, y: 200 + 0x800, z: 300 }]);
        let mut g = Row(vec![]);
        draw_flash(&[], &mut list, &mut g);
        let mut full = vec![Effect::default(); 30];
        draw_flash(&t, &mut full, &mut g);
        assert_eq!(full.len(), 30);
    }

    #[test]
    fn track02_crowd_has_triangles() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("NOTE: game installation not found; test skipped.");
            return;
        }
        let Ok(world) = lm24_engine::world::World::from_install(&root, 2) else {
            return;
        };
        let folder = lm24_core::game_dir::data_dir(&root).join("track02");
        let tex: Vec<String> = lm24_data::tex::TexFile::open(folder.join("track02.tex"))
            .expect("tex")
            .textures
            .iter()
            .map(|t| t.name())
            .collect();
        let crowd: Vec<String> = ["CRWDST64", "OPIT2", "CROWD"].iter().map(|s| s.to_string()).collect();
        let ids = crowd_ids(&tex, &crowd);
        println!("ids {ids:?}");
        assert!(ids.iter().all(|&i| i >= 99), "the 3 names are in the .tex: {ids:?}");
        let t = crowd_triangles(&world.track, &ids);
        let total: usize = t.iter().map(Vec::len).sum();
        let cells = t.iter().filter(|v| !v.is_empty()).count();
        println!("{total} triangles in {cells} cells");
        assert!(total > 0 && cells > 0);
        assert!(t.iter().all(|v| v.len() <= MAX_CROWD_TRIANGLES));
        let meshes = world.track.resource_meshes.as_ref().expect("meshes");
        for (i, v) in t.iter().enumerate().filter(|(_, v)| !v.is_empty()) {
            let (x, z) = ((i / COLUMN_STEP) as i32, (i % COLUMN_STEP) as i32);
            let c = meshes.cell_k(meshes.k(x, z)).expect("cell with a mesh");
            for tri in v {
                for e in 0..3 {
                    let l = tri.origin[e] - c.pos[e];
                    let (lo, hi) = (c.mesh.bounds[2 * e], c.mesh.bounds[2 * e + 1]);
                    assert!(
                        (i32::from(lo) - 2..=i32::from(hi) + 2).contains(&l),
                        "cell ({x},{z}) axis {e}: {l} outside {lo}..{hi}"
                    );
                }
            }
        }
    }

    fn camera(x: i32, z: i32, pitch: i16) -> Camera {
        Camera {
            pos: [x, 0, z],
            axes: [0x1000, 0, 0, 0, pitch, 0, 0, 0, 0x1000],
            ..Default::default()
        }
    }

    fn track_3x3() -> Track {
        let face = FaceWorld {
            vertices: [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
            uv: [[0.0; 2]; 3],
            uv2: [[0.0; 2]; 3],
            color: [0; 3],
            material: 0,
            material_code: 0,
            wrap: false,
            nocull: false,
        };
        let mut cells = Vec::new();
        for k in 0..9usize {
            cells.push(WorldCell {
                index: k,
                line: (k / 3) as u32,
                column: (k % 3) as u32,
                label: String::new(),
                origin: [0.0; 3],
                vertices: vec![[0.0; 3]; 3],
                triangles: Vec::new(),
                faces: vec![face],
                box_: [0; 6],
                column_coordinate: None,
                colors: Default::default(),
                regions: 0,
            });
        }
        Track {
            name: "T".into(),
            dims: (3, 3),
            this_step: 2.0,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells,
            materials: Vec::new(),
            panels: Vec::new(),
            normal: Vec::new(),
            resource_meshes: None,
        }
    }

    #[test]
    fn step_int03_order_with_sky_on() {
        let cam = camera(8192, 8192, 4000);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        let mut l = DrawingBinding::new(
            DrawingConfig::default(),
            TrackData::from_track(&track_3x3(), LOD_OMISSO),
        );
        let new = l.frame(&mut e);
        assert_eq!(new, 1);
        assert_eq!(
            l.steps(),
            vec![
                Step::Camera,
                Step::Sky,
                Step::Regions,
                Step::Publish,
                Step::Track,
                Step::Objects,
                Step::Transparencies,
                Step::Count,
                Step::Effects,
                Step::Close,
                Step::KeepCamera,
                Step::Final
            ]
        );
    }

    #[test]
    fn int03_sky_turned_off_only_clears_and_pause_skips_effects() {
        let cam = camera(8192, 8192, 4000);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        e.sky_on = false;
        e.pause = true;
        let mut l = DrawingBinding::default();
        let new = l.frame(&mut e);
        assert_eq!(new, 0, "pause: the counter does not go up");
        let sky: Vec<_> = l.from_step(Step::Sky).collect();
        assert!(matches!(sky[0], Primitive::StateSky { .. }));
        assert!(matches!(sky[1], Primitive::ClearSky { .. }));
        assert!(!sky.iter().any(|p| matches!(p, Primitive::BandSky { .. })));
        assert_eq!(l.from_step(Step::Effects).count(), 0);
        assert!(!l.output.iter().any(|p| matches!(
            p,
            Primitive::Alpha {
                op: "DrawAlphas",
                ..
            }
        )));
    }

    #[test]
    fn int03_sky_on_has_bands_and_background_with_camera_front() {
        let cam = camera(0, 0, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        let mut l = DrawingBinding::default();
        l.frame(&mut e);
        let n = l
            .output
            .iter()
            .filter(|p| matches!(p, Primitive::BandSky { .. }))
            .count();
        assert!(n >= 1 && n <= 5, "bands {n}");
    }

    #[test]
    fn int03_real_track_block_10x10_draws_9_cells_by_order() {
        let cam = camera(8192 + 100, 8192 + 100, 4000);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        let mut l = DrawingBinding::new(
            DrawingConfig::default(),
            TrackData::from_track(&track_3x3(), LOD_OMISSO),
        );
        l.frame(&mut e);
        let cells: Vec<(usize, usize)> = l
            .output
            .iter()
            .filter_map(|p| match p {
                Primitive::CellTrack { x, z } => Some((*x, *z)),
                _ => None,
            })
            .collect();
        assert_eq!(cells.len(), 9);
        assert_eq!(cells[0], (0, 0));
        assert_eq!(cells[8], (2, 2));
        let tri = l
            .output
            .iter()
            .filter(|p| matches!(p, Primitive::TriangleTrack { .. }))
            .count();
        assert_eq!(tri, 9);
        assert!(l
            .output
            .iter()
            .any(|p| matches!(p, Primitive::FaceTrack { material: 0 })));
    }

    #[test]
    fn region_int03_mask_excludes_cells() {
        let mut d = TrackData::from_track(&track_3x3(), LOD_OMISSO);
        d.grid.cells[COLUMN_STEP + 1].region = 0b10;
        let cam = camera(8192 + 100, 8192 + 100, 4000);
        let rel = ClockOutput::default();
        let rg = vec![vec![[0, 20000, 0, 20000]], vec![[0, 20000, 0, 20000]]];
        let mut e = basic_state(&cam, &rel, &rg);
        let mut l = DrawingBinding::new(DrawingConfig::default(), d);
        l.frame(&mut e);
        let n = l
            .output
            .iter()
            .filter(|p| matches!(p, Primitive::CellTrack { .. }))
            .count();
        assert_eq!(n, 8, "the mask 0b11 excludes the cell with bit 1");
    }

    #[test]
    fn int03_config_focal_512_is_center_320_240() {
        let c = DrawingConfig::default();
        assert_eq!((c.center_x, c.center_y, c.focal), (320, 240, 512));
    }

    #[test]
    fn grid_int03_origin_is_half_cell_before() {
        let mut p = track_3x3();
        p.displacement_z = -2.0;
        let d = TrackData::from_track(&p, LOD_OMISSO);
        assert_eq!(d.grid.origin, [-0x1000, -8192 - 0x1000]);
        assert_eq!((0 - d.grid.origin[0]) >> 13, 0);
        assert_eq!((-0x1001 - d.grid.origin[0]) >> 13, -1);
        assert!(d.details.iter().all(|c| c.cell.region == 0));
    }

    #[test]
    fn sky_int03_fog_and_6fd859() {
        let cam = camera(0, 0, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        let cfg = DrawingConfig {
            sky_with_fog: Some(true),
            ..Default::default()
        };
        let mut l = DrawingBinding::new(cfg, TrackData::default());
        l.frame(&mut e);
        assert!(l
            .output
            .iter()
            .any(|p| matches!(p, Primitive::StateSky { fog_off: false })));
        let mut e = basic_state(&cam, &rel, &rg);
        let mut l = DrawingBinding::default();
        l.frame(&mut e);
        assert!(l
            .output
            .iter()
            .any(|p| matches!(p, Primitive::StateSky { fog_off: true })));
    }

    #[test]
    fn int03_lod_in_cells_and_fifth_part() {
        assert_eq!(lod_in_cells(LOD_OMISSO), 17);
    }

    fn drawable(
        phase: lm24_engine::render::Phase,
        geometry: lm24_engine::render::Geometry,
    ) -> lm24_engine::render::Drawable {
        use lm24_engine::render::{
            Drawable, TextureSource, Mode, Pass, IdRule, ResolvedTexture,
        };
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

    fn test_scene() -> Scene {
        use lm24_engine::render::{Phase, Geometry};
        let mut ds = Vec::new();
        for band in 0..5 {
            ds.push(drawable(Phase::Sky, Geometry::SkyBand { band }));
        }
        for cell in 0..9 {
            ds.push(drawable(
                Phase::Grid,
                Geometry::Cell {
                    cell,
                    faces: vec![0],
                },
            ));
        }
        ds.push(drawable(Phase::Objects, Geometry::Panel { index: 0 }));
        ds.push(drawable(
            Phase::Transparencies,
            Geometry::Panel { index: 1 },
        ));
        Scene {
            sky: None,
            clear: None,
            fog: None,
            darkness: 0,
            drawables: ds,
            cell_colors: Vec::new(),
        }
    }

    #[test]
    fn int05_primitives_to_drawables_count_is_order() {
        use lm24_engine::render::Phase;
        let scene = test_scene();
        let data = TrackData::from_track(&track_3x3(), LOD_OMISSO);
        let prims = vec![
            Primitive::BandSky {
                texture: 0,
                corners: [[0.0; 3]; 4],
            },
            Primitive::BandSky {
                texture: 1,
                corners: [[0.0; 3]; 4],
            },
            Primitive::CellTrack { x: 1, z: 1 },
            Primitive::CellTrack { x: 0, z: 2 },
            Primitive::Objects { frame: 0 },
        ];
        let all = filter_scene(&scene, &prims, &data, false);
        assert_eq!(all.from_phase(Phase::Sky).count(), 2);
        assert_eq!(all.from_phase(Phase::Grid).count(), 9);
        assert_eq!(all.from_phase(Phase::Objects).count(), 1);
        assert_eq!(all.from_phase(Phase::Transparencies).count(), 0);
        let rec = filter_scene(&scene, &prims, &data, true);
        let cs: Vec<usize> = rec
            .from_phase(Phase::Grid)
            .filter_map(|d| match d.geometry {
                lm24_engine::render::Geometry::Cell { cell, .. } => Some(cell),
                _ => None,
            })
            .collect();
        assert_eq!(cs, vec![2, 4]);
        assert!(rec.phases_in_order());
    }

    #[test]
    fn binding_int05_real_frame_generates_filtered_scene() {
        let scene = test_scene();
        let (c, n) = scene_by_binding(&scene, &track_3x3(), [4.0, 0.0, 4.0]);
        assert!(n > 0);
        let lack: Vec<_> = scene
            .drawables
            .iter()
            .filter(|d| !c.drawables.contains(d))
            .map(|d| d.geometry.clone())
            .collect();
        assert!(lack.is_empty(), "{lack:?}");
    }

    /// The body light (the object loop of `RaceRender`, `0x458b66..0x458ca6`): `SetupObjectRender`
    /// runs with the car's `+0x44` stamp older than `0x6fe17c`, or at LOD 0 on the camera car and 1
    /// frame in 4 on the others. The stamp belongs to the car, goes back to `−1` at restart
    /// (`FUN_00420b70`) and a car outside the list does not get it.
    #[test]
    fn the_body_light_follows_the_stamp_and_the_cadence() {
        let scene = scene_with_cars();
        let data = TrackData::from_track(&track_3x3(), LOD_OMISSO);
        let mut l = DrawingBinding::new(DrawingConfig::default(), data);
        l.fill_cars(car_visible(&scene));
        let cam = camera(0, 0, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut f = 0i64;
        let step = |l: &mut DrawingBinding, f: &mut i64| {
            let mut e = basic_state(&cam, &rel, &rg);
            e.frame = *f;
            *f = l.frame(&mut e);
            (l.cars_with_step(ObjectStep::Setup), l.cars_in_glow_cadence())
        };
        // Car 1 far (LOD 1); 0 is the camera one, at LOD 0.
        l.visible[1].model_e0 = 1;
        // 1st frame: `−1 < 0x6fe17c = 0`, both are lit.
        assert_eq!(step(&mut l, &mut f).0, vec![0, 1]);
        // Then the far one keeps its colour; the camera one is always lit.
        for _ in 0..6 {
            let (light, glow) = step(&mut l, &mut f);
            assert_eq!(light, vec![0]);
            assert_eq!(glow, vec![0], "no glow outside LOD 0");
        }
        // The clock light changes (`0x6fe17c = 0x6fd860`): the far one is lit once.
        l.frame_light = f as i32;
        assert_eq!(step(&mut l, &mut f).0, vec![0, 1]);
        assert_eq!(step(&mut l, &mut f).0, vec![0]);
        // Outside the list it is neither lit nor stamped: when it comes back, it is lit.
        l.outside_list = vec![1];
        l.frame_light = f as i32;
        assert_eq!(step(&mut l, &mut f).0, vec![0]);
        l.outside_list.clear();
        assert_eq!(step(&mut l, &mut f).0, vec![0, 1]);
        // Restart: `0x6fd860 = 0`, `+0x44 = −1`, `0x6fe17c = 0`.
        f = 0;
        l.frame_light = 0;
        l.reset_stamps();
        assert_eq!(step(&mut l, &mut f).0, vec![0, 1]);
        // At LOD 0, off the camera: 1 frame in 4, by list position (`(1 + f) & 3 == 0`).
        l.visible[1].model_e0 = 0;
        let mut times = Vec::new();
        for _ in 0..8 {
            let before = f;
            let (light, glow) = step(&mut l, &mut f);
            assert_eq!(light.contains(&1), glow.contains(&1));
            if light.contains(&1) {
                times.push(before);
            }
        }
        assert_eq!(times, vec![3, 7]);
    }

    /// The `i` of the 1-in-4 is the position in this frame's `PrepareObjectModel` list: with the
    /// player out of the list, car 1 moves to position 0 and is lit on frames `f & 3 == 0`.
    #[test]
    fn the_cadence_counts_the_position_in_the_frame_list() {
        let scene = scene_with_cars();
        let data = TrackData::from_track(&track_3x3(), LOD_OMISSO);
        let mut l = DrawingBinding::new(DrawingConfig::default(), data);
        l.fill_cars(car_visible(&scene));
        let cam = camera(0, 0, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut f = 0i64;
        let times = |l: &mut DrawingBinding, f: &mut i64| {
            let mut v = Vec::new();
            for _ in 0..8 {
                let before = *f;
                let mut e = basic_state(&cam, &rel, &rg);
                e.frame = *f;
                *f = l.frame(&mut e);
                if l.cars_in_glow_cadence().contains(&1) {
                    v.push(before);
                }
            }
            v
        };
        // Both in the list: 1 at position 1.
        l.order_the_list(&[0, 1]);
        assert_eq!(l.object_car, vec![Some(0), Some(1)]);
        assert_eq!(times(&mut l, &mut f), vec![3, 7]);
        // Only 1 (the player hidden or off screen): position 0.
        l.order_the_list(&[1]);
        assert_eq!(l.object_car, vec![Some(1)]);
        assert_eq!(times(&mut l, &mut f), vec![8, 12]);
        // A car without an object is skipped.
        l.order_the_list(&[9, 1]);
        assert_eq!(l.object_car, vec![Some(1)]);
    }

    fn scene_with_cars() -> Scene {
        use lm24_engine::render::{Phase, Geometry};
        let mut c = test_scene();
        for car in 0..2 {
            c.drawables.push(drawable(
                Phase::Objects,
                Geometry::CarBody {
                    car,
                    faces: vec![0, 1, 2],
                    colors: None,
                },
            ));
            c.drawables.push(drawable(
                Phase::Objects,
                Geometry::WheelSprite { car, wheel: 0 },
            ));
        }
        c
    }

    #[test]
    fn int05_cars_only_with_model_in_visible_list() {
        use lm24_engine::render::Geometry;
        let scene = scene_with_cars();
        let data = TrackData::from_track(&track_3x3(), LOD_OMISSO);
        let mut l = DrawingBinding::new(DrawingConfig::default(), data);
        let all = car_visible(&scene);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].1.model.faces.len(), 3);
        assert!(all[0].1.is_camera && !all[1].1.is_camera);
        l.fill_cars(all.into_iter().skip(1));
        let cam = camera(0, 0, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut e = basic_state(&cam, &rel, &rg);
        l.frame(&mut e);
        assert!(l
            .output
            .iter()
            .any(|p| matches!(p, Primitive::FaceModel { object: 0, .. })));
        assert!(l.output.iter().any(|p| matches!(
            p,
            Primitive::StepObject {
                i: 0,
                this_step: ObjectStep::Setup
            }
        )));
        let c = filter_scene(&scene, &l.output, &l.data_track, false);
        let ids: Vec<usize> =
            c.drawables
                .iter()
                .filter_map(|d| match d.geometry {
                    Geometry::CarBody { car, .. }
                    | Geometry::WheelSprite { car, .. } => Some(car),
                    _ => None,
                })
                .collect();
        assert_eq!(ids, vec![1, 1]);
    }

    #[test]
    fn int05_rain_generates_streaks_and_only_runs_with_sound_environment() {
        let cam = camera(8192, 8192, 4096);
        let rel = ClockOutput::default();
        let rg: Vec<Vec<[i32; 4]>> = Vec::new();
        let mut l = DrawingBinding::default();
        l.rain = Some(Rain {
            on: true,
            density: 300,
            box_: [0, 16384, 0, 16384],
            ..Default::default()
        });
        let mut e = basic_state(&cam, &rel, &rg);
        l.frame(&mut e);
        assert!(l
            .output
            .iter()
            .all(|p| !matches!(p, Primitive::StreakRain { .. })));
        let mut e = basic_state(&cam, &rel, &rg);
        e.environment_sound = true;
        l.frame(&mut e);
        assert!(l
            .output
            .iter()
            .any(|p| matches!(p, Primitive::StreakRain { .. })));
        assert!(l
            .from_step(Step::Sound)
            .any(|p| matches!(p, Primitive::ClassRain { .. })));
    }

}
