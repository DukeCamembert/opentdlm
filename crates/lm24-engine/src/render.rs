//! Drawing: the engine's scene description, an ordered list of drawables (geometry, resolved
//! material and texture, transparency mode, billboard flag and transform) in the original's order.
//!
//! Pure Rust, without Bevy or a GPU: this produces what to draw, not the drawing.
//! `lm24-render-bevy` and `lm24-app` present it.
//!
//! # The order (`RaceRender`, `0x4584a0`)
//!
//! 1. camera (from `lm24-app`, not geometry)
//! 2. sky: `DrawSky` (`0x45a130`), 5 bands (`SKY1`..`SKY5`)
//! 3. grid: `DrawTrackTiles` (`0x461ad0`) → `DrawTrackTile` (`0x460fc0`), per cell and per material
//! 4. world objects: panels, wheels and car bodies
//! 5. the alpha bucket (`g_dwGfxDrawAlphas`)
//! 6. the sun and the lens flare

use std::collections::BTreeMap;
use std::fmt::Write as _;

use lm24_data::colour::Rgb;
use lm24_data::race_drawing::{PassState, Pass as EnginePass};
use lm24_data::edge_objects::{Board, ALPHA_MODE_80, OPAQUE_MODE};
use lm24_data::tex_cars::CarTexFile;
use lm24_data::tex_passes::TRANSPARENT_KIND;
use lm24_data::trk::RecordMaterial;

use crate::car::{
    light_scale, scene_hour, light_of_one_track, transparency_mode,
    drawing_sun, Car, MaterialClass, CarFace, TransparencyMode, InWorld,
    Pose, TextureResolution,
};
use crate::world::{
    face_texture, panel_texture, CellFace, World, Fog, Textures,
    TEX_ID_MINIMUM, 
};


/// How many sky bands `DrawSky` (`0x45a130`) draws: 5 textured quads (`DAT_006f4f60/38/10/88/b0`).
pub const SKY_N_BANDS: usize = 5;

/// Names of the 5 bands in `DrawSky` order (`DAT_006f4f60/38/10/88/b0`).
pub const BAND_NAMES: [&str; SKY_N_BANDS] = ["SKY3", "SKY2", "SKY1", "SKY4", "SKY5"];

/// Names in the order of the images of a `sky2.dat` group: `LoadSky` copies them to
/// `DAT_100cbd20..30`, which `LoadTrackTextures` (`0x100054d0`) binds to `SKY1..SKY5` by name.
pub const NAMES_IN_SKY_DAT: [&str; SKY_N_BANDS] = ["SKY1", "SKY2", "SKY3", "SKY4", "SKY5"];

/// `LoadSky` (`d3ddll.dll` `0x10005f30`): replaces the pixels of `SKY1..SKY5` in the `.tex` with
/// the 5 images of group `group` of `Data\Gfx\sky2.dat`.
///
/// With `high` (the menu's *HD Sky*, **improvement**) it reads `sky4.dat`: the same group at twice
/// the resolution, which the original `LoadSky` opens with `+0x20e28 = 2`. The textures take the
/// size of the images (the sky UVs go from 0 to 1).
pub fn swap_sky_by_sky_dat(
    tex: &mut lm24_data::tex::TexFile,
    data: &std::path::Path,
    group: u32,
    high: bool,
) -> Result<usize, String> {
    let file = if high { "sky4.dat" } else { "sky2.dat" };
    let dat = lm24_data::gfx_dat::GfxDat::open(data.join("Gfx").join(file))
        .map_err(|e| format!("{file}: {e}"))?;
    let first = group as usize * SKY_N_BANDS;
    let mut swapped = 0;
    for (k, name) in NAMES_IN_SKY_DAT.iter().enumerate() {
        let Some(img) = dat.image(first + k) else {
            return Err(format!("{file} without image {}", first + k));
        };
        let Some(i) = tex
            .textures
            .iter()
            .position(|t| t.name().eq_ignore_ascii_case(name))
        else {
            continue;
        };
        let t = &tex.textures[i];
        let (w, h) = (u32::from(img.width), u32::from(img.height));
        let rgba = img.rgba8_how_load_sky(dat.data());
        let replaced = if high {
            // `sky4.dat` has twice each side of the `.tex` `SKY1..SKY5`.
            if (w, h) != (t.width * 2, t.height * 2) {
                return Err(format!(
                    "{name}: {}x{} in the .tex, {w}x{h} in {file}",
                    t.width, t.height
                ));
            }
            tex.replace_rgba_with_size(i, w, h, rgba)
        } else {
            if (w, h) != (t.width, t.height) {
                return Err(format!(
                    "{name}: {}x{} in the .tex, {w}x{h} in {file}",
                    t.width, t.height
                ));
            }
            tex.replace_rgba(i, rgba)
        };
        if replaced {
            swapped += 1;
        }
    }
    Ok(swapped)
}

/// `0x70681c = ftol(0x11 << 13)`: half edge of the sky box.
pub const SKY_HW: i32 = 139_264;
/// `0x706818 = 0x70681c >> 1`: height of the sky box.
pub const SKY_H: i32 = 69_632;
/// Vertices (corner indices) of the 5 textured bands, in order v0..v3.
pub const BAND_SKY: [[usize; 4]; SKY_N_BANDS] = [
    [1, 0, 2, 3],
    [0, 4, 6, 2],
    [4, 5, 7, 6],
    [5, 1, 3, 7],
    [6, 7, 3, 2],
];
/// Sixth quad (flat, untextured, `0x44af00`).
pub const BACKGROUND_SKY: [usize; 4] = [5, 4, 0, 1];

/// `FUN_00453080`: `out[k] = (sum_j M[k][j] * v[j]) >> 12`, without translation.
pub fn rotate_corner(m: &[i16; 9], v: [i32; 3]) -> [i32; 3] {
    let mut o = [0i32; 3];
    for (k, ok) in o.iter_mut().enumerate() {
        let s: i64 = (0..3).map(|j| m[k * 3 + j] as i64 * v[j] as i64).sum();
        *ok = (s >> 12) as i32;
    }
    o
}

/// The 8 rotated corners: `x = ±hw`, `y = h*(bit1)` (0 or h), `z = ±hw`; for `i > 3` (z = +hw) `y
/// -= d` (`0x6fd41c`). Frame: the game camera's (z forward).
pub fn sky_corners(m: &[i16; 9], d: i32) -> [[i32; 3]; 8] {
    let mut c = [[0i32; 3]; 8];
    for (i, ci) in c.iter_mut().enumerate() {
        let x = (((i & 1) as i32) * 2 - 1) * SKY_HW;
        let mut y = SKY_H + ((((i >> 1) & 1) as i32) - 1) * SKY_H;
        let z = ((((i >> 2) & 1) as i32) * 2 - 1) * SKY_HW;
        if i > 3 {
            y -= d;
        }
        *ci = rotate_corner(m, [x, y, z]);
    }
    c
}

/// The faces of the sky box on the world axes, relative to the camera position, in game units
/// (`u`), with `d` = `0x6fd41c` (the camera height in `u`).
pub fn sky_faces(d: i32) -> ([[[f32; 3]; 4]; SKY_N_BANDS], [[f32; 3]; 4]) {
    let id: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
    let cs = sky_corners(&id, d);
    let f = |i: usize| [cs[i][0] as f32, cs[i][1] as f32, cs[i][2] as f32];
    (BAND_SKY.map(|b| b.map(f)), BACKGROUND_SKY.map(f))
}

#[cfg(test)]
mod sky_tests_box {
    use super::*;

    #[test]
    fn each_band_has_4_expected_indices() {
        assert_eq!(BAND_SKY[0], [1, 0, 2, 3]);
        assert_eq!(BAND_SKY[1], [0, 4, 6, 2]);
        assert_eq!(BAND_SKY[2], [4, 5, 7, 6]);
        assert_eq!(BAND_SKY[3], [5, 1, 3, 7]);
        assert_eq!(BAND_SKY[4], [6, 7, 3, 2]);
        assert_eq!(BACKGROUND_SKY, [5, 4, 0, 1]);
        for b in BAND_SKY.iter().chain(std::iter::once(&BACKGROUND_SKY)) {
            assert!(b.iter().all(|&i| i < 8));
        }
    }

    #[test]
    fn d_lowers_side_z_more_sky() {
        let (bands, background) = sky_faces(1578);
        for c in background {
            let expected = if c[2] > 0.0 { -1578.0 } else { 0.0 };
            assert_eq!(c[1], expected, "{c:?}");
        }
        assert!(bands[2].iter().all(|c| c[1] == -1578.0 || c[1] == SKY_H as f32 - 1578.0));
    }
}

/// The alpha the original sets for material mode 1 (`material + 7 = 1`): `SetAlpha(1, 0xffffff80)`
/// (`0x4580a5`).
pub const MODE_1_ALPHA: u8 = 0x80;

/// Wheel parts of a car: `DrawObjectQuads` (`0x45fba0`) is called 4 times with
/// `object+0x104/108/10c/110`.
pub const WHEELS_PER_CAR: usize = 4;


/// The `RaceRender` phase of a drawable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// The sky (the 5 bands of `DrawSky`).
    Sky,
    /// The track grid (`DrawTrackTiles`, per cell).
    Grid,
    /// World objects: panels drawn immediately, the 4 wheels of each car and the bodies (base pass
    /// and the object's second alpha pass).
    Objects,
    /// Accumulated transparencies (the alpha bucket, `g_dwGfxDrawAlphas`).
    Transparencies,
    /// The sun and the lens flare.
    Sun,
}

impl Phase {
    /// An order number.
    pub fn order(self) -> u8 {
        match self {
            Phase::Sky => 0,
            Phase::Grid => 1,
            Phase::Objects => 2,
            Phase::Transparencies => 3,
            Phase::Sun => 4,
        }
    }

    /// All phases, in the original's order.
    pub fn all() -> [Phase; 5] {
        [
            Phase::Sky,
            Phase::Grid,
            Phase::Objects,
            Phase::Transparencies,
            Phase::Sun,
        ]
    }
}

/// The pass of a drawable (`lm24_data::race_drawing::Pass`, `0x458adf`…`0x458ff7`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pass {
    /// First pass: normal drawing.
    Base,
    /// Second pass of the track, the lit night version: the second texture (`material + 0x10`) with
    /// alpha = darkness (`0xFF − light`). Drawn right after the `Base` of the same material.
    Lit,
    /// Second pass of the objects: per-object alpha (`SetAlpha(2, object+0xf8)` +
    /// `DrawModelBlend*`; conditions in `race_drawing::PassState`).
    ObjectAlpha,
    /// Third pass: the alpha bucket (`g_dwGfxDrawAlphas`).
    Accumulated,
}


/// Which `.tex` file the texture comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TextureSource {
    /// The track's `.tex` (`Data\trackNN\trackNN.tex`).
    Track,
    /// The cars' `.tex` (`Data\lmcars\lmcars.tex`, the 99 `CarGroupNN`).
    Car,
}

/// The rule that resolved the id. Faces and panels use different rules, and swapping them gives
/// wrong textures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum IdRule {
    /// Face rule: `materials[i].id_from_texture() − 99`.
    Face,
    /// Panel rule: `id − 99` directly (the id is already an engine id).
    Panel,
    /// The texture name in the `.tex` (the sky: `SKY1..SKY5`).
    Name,
    /// The texture index of `lmcars.tex` (`u16` at `+0x04` of the car's material record).
    Car,
    /// No rule applies (the sun, a flat primitive).
    NotIfApplies,
}

/// Result of resolving a texture id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Response {
    /// Resolved: the index in the `.tex` (0-based).
    Resolved {
        /// Position of the texture in the `.tex` (file order).
        index: usize,
    },
    /// The texture is bound outside `DrawObjectQuads` (the wheel sprite). The drawing side chooses;
    /// not an error.
    NotProved,
    /// Untextured by design (the sun, the smooth groups).
    WithoutTexture,
    /// The rule applied but gave no answer: a bug on our side.
    Failed,
}

impl Response {
    /// Whether it has no answer (only [`Response::Failed`] counts).
    pub fn without_response(self) -> bool {
        matches!(self, Response::Failed)
    }

    /// The index in the `.tex`, when resolved.
    pub fn index(self) -> Option<usize> {
        match self {
            Response::Resolved { index } => Some(index),
            _ => None,
        }
    }
}

/// A resolved texture: where it is, by which rule, its name and colour key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTexture {
    /// The source `.tex`.
    pub font: TextureSource,
    /// The rule that gave the index.
    pub rule: IdRule,
    /// The result.
    pub response: Response,
    /// The engine id (`99 + index`), when the original id was one.
    pub engine_id: Option<i32>,
    /// The name in the `.tex`.
    pub name: Option<String>,
    /// The colour key (Glide's chroma key), if any.
    pub key_color: Option<(u8, u8, u8)>,
    /// Width and height in the `.tex` (0 if not resolved).
    pub size: (u32, u32),
}

impl ResolvedTexture {
    /// A texture a rule could not resolve.
    pub fn failed(font: TextureSource, rule: IdRule) -> Self {
        Self {
            font,
            rule,
            response: Response::Failed,
            engine_id: None,
            name: None,
            key_color: None,
            size: (0, 0),
        }
    }

    /// A texture that does not apply (dark, unproven or smooth).
    pub fn without_texture(
        font: TextureSource,
        rule: IdRule,
        response: Response,
        engine_id: Option<i32>,
    ) -> Self {
        debug_assert!(!response.without_response());
        Self {
            font,
            rule,
            response,
            engine_id,
            name: None,
            key_color: None,
            size: (0, 0),
        }
    }

    /// Whether it has no answer (a bug on our side).
    pub fn without_response(&self) -> bool {
        self.response.without_response()
    }

    /// The index in the `.tex`, if any.
    pub fn index(&self) -> Option<usize> {
        self.response.index()
    }

    /// Whether the texture has a colour key (the second source of transparency).
    pub fn has_color_key(&self) -> bool {
        self.key_color.is_some()
    }
}

impl<'a> Textures<'a> {
    /// The texture at index `i` (0-based), as the scene wants it.
    pub fn index_resolved(
        &self,
        i: usize,
        font: TextureSource,
        rule: IdRule,
    ) -> ResolvedTexture {
        match self.tex.textures.get(i) {
            Some(t) => ResolvedTexture {
                font,
                rule,
                response: Response::Resolved { index: i },
                engine_id: Some(i as i32 + 99),
                name: Some(t.name()),
                key_color: t.color_key_rgb(),
                size: (t.width, t.height),
            },
            None => ResolvedTexture::failed(font, rule),
        }
    }

    /// The texture of engine id `id` (`99 + .tex index`): the panel rule, without any table.
    pub fn resolved_of_id(
        &self,
        id: i32,
        font: TextureSource,
        rule: IdRule,
    ) -> ResolvedTexture {
        match panel_texture(id) {
            Some(i) => {
                let mut t = self.index_resolved(i, font, rule);
                if t.without_response() {
                    t.engine_id = Some(id);
                }
                t
            }
            None => {
                let mut t = ResolvedTexture::failed(font, rule);
                t.engine_id = Some(id);
                t
            }
        }
    }

    /// `.tex` index of the texture with this name (cut at NUL, case-insensitive); used by the sky.
    pub fn index_per_name(&self, name: &str) -> Option<usize> {
        self.tex
            .textures
            .iter()
            .position(|t| t.name().eq_ignore_ascii_case(name))
    }
}


/// Transparency mode of a drawable (both sources combined).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Mode {
    /// No transparency.
    Opaque,
    /// Cutout by the texture's colour key (Glide's chroma key).
    Crop,
    /// Fixed alpha per vertex (`SetAlpha(1, v)`; mode 1 uses [`MODE_1_ALPHA`], darkness uses the
    /// second pass).
    FixedAlpha(u8),
    /// Alpha blending (the alpha bucket / `DrawModelBlend*`).
    Mix,
    /// Smooth (an untextured car group): `DrawPrim` with the per-vertex colour of table `+0xc0`.
    Smooth,
}
/// Geometry of a drawable. The indices point into their source (the cell, the panel list, the car
/// geometry): no vertices are copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Geometry {
    /// A sky band (`0..N_BANDS_OF_SKY`).
    SkyBand {
        /// Band index, in `DrawSky` order.
        band: usize,
    },
    /// Consecutive faces of a track cell with the same material: indices into the cell's faces.
    /// This is the "group" of `DrawTrackTile`, which changes material when `+0x10` changes.
    Cell {
        /// Cell index (stream order; `cells[k]`).
        cell: usize,
        /// Face indices, in file order.
        faces: Vec<usize>,
    },
    /// A trackside panel (billboard): an index into the track's panels. The width applies on
    /// screen; `lm24_data::edge_objects::corners` builds the 4 corners.
    Panel {
        /// Index in [`Track::panels`].
        index: usize,
    },
    /// Consecutive body faces with the same material: indices into `Car::geometry()`.
    CarBody {
        /// Index of the car in the vector passed to [`mount`].
        car: usize,
        /// Indices into `Car::geometry()`.
        faces: Vec<usize>,
        /// Per-corner colour of the textured faces (one per face of `faces`, same order): the
        /// `+0xc0` colour that `DrawModelMeshDirect` (`0x449a70`) writes per vertex and Glide
        /// multiplies by the texture.
        colors: Option<Vec<[[u8; 3]; 3]>>,
    },
    /// A car's wheel sprite (a quad in YZ): `Car::wheels[wheel]` and the pose give the centre
    /// (`Pose::sprite_center`).
    WheelSprite {
        /// Car index.
        car: usize,
        /// Wheel index; the order is front left, front right, rear left, rear right.
        wheel: usize,
    },
    /// The sun and lens flare (8 radial quads, `g_dwGfxDrawPrim(6,…)`).
    Sun,
}

/// One thing to draw, with its material resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawable {
    /// The phase.
    pub phase: Phase,
    /// The pass.
    pub pass: Pass,
    /// What is drawn.
    pub geometry: Geometry,
    /// The resolved texture.
    pub material: ResolvedTexture,
    /// The second texture (lit pass; `material + 0x10`), used only by the track.
    pub second_texture: Option<ResolvedTexture>,
    /// Transparency mode.
    pub mode: Mode,
    /// Whether it is a billboard (faces the camera).
    pub billboard: bool,
    /// Material colour (`+0x00..+0x02` of the record; only the `Blend` drawing functions read it).
    pub color: [u8; 3],
    /// Local → world transform: `Some` for cars (the pose), `None` for what is already in world
    /// space.
    pub transform: Option<InWorld>,
}

impl Drawable {
    /// Whether the texture has no answer (a bug on our side).
    pub fn without_response(&self) -> bool {
        self.material.without_response()
            || self
                .second_texture
                .as_ref()
                .map_or(false, |t| t.without_response())
    }
}


/// The scene description: the ordered drawables plus the environment (sky, fog) and the darkness.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    /// Sky quad colour (`slot 28` of `track.coN`), not the clear colour.
    pub sky: Option<Rgb>,
    /// Clear colour (`slot 31` of the `.coN`), to be used as the background (`FUN_004669E0` →
    /// `0x6FD95F/960/961`).
    pub clear: Option<Rgb>,
    /// Fog of the weather condition (`WCOND` in the `.ws`).
    pub fog: Option<Fog>,
    /// Darkness (`0xFF − light`, `DAT_006c9c7c`): `0` by day, about 255 at night.
    pub darkness: u8,
    /// The drawables, in the original's order.
    pub drawables: Vec<Drawable>,
    /// Lit palette of each cell (`cell_colors[k]` = cell `k`): the per-vertex colour of the track
    /// faces (`palette[colour index]`, `FUN_0044fa50`); see [`cell_lit_palette`]. Empty = no
    /// colour.
    pub cell_colors: Vec<Vec<[u8; 3]>>,
}

impl Scene {
    /// How many drawables have no answer (a bug on our side).
    pub fn without_response(&self) -> usize {
        self.drawables.iter().filter(|d| d.without_response()).count()
    }

    /// The drawables of a phase.
    pub fn from_phase(&self, phase: Phase) -> impl Iterator<Item = &Drawable> {
        self.drawables.iter().filter(move |d| d.phase == phase)
    }

    /// The phases present, in order, without repeats.
    pub fn phases(&self) -> Vec<Phase> {
        let mut out: Vec<Phase> = Vec::new();
        for d in &self.drawables {
            if out.last() != Some(&d.phase) {
                out.push(d.phase);
            }
        }
        out
    }

    /// Whether the list is in non-decreasing phase order.
    pub fn phases_in_order(&self) -> bool {
        self.drawables
            .windows(2)
            .all(|w| w[0].phase.order() <= w[1].phase.order())
    }

    /// How many billboards there are (panels + wheels).
    pub fn n_billboards(&self) -> usize {
        self.drawables.iter().filter(|d| d.billboard).count()
    }

    /// How many textures each rule resolved.
    pub fn by_rule(&self) -> BTreeMap<IdRule, usize> {
        let mut out = BTreeMap::new();
        for d in &self.drawables {
            for t in std::iter::once(&d.material).chain(d.second_texture.iter()) {
                if !t.without_response() {
                    *out.entry(t.rule).or_insert(0) += 1;
                }
            }
        }
        out
    }

    /// A text summary in numbers, for tests and the startup log.
    pub fn summary(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(
            s,
            "scene: {} drawables ({} billboards), darkness {}, sky {:?}, fog {:?}",
            self.drawables.len(),
            self.n_billboards(),
            self.darkness,
            self.sky,
            self.fog
        );
        for phase in Phase::all() {
            let d: Vec<&Drawable> = self.from_phase(phase).collect();
            if d.is_empty() {
                continue;
            }
            let base = d.iter().filter(|x| x.pass == Pass::Base).count();
            let lit = d.iter().filter(|x| x.pass == Pass::Lit).count();
            let alpha = d.iter().filter(|x| x.pass == Pass::ObjectAlpha).count();
            let acum = d.iter().filter(|x| x.pass == Pass::Accumulated).count();
            let _ = writeln!(
                s,
                "  {:?}: {} (base {base}, lit {lit}, object alpha {alpha}, accumulated {acum})",
                phase,
                d.len()
            );
        }
        let _ = write!(s, "  textures:");
        for (rule, n) in self.by_rule() {
            let _ = write!(s, "{rule:?} {n}, ");
        }
        let _ = write!(s, "no answer {}", self.without_response());
        s
    }
}

/// A car in the scene: the model, the pose (which places it in the world) and its `.tex`.
#[derive(Debug, Clone, Copy)]
pub struct CarInScene<'a> {
    /// The car model (`lmcars.trk`).
    pub car: &'a Car,
    /// The resolved pose (position, orientation and the 4 wheel mounts).
    pub pose: &'a Pose,
    /// `lmcars.tex` (the 99 `CarGroupNN`).
    pub textures: &'a CarTexFile,
    /// Race number of the car (`0` = the player, `k + 1` = opponent `k`). Not the list position:
    /// without a player car (demo, type 8) the list starts at `1`.
    pub index: usize,
}


/// Builds the scene of a world and its cars, in the original's order.
///
/// `darkness` is `0xFF − light` (`DAT_006c9c7c`): `0` means no second pass; above 0 the lit night
/// version is added. `passes` holds the conditions of the object passes.
pub fn mount(
    world: &World,
    textures: &Textures<'_>,
    cars: &[CarInScene<'_>],
    darkness: u8,
    passes: &PassState,
) -> Scene {
    let track = &world.track;
    let mut drawables = Vec::new();
    // The alpha bucket is a separate list: the original fills it during the first and second passes
    // and flushes it at the end (`g_dwGfxDrawAlphas`).
    let mut bucket: Vec<Drawable> = Vec::new();

    // 0. Scene light (used by `FUN_0045efc0`). `track.coN` gives the sun (`slot 7`) and the sky
    //   ambient (`slot 19`); the day factor is `1 − darkness/255` (`DAT_006fd79c = trunc(f·255)`).
    let (light, direction) = light_is_object_direction(world, darkness);
    // Light of the track cells (`DrawObjectSprites` → `FUN_0045f780` + `FUN_0045e870`), with the
    // scene base (`0x7067e2 = 0x6fd90a..`) and the ambient of `slot 2`.
    let track_environment = world.weather.track_environment.unwrap_or(DEFAULT_TRACK_ENVIRONMENT);
    let ink = world
        .weather
        .ink
        .map(|c| [c.r, c.g, c.b])
        .unwrap_or([128, 128, 128]);
    let cell_colors = cell_palettes(track, &light, direction, track_environment, ink);

    // 1. The sky (`DrawSky`: 5 bands).
    for band in 0..SKY_N_BANDS {
        let name = BAND_NAMES[band];
        let material = match textures.index_per_name(name) {
            Some(i) => textures.index_resolved(i, TextureSource::Track, IdRule::Name),
            None => ResolvedTexture::failed(TextureSource::Track, IdRule::Name),
        };
        drawables.push(Drawable {
            phase: Phase::Sky,
            pass: Pass::Base,
            geometry: Geometry::SkyBand { band },
            material,
            second_texture: None,
            // `DrawSky` sets alpha to 0 and turns the z-buffer on; the bands are opaque.
            mode: Mode::Opaque,
            billboard: false,
            color: [0xFF, 0xFF, 0xFF],
            transform: None,
        });
    }

    // 2. The track grid (`DrawTrackTiles` → `DrawTrackTile`). Cells are in stream order
    //   (`cells[k]`).
    for (ci, cell) in track.cells.iter().enumerate() {
        if !cell.has_mesh() {
            continue;
        }
        for (raw_material, faces) in races_per_material(&cell.faces) {
            let record = material_record(&track.materials, raw_material);
            let material = resolved_face_texture(textures, &track.materials, raw_material);
            let color = record.map(|m| m.color8()).unwrap_or([0, 0, 0]);
            let mode = record_mode(record, material.has_color_key());
            let code = cell
                .faces
                .get(faces[0])
                .map(|f| f.material_code)
                .unwrap_or(0);
            let second = record
                .and_then(|m| m.second_texture_id())
                // The field is `0` in materials without a second texture (`0xFFFF` is the
                // documented "none"). An id below 99 is not a `.tex` id: the original calls
                // `DrawPrimT` with it and nothing is drawn.
                .filter(|id| *id >= TEX_ID_MINIMUM)
                .map(|id| textures.resolved_of_id(id, TextureSource::Track, IdRule::Panel));

            // The base is drawn now unless the material sends it to the alpha bucket (`material + 7
            // != 0` or type `10` in table `DAT_004a7900`).
            let go_to_bucket = race_goes_to_bucket(mode, code);
            if !go_to_bucket || passes.run(EnginePass::AccumulatedAlpha) {
                let d = Drawable {
                    phase: if go_to_bucket {
                        Phase::Transparencies
                    } else {
                        Phase::Grid
                    },
                    pass: if go_to_bucket {
                        Pass::Accumulated
                    } else {
                        Pass::Base
                    },
                    geometry: Geometry::Cell {
                        cell: ci,
                        faces: faces.clone(),
                    },
                    material,
                    second_texture: second.clone(),
                    mode,
                    billboard: false,
                    color,
                    transform: None,
                };
                if go_to_bucket {
                    bucket.push(d);
                } else {
                    drawables.push(d);
                }
            }

            // Second pass (the lit night version): only with a second texture and darkness on
            // (`material[+0x10] != 0xFFFF && DAT_006c9c7c > 0`). Drawn right after, as in
            // `DrawTrackTile`.
            if darkness > 0 {
                if let Some(t2) = second {
                    drawables.push(Drawable {
                        phase: Phase::Grid,
                        pass: Pass::Lit,
                        geometry: Geometry::Cell {
                            cell: ci,
                            faces: faces.clone(),
                        },
                        material: t2,
                        second_texture: None,
                        // `SetAlpha(1, darkness)`.
                        mode: Mode::FixedAlpha(darkness),
                        billboard: false,
                        // The second pass is white (the original forces 0xFF).
                        color: [0xFF, 0xFF, 0xFF],
                        transform: None,
                    });
                }
            }
        }
    }

    // 3. Trackside panels. The original walks the object list `DAT_006fb78c` in two levels; here
    //   the panels come in cell order.
    for (pi, q) in track.panels.iter().enumerate() {
        let material = match q.texture {
            Some(id) => textures.resolved_of_id(id, TextureSource::Track, IdRule::Panel),
            None => ResolvedTexture::failed(TextureSource::Track, IdRule::Panel),
        };
        let mode = panel_mode(q, material.has_color_key());
        let d = Drawable {
            phase: Phase::Objects,
            pass: Pass::Base,
            geometry: Geometry::Panel { index: pi },
            material,
            // The panel drawing function never reads `material + 0x10`.
            second_texture: None,
            mode,
            billboard: true,
            color: q.color,
            transform: None,
        };
        if d.mode == Mode::Opaque || d.mode == Mode::Crop {
            // Mode 0 is drawn now (the cutout comes from the texture).
            drawables.push(d);
        } else if passes.run(EnginePass::AccumulatedAlpha) {
            // Mode ≠ 0 goes to the alpha bucket and is drawn in the third pass.
            bucket.push(Drawable {
                phase: Phase::Transparencies,
                pass: Pass::Accumulated,
                ..d
            });
        }
    }

    // 4. The cars. The original's order per object is sprites → shadow → overlay → the 4 wheels →
    //   the body.
    for c in cars {
        // The car's race number ([`CarInScene::index`]), not its position in the list of visible
        // cars.
        let ci = c.index;
        // `LM24_NO_WHEELS=1`: does not draw the wheel sprites (debugging).
        let with_wheels = std::env::var("LM24_NO_WHEELS").ok().as_deref() != Some("1");
        for ri in 0..WHEELS_PER_CAR.min(c.car.wheels.len()) {
            if !with_wheels {
                break;
            }
            let material = ResolvedTexture::without_texture(
                TextureSource::Car,
                IdRule::NotIfApplies,
                Response::NotProved,
                None,
            );
            drawables.push(Drawable {
                phase: Phase::Objects,
                pass: Pass::Base,
                geometry: Geometry::WheelSprite {
                    car: ci,
                    wheel: ri,
                },
                material,
                second_texture: None,
                // The original draws several quads per wheel (dark, textured, object colour,
                // alpha); here only one is given.
                mode: Mode::Crop,
                billboard: true,
                color: [0xFF, 0xFF, 0xFF],
                transform: Some(c.pose.in_world),
            });
        }

        let geometry = c.car.geometry();
        // The colour of each face: table `+0xc0` rebuilt from the `c52` flow (`FUN_0045efc0`). It
        // must be part of the run key, because two smooth faces of different colours cannot share a
        // run.
        let color_choice = environment_smooth_color();
        let with_flow = color_choice == SmoothColor::Flow;
        // Only the black table groups without the colour in the key, to allow comparing drawable
        // counts.
        let separate_per_color = color_choice != SmoothColor::Black;
        let lit_table: Option<Vec<[u8; 3]>> = if with_flow {
            // The light uses the original's `base[0]`, not the "physical" direction: the file's
            // normals have the opposite vertical sign.
            let m = Car::matrix_to_sun(&c.pose.in_world, drawing_sun(direction));
            Some(c.car.color_table(&m, &light))
        } else {
            None
        };
        let colors: Vec<[u8; 3]> = geometry
            .iter()
            .map(|f| car_face_color(c.car, f, separate_per_color, lit_table.as_deref()))
            .collect();
        // Per-corner colour of the textured faces: the `+0xc0` table indexed by each corner
        // (`DrawModelMeshDirect` `0x449a70`: `color = table[+0x60[i].color]`).
        let corner_color = |t: &[[u8; 3]], i: u16| t.get(i as usize).copied().unwrap_or([0, 0, 0]);
        let colors_per_corner: Vec<[[u8; 3]; 3]> = geometry
            .iter()
            .map(|f| match lit_table.as_deref() {
                Some(t) => f.triangle.color_indices.map(|i| corner_color(t, i)),
                None => f.colors,
            })
            .collect();
        let seconds_colors: Vec<Option<[[u8; 3]; 3]>> = geometry
            .iter()
            .map(|f| {
                f.second.map(|s| match lit_table.as_deref() {
                    Some(t) => s.color_indices.map(|i| corner_color(t, i)),
                    None => s.colors,
                })
            })
            .collect();
        for (class, resolution, face_color, faces) in
            car_races(&geometry, &colors, separate_per_color)
        {
            let (material, mode, color) = car_texture(c, class, resolution, face_color);
            // Only textured groups carry per-corner colour; smooth and transparent ones use the
            // flat drawable colour.
            let group_colors: Option<Vec<[[u8; 3]; 3]>> = (class == MaterialClass::Textured
                && color_per_vertex()
                && lit_table.is_some())
            .then(|| {
                let mut v: Vec<[[u8; 3]; 3]> = faces.iter().map(|f| colors_per_corner[*f]).collect();
                v.extend(faces.iter().filter_map(|f| seconds_colors[*f]));
                v
            });
            drawables.push(Drawable {
                phase: Phase::Objects,
                pass: Pass::Base,
                geometry: Geometry::CarBody {
                    car: ci,
                    faces: faces.clone(),
                    colors: group_colors.clone(),
                },
                material: material.clone(),
                second_texture: None,
                mode,
                billboard: false,
                color,
                transform: Some(c.pose.in_world),
            });

            // Second pass of the objects: the walk is repeated with the object alpha (`SetAlpha(2,
            // object+0xf8)` + `DrawModelBlend*`), only for mode 0 objects.
            if passes.run(EnginePass::ObjectAlpha) {
                drawables.push(Drawable {
                    phase: Phase::Objects,
                    pass: Pass::ObjectAlpha,
                    geometry: Geometry::CarBody {
                        car: ci,
                        faces: faces.clone(),
                        colors: group_colors,
                    },
                    material,
                    second_texture: None,
                    mode: Mode::Mix,
                    billboard: false,
                    color,
                    transform: Some(c.pose.in_world),
                });
            }
        }
    }

    // 6. The alpha bucket (third pass, `g_dwGfxDrawAlphas`) and the sun.
    drawables.append(&mut bucket);

    drawables.push(Drawable {
        phase: Phase::Sun,
        pass: Pass::Base,
        geometry: Geometry::Sun,
        material: ResolvedTexture::without_texture(
            TextureSource::Track,
            IdRule::NotIfApplies,
            Response::WithoutTexture,
            None,
        ),
        second_texture: None,
        mode: Mode::Mix,
        billboard: false,
        color: [0xFF, 0xFF, 0xFF],
        transform: None,
    });

    Scene {
        sky: world.weather.sky,
        clear: world.weather.clear,
        fog: world.weather.fog,
        darkness,
        drawables,
        cell_colors,
    }
}

/// Scene light of the objects and the physical sun direction, as [`mount`] gives them to the cars;
/// the app uses them to relight cars every frame (`SetupObjectRender`).
pub fn light_is_object_direction(world: &World, darkness: u8) -> (crate::car::LightQ12, [i32; 3]) {
    let sky_environment = lm24_data::colour_map::SKY_ENVIRONMENT;
    let sun = world
        .weather
        .sun
        .map(|c| [c.r, c.g, c.b])
        .unwrap_or([255, 255, 255]);
    let day_factor = 1.0 - darkness as f64 / 255.0;
    let mut light = light_scale(light_of_one_track(sun, sky_environment, day_factor));
    // The third column (`0x6fd8fc/902/908`) is written and then cleared when the clock is
    // recomputed (`FUN_004669e0` `0x4671d2..0x467203`): in the race it is always 0.
    for c in light.iter_mut() {
        c[2] = 0;
    }
    (light, weather_sun_direction(&world.weather))
}

/// The scene light as the clock leaves it (`FUN_004669e0`, step 9): the sun column is
/// `0x6fd8f8/8fe/904` (`sky`, already `<< 6`); column 1 is never written and column 2 is cleared
/// (`0x4671d2`).
pub fn clock_light(sky: [u16; 3]) -> crate::car::LightQ12 {
    light_scale(sky.map(|v| [i32::from(v as i16), 0, 0]))
}

/// Physical sun direction from the clock's scene base (`0x6fd90a/90c/90e`, `y` down): the inverse
/// of [`crate::car::sun_base`].
pub fn clock_direction(sun: [i16; 3]) -> [i32; 3] {
    [i32::from(sun[0]), -i32::from(sun[1]), i32::from(sun[2])]
}

/// The lit palette of every cell (`cell_colors`).
pub fn cell_palettes(
    track: &crate::world::Track,
    light: &crate::car::LightQ12,
    direction: [i32; 3],
    environment: i32,
    ink: [u8; 3],
) -> Vec<Vec<[u8; 3]>> {
    let sun_base = drawing_sun(direction);
    track
        .cells
        .iter()
        .map(|c| cell_lit_palette(c, &track.normal, sun_base, light, environment, ink))
        .collect()
}

/// Physical sun direction from the weather's time and azimuth (`slot 5`) (`FUN_004669E0`).
pub fn weather_sun_direction(weather: &crate::world::Weather) -> [i32; 3] {
    lm24_data::colour_map::sun_vector(
        scene_hour(weather.seconds_hour),
        lm24_data::race_24h::DEFAULT_SUNRISE,
        lm24_data::race_24h::DEFAULT_SUNSET,
        weather.sun_azimuth,
    )
}

/// Track ambient without a `.coN` (`slot 2` of `track.co1`: 100).
pub const DEFAULT_TRACK_ENVIRONMENT: i32 = 100;

/// A cell palette as the original leaves it per frame (`DrawObjectSprites` `0x45fa90`):
///
/// 1. the file palette (`ca`, `FUN_00455540`);
/// 2. `FUN_0045f780`: `palette[i] = min(255, rgb · ink >> 7)` for the listed indices;
/// 3. `FUN_0045e870`: adds the light through the normals.
pub fn cell_lit_palette(
    c: &crate::world::Cell,
    normal: &[[i16; 3]],
    sun_base: [i32; 3],
    light: &crate::car::LightQ12,
    environment: i32,
    ink: [u8; 3],
) -> Vec<[u8; 3]> {
    color_lit_palette(&c.colors, normal, sun_base, light, environment, ink)
}

/// [`cell_lit_palette`] with only the cell's colours (the app keeps them to repaint the track when
/// the clock light changes).
pub fn color_lit_palette(
    c: &crate::world::CellColors,
    normal: &[[i16; 3]],
    sun_base: [i32; 3],
    light: &crate::car::LightQ12,
    environment: i32,
    ink: [u8; 3],
) -> Vec<[u8; 3]> {
    let mut t = c.palette.clone();
    for r in &c.records_g {
        if let Some(slot) = t.get_mut(r.index as usize) {
            *slot = [0, 1, 2].map(|k| ((r.rgb[k] as u32 * ink[k] as u32) >> 7).min(0xff) as u8);
        }
    }
    let m: crate::car::MatrixQ12 = [sun_base, [0; 3], [0; 3]];
    for g in &c.groups {
        let mut color = g.color;
        for &raw in &g.raw_values {
            if raw & 0x8000 == 0 {
                if let Some(slot) = t.get_mut(raw as usize) {
                    *slot = color;
                }
            } else if let Some(n) = normal.get((raw & 0x7fff) as usize) {
                color = crate::car::light_per_normal_with_base(*n, &m, light, g.color, environment);
            }
        }
    }
    t
}


/// Material record `i` of the `.trk` table.
fn material_record(materials: &[RecordMaterial], i: i32) -> Option<&RecordMaterial> {
    usize::try_from(i).ok().and_then(|i| materials.get(i))
}

/// Texture of a track face (the face rule, never the panel one).
fn resolved_face_texture(
    textures: &Textures<'_>,
    materials: &[RecordMaterial],
    material: i32,
) -> ResolvedTexture {
    match face_texture(materials, material) {
        Some(i) => textures.index_resolved(i, TextureSource::Track, IdRule::Face),
        None => {
            let mut t = ResolvedTexture::failed(TextureSource::Track, IdRule::Face);
            // Keeps what was looked up, so a failure can be diagnosed.
            t.engine_id = material_record(materials, material).map(|m| m.texture_id());
            t
        }
    }
}

/// Mode of a track face: byte `+0x07` of the record decides; otherwise the texture's colour key.
fn record_mode(record: Option<&RecordMaterial>, has_color_key: bool) -> Mode {
    let byte = record.map(|m| m.raw[0x07]).unwrap_or(OPAQUE_MODE);
    match byte {
        OPAQUE_MODE if has_color_key => Mode::Crop,
        OPAQUE_MODE => Mode::Opaque,
        ALPHA_MODE_80 => Mode::FixedAlpha(MODE_1_ALPHA),
        _ => Mode::Mix,
    }
}

/// Mode of a panel (the same byte `+0x07` plus the colour key).
fn panel_mode(q: &Board, has_color_key: bool) -> Mode {
    match q.transparency_mode {
        OPAQUE_MODE if has_color_key => Mode::Crop,
        OPAQUE_MODE => Mode::Opaque,
        ALPHA_MODE_80 => Mode::FixedAlpha(MODE_1_ALPHA),
        _ => Mode::Mix,
    }
}

/// Whether a grid run goes to the alpha bucket instead of being drawn now: the face is type `10` in
/// table `DAT_004a7900` (`& 0x400`) or `material + 7 != 0`.
fn race_goes_to_bucket(mode: Mode, code: u8) -> bool {
    matches!(mode, Mode::FixedAlpha(_) | Mode::Mix) || code == TRANSPARENT_KIND
}

/// (material, faces): runs of faces with the same `+0x10`, in file order.
pub fn races_per_material(faces: &[CellFace]) -> Vec<(i32, Vec<usize>)> {
    let mut out: Vec<(i32, Vec<usize>)> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        match out.last_mut() {
            Some((m, v)) if *m == f.material => v.push(i),
            _ => out.push((f.material, vec![i])),
        }
    }
    out
}

/// Colour of a body face before [`car_texture`] decides. By default, the per-vertex colour of table
/// `+0xc0` (first corner).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmoothColor {
    /// Default: the `c52` flow plus the scene light (`LM24_CAR_SMOOTH_COLOR=normal` is an alias).
    Flow,
    /// The first file group that contains the index, with its flat colour (gives false positives).
    Groups,
    /// Table `+0xc0` as created (black, with only the file's `ca` entries).
    Black,
    /// The material record colour (`+0x18`, `×4`, saturated).
    Material,
}

/// Parses the choice (`None` = variable not set).
pub fn smooth_color(choice: Option<&str>) -> SmoothColor {
    match choice {
        Some("groups") => SmoothColor::Groups,
        Some("black") => SmoothColor::Black,
        Some("material") => SmoothColor::Material,
        _ => SmoothColor::Flow,
    }
}

/// The environment choice (`LM24_CAR_SMOOTH_COLOR`): `None`/`normal` ⇒ [`SmoothColor::Flow`].
pub fn environment_smooth_color() -> SmoothColor {
    smooth_color(std::env::var("LM24_CAR_SMOOTH_COLOR").ok().as_deref())
}

/// Per-vertex colour on textured faces (`LM24_CAR_VERTEX_COLOR=0` turns it off):
/// `DrawModelMeshDirect` (`0x449a70`) passes table `+0xc0` per corner.
pub fn color_per_vertex() -> bool {
    std::env::var("LM24_CAR_VERTEX_COLOR").ok().as_deref() != Some("0")
}

fn car_face_color(
    car: &Car,
    f: &CarFace,
    groups: bool,
    lit_table: Option<&[[u8; 3]]>,
) -> [u8; 3] {
    if let (true, Some(table)) = (groups, lit_table) {
        if f.class == MaterialClass::Smooth {
            return table
                .get(f.triangle.color_index as usize)
                .copied()
                .unwrap_or([0, 0, 0]);
        }
    }
    if groups && f.class == MaterialClass::Smooth {
        car.index_color(f.triangle.color_index)
    } else {
        f.colors[0]
    }
}

/// (class, resolution, colour, faces): body runs with the same material class and texture
/// resolution, in mesh order. The class is part of the key because the original draws each one
/// differently.
fn car_races(
    geometry: &[CarFace],
    colors: &[[u8; 3]],
    separate_per_color: bool,
) -> Vec<(MaterialClass, TextureResolution, [u8; 3], Vec<usize>)> {
    let mut out: Vec<(MaterialClass, TextureResolution, [u8; 3], Vec<usize>)> = Vec::new();
    for (i, f) in geometry.iter().enumerate() {
        let color = colors.get(i).copied().unwrap_or([0, 0, 0]);
        let separate = separate_per_color && f.class == MaterialClass::Smooth;
        match out.last_mut() {
            Some((c, r, cc, v)) if *c == f.class && *r == f.texture && (!separate || *cc == color) => {
                v.push(i)
            }
            _ => out.push((f.class, f.texture, color, vec![i])),
        }
    }
    out
}

/// Texture, mode and colour of a body run. The class decides: only textured groups
/// (`DAT_004a7900[code] & 0x7a3c0`) take the texture.
fn car_texture(
    c: &CarInScene<'_>,
    class: MaterialClass,
    resolution: TextureResolution,
    face_color: [u8; 3],
) -> (ResolvedTexture, Mode, [u8; 3]) {
    // The material record colour (`+0x18`), `×4` and saturated. Smooth groups only use it with
    // `LM24_CAR_SMOOTH_COLOR=material`.
    let material_color = match resolution {
        TextureResolution::Index { material, .. } => c.car.material(material as i32).map(|m| {
            let mut v = m.color;
            for x in v.iter_mut() {
                *x = (*x as u16 * 4).min(0xFF) as u8;
            }
            v
        }),
        _ => None,
    };
    // Smooth groups: `DrawPrim` without texture, with the per-vertex colour of table `+0xc0`.
    if class == MaterialClass::Smooth {
        let color = match std::env::var("LM24_CAR_SMOOTH_COLOR").ok().as_deref() {
            Some("material") => material_color.unwrap_or(face_color),
            _ => face_color,
        };
        return (
            ResolvedTexture::without_texture(
                TextureSource::Car,
                IdRule::Car,
                Response::WithoutTexture,
                None,
            ),
            Mode::Smooth,
            color,
        );
    }
    // Transparent groups: `SetAlpha(1, 0x80)` + `DrawPrim`, without texture.
    if class == MaterialClass::Transparent {
        return (
            ResolvedTexture::without_texture(
                TextureSource::Car,
                IdRule::Car,
                Response::WithoutTexture,
                None,
            ),
            Mode::FixedAlpha(0x80),
            [0xFF, 0xFF, 0xFF],
        );
    }
    let color = material_color.unwrap_or([0, 0, 0]);

    let (material, mode) = match resolution {
        TextureResolution::Index { texture, .. } => {
            let t = match c.textures.textures.get(texture as usize) {
                Some(t) => ResolvedTexture {
                    font: TextureSource::Car,
                    rule: IdRule::Car,
                    response: Response::Resolved {
                        index: texture as usize,
                    },
                    engine_id: None,
                    name: Some(t.name()),
                    key_color: t.color_key_rgb(),
                    size: (t.width, t.height),
                },
                None => ResolvedTexture::failed(TextureSource::Car, IdRule::Car),
            };
            let mode = match transparency_mode(c.textures, texture as usize) {
                TransparencyMode::Opaque => Mode::Opaque,
                TransparencyMode::Crop => Mode::Crop,
                TransparencyMode::Mix => Mode::Mix,
            };
            (t, mode)
        }
        TextureResolution::Invalid { .. } | TextureResolution::TextureOutsideTex { .. } => (
            ResolvedTexture::failed(TextureSource::Car, IdRule::Car),
            Mode::Opaque,
        ),
    };
    (material, mode, color)
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Track;
    use lm24_data::lmcars_body::{
        BodyFace, BodyFaceVertex, BodyMesh, BodyTransform, BodyTriangle, ColorGroup,
    };
    use lm24_data::tex::TexFile;
    use lm24_data::trk::{CellMesh, RecordMaterial};

    use crate::car::{Axis, Side, CarMaterial, Wheel, WheelSprite};
    use crate::world::{mesh_cell, cell_origin, GRID_STEP};


    fn synthetic_tex(names: &[&str]) -> TexFile {
        let mut b = Vec::new();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&[0u8; 1024]);
        b.extend_from_slice(&(names.len() as u32).to_le_bytes());
        for name in names {
            let mut h = [0u8; 0x48];
            h[..name.len()].copy_from_slice(name.as_bytes());
            b.extend_from_slice(&h);
        }
        TexFile::parse(&b).expect("the synthetic .tex should open")
    }

    fn tex_synthetic_car(names: &[&str], with_key_color: bool) -> CarTexFile {
        let mut b = Vec::new();
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&(names.len() as u32).to_le_bytes());
        for name in names {
            let mut h = [0u8; 0x48];
            h[..name.len()].copy_from_slice(name.as_bytes());
            if with_key_color {
                h[0x20..0x24].copy_from_slice(&0x8000_0000u32.to_le_bytes());
            }
            b.extend_from_slice(&h);
        }
        CarTexFile::parse(&b).expect("the synthetic car .tex should open")
    }

    fn record(mode: u8, id_engine: u16, second: Option<u16>) -> RecordMaterial {
        let mut raw = [0u8; 0x1C];
        raw[0x07] = mode;
        raw[0x08..0x0A].copy_from_slice(&id_engine.to_le_bytes());
        if let Some(s) = second {
            raw[0x10..0x12].copy_from_slice(&s.to_le_bytes());
        }
        RecordMaterial { raw }
    }

    fn mesh_with_race_two() -> lm24_data::trk::CellMesh {
        use lm24_data::trk::{MeshFace, MeshFaceVertex};
        let vertices: Vec<[i32; 3]> = vec![
            [0, 0, 0],
            [4096, 0, 0],
            [0, 0, 4096],
            [4096, 0, 0],
            [8192, 0, 0],
            [4096, 0, 4096],
        ];
        let face_vertices = (0..6)
            .map(|i| MeshFaceVertex {
                position: i,
                color_index: i as u16,
                uv: [0.1, 0.2, 0.3, 0.4],
            })
            .collect();
        CellMesh {
            record_offset: 0,
            start: 0,
            unknown0: 0,
            vertex_count: 6,
            vertices,
            bounds: [0, 8192, 0, 0, 0, 4096],
            faces: vec![
                MeshFace {
                    first: 0,
                    plane: [0, 4096, 0, 0],
                    extra: [0, 0, 0, 0], // material 0
                },
                MeshFace {
                    first: 3,
                    plane: [0, 4096, 0, 0],
                    extra: [0, 1, 0, 0], // material 1
                },
            ],
            face_vertices,
            face_list_gap: 0,
            objects: Vec::new(),
            field_before_face_vertices: None,
            bsp_root: None,
        }
    }

    fn synthetic_world() -> (World, TexFile) {
        use lm24_data::edge_objects::Board;
        use lm24_data::trk::CellRecord;

        let materials = vec![
            record(0, 99, None),       // material 0 → .tex[0]
            record(0, 100, Some(102)), // material 1 → .tex[1], 2.ª → .tex[3]
        ];
        let rec = CellRecord {
            offset: 0,
            name: lm24_data::trk::cell_label(0, 0),
            col: 0,
            row: 0,
            payload: 0..0,
            regions: None,
        };
        let mut cel = mesh_cell(
            &rec,
            &mesh_with_race_two(),
            GRID_STEP,
            &materials,
        );
        cel.index = 0;

        let panel = Board {
            cell: [0, 0],
            cell_origin: cell_origin(0, 0, GRID_STEP),
            position: [1.0, 0.5, 1.0],
            location_position: [1.0, 0.5, 1.0],
            position_raw_location: [4096, 2048, 4096],
            width: 0.5,
            height: 1.0,
            uv: [0.0, 0.0, 1.0, 1.0],
            material_index: 0,
            texture: Some(101),
            second_texture: None,
            color: [255, 255, 255],
            raw_color: [63, 63, 63],
            transparency_mode: 0,
        };

        let track = Track {
            name: "TRACKXX".into(),
            dims: (1, 1),
            this_step: GRID_STEP,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells: vec![cel],
            materials,
            panels: vec![panel],
            normal: Vec::new(),
            resource_meshes: None,
        };
        (
            World {
                track,
                weather: crate::world::Weather::empty(),
                start: None,
            },
            synthetic_tex(&[
                "OHTREE1",
                "OXROAD1",
                "MICH2",
                "HIGHLIGHT",
                "SKY1",
                "SKY2",
                "SKY3",
                "SKY4",
                "SKY5",
            ]),
        )
    }

    fn base_race() -> PassState {
        PassState::default()
    }


    #[test]
    fn scene_reads_engine_order_and_two_rules_of_id() {
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        let scene = mount(&world, &textures, &[], 0, &base_race());

        assert!(scene.phases_in_order(), "{}", scene.summary());
        assert_eq!(
            scene.phases(),
            vec![Phase::Sky, Phase::Grid, Phase::Objects, Phase::Sun],
            "no transparencies and no darkness"
        );
        assert_eq!(scene.from_phase(Phase::Sky).count(), SKY_N_BANDS);
        assert_eq!(
            scene.from_phase(Phase::Grid).count(),
            2,
            "two material runs"
        );
        assert_eq!(scene.from_phase(Phase::Objects).count(), 1, "the panel");
        assert_eq!(scene.from_phase(Phase::Sun).count(), 1);

        let names: Vec<Option<String>> = scene
            .from_phase(Phase::Grid)
            .map(|d| d.material.name.clone())
            .collect();
        assert_eq!(names, vec![Some("OHTREE1".into()), Some("OXROAD1".into())]);
        assert!(scene
            .from_phase(Phase::Grid)
            .all(|d| d.material.rule == IdRule::Face));

        let p = scene.from_phase(Phase::Objects).next().unwrap();
        assert_eq!(p.material.rule, IdRule::Panel);
        assert_eq!(p.material.index(), Some(2));
        assert_eq!(p.material.name.as_deref(), Some("MICH2"));
        assert!(p.billboard);

        assert!(scene
            .from_phase(Phase::Sky)
            .all(|d| d.material.rule == IdRule::Name && d.material.index().is_some()));
        let sky: Vec<Option<String>> = scene
            .from_phase(Phase::Sky)
            .map(|d| d.material.name.clone())
            .collect();
        assert_eq!(
            sky,
            ["SKY3", "SKY2", "SKY1", "SKY4", "SKY5"]
                .map(|n| Some(n.to_string()))
                .to_vec()
        );

        assert!(scene.summary().contains("no answer 0"));
    }

    #[test]
    fn second_pass_only_exits_with_darkness() {
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);

        let day = mount(&world, &textures, &[], 0, &base_race());
        assert_eq!(
            day.from_phase(Phase::Grid)
                .filter(|d| d.pass == Pass::Lit)
                .count(),
            0
        );

        let night = mount(&world, &textures, &[], 200, &base_race());
        let lit: Vec<&Drawable> = night
            .from_phase(Phase::Grid)
            .filter(|d| d.pass == Pass::Lit)
            .collect();
        assert_eq!(lit.len(), 1, "{}", night.summary());
        let a = lit[0];
        // `Some(102)` → `102 − 99 = 3` → a textura `HIGHLIGHT`.
        assert_eq!(a.material.index(), Some(3));
        assert_eq!(a.material.name.as_deref(), Some("HIGHLIGHT"));
        assert_eq!(
            a.mode,
            Mode::FixedAlpha(200),
            "the alpha of the second pass is the darkness"
        );
        assert_eq!(a.color, [0xFF, 0xFF, 0xFF], "the colour of the second pass is white");
        assert_eq!(night.without_response(), 0);
        let order: Vec<(Pass, usize)> = night
            .from_phase(Phase::Grid)
            .map(|d| {
                let n = match &d.geometry {
                    Geometry::Cell { faces, .. } => faces[0],
                    _ => 0,
                };
                (d.pass, n)
            })
            .collect();
        assert_eq!(
            order,
            vec![(Pass::Base, 0), (Pass::Base, 1), (Pass::Lit, 1)]
        );
    }

    #[test]
    fn grid_race_with_mode_goes_to_bucket_and_order_holds() {
        let (mut world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        world.track.materials[1].raw[0x07] = 2;

        let scene = mount(&world, &textures, &[], 0, &base_race());
        assert!(scene.phases_in_order(), "{}", scene.summary());
        assert_eq!(scene.from_phase(Phase::Grid).count(), 1);
        assert_eq!(scene.from_phase(Phase::Transparencies).count(), 1);
        let in_bucket = scene.from_phase(Phase::Transparencies).next().unwrap();
        assert_eq!(in_bucket.pass, Pass::Accumulated);
        assert_eq!(in_bucket.mode, Mode::Mix);
        let phases = scene.phases();
        let pos = |f: Phase| phases.iter().position(|x| *x == f);
        assert!(pos(Phase::Objects) < pos(Phase::Transparencies));
        assert!(pos(Phase::Transparencies) < pos(Phase::Sun));

        let mut passes = base_race();
        passes.pause = true;
        let scene = mount(&world, &textures, &[], 0, &passes);
        assert_eq!(scene.from_phase(Phase::Transparencies).count(), 0);
        assert_eq!(scene.from_phase(Phase::Grid).count(), 1);
        assert!(scene.phases_in_order());
    }

    #[test]
    fn transparent_panel_goes_to_alpha_bucket() {
        let (mut world, tex) = synthetic_world();
        let textures = Textures::new(&tex);

        world.track.panels[0].transparency_mode = ALPHA_MODE_80;
        let scene = mount(&world, &textures, &[], 0, &base_race());
        assert_eq!(scene.from_phase(Phase::Objects).count(), 0);
        let t: Vec<&Drawable> = scene.from_phase(Phase::Transparencies).collect();
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].mode, Mode::FixedAlpha(MODE_1_ALPHA));
        assert_eq!(t[0].pass, Pass::Accumulated);
        assert!(scene.phases_in_order(), "{}", scene.summary());

        world.track.panels[0].transparency_mode = 3;
        let scene = mount(&world, &textures, &[], 0, &base_race());
        assert_eq!(
            scene.from_phase(Phase::Transparencies).next().unwrap().mode,
            Mode::Mix
        );

        let mut passes = base_race();
        passes.pause = true;
        let scene = mount(&world, &textures, &[], 0, &passes);
        assert_eq!(scene.from_phase(Phase::Transparencies).count(), 0);
        assert!(scene.phases_in_order());
    }

    #[test]
    fn color_key_turns_on_crop_and_not_bucket() {
        let (world, _) = synthetic_world();
        let without = synthetic_tex(&["A", "B", "C", "D", "SKY1", "SKY2", "SKY3", "SKY4", "SKY5"]);
        let textures = Textures::new(&without);
        let scene = mount(&world, &textures, &[], 0, &base_race());
        assert!(scene.from_phase(Phase::Grid).all(|d| d.mode == Mode::Opaque));
        assert_eq!(scene.from_phase(Phase::Transparencies).count(), 0);

        let mut with = synthetic_tex(&["A", "B", "C", "D", "SKY1", "SKY2", "SKY3", "SKY4", "SKY5"]);
        with.textures[0].color_key = 0x8000_0000 | 0x0012_3456;
        let textures = Textures::new(&with);
        let scene = mount(&world, &textures, &[], 0, &base_race());
        let base0 = scene
            .from_phase(Phase::Grid)
            .find(|d| d.material.index() == Some(0))
            .unwrap();
        assert_eq!(base0.mode, Mode::Crop);
        assert_eq!(base0.material.key_color, Some((0x56, 0x34, 0x12)));
        assert_eq!(
            scene.from_phase(Phase::Transparencies).count(),
            0,
            "the cutout is drawn now, not sent to the bucket"
        );
    }

    #[test]
    fn one_car_puts_wheels_before_body() {
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        let car = synthetic_car();
        let tex_car = tex_synthetic_car(&["CarGroup1", "CarGroup2"], true);
        let pose = Pose {
            in_world: InWorld::standing([10.0, 0.0, 10.0]),
            wheels: [crate::car::PoseContact::EMPTY; 4],
            mean_value: [10.0, 0.0, 10.0],
            ground_normal: [0.0, 1.0, 0.0],
            wheels_in_ground: 0,
            flag: 0,
            limit: 0.04,
        };
        let cars = vec![CarInScene {
            car: &car,
            pose: &pose,
            textures: &tex_car,
            index: 0,
        }];
        let scene = mount(&world, &textures, &cars, 0, &base_race());

        let objects: Vec<&Drawable> = scene.from_phase(Phase::Objects).collect();
        let from_car: Vec<&Drawable> = objects
            .iter()
            .copied()
            .filter(|d| d.transform.is_some())
            .collect();
        let wheels = from_car
            .iter()
            .filter(|d| matches!(d.geometry, Geometry::WheelSprite { .. }))
            .count();
        assert_eq!(wheels, WHEELS_PER_CAR);
        assert!(from_car[..WHEELS_PER_CAR]
            .iter()
            .all(|d| matches!(d.geometry, Geometry::WheelSprite { .. })));
        assert!(
            matches!(
                from_car[WHEELS_PER_CAR].geometry,
                Geometry::CarBody { .. }
            ),
            "the body comes after the wheels"
        );

        let bodies: Vec<&Drawable> = from_car
            .iter()
            .copied()
            .filter(|d| matches!(d.geometry, Geometry::CarBody { .. }))
            .collect();
        assert_eq!(bodies.iter().filter(|d| d.pass == Pass::Base).count(), 2);
        assert_eq!(
            bodies
                .iter()
                .filter(|d| d.pass == Pass::ObjectAlpha)
                .count(),
            2
        );
        assert!(bodies
            .iter()
            .filter(|d| d.pass == Pass::Base)
            .all(|d| d.material.rule == IdRule::Car && d.material.index().is_some()));
        assert_eq!(
            scene.n_billboards(),
            WHEELS_PER_CAR + 1,
            "4 wheels + 1 panel"
        );
        assert!(scene.phases_in_order(), "{}", scene.summary());

        let mut with_fog = base_race();
        with_fog.fog = true;
        let scene = mount(&world, &textures, &cars, 0, &with_fog);
        assert_eq!(
            scene.from_phase(Phase::Objects)
                .filter(|d| d.pass == Pass::ObjectAlpha)
                .count(),
            0
        );
    }

    #[test]
    fn one_car_smooth_group_does_not_carry_texture() {
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        let mut car = synthetic_car();
        for f in car.mesh.faces.iter_mut() {
            f.extra[0] = 1 << 8;
        }
        let tex_car = tex_synthetic_car(&["CarGroup1", "CarGroup2"], false);
        let pose = Pose {
            in_world: InWorld::standing([0.0, 0.0, 0.0]),
            wheels: [crate::car::PoseContact::EMPTY; 4],
            mean_value: [0.0; 3],
            ground_normal: [0.0, 1.0, 0.0],
            wheels_in_ground: 0,
            flag: 0,
            limit: 0.0,
        };
        let scene = mount(
            &world,
            &textures,
            &[CarInScene {
                car: &car,
                pose: &pose,
                textures: &tex_car,
                index: 0,
            }],
            0,
            &base_race(),
        );
        let smooth: Vec<&Drawable> = scene
            .from_phase(Phase::Objects)
            .filter(|d| matches!(d.geometry, Geometry::CarBody { .. }))
            .filter(|d| d.mode == Mode::Smooth)
            .collect();
        assert!(
            !smooth.is_empty(),
            "smooth groups should have `Mode::Smooth`"
        );
        assert!(smooth.iter().all(|d| d.material.index().is_none()));
        assert!(smooth.iter().all(|d| d.color == [0, 0, 0]));
    }

    #[test]
    fn material_outside_car_table_is_without_response() {
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        let mut car = synthetic_car();
        car.mesh.faces[1].extra[1] = 2;
        let tex_car = tex_synthetic_car(&["CarGroup1", "CarGroup2"], false);
        let pose = Pose {
            in_world: InWorld::standing([0.0, 0.0, 0.0]),
            wheels: [crate::car::PoseContact::EMPTY; 4],
            mean_value: [0.0; 3],
            ground_normal: [0.0, 1.0, 0.0],
            wheels_in_ground: 0,
            flag: 0,
            limit: 0.0,
        };
        let scene = mount(
            &world,
            &textures,
            &[CarInScene {
                car: &car,
                pose: &pose,
                textures: &tex_car,
                index: 0,
            }],
            0,
            &base_race(),
        );
        assert!(
            scene.from_phase(Phase::Objects)
                .any(|d| d.material.response == Response::Failed),
            "a face outside the table should have no answer"
        );
        assert!(scene.without_response() > 0);
    }

    #[test]
    fn one_empty_track_does_not_enter_in_panic() {
        let track = Track {
            name: String::new(),
            dims: (0, 0),
            this_step: GRID_STEP,
            displacement_z: 0.0,
            displacement_x: 0.0,
            cells: Vec::new(),
            materials: Vec::new(),
            panels: Vec::new(),
            normal: Vec::new(),
            resource_meshes: None,
        };
        let world = World {
            track,
            weather: crate::world::Weather::empty(),
            start: None,
        };
        let tex = synthetic_tex(&["SKY1", "SKY2", "SKY3", "SKY4", "SKY5"]);
        let textures = Textures::new(&tex);
        let scene = mount(&world, &textures, &[], 255, &base_race());
        assert_eq!(scene.from_phase(Phase::Sky).count(), 5);
        assert_eq!(scene.from_phase(Phase::Sun).count(), 1);
        assert_eq!(scene.without_response(), 0);
        assert!(scene.phases_in_order());

        let empty = synthetic_tex(&[]);
        let textures = Textures::new(&empty);
        let scene = mount(&world, &textures, &[], 255, &base_race());
        assert_eq!(scene.without_response(), SKY_N_BANDS);
    }

    fn synthetic_car() -> Car {
        let vertices: Vec<[i16; 3]> = vec![[0, 0, 0], [4096, 0, 0], [0, 0, 4096]];
        let face_vertices: Vec<BodyFaceVertex> = (0..3)
            .map(|i| BodyFaceVertex {
                raw: i as u32,
                uv: [0.0, 0.0, 0.0, 0.0],
            })
            .collect();
        let mesh = BodyMesh {
            start: 0,
            end: 0,
            pre: [0; 8],
            vertices,
            bounds: [0, 4096, 0, 0, 0, 4096],
            faces: vec![
                BodyFace {
                    first: 0,
                    plane: [0, 4096, 0, 0],
                    extra: [9 << 8, 0],
                },
                BodyFace {
                    first: 0,
                    plane: [0, 4096, 0, 0],
                    extra: [9 << 8, 1],
                },
            ],
            objects: Vec::new(),
            list8: Vec::new(),
            face_vertices,
            colors: Vec::new(),
            color_groups: Vec::new(),
            c4c: Vec::new(),
            tail_u32: [0; 2],
            rest_counts: [0; 5],
            tail_shorts: [0; 15],
        };
        let materials = vec![
            CarMaterial {
                index: 0,
                texture: 0,
                genre: 1,
                color: [10, 20, 30],
                full: true,
            },
            CarMaterial {
                index: 1,
                texture: 1,
                genre: 1,
                color: [40, 50, 60],
                full: true,
            },
        ];
        let mut wheels = Vec::new();
        for (i, (side, axis)) in [
            (Side::Left, Axis::Front),
            (Side::Right, Axis::Front),
            (Side::Left, Axis::Behind),
            (Side::Right, Axis::Behind),
        ]
        .into_iter()
        .enumerate()
        {
            wheels.push(Wheel {
                name: format!("RODA{i}"),
                number: i as u64 + 1,
                position_q12: [
                    side.sign() * 1024,
                    512,
                    if axis == Axis::Front { 1024 } else { -1024 },
                ],
                side,
                axis,
                sprite: WheelSprite {
                    texture: 98,
                    side_middle: 512,
                    offsets: [0, 0],
                    extra: [0, 0],
                    uv: [0.0, 0.0, 1.0, 1.0],
                },
                wheel_134: 0,
                wheel_136: 0,
                wheel_138: 0,
            });
        }
        Car {
            name: "LMCARXX".into(),
            transformed: BodyTransform::default(),
            header: [0, 200, 0],
            mesh,
            materials,
            normal: Vec::new(),
            wheels,
            all_strips: false,
            forced_lod: None,
        }
    }


    fn synthetic_face(
        class: MaterialClass,
        code: u8,
        table_color: [u8; 3],
        color_index: u16,
    ) -> CarFace {
        CarFace {
            triangle: BodyTriangle {
                positions: [[0.0, 0.0, 0.0]; 3],
                normal: [0.0, 1.0, 0.0],
                distance: 0.0,
                uvs: [[0.0, 0.0]; 3],
                color_index: color_index,
                color_indices: [color_index; 3],
                index: 0,
                code: code,
                without_cull: false,
                colors: [table_color; 3],
                vertices: [0; 3],
            },
            second: None,
            texture: TextureResolution::Invalid { index: 0 },
            without_cull: false,
            code,
            class,
            colors: [table_color; 3],
        }
    }

    fn car_with_groups() -> Car {
        let mesh = BodyMesh {
            start: 0,
            end: 0,
            pre: [0; 8],
            vertices: Vec::new(),
            bounds: [0; 6],
            faces: Vec::new(),
            objects: Vec::new(),
            list8: Vec::new(),
            face_vertices: Vec::new(),
            colors: vec![[0, 0, 0]; 32],
            color_groups: vec![
                ColorGroup {
                    color: [255, 255, 255],
                    indices: vec![10, 11],
                    lit: Vec::new(),
                    raw_values: vec![10, 11],
                },
                ColorGroup {
                    color: [56, 0, 38],
                    indices: vec![20, 21],
                    lit: Vec::new(),
                    raw_values: vec![20, 21],
                },
            ],
            c4c: Vec::new(),
            tail_u32: [0; 2],
            rest_counts: [0; 5],
            tail_shorts: [0; 15],
        };
        Car {
            name: "LMTEST".to_string(),
            transformed: BodyTransform::default(),
            header: [0; 3],
            mesh,
            materials: Vec::new(),
            normal: Vec::new(),
            wheels: Vec::new(),
            all_strips: false,
            forced_lod: None,
        }
    }

    fn smooth_synthetic_car() -> Car {
        let mut car = car_with_groups();
        car.mesh.vertices = vec![[0, 0, 0], [4096, 0, 0], [0, 0, 4096]];
        car.mesh.face_vertices = (0..6)
            .map(|i| BodyFaceVertex {
                raw: ((if i < 3 { 10u32 } else { 20 }) << 16) | (i % 3) as u32,
                uv: [0.0; 4],
            })
            .collect();
        car.mesh.faces = vec![
            BodyFace {
                first: 0,
                plane: [0, 4096, 0, 0],
                extra: [0, 0],
            },
            BodyFace {
                first: 3,
                plane: [0, 4096, 0, 0],
                extra: [0, 0],
            },
        ];
        car
    }

    #[test]
    fn map_c52_only_enters_with_variable_on() {
        let car = car_with_groups();
        let smooth = synthetic_face(MaterialClass::Smooth, 0, [0, 0, 0], 21);
        assert_eq!(
            car_face_color(&car, &smooth, false, None),
            [0, 0, 0],
            "without the variable the colour is the one in table `+0xc0` (black)"
        );
        assert_eq!(
            car_face_color(&car, &smooth, true, None),
            [56, 0, 38],
            "with the variable the colour is the one of the `c52` group"
        );
        let residue = synthetic_face(MaterialClass::Smooth, 0, [0, 0, 0], 999);
        assert_eq!(
            car_face_color(&car, &residue, true, None),
            [0, 0, 0]
        );
        let tex = synthetic_face(MaterialClass::Textured, 9, [7, 8, 9], 20);
        assert_eq!(car_face_color(&car, &tex, false, None), [7, 8, 9]);
        assert_eq!(car_face_color(&car, &tex, true, None), [7, 8, 9]);
        assert_eq!(car.index_color(10), [255, 255, 255]);
        assert_eq!(car.index_color(21), [56, 0, 38]);
        assert_eq!(car.index_color(999), [0, 0, 0]);
    }

    #[test]
    fn without_smooth_variable_grouping_does_not_separate_per_color() {
        let car = car_with_groups();
        let geo = vec![
            synthetic_face(MaterialClass::Smooth, 0, [0, 0, 0], 10),
            synthetic_face(MaterialClass::Smooth, 0, [0, 0, 0], 20),
            synthetic_face(MaterialClass::Textured, 9, [1, 2, 3], 10),
        ];
        let table_colors: Vec<[u8; 3]> = geo.iter().map(|f| f.colors[0]).collect();
        let group_colors: Vec<[u8; 3]> = geo
            .iter()
            .map(|f| car_face_color(&car, f, true, None))
            .collect();

        let old = car_races(&geo, &table_colors, false);
        assert_eq!(old.len(), 2, "smooth (2 faces) + textured");
        assert_eq!(old[0].3, vec![0, 1], "both smooth faces in one group");
        assert_eq!(old[0].2, [0, 0, 0], "the colour of the first face");
        assert_eq!(old[1].3, vec![2]);

        let new = car_races(&geo, &group_colors, true);
        assert_eq!(new.len(), 3, "white + purple + textured");
        assert_eq!(new[0].2, [255, 255, 255]);
        assert_eq!(new[0].3, vec![0]);
        assert_eq!(new[1].2, [56, 0, 38]);
        assert_eq!(new[1].3, vec![1]);
    }

    #[test]
    fn lit_table_enters_only_in_smooth() {
        let car = car_with_groups();
        let smooth = synthetic_face(MaterialClass::Smooth, 0, [0, 0, 0], 20);
        let tex = synthetic_face(MaterialClass::Textured, 9, [7, 8, 9], 20);
        let table = vec![[9u8, 8, 7]; 32];
        assert_eq!(
            car_face_color(&car, &smooth, true, Some(&table)),
            [9, 8, 7],
            "a smooth face takes the table colour"
        );
        assert_eq!(
            car_face_color(&car, &tex, true, Some(&table)),
            [7, 8, 9],
            "a textured face is not changed by the table"
        );
        assert_eq!(
            car_face_color(&car, &smooth, true, None),
            [56, 0, 38],
            "without the table the group colour stays"
        );
    }

    #[test]
    fn by_car_default_scene_uses_group_color() {
        if std::env::var("LM24_CAR_SMOOTH_COLOR").ok().as_deref() == Some("black") {
            return;
        }
        let (world, tex) = synthetic_world();
        let textures = Textures::new(&tex);
        let car = smooth_synthetic_car();
        let tex_car = tex_synthetic_car(&["CarGroup1"], false);
        let pose = Pose {
            in_world: InWorld::standing([10.0, 0.0, 10.0]),
            wheels: [crate::car::PoseContact::EMPTY; 4],
            mean_value: [10.0, 0.0, 10.0],
            ground_normal: [0.0, 1.0, 0.0],
            wheels_in_ground: 0,
            flag: 0,
            limit: 0.04,
        };
        let cars = vec![CarInScene {
            car: &car,
            pose: &pose,
            textures: &tex_car,
            index: 0,
        }];
        let scene = mount(&world, &textures, &cars, 0, &base_race());
        let smooth: Vec<&Drawable> = scene
            .from_phase(Phase::Objects)
            .filter(|d| {
                d.pass == Pass::Base
                    && d.mode == Mode::Smooth
                    && matches!(d.geometry, Geometry::CarBody { .. })
            })
            .collect();
        assert_eq!(
            smooth.len(),
            2,
            "different colours ⇒ separate groups"
        );
        let mut colors: Vec<[u8; 3]> = smooth.iter().map(|d| d.color).collect();
        colors.sort();
        assert_eq!(
            colors,
            vec![[56, 0, 38], [255, 255, 255]],
            "the colours of the c52 groups"
        );
    }
}
