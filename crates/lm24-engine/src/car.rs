//! The car model: the `BODY` mesh, the materials and textures of the `LMCARnn` section, the pose
//! (resolved from the wheel contacts) and the 4 wheels.
//!
//! Pure Rust: no window and no GPU.
//!
//! - The mesh starts at `payload + 54` of the `BODY` record ([`Car::mesh`],
//!   `lm24_data::lmcars_body::parse_car_body`).
//! - `+0x10` of a face is the index of a material record of the same car's `LMCARnn`, whose texture
//!   index goes 0..98.
//! - The wheels are 4 parts with a 105-byte payload each.
//!
//! Positions in the file are in 1/4096 of a world unit.

use std::fmt;
use std::path::{Path, PathBuf};

use lm24_data::car_sim::{CarState, POS_SHIFT};
use lm24_data::lmcars::{parse_lmcar, scan_car_sections, CarError, CarSectionKind};
use lm24_data::lmcars_body::{
    car_payload_range, find_wheel_parts, parse_body, parse_car_body, BodyError, BodyMesh,
    BodyTransform, BodyTriangle, WheelPart, FIXED_ONE, WHEEL_DATA_LEN, W_UVS,
};
use lm24_data::tex_cars::CarTexFile;

use crate::ground::{wheel_contact, resource_contact, GroundTriangle};


/// How many records `lmcars.tex` has (the 99 `CarGroupNN`).
pub const N_TEXTURES: u16 = 99;

/// Half the side of the wheel sprite in the part payload (`i16`); `+0x134` of the object
/// (`DrawObjectQuads`, `0x45fba0`).
pub const SPRITE_TEXTURE: usize = 0x40;

pub const SPRITE_SIDE_MIDDLE: usize = 0x30;
/// The two lateral offsets of the sprite in the payload (`i16`; `+0x136` and `+0x138` of the
/// object, chosen by sign).
pub const SPRITE_OFFSET: [usize; 2] = [0x32, 0x34];

/// The next two `i16` (`+0x36`/`+0x38` → object `+0x13a`/`+0x13c`): `−(side+1)` and `+side` in the
/// 196 wheels.
pub const SPRITE_EXTRA: [usize; 2] = [0x36, 0x38];

/// The 3 `i16` of the `CarDesc` branch (between the body transform and the mesh, `payload + 0x30`).
pub const OFF_HEADER: usize = 0x30;

// LOD by distance: the thresholds of `PrepareObjectModel` (`0x45d620`), which writes the level to
// `object + 0xe0`.

/// The 3 LOD distance thresholds in the 3 presets of `lemans.exe`, in Q12 ticks (`4096` = 1 unit).
/// `FUN_004235d0`, called by `RaceLoadTrackAndCars` (`0x42339b`) at race start, picks the preset
/// from `DAT_006eade8`: `0` low, `1` medium, other high. `DAT_006eade8` is the Car Detail option of
/// screen 8 (field `+0x20e34` of the structure `0x6c9fb4` handed to `frontend.dll`); the menu
/// default (`FUN_10019140`) is High. See [`thresholds_for_detail`].
pub const LOD_LOW_PRESET: [f32; 3] = [4000.0, 7000.0, 10000.0]; // 0x0FA0 / 0x1B58 / 0x2710
/// The medium preset (Car Detail Medium, `DAT_006eade8 == 1`).
pub const LOD_MEAN_PRESET: [f32; 3] = [6000.0, 9000.0, 12000.0]; // 0x1770 / 0x2328 / 0x2EE0
/// The high preset (Car Detail High, `DAT_006eade8` ≠ 0 and ≠ 1); also the one of `FUN_00462cd0`
/// before the first race.
pub const LOD_HIGH_PRESET: [f32; 3] = [9000.0, 12000.0, 15000.0]; // 0x2328 / 0x2EE0 / 0x3A98

/// The thresholds with the default Car Detail (High, `FUN_10019140`): [`LOD_HIGH_PRESET`].
pub const LOD_THRESHOLDS: [f32; 3] = LOD_HIGH_PRESET;

/// The thresholds of Car Detail `detail` (`0` Low, `1` Medium, other High), as `FUN_004235d0`.
pub fn thresholds_for_detail(detail: u8) -> [f32; 3] {
    match detail {
        0 => LOD_LOW_PRESET,
        1 => LOD_MEAN_PRESET,
        _ => LOD_HIGH_PRESET,
    }
}

/// Distance guard: the level is only recomputed if the object is within `0x10000` ticks (16 units)
/// of the camera in x and in z (world axes).
pub const LOD_GUARD: f32 = 65536.0;

/// Depth (in Q12 ticks) from a distance in world units.
pub fn depth_in_ticks(units: f32) -> f32 {
    units * FIXED_ONE as f32
}

/// LOD level by distance, the formula of `PrepareObjectModel` (`0x45d620`).
///
/// The "distance" is not Euclidean: it is the depth of the object centre in camera space, floored
/// (`FUN_00494cd0`), with negatives clamped to 0. The level is the number of thresholds it passes
/// (0 = finest, 3 = coarsest).
pub fn level_per_distance(depth: f32) -> u32 {
    level_per_distance_with(depth, LOD_THRESHOLDS)
}

/// The same formula with other thresholds (for the other presets and the tests).
pub fn level_per_distance_with(depth: f32, thresholds: [f32; 3]) -> u32 {
    // The floor and the clamp of negatives are the original's (`0x45d9fd`–`0x45da03`). A `NaN`
    // becomes 0.
    let d = depth.floor().max(0.0);
    if d < thresholds[0] {
        0
    } else if d < thresholds[1] {
        1
    } else if d < thresholds[2] {
        2
    } else {
        3
    }
}

/// The geometry strip: `LM24_CAR_LOD` always wins (`all` or a non-number = the 4 strips, `0`..`3`
/// = that strip); without it, the forced strip ([`Car::forced_lod`], the viewer's choice); without
/// that, the 4 strips if the car asks for them ([`Car::all_strips`]), otherwise strip 0 (the
/// finest). Anything above 3 stays at 3, in the forced strip too.
pub fn lod_level_with(env: Option<&str>, forced: Option<u32>, all_strips: bool) -> Option<u32> {
    match env {
        Some("all") => None,
        Some(s) => s.trim().parse::<u32>().ok().map(|n| n.min(3)),
        None => match forced {
            Some(n) => Some(n.min(3)),
            None if all_strips => None,
            None => Some(0),
        },
    }
}


/// What can go wrong when building a car.
#[derive(Debug)]
pub enum ErrorCar {
    /// `lmcars.trk` has no `LMCARnn` section with that name.
    WithoutCar {
        name: String,
    },
    /// The `LMCARnn` exists but no `BODY` section follows.
    WithoutBody {
        name: String,
    },
    /// The `LMCARnn` did not close (the layout left bytes over).
    LmCar {
        name: String,
        source: CarError,
    },
    /// The `BODY` record could not be read.
    Body {
        name: String,
        source: BodyError,
    },
    /// The body mesh does not close at the end of the car payload.
    BodyDoesNotClose {
        name: String,
    },
    /// A face points to a material record outside the table (none of the 49 cars does). What the
    /// original would do is unknown, so the car is rejected.
    MaterialOutsideTable {
        name: String,
        /// Position of the face in the mesh.
        face: usize,
        /// Raw `+0x10` of the face.
        index: i32,
        /// How many records the table has.
        materials: usize,
    },
    /// The installation file could not be read.
    Install {
        /// The path that was tried.
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for ErrorCar {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WithoutCar { name } => write!(f, "no section '{name}' in lmcars.trk"),
            Self::WithoutBody { name } => write!(f, "'{name}' has no BODY section after it"),
            Self::LmCar { name, source } => write!(f, "'{name}': {source}"),
            Self::Body { name, source } => write!(f, "'{name}' (BODY): {source}"),
            Self::BodyDoesNotClose { name } => {
                write!(f, "'{name}': the body mesh does not close at the end of the payload")
            }
            Self::MaterialOutsideTable {
                name,
                face,
                index,
                materials,
            } => write!(
                f,
                "'{name}': face {face} uses material {index}, outside the table of {materials}"
            ),
            Self::Install { path, source } => {
                write!(f, "could not read {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ErrorCar {}


/// A parsed 28-byte material record of an `LMCARnn`: texture, kind and colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarMaterial {
    /// Record index (0-based), the value of `+0x10` of a face.
    pub index: usize,
    /// Texture index in `lmcars.tex`.
    pub texture: u16,
    /// Kind byte (`+0x1b`).
    pub genre: u8,
    /// Record colour (`+0x00..+0x02`).
    pub color: [u8; 3],
    /// Whether the record has the `0xFFFF` marker (`+0x10`).
    pub full: bool,
}

impl CarMaterial {
    /// Whether the texture index fits in the 99 `CarGroupNN`.
    pub fn valid_texture(&self) -> bool {
        self.texture < N_TEXTURES
    }
}

/// How a car face resolves its texture: `+0x10` of the face is the material record index (0-based),
/// and the record gives the texture index in `lmcars.tex`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextureResolution {
    /// Resolved: `material` is the record and `texture` the index in the `.tex`.
    Index {
        material: usize,
        texture: u16,
    },
    /// The index is outside the material table. A [`Car`] read with [`Car::from_bytes`] never has
    /// such faces ([`ErrorCar::MaterialOutsideTable`]).
    Invalid {
        index: i32,
    },
    /// The material exists but its texture index is outside the 99 of the `.tex`.
    TextureOutsideTex {
        material: usize,
        texture: u16,
    },
}

impl TextureResolution {
    /// The index in `lmcars.tex`, if any.
    pub fn index_in_tex(self) -> Option<usize> {
        match self {
            Self::Index { texture, .. } => Some(texture as usize),
            _ => None,
        }
    }

    /// Whether the face has no texture answer.
    pub fn is_without_response(self) -> bool {
        matches!(self, Self::Invalid { .. } | Self::TextureOutsideTex { .. })
    }
}


/// Which side the wheel is on, by the sign of its lateral position (left +, right −). The part name
/// (`FLWHEEL`…) is not reliable in 3 cars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    /// Classifies by the sign of the lateral offset.
    pub fn from_sign(lateral: i32) -> Self {
        if lateral < 0 {
            Self::Right
        } else {
            Self::Left
        }
    }

    /// The sign the lateral position of this wheel should have.
    pub fn sign(self) -> i32 {
        match self {
            Self::Left => 1,
            Self::Right => -1,
        }
    }
}

/// Which axle (front/rear) the wheel is on, by the sign of its longitudinal position (front +, rear
/// −).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Front,
    Behind,
}

impl Axis {
    /// Classifies by the sign of the longitudinal offset.
    pub fn from_sign(longitudinal: i32) -> Self {
        if longitudinal < 0 {
            Self::Behind
        } else {
            Self::Front
        }
    }
}

/// Geometry of the wheel sprite: the quad drawn by `DrawObjectQuads` (`0x45fba0`), on the YZ plane
/// (perpendicular to the lateral axis).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelSprite {
    /// The livery texture used by the sprite: the `u16` at `+0x40` of the wheel payload, always `99
    /// − n`.
    pub texture: u16,
    /// Half the side of the quad (`i16`, in 1/4096), payload `+0x30`.
    pub side_middle: i16,
    /// The two lateral offsets (`+0x32`/`+0x34`): the first for the negative side (right), the
    /// second for the positive (left).
    pub offsets: [i16; 2],
    /// The next two `i16` (`+0x36`/`+0x38`).
    pub extra: [i16; 2],
    /// The 4 UVs (`[u0, v0, u1, v1]`, `+0x4C…+0x5B`).
    pub uv: [f32; 4],
}

impl WheelSprite {
    /// Reads the sprite from a wheel part payload (104 B).
    pub fn from_payload(data: &[u8; WHEEL_DATA_LEN]) -> Self {
        Self {
            texture: u16::from_le_bytes([data[SPRITE_TEXTURE], data[SPRITE_TEXTURE + 1]]),
            side_middle: i16_in(data, SPRITE_SIDE_MIDDLE),
            offsets: [
                i16_in(data, SPRITE_OFFSET[0]),
                i16_in(data, SPRITE_OFFSET[1]),
            ],
            extra: [i16_in(data, SPRITE_EXTRA[0]), i16_in(data, SPRITE_EXTRA[1])],
            uv: [
                f32_in(data, W_UVS[0]),
                f32_in(data, W_UVS[1]),
                f32_in(data, W_UVS[2]),
                f32_in(data, W_UVS[3]),
            ],
        }
    }

    /// Half the side in world units.
    pub fn side_middle_in_world(&self) -> f32 {
        self.side_middle as f32 / FIXED_ONE as f32
    }

    /// The outward lateral offset: the second value (`+0x34`) for a positive lateral and the first
    /// (`+0x32`) for a negative one, in world units.
    pub fn offset_to_outside(&self, lateral: i32) -> f32 {
        let v = if lateral < 0 {
            self.offsets[0]
        } else {
            self.offsets[1]
        };
        v as f32 / FIXED_ONE as f32
    }

    /// The 4 corners of the quad, on plane `x = 0` (in world units).
    pub fn corners(&self) -> [[f32; 3]; 4] {
        let s = self.side_middle_in_world();
        [[0.0, -s, -s], [0.0, s, -s], [0.0, s, s], [0.0, -s, s]]
    }

    /// UVs of the 4 corners, in the order of [`WheelSprite::corners`].
    pub fn corner_uv(&self) -> [[f32; 2]; 4] {
        let [u0, v0, u1, v1] = self.uv;
        [[u0, v0], [u1, v0], [u1, v1], [u0, v1]]
    }
}

/// The 5 pieces `DrawObjectQuads` (`0x45fba0`) draws per wheel, in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelPiece {
    /// The face away from the camera: the livery texture in black.
    FarFace,
    /// An untextured black square of half side `|−sin45°·r| − 4`, 2 u beyond the far face.
    Interior,
    /// The disc (track sprite 108, UVs `0x6f54c0..cc`), 2 u inside the near face, with colour
    /// `0x706498` (from `object+0xfc`).
    Disc,
    /// The face towards the camera: the livery texture with the wheel light colour (`+0x130..132`).
    FaceNear,
    /// The tread: a black rectangle from `x = +0x136` to `+0x138`, perpendicular to the camera
    /// direction.
    Floor,
}

/// A wheel quad, in the body frame (world units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelQuad {
    pub piece: WheelPiece,
    pub corners: [[f32; 3]; 4],
}

/// Sine from the game's table (`0x4b619a`, 4096 per turn), in Q12.
fn sine_q12(a: i32) -> f32 {
    (std::f32::consts::TAU * (a & 0xfff) as f32 / 4096.0).sin()
}

/// The wheel matrix (rows), as `CarUpdateBodyPlayer` writes it to `part+0xc..0x1c`
/// (`0x43ab14..0x43ac63`): rotation in `x` by the angle (`+0x25ac` front / `+0x25b0` rear), and on
/// the front wheels the steering first.
pub fn wheel_matrix(angle: i32, direction: i32) -> [[f32; 3]; 3] {
    let (sa, ca) = (sine_q12(angle), sine_q12(angle + 0x400));
    let (sd, cd) = (sine_q12(direction), sine_q12(direction + 0x400));
    let rx = [[1.0, 0.0, 0.0], [0.0, ca, sa], [0.0, -sa, ca]];
    let ry = [[cd, 0.0, sd], [0.0, 1.0, 0.0], [-sd, 0.0, cd]];
    let mut m = [[0.0f32; 3]; 3];
    for (i, line) in m.iter_mut().enumerate() {
        for (j, v) in line.iter_mut().enumerate() {
            *v = (0..3).map(|k| ry[i][k] * rx[k][j]).sum();
        }
    }
    m
}

/// The 5 pieces of a wheel (`DrawObjectQuads` `0x45fba0`) in the body frame.
///
/// `center` = wheel position in the body (`part+0x20`); `m` = [`wheel_matrix`]; `camera` = camera
/// position in the body frame.
pub fn wheel_quads(
    wheel: &Wheel,
    center: [f32; 3],
    m: [[f32; 3]; 3],
    camera: [f32; 3],
) -> [WheelQuad; 5] {
    let u = FIXED_ONE as f32;
    let r = wheel.wheel_134 as f32 / u;
    let (x136, x138) = (wheel.wheel_136 as f32 / u, wheel.wheel_138 as f32 / u);
    let two = 2.0 / u;
    // The camera in the wheel frame: `local_20/1c/18` = Mᵀ·(camera − centre).
    let d = [camera[0] - center[0], camera[1] - center[1], camera[2] - center[2]];
    let cl: [f32; 3] = std::array::from_fn(|j| (0..3).map(|k| m[k][j] * d[k]).sum());
    let put = |p: [f32; 3]| -> [f32; 3] {
        std::array::from_fn(|i| center[i] + (0..3).map(|k| m[i][k] * p[k]).sum::<f32>())
    };
    let square = |x: f32, s: f32| -> [[f32; 3]; 4] {
        [[x, -s, -s], [x, s, -s], [x, s, s], [x, -s, s]].map(put)
    };
    let far = if cl[0] < 0.0 { x138 } else { x136 };
    let near = if cl[0] > 0.0 { x138 } else { x136 };
    // `((short)−sin45° · r >> 12) + 4` (`_DAT_004b659a` = the table at index 0x200).
    let interior = (-(2896.0 / 4096.0) * r + 4.0 / u).abs();
    let x_interior = if cl[0] < 0.0 { far + two } else { far - two };
    let x_disc = if cl[0] < 1.0 / u { x136 + two } else { x138 - two };
    // The tread: camera direction on the wheel's YZ plane, normalised (`FUN_0042a750`); when too
    // close (`< 4` u) uses `(1, 0)`.
    let n = (cl[1] * cl[1] + cl[2] * cl[2]).sqrt();
    let (dy, dz) = if n * u < 4.0 { (1.0, 0.0) } else { (cl[1] / n, cl[2] / n) };
    let (py, pz) = (dz * r, -dy * r);
    let floor = [[x136, py, pz], [x138, py, pz], [x138, -py, -pz], [x136, -py, -pz]].map(put);
    [
        WheelQuad { piece: WheelPiece::FarFace, corners: square(far, r) },
        WheelQuad { piece: WheelPiece::Interior, corners: square(x_interior, interior) },
        WheelQuad { piece: WheelPiece::Disc, corners: square(x_disc, r) },
        WheelQuad { piece: WheelPiece::FaceNear, corners: square(near, r) },
        WheelQuad { piece: WheelPiece::Floor, corners: floor },
    ]
}

/// One of the 4 wheels of a car: its position and sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct Wheel {
    /// The name in the file (`FLWHEEL`, `FRWHEEL`, `BLWHEEL`, `BRWHEEL`).
    pub name: String,
    /// Part number in the file (`1..=4`).
    pub number: u64,
    /// Position in body space, in 1/4096: `(lateral, height, longitudinal)`, payload
    /// `+0x00`/`+0x04`/`+0x08`.
    pub position_q12: [i32; 3],
    /// The side, from the position (not the name).
    pub side: Side,
    /// The axle, from the position.
    pub axis: Axis,
    pub sprite: WheelSprite,
    /// `wheel+0x134` (`WheelPart::wheel_134`).
    pub wheel_134: i16,
    /// `wheel+0x136` / `wheel+0x138`: `(138 − 136) >> 1` is the half width of the tyre marks.
    pub wheel_136: i16,
    pub wheel_138: i16,
}

impl Wheel {
    /// Builds the wheel from the parsed part.
    pub fn from_part(p: &WheelPart) -> Self {
        let position_q12 = p.position();
        Self {
            name: p.name.clone(),
            number: p.number,
            position_q12,
            side: Side::from_sign(position_q12[0]),
            axis: Axis::from_sign(position_q12[2]),
            sprite: WheelSprite::from_payload(&p.data),
            wheel_134: p.wheel_134(),
            wheel_136: p.wheel_136(),
            wheel_138: p.wheel_138(),
        }
    }

    /// The position in world units.
    pub fn position_in_world(&self) -> [f32; 3] {
        [
            self.position_q12[0] as f32 / FIXED_ONE as f32,
            self.position_q12[1] as f32 / FIXED_ONE as f32,
            self.position_q12[2] as f32 / FIXED_ONE as f32,
        ]
    }
}


/// A body face with its texture resolved.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarFace {
    /// The triangle (positions, normal, UVs, colour and raw `+0x10`).
    pub triangle: BodyTriangle,
    /// The second triangle `(0,2,3)` of 4-corner faces (the original's triangle fan).
    pub second: Option<BodyTriangle>,
    /// How the face resolves its texture.
    pub texture: TextureResolution,
    /// Material code (`+0xd & 0x1f`), an index into table `DAT_004a7900`.
    pub without_cull: bool,
    /// Bit 0x80 of `+0xd`: no culling.
    pub code: u8,
    /// Class of the group (how the original draws it).
    pub class: MaterialClass,
    /// Colour per vertex (table `+0xc0`), one per face point.
    pub colors: [[u8; 3]; 3],
}

/// Material class of a group, which decides how it is drawn (`DAT_004a7900[c] = 1 << c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaterialClass {
    /// `DAT_004a7900[code] & 0x7a3c0` ⇒ textured (`g_dwGfxDrawPrimT`).
    Textured,
    /// `DAT_004a7900[code] & 0x400` ⇒ transparent: `SetAlpha(1, 0x80)` + `DrawPrim`.
    Transparent,
    /// Otherwise ⇒ smooth: `DrawPrim` without texture, with the per-vertex colour.
    Smooth,
}

impl MaterialClass {
    /// Mask `0x7a3c0`: the textured codes.
    pub const TEXTURED_MASK: u32 = 0x7a3c0;
    /// Mask `0x400`: the transparent code.
    pub const TRANSPARENT_MASK: u32 = 0x400;

    /// Class of a group's material code (only codes `< 0x20` are tested).
    pub fn from_code(code: u8) -> Self {
        if code >= 0x20 {
            return Self::Smooth;
        }
        let bit = 1u32 << code;
        if bit & Self::TEXTURED_MASK != 0 {
            Self::Textured
        } else if bit & Self::TRANSPARENT_MASK != 0 {
            Self::Transparent
        } else {
            Self::Smooth
        }
    }
}

/// A car built from `lmcars.trk`: mesh, materials and wheels. It holds texture indices, not
/// textures (the `.tex` is read by `lm24_data::tex_cars`).
#[derive(Debug, Clone)]
pub struct Car {
    /// Section name (e.g. `LMCAR01`).
    pub name: String,
    /// Body transform; the identity in all 49 cars (not applied).
    pub transformed: BodyTransform,
    /// The 3 `i16` of the `CarDesc` branch (mesh prefix, `payload + 0x30`).
    pub header: [i16; 3],
    /// The body mesh (without the 4 wheel parts).
    pub mesh: BodyMesh,
    /// The materials of the car's `LMCARnn` (the index is `+0x10` of the faces).
    pub materials: Vec<CarMaterial>,
    /// The normal pool of the `LMCARnn` section (its last block: 8 B per normal, 3 `i16` in Q12 + 1
    /// of padding), used by `FUN_0045efc0`.
    pub normal: Vec<[i16; 3]>,
    /// The 4 wheels, in order: front left, front right, rear left, rear right (by position, not by
    /// name).
    pub wheels: Vec<Wheel>,
    /// The 4 LOD strips in [`Car::geometry`] (false at birth = strip 0 only). `lm24-app` turns it on
    /// in the copies the race draws: one mesh per strip, showing per car and per frame the one of
    /// the `PrepareObjectModel` level ([`Car::face_strip`]). Off with Car Detail Max (improvement).
    pub all_strips: bool,
    /// A **forced** LOD strip (`0` = the finest .. `3` = the coarsest), or `None`. Only the viewer
    /// uses it; the game leaves it `None`. It wins over [`Car::all_strips`]; `LM24_CAR_LOD` wins
    /// over it.
    pub forced_lod: Option<u32>,
}

impl Car {
    /// Builds a car from an `lmcars.trk` already in memory. `name` is the section (`LMCAR01`); the
    /// body is the `BODY` section that follows it.
    pub fn from_bytes(b: &[u8], name: &str) -> Result<Self, ErrorCar> {
        let sections = scan_car_sections(b);
        let pos = sections
            .iter()
            .position(|s| s.kind == CarSectionKind::LmCar && s.name == name)
            .ok_or_else(|| ErrorCar::WithoutCar {
                name: name.to_string(),
            })?;
        let lmcar = &sections[pos];
        let body = sections[pos..]
            .iter()
            .find(|s| s.kind == CarSectionKind::Body)
            .ok_or_else(|| ErrorCar::WithoutBody {
                name: name.to_string(),
            })?;

        let lm = parse_lmcar(b, lmcar).map_err(|source| ErrorCar::LmCar {
            name: name.to_string(),
            source,
        })?;
        let rec = parse_body(b, body.name_offset, body.data_end).map_err(|source| {
            ErrorCar::Body {
                name: name.to_string(),
                source,
            }
        })?;
        let (from, to) = car_payload_range(b, &rec);
        if from + OFF_HEADER + 6 > to || to > b.len() {
            return Err(ErrorCar::BodyDoesNotClose {
                name: name.to_string(),
            });
        }
        let header = [
            i16_in(b, from + OFF_HEADER),
            i16_in(b, from + OFF_HEADER + 2),
            i16_in(b, from + OFF_HEADER + 4),
        ];
        let (transformed, mesh) =
            parse_car_body(b, &rec).ok_or_else(|| ErrorCar::BodyDoesNotClose {
                name: name.to_string(),
            })?;

        let mut wheels: Vec<Wheel> = find_wheel_parts(b, body.data_offset, body.data_end)
            .iter()
            .map(Wheel::from_part)
            .collect();
        wheels.sort_by_key(|r| {
            (
                match r.axis {
                    Axis::Front => 0,
                    Axis::Behind => 1,
                },
                match r.side {
                    Side::Left => 0,
                    Side::Right => 1,
                },
            )
        });

        let materials: Vec<CarMaterial> = lm
            .records
            .iter()
            .enumerate()
            .map(|(index, r)| CarMaterial {
                index,
                texture: (r.value() & 0xFFFF) as u16,
                genre: r.kind(),
                color: r.color(),
                full: r.is_filled(),
            })
            .collect();
        // Every face points to an existing record.
        if let Some((face, f)) = mesh
            .faces
            .iter()
            .enumerate()
            .find(|(_, f)| usize::try_from(f.index()).map_or(true, |i| i >= materials.len()))
        {
            return Err(ErrorCar::MaterialOutsideTable {
                name: name.to_string(),
                face,
                index: f.index(),
                materials: materials.len(),
            });
        }

        Ok(Self {
            name: name.to_string(),
            transformed,
            header,
            mesh,
            materials,
            normal: lm.normals,
            wheels,
            all_strips: false,
            forced_lod: None,
        })
    }

    /// Builds a car from the installation at `root` (`Data\lmcars\lmcars.trk`).
    pub fn from_install(root: &Path, name: &str) -> Result<Self, ErrorCar> {
        let path = lm24_core::game_dir::cars_trk(root);
        let b = std::fs::read(&path).map_err(|source| ErrorCar::Install {
            path: path.clone(),
            source,
        })?;
        Self::from_bytes(&b, name)
    }

    /// Names of all the cars in `lmcars.trk` (the `LMCARnn` sections).
    pub fn names(b: &[u8]) -> Vec<String> {
        scan_car_sections(b)
            .into_iter()
            .filter(|s| s.kind == CarSectionKind::LmCar)
            .map(|s| s.name)
            .collect()
    }

    /// Material `index` (`+0x10` of a face).
    pub fn material(&self, index: i32) -> Option<&CarMaterial> {
        usize::try_from(index)
            .ok()
            .and_then(|i| self.materials.get(i))
    }

    /// How a face with `+0x10 = index` resolves its texture.
    pub fn texture(&self, index: i32) -> TextureResolution {
        match usize::try_from(index) {
            Ok(i) => match self.materials.get(i) {
                Some(m) if m.valid_texture() => TextureResolution::Index {
                    material: i,
                    texture: m.texture,
                },
                Some(m) => TextureResolution::TextureOutsideTex {
                    material: i,
                    texture: m.texture,
                },
                None => TextureResolution::Invalid { index },
            },
            Err(_) => TextureResolution::Invalid { index },
        }
    }

    /// The mesh triangles.
    pub fn triangles(&self) -> Vec<BodyTriangle> {
        self.mesh.triangles()
    }

    /// Colour of the `c52` group that contains this colour index: the first group in the file wins.
    pub fn index_color(&self, index: u16) -> [u8; 3] {
        self.mesh
            .color_groups
            .iter()
            .find(|g| g.indices.contains(&index))
            .map(|g| g.color)
            .unwrap_or([0, 0, 0])
    }

    /// A normal of the pool (index without bit 15). `None` when out of range.
    pub fn normal(&self, index: u16) -> Option<[i16; 3]> {
        self.normal.get(index as usize).copied()
    }

    /// The per-vertex colour table (`+0xc0`), rebuilt like its first writer, `FUN_0045efc0`, with
    /// the object matrix and the scene light.
    ///
    /// The table starts with the file's `ca` entries. Each `c52` group is a stream of `u16`: an
    /// index without bit 15 is a destination that takes the last computed colour; an index with bit
    /// 15 computes a new one from a normal of the pool.
    pub fn color_table(&self, m: &MatrixQ12, light: &LightQ12) -> Vec<[u8; 3]> {
        self.color_table_with_base(m, light, CAR_BASE)
    }

    /// [`Self::color_table`] with an explicit ambient base: with a time scale > 0 (`DAT_006eae08`,
    /// the 24 Hours) `FUN_0045efc0` adds `0x6fd79c >> 1` to `0x40` (`0x45f08f`, `0x45f293`).
    pub fn color_table_with_base(&self, m: &MatrixQ12, light: &LightQ12, base: i32) -> Vec<[u8; 3]> {
        let mut table = self.mesh.colors.clone();
        for g in &self.mesh.color_groups {
            let mut color = g.color;
            for &raw in &g.raw_values {
                if raw & 0x8000 == 0 {
                    if let Some(slot) = table.get_mut(raw as usize) {
                        *slot = color;
                    }
                } else {
                    let normal = raw & 0x7FFF;
                    color = match self.normal(normal) {
                        Some(n) => light_per_normal_with_base(n, m, light, g.color, base),
                        None => color,
                    };
                }
            }
        }
        table
    }

    /// The Q12 3×3 matrix passed to `FUN_0045efc0`, built per object at `0x7067e2` = `[0x6fe1ba] ×
    /// [object+0xc]ᵀ` (`FUN_0042a870`, called at `0x458b53`/`0x458b95`/`0x458cb9`).
    pub fn car_matrix(in_world: &InWorld) -> MatrixQ12 {
        let mut m = [[0i32; 3]; 3];
        for (r, line) in in_world.orientation.iter().enumerate() {
            for (c, v) in line.iter().enumerate() {
                m[r][c] = (v * FIXED_ONE as f32).round() as i32;
            }
        }
        m
    }

    /// The full Q12 3×3 matrix `M` read by `FUN_0045efc0` at `0x7067e2`: `M = base × objectᵀ`, so
    /// `p₀ = M[0]·n = base[0]·n_world`, where `base[0]` is the sun direction ([`sun_base`]).
    pub fn matrix_to_sun(in_world: &InWorld, dir: [i32; 3]) -> MatrixQ12 {
        let mut m = [[0i32; 3]; 3];
        m[0] = Self::base_line(in_world, dir);
        m
    }

    /// One row of `M = base × object` (`FUN_0042a870`, `0x458b53`): `M[r][c] = Σk
    /// base[r][k]·R[k][c] >> 12`.
    pub fn base_line(in_world: &InWorld, dir: [i32; 3]) -> [i32; 3] {
        let r = Self::car_matrix(in_world);
        [0, 1, 2].map(|c| (r[0][c] * dir[0] + r[1][c] * dir[1] + r[2][c] * dir[2]) >> 12)
    }

    /// Steps of the `c4c` block (`FUN_0045e4e0`, another writer of table `+0xc0`): a stream of
    /// `u16`, not fixed triples.
    pub fn reflection_steps(&self) -> Vec<ReflectionStep> {
        let mut out = Vec::new();
        let mut i = 0usize;
        while i < self.mesh.c4c.len() {
            let v = self.mesh.c4c[i];
            if v & 0x8000 == 0 {
                out.push(ReflectionStep::Write { destination: v });
                i += 1;
            } else {
                let Some(vertex) = self.mesh.c4c.get(i + 1).copied() else {
                    break;
                };
                out.push(ReflectionStep::Compute {
                    normal: v & 0x7FFF,
                    vertex,
                });
                i += 2;
            }
        }
        out
    }

    /// Reflection entries (`FUN_0045e4e0` walking the `c4c` list): for each destination, the colour
    /// `(u, intensity, v)` of the last calculation, with the car at `in_world` and the camera at
    /// `view`.
    pub fn reflection_inputs(
        &self,
        in_world: &InWorld,
        view: &ReflectionView,
    ) -> Vec<(u16, [u8; 3])> {
        let m = view.matrix();
        let mut out = Vec::new();
        let mut color: Option<[u8; 3]> = None;
        for this_step in self.reflection_steps() {
            match this_step {
                ReflectionStep::Compute { normal, vertex } => {
                    let (Some(n), Some(v)) = (
                        self.normal(normal),
                        self.mesh.vertex_f32(vertex as usize),
                    ) else {
                        color = None;
                        continue;
                    };
                    let s = 1.0 / FIXED_ONE as f32;
                    let n = in_world.direction_in_world([n[0] as f32 * s, n[1] as f32 * s, n[2] as f32 * s]);
                    color = environment_reflection(in_world.point_in_world(v), n, view, &m);
                }
                ReflectionStep::Write { destination } => {
                    if let Some(c) = color {
                        out.push((destination, c));
                    }
                }
            }
        }
        out
    }

    /// The face range the original draws for LOD level `mode`: the rule of `CullModelGroups`
    /// (`0x459f20`). The 8 `u32` at the start of the mesh (`pre`) split the faces into 4 strips.
    pub fn lod_strip(&self, mode: u32) -> (usize, usize) {
        let total = self.mesh.faces.len();
        let v = |i: usize| self.mesh.pre.get(i).copied().unwrap_or(0) as usize;
        let (a, b, c) = (v(4), v(5), v(6));
        let (from, until) = match mode {
            3 => (0, a),
            2 => (a, a + b),
            1 => (a + b, a + b + c),
            _ => (a + b + c, total),
        };
        (from.min(total), until.min(total).max(from.min(total)))
    }

    /// The requested LOD strip: with [`Car::all_strips`] the 4 (`None`; the drawing picks one per
    /// frame, as `PrepareObjectModel` `0x45d620`), otherwise strip 0.
    fn lod_level(&self) -> Option<u32> {
        lod_level_with(
            std::env::var("LM24_CAR_LOD").ok().as_deref(),
            self.forced_lod,
            self.all_strips,
        )
    }

    /// The LOD level (`0..3`, the `model+0xe0` that draws it) of face `k` of [`Car::geometry`]:
    /// with the 4 strips, the strip the index falls in ([`Car::lod_strip`]); with one, its level.
    pub fn face_strip(&self, k: usize) -> u32 {
        match self.lod_level() {
            Some(n) => n,
            None => (0..4)
                .find(|&m| {
                    let (from, until) = self.lod_strip(m);
                    k >= from && k < until
                })
                .unwrap_or(0),
        }
    }

    /// The faces of the current LOD strip ([`Car::lod_strip`]) with their texture and material
    /// class resolved.
    pub fn geometry(&self) -> Vec<CarFace> {
        let turn_off = std::env::var("LM24_CAR_GROUPS").ok().as_deref() == Some("0");
        let (from, until) = match self.lod_level() {
            Some(mode) => self.lod_strip(mode),
            None => (0, usize::MAX),
        };
        self.mesh
            .faces_with_corners()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| *i >= from && *i < until)
            .map(|(_, face)| (face.triangle, face.second))
            .map(|(t, second)| CarFace {
                second,
                texture: self.texture(t.index),
                code: t.code,
                without_cull: t.without_cull,
                class: if turn_off {
                    MaterialClass::Textured
                } else {
                    MaterialClass::from_code(t.code)
                },
                colors: t.colors,
                triangle: t,
            })
            .collect()
    }

    /// The mesh box (`min`, `max`) in world units.
    pub fn box_(&self) -> ([f32; 3], [f32; 3]) {
        self.mesh.bounds_f32()
    }

    /// Whether every face resolves through the material table.
    pub fn without_gray(&self) -> bool {
        self.mesh
            .faces
            .iter()
            .all(|f| !self.texture(f.index()).is_without_response())
    }

    /// The wheel on the given side and axle.
    pub fn wheel(&self, side: Side, axis: Axis) -> Option<&Wheel> {
        self.wheels.iter().find(|r| r.side == side && r.axis == axis)
    }

    /// The 4 wheel positions in Q12, in the order of [`Car::wheels`].
    pub fn wheel_positions(&self) -> Vec<[i32; 3]> {
        self.wheels.iter().map(|r| r.position_q12).collect()
    }

    /// Tyre radius of the model: half the side of the sprite quad (`+0x134`).
    pub fn tire_radius(&self) -> f32 {
        self.wheels
            .iter()
            .map(|r| r.sprite.side_middle_in_world())
            .fold(0.0f32, f32::max)
    }

    /// Height of the wheel centres in the model (world units), the lowest of the 4.
    pub fn wheel_center_height(&self) -> f32 {
        self.wheels
            .iter()
            .map(|r| r.position_q12[1] as f32 / FIXED_ONE as f32)
            .fold(f32::MAX, f32::min)
    }

    /// How far above the road the car origin must be for the tyres to touch it: `radius − wheel
    /// centre height`. Needed because [`resolve_wheel_pose`] only measures the contacts.
    pub fn origin_height_above_road(&self) -> f32 {
        self.tire_radius() - self.wheel_center_height()
    }

    /// Resolves the pose of this car (see [`resolve_wheel_pose`]).
    pub fn resolve_pose(
        &self,
        in_world: &InWorld,
        ground: &[GroundTriangle],
        params: &PoseParameters,
    ) -> Pose {
        resolve_wheel_pose(&self.wheel_positions(), in_world, ground, params)
    }
}


/// A 3×3 matrix in Q12 (`4096` = 1.0). Row `r` holds the 3 components.
pub type MatrixQ12 = [[i32; 3]; 3];

/// The 3 light vectors, one per channel (R, G, B), each a direction × intensity in Q12:
/// `DAT_006fe184/6/8`, `DAT_006fe18a/c/e`, `DAT_006fe190/2/4`, read by `FUN_0045efc0`.
pub type LightQ12 = [[i32; 3]; 3];

/// Light of an object from the regions it is in (`SetupObjectRender` `0x45df90`, the branches on
/// `obj+0xd8`, written each step by `CarRegionFlags` `0x459a20`).
pub fn object_light_by_regions(
    bits: u32,
    light: LightQ12,
    base: [i32; 3],
    factor: i32,
) -> (LightQ12, [i32; 3], i32) {
    const FROM_TOP: [i32; 3] = [0, -0x1000, 0];
    let with_sun = |v: i32| {
        let mut l = light;
        for c in &mut l {
            c[0] = v;
        }
        l
    };
    if bits & (0x2000 | 0x8000) != 0 {
        let mut l = light;
        for c in &mut l {
            // `sVar >> 2` on the `i16` (`0x45e33a..`).
            c[0] = i32::from(c[0] as i16 >> 2);
        }
        (l, FROM_TOP, factor >> 2)
    } else if bits & 0x4000 != 0 {
        (with_sun(0x2000), FROM_TOP, 200)
    } else if bits & 0x40000 != 0 {
        (with_sun(0x1000), FROM_TOP, 100)
    } else if bits & 0x20000 != 0 {
        (with_sun(0x800), FROM_TOP, 0x32)
    } else {
        (light, base, factor)
    }
}

/// Third light colour of an object with no other car's headlight nearby (`0x45e2eb..0x45e307`):
/// `0x300` on all three channels.
pub const LIGHT_2_WITHOUT_HEADLIGHT: i32 = 0x300;

/// Light of an object from the headlight that lights it most (`SetupObjectRender`
/// `0x45e1ba..0x45e30e`, before the region branches).
pub fn object_light_by_headlight(
    light: LightQ12,
    l: i32,
    headlight_orient: Option<&[i16; 9]>,
) -> (LightQ12, Option<[i32; 3]>) {
    let scale = |v: i32| i32::from(((v * l) >> 8) as i16);
    let mut out = light;
    for c in &mut out {
        c[0] = scale(c[0]);
        c[2] = match headlight_orient {
            Some(_) => scale(c[2]),
            None => LIGHT_2_WITHOUT_HEADLIGHT,
        };
    }
    (out, headlight_orient.map(headlight_direction))
}

/// Direction of the headlight's light (`0x45e27e..0x45e2db`): `(−1000·R[r][1] + 3000·R[r][2]) >>
/// 12` per row `r` of matrix `obj+0xc` of the car that lights.
pub fn headlight_direction(o: &[i16; 9]) -> [i32; 3] {
    [0, 1, 2].map(|r| {
        let v = (-1000 * i32::from(o[3 * r + 1]) + 3000 * i32::from(o[3 * r + 2])) >> 12;
        i32::from(v as i16)
    })
}

/// Colour lit by the normal: the `index >= 0x8000` branch of `FUN_0045efc0`. The light rows are
/// projected on the normal, negatives are clamped, the ambient is added, and the result modulates
/// the group colour.
pub fn light_per_normal(n: [i16; 3], m: &MatrixQ12, light: &LightQ12, albedo: [u8; 3]) -> [u8; 3] {
    light_per_normal_with_base(n, m, light, albedo, CAR_BASE)
}

/// Ambient of the car body and wheels (`FUN_0045efc0`, `FUN_0045f850`).
pub const CAR_BASE: i32 = 0x40;

/// Colour of a wheel face (`FUN_0045f850`, `part+0x130..132`): the body light with the normal on
/// the car's `x` axis, `−x` on even wheels (0/2) and `+x` on odd ones (1/3), without albedo.
pub fn wheel_face_color(index: usize, m: &MatrixQ12, light: &LightQ12, base: i32) -> [u8; 3] {
    let s = if index & 1 == 0 { -0x1000 } else { 0x1000 };
    let p = [0, 1, 2].map(|r| (m[r][0] * s) >> 12);
    let p = [p[0].max(0), p[1].max(0), p[2].max(0x100)];
    [0, 1, 2].map(|c| {
        let l = light[c];
        (((p[0] * l[0] + p[1] * l[1] + p[2] * l[2]) >> 17) + base).clamp(0, 0xff) as u8
    })
}

/// The same with an explicit ambient base: `0x40` for cars (`FUN_0045efc0`) and `DAT_006fd8ec` for
/// track cells (`FUN_0045e870`).
pub fn light_per_normal_with_base(
    n: [i16; 3],
    m: &MatrixQ12,
    light: &LightQ12,
    albedo: [u8; 3],
    base: i32,
) -> [u8; 3] {
    let n = [n[0] as i32, n[1] as i32, n[2] as i32];
    let p = [
        (m[0][0] * n[0] + m[0][1] * n[1] + m[0][2] * n[2]) >> 12,
        (m[1][0] * n[0] + m[1][1] * n[1] + m[1][2] * n[2]) >> 12,
        (m[2][0] * n[0] + m[2][1] * n[1] + m[2][2] * n[2]) >> 12,
    ];
    let p = [p[0].max(0), p[1].max(0), p[2].max(0x100)];
    let mut out = [0u8; 3];
    for c in 0..3 {
        let l = light[c];
        let v = ((p[0] * l[0] + p[1] * l[1] + p[2] * l[2]) >> 17) + base;
        let v = v.clamp(0, 0xFF);
        out[c] = ((albedo[c] as i32 * v) >> 8).clamp(0, 0xFF) as u8;
    }
    out
}

/// The scene light. The 9 `i16` of `DAT_006fe184…DAT_006fe194` come from the track colour file
/// (`Data\Colour\track.coN`): the sun colour, the sky ambient and the day factor.
pub fn scene_light() -> LightQ12 {
    light_scale(SCENE_LIGHT)
}

/// Scales the light by `LM24_CAR_LIGHT=<percentage>` (default 100), for debugging.
pub fn light_scale(mut l: LightQ12) -> LightQ12 {
    if let Some(p) = std::env::var("LM24_CAR_LIGHT")
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok())
    {
        if p != 100 {
            let p = p.max(0);
            for channel in l.iter_mut() {
                for v in channel.iter_mut() {
                    *v = (*v * p) / 100;
                }
            }
        }
    }
    l
}

/// Default scene light: `track.co1` (sun) at noon, the same as [`light_of_one_track`] with `sun =
/// (255,255,255)` and `environment = (255,255,200)`.
pub const SCENE_LIGHT: LightQ12 = [[16320, 0, 16320], [16320, 0, 16320], [16320, 0, 12800]];

/// Scene light from the two `track.coN` colours and the day factor (`0` = night, `1` = day); see
/// [`lm24_data::colour_map::scene_light`].
pub fn light_of_one_track(sun: [u8; 3], environment: [u8; 3], day_factor: f64) -> LightQ12 {
    let s = |v: u8| lm24_data::colour_map::sun_component(v, day_factor) as i32;
    let a = |v: u8| lm24_data::colour_map::environment_component(v, day_factor) as i32;
    [
        [s(sun[0]), 0, a(environment[0])],
        [s(sun[1]), 0, a(environment[1])],
        [s(sun[2]), 0, a(environment[2])],
    ]
}

/// The sun vector (length `3000`, Q12) for a time of day (`FUN_004669E0`), with `y` up: `(0, +3000,
/// 0)` at noon, `(-3000, 0, 0)` at sunrise and `(+3000, 0, 0)` at sunset.
pub fn sun_direction(hour: i32, spawn: i32, per_: i32) -> [i32; 3] {
    lm24_data::colour_map::sun_vector(hour, spawn, per_, 0)
}

/// The `base[0]` used for the light, to be passed to [`Car::matrix_to_sun`]: [`sun_direction`]
/// mirrored in `y`, `[x, −y, z]`.
///
/// The normals stored in the file have the opposite vertical sign, so with the physical direction
/// the roof of the car would be dark at noon. The original keeps this vector with `y` down.
pub fn sun_base(dir: [i32; 3]) -> [i32; 3] {
    [dir[0], -dir[1], dir[2]]
}

/// The sun direction used for drawing: [`sun_base`] of the physical direction.
/// `LM24_CAR_SUN=physical` uses the physical one instead (debugging).
pub fn drawing_sun(dir: [i32; 3]) -> [i32; 3] {
    match std::env::var("LM24_CAR_SUN").ok().as_deref() {
        Some("physical") => dir,
        _ => sun_base(dir),
    }
}

/// The scene time in seconds since midnight: `LM24_CAR_TIME=<seconds>` if set, then `hour_weather`.
pub fn scene_hour(hour_weather: u32) -> i32 {
    if let Some(h) = std::env::var("LM24_CAR_TIME")
        .ok()
        .and_then(|s| s.trim().parse::<i32>().ok())
    {
        return h;
    }
    hour_weather as i32
}

/// A step of the `c4c` block (`FUN_0045e4e0`). The list is a stream of `u16`: see
/// [`Car::reflection_steps`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReflectionStep {
    /// A value without bit 15: writes to index `destination` of table `+0xc0` the colour of the
    /// previous [`ReflectionStep::Compute`].
    Write {
        destination: u16,
    },
    /// A value with bit 15: computes the colour from a normal of the pool and a vertex position
    /// (its screen position gives the view direction).
    Compute {
        /// Index into the normal pool (bit 15 removed).
        normal: u16,
        /// Vertex index (the next `u16`): the screen `x, y` of the transformed vertex (`+4`/`+8` of
        /// the `0x14`-byte record of `model+0x58`).
        vertex: u16,
    },
}

/// Reflection environment (`0x6fd92e`, `FUN_00466310`): `Ry(slot 24) × Rx(slot 23)` of the `.coN`,
/// in degrees (`degrees·4096/360`, sine table `0x4b619a`).
pub fn environment_base(degrees_x: i32, degrees_y: i32) -> [[i32; 3]; 3] {
    let cos_sine = |degrees: i32| {
        let a = ((degrees << 12) / 360) & 0xfff;
        let t = a as f64 * std::f64::consts::TAU / 4096.0;
        (
            (t.sin() * FIXED_ONE as f64).round() as i32,
            (t.cos() * FIXED_ONE as f64).round() as i32,
        )
    };
    // `FUN_00452f40` (Rx) and `FUN_00452fa0` (Ry), row by row.
    let (sx, cx) = cos_sine(degrees_x);
    let rx = [[FIXED_ONE, 0, 0], [0, cx, sx], [0, -sx, cx]];
    let (sy, cy) = cos_sine(degrees_y);
    let ry = [[cy, 0, sy], [0, FIXED_ONE, 0], [-sy, 0, cy]];
    product_q12(&ry, &rx)
}

/// `FUN_0042a870`: `out[i][j] = Σ A[i][k]·B[k][j] >> 12` (the engine's Q12 `A × B`).
pub fn product_q12(a: &[[i32; 3]; 3], b: &[[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let mut out = [[0i32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (a[i][0] * b[0][j] + a[i][1] * b[1][j] + a[i][2] * b[2][j]) >> 12;
        }
    }
    out
}

/// What `FUN_0045e4e0` (the environment reflection) reads from the scene. `lines` = camera
/// `0x6fd428` as the original stores it: right, up, −front (unit vectors, in world space).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ReflectionView {
    /// Camera position, in `E`.
    pub camera: [f32; 3],
    /// The 3 rows of `0x6fd428`: right, up and −front.
    pub lines: [[f32; 3]; 3],
    /// The environment `0x6fd92e` (Q12).
    pub base: [[i32; 3]; 3],
    /// `0x7062b0` (o *slot* 25).
    pub scale_g: f32,
    /// `0x7062b4` (o *slot* 26).
    pub deviation_g: f32,
}

/// The `.coN` slots that are the same in all 34 files.
pub const DEFAULT_REFLECTION_SLOTS: [i32; 4] = [180, 0, 50, 0];

impl ReflectionView {
    /// The view from the camera and slots 23..26 of the `.coN`.
    pub fn new(camera: [f32; 3], lines: [[f32; 3]; 3], slots: [i32; 4]) -> Self {
        Self {
            camera,
            lines,
            base: environment_base(slots[0], slots[1]),
            scale_g: slots[2] as f32,
            deviation_g: slots[3] as f32,
        }
    }

    /// `0x7067f4` = `base × transpose(0x6fd428)`, in Q12 (`FUN_0042a870`).
    pub fn matrix(&self) -> [[i32; 3]; 3] {
        let q = |v: f32| (v * FIXED_ONE as f32).round() as i32;
        let mut t = [[0i32; 3]; 3];
        for (j, line) in self.lines.iter().enumerate() {
            for (k, v) in line.iter().enumerate() {
                t[k][j] = q(*v);
            }
        }
        product_q12(&self.base, &t)
    }
}

/// One calculation of `FUN_0045e4e0`: the colour `(u, intensity, v)` of a vertex. `p` is its
/// position and `n` its unit normal, both in world space; `m` is [`ReflectionView::matrix`].
pub fn environment_reflection(
    p: [f32; 3],
    n: [f32; 3],
    view: &ReflectionView,
    m: &[[i32; 3]; 3],
) -> Option<[u8; 3]> {
    let pt = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let q = [
        p[0] - view.camera[0],
        p[1] - view.camera[1],
        p[2] - view.camera[2],
    ];
    let [right, top, behind] = view.lines;
    let z = -pt(behind, q);
    if z <= 1e-6 {
        return None;
    }
    let dx = 0.5 * pt(right, q) / z;
    let dy = -0.5 * pt(top, q) / z;
    let (a, b, c) = (pt(right, n), pt(top, n), pt(behind, n));
    let f = 2.0 * (c * 0.5 + b * dy + a * dx);
    let r = [
        (dx - f * a) * 0.031_25,
        (dy - f * b) * 0.031_25,
        (0.5 - f * c) * 0.031_25,
    ];
    let line = |i: usize| m[i][0] as f32 * r[0] + m[i][1] as f32 * r[1] + m[i][2] as f32 * r[2];
    let sat = |v: f32| v.clamp(0.0, 255.0) as u8;
    Some([
        sat(line(0) + 128.0),
        sat(line(1) * view.scale_g / 16.0 + view.deviation_g),
        sat(line(2) + 128.0),
    ])
}

// ---------------------------------------------------------------------------
// A pose
// ---------------------------------------------------------------------------

/// Wheel rolling: the 2 rotation angles (`car+0x25ac`/`+0x25b0`, Q12, wrapping at `0x1000`) and the
/// applied steering (`car+0x25b4`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Rolling {
    /// The 2 angles (`[0]` = front wheels).
    pub angles: [i32; 2],
    /// Applied steering (`+0x25b4`, Q12), front wheels only.
    pub manure: i32,
}

impl Rolling {
    /// No rotation or steering.
    pub fn stopped() -> Self {
        Self::default()
    }

    /// Reads the rolling from the car state.
    pub fn from_state(car: &CarState) -> Self {
        Self {
            angles: car.wheel_angle,
            manure: car.steer,
        }
    }
}

/// How many `pos` of `car_sim` (raw, the game's `u` in Q6) there are in a world unit (`E`): `64 ×
/// 4096 = 262144`.
pub const UWORLD_PER_POS: i64 = (1i64 << POS_SHIFT) * FIXED_ONE as i64;

/// Where the car is in the world and where it points. The orientation is the local → world matrix
/// of `car+0xa4…+0xb4` (9 Q12 `i16`, row by row).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InWorld {
    /// Position in world units (`E`); see [`InWorld::from_state`].
    pub origin: [f32; 3],
    /// Local → world matrix.
    pub orientation: [[f32; 3]; 3],
    /// Suspension axis (the car's "down", unit vector, world space).
    pub suspension_axis: [f32; 3],
    /// Wheel rolling.
    pub rolling: Rolling,
}

impl InWorld {
    /// An upright car (identity orientation) at a position.
    pub fn standing(origin: [f32; 3]) -> Self {
        Self {
            origin,
            orientation: IDENTITY,
            suspension_axis: [0.0, -1.0, 0.0],
            rolling: Rolling::stopped(),
        }
    }

    /// Reads the placement from the car state. The position goes from raw to `E` by division, not
    /// by `>>`, which would truncate.
    pub fn from_state(car: &CarState) -> Self {
        let s = 1.0 / FIXED_ONE as f32;
        let mut m = IDENTITY;
        for r in 0..3 {
            for c in 0..3 {
                m[r][c] = car.orient[r * 3 + c] as f32 * s;
            }
        }
        let top = normalize([m[0][1], m[1][1], m[2][1]]);
        let to_world = 1.0 / UWORLD_PER_POS as f32;
        Self {
            origin: [
                car.pos[0] as f32 * to_world,
                car.pos[1] as f32 * to_world,
                car.pos[2] as f32 * to_world,
            ],
            orientation: m,
            suspension_axis: [-top[0], -top[1], -top[2]],
            rolling: Rolling::from_state(car),
        }
    }

    /// The car's "up" (the opposite of the suspension axis).
    pub fn to_top(&self) -> [f32; 3] {
        [
            -self.suspension_axis[0],
            -self.suspension_axis[1],
            -self.suspension_axis[2],
        ]
    }

    /// A local point in world space (`origin + R · local`).
    pub fn point_in_world(&self, local: [f32; 3]) -> [f32; 3] {
        let mut out = self.origin;
        for (r, line) in self.orientation.iter().enumerate() {
            out[r] += line[0] * local[0] + line[1] * local[1] + line[2] * local[2];
        }
        out
    }

    /// A local direction in world space (`R · d`, no translation).
    pub fn direction_in_world(&self, d: [f32; 3]) -> [f32; 3] {
        let mut out = [0.0f32; 3];
        for (r, line) in self.orientation.iter().enumerate() {
            out[r] = line[0] * d[0] + line[1] * d[1] + line[2] * d[2];
        }
        out
    }
}

/// The identity matrix.
const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Pose parameters.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseParameters {
    /// Length of each wheel's probe along the suspension axis (segment A→B of
    /// `WheelGroundContact`), from `centre + window/2` to `centre − window/2`.
    pub suspension_window: f32,
    /// Maximum suspension travel (`limit`, compared with `0x5c8` in `CarBuildPoseAi`).
    pub limit: f32,
}

impl Default for PoseParameters {
    fn default() -> Self {
        Self {
            suspension_window: 0.06,
            limit: 0.04,
        }
    }
}

impl PoseParameters {
    /// Derives window and limit from the car's geometry: the window is `4 × side_middle` (the wheel
    /// diameter with margin) and the limit `2 × side_middle`.
    pub fn from_car(car: &Car) -> Self {
        let side = car
            .wheels
            .iter()
            .map(|r| r.sprite.side_middle_in_world())
            .fold(0.0f32, f32::max);
        if side <= 0.0 {
            return Self::default();
        }
        Self {
            suspension_window: 4.0 * side,
            limit: 2.0 * side,
        }
    }
}

/// What the pose resolved for a wheel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoseContact {
    /// Whether the wheel found a surface.
    pub found: bool,
    /// Contact point in world space (or the bottom of the probe without contact).
    pub point: [f32; 3],
    /// Normal of the ground face (or the car's "up" without contact).
    pub normal: [f32; 3],
    /// Suspension travel: distance from the wheel centre to the face plane along the normal,
    /// limited to [`PoseParameters::limit`], in world units.
    pub travel: f32,
    /// The same in Q12 (an `i16` in the original).
    pub travel_q12: i16,
    /// Probe mount point in body coordinates: the wheel position in the file plus the vertical
    /// travel. Not the centre of the drawn wheel, which is `+0x20/24/28` of each wheel.
    pub location_fixing: [i16; 3],
    /// The same point in world space.
    pub world_fixing: [f32; 3],
    /// Material of the contact face (`−1` if none).
    pub material: i32,
    /// Material code (`+0x03` of the record) of the contact face.
    pub material_code: u8,
}

impl PoseContact {
    /// An empty contact (no ground found).
    pub const EMPTY: Self = Self {
        found: false,
        point: [0.0; 3],
        normal: [0.0, 1.0, 0.0],
        travel: 0.0,
        travel_q12: 0,
        location_fixing: [0; 3],
        world_fixing: [0.0; 3],
        material: -1,
        material_code: 0,
    };
}

/// The car pose resolved from the contacts of the 4 wheels.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    /// Where the car was.
    pub in_world: InWorld,
    /// The 4 wheels, in the order of [`Car::wheels`].
    pub wheels: [PoseContact; 4],
    /// Mean of the contact points (`CarBuildPoseAi`, step 1), only of wheels on the ground. Without
    /// contacts, the mean of the probe bottoms.
    pub mean_value: [f32; 3],
    /// Ground normal: the normalised sum of the 4 surface normals. Without contacts, the car's
    /// "up".
    pub ground_normal: [f32; 3],
    /// How many wheels found a surface.
    pub wheels_in_ground: u8,
    /// Flag `body+0xb8` (`0` or `1`): `1` if any wheel found ground.
    pub flag: u8,
    /// The limit applied.
    pub limit: f32,
}

impl Pose {
    /// How many wheels are in the air.
    pub fn wheels_in_air(&self) -> u8 {
        4 - self.wheels_in_ground
    }

    /// World point where the wheel is drawn: the mount with the sprite moved outwards
    /// (`+0x136`/`+0x138`, chosen by sign).
    pub fn sprite_center(&self, wheel: &Wheel, i: usize) -> [f32; 3] {
        let af = wheel.sprite.offset_to_outside(wheel.position_q12[0]);
        let local = [
            self.wheels[i].location_fixing[0] as f32 / FIXED_ONE as f32 + af,
            self.wheels[i].location_fixing[1] as f32 / FIXED_ONE as f32,
            self.wheels[i].location_fixing[2] as f32 / FIXED_ONE as f32,
        ];
        self.in_world.point_in_world(local)
    }
}

/// Resolves the pose of the 4 wheels from the ground contact. Takes the wheel positions (Q12)
/// instead of the [`Car`] so it can be tested without the real file.
pub fn resolve_wheel_pose(
    wheels: &[[i32; 3]],
    in_world: &InWorld,
    ground: &[GroundTriangle],
    params: &PoseParameters,
) -> Pose {
    resolve_wheel_pose_with(wheels, in_world, params, |a, b, center| {
        wheel_contact(ground, a, b).or_else(|| {
            resource_contact(ground, center, params.suspension_window.max(0.06), 2.0)
        })
    })
}

/// [`resolve_wheel_pose`] with each wheel's contact given by `touch(a, b, center)`, so the app can
/// pass the game's search (`ground::game_wheel_contact`).
pub fn resolve_wheel_pose_with(
    wheels: &[[i32; 3]],
    in_world: &InWorld,
    params: &PoseParameters,
    mut touch: impl FnMut([f32; 3], [f32; 3], [f32; 3]) -> Option<crate::ground::GroundContact>,
) -> Pose {
    let mut contacts = [PoseContact::EMPTY; 4];
    let window_half = params.suspension_window * 0.5;
    let axis = in_world.suspension_axis;
    let top = in_world.to_top();

    let mut point_sum = [0.0f32; 3];
    let mut background_sum = [0.0f32; 3];
    let mut normal_sum = [0.0f32; 3];
    let mut in_ground = 0u8;
    let how_many = wheels.len().min(4).max(1) as f32;

    for (i, pos) in wheels.iter().take(4).enumerate() {
        let local = [
            pos[0] as f32 / FIXED_ONE as f32,
            pos[1] as f32 / FIXED_ONE as f32,
            pos[2] as f32 / FIXED_ONE as f32,
        ];
        let center = in_world.point_in_world(local);
        let a = [
            center[0] - axis[0] * window_half,
            center[1] - axis[1] * window_half,
            center[2] - axis[2] * window_half,
        ];
        let b = [
            center[0] + axis[0] * window_half,
            center[1] + axis[1] * window_half,
            center[2] + axis[2] * window_half,
        ];

        let mut c = PoseContact {
            point: b,
            normal: top,
            ..PoseContact::EMPTY
        };
        // `WheelContactFallback`: when the segment crosses no face (gaps in the `.trk`), looks for
        // the nearest horizontal face.
        let found = touch(a, b, center);
        if let Some(found) = found {
            let plane = found.plane;
            let travel = plane.distance(center).clamp(0.0, params.limit);
            let travel_q12 = (travel * FIXED_ONE as f32).round() as i16;
            let location_fixing = [
                pos[0] as i16,
                (pos[1] + travel_q12 as i32).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                pos[2] as i16,
            ];
            let fix_local_f = [
                location_fixing[0] as f32 / FIXED_ONE as f32,
                location_fixing[1] as f32 / FIXED_ONE as f32,
                location_fixing[2] as f32 / FIXED_ONE as f32,
            ];
            c = PoseContact {
                found: true,
                point: found.point,
                normal: plane.normal,
                travel,
                travel_q12,
                location_fixing,
                world_fixing: in_world.point_in_world(fix_local_f),
                material: found.material,
                material_code: found.material_code,
            };
            in_ground += 1;
            for k in 0..3 {
                point_sum[k] += found.point[k];
                normal_sum[k] += plane.normal[k];
            }
        } else {
            // Without contact the mount is the wheel position itself.
            let location_fixing = [
                pos[0] as i16,
                pos[1].clamp(i16::MIN as i32, i16::MAX as i32) as i16,
                pos[2] as i16,
            ];
            let fix_local_f = [
                location_fixing[0] as f32 / FIXED_ONE as f32,
                location_fixing[1] as f32 / FIXED_ONE as f32,
                location_fixing[2] as f32 / FIXED_ONE as f32,
            ];
            c.location_fixing = location_fixing;
            c.world_fixing = in_world.point_in_world(fix_local_f);
            // The original only averages contact points. Without contact (`0x7fff`) there is no
            // point; the probe bottom is kept in case no wheel finds ground.
            for k in 0..3 {
                background_sum[k] += b[k];
            }
        }
        contacts[i] = c;
    }

    let mean_value = if in_ground > 0 {
        [0usize, 1, 2].map(|k| point_sum[k] / in_ground as f32)
    } else {
        [0usize, 1, 2].map(|k| background_sum[k] / how_many)
    };
    let ground_normal = if in_ground > 0 {
        normalize(normal_sum)
    } else {
        top
    };

    Pose {
        in_world: *in_world,
        wheels: contacts,
        mean_value,
        ground_normal,
        wheels_in_ground: in_ground,
        flag: u8::from(in_ground > 0),
        limit: params.limit,
    }
}

/// The 4 body probes (`CarUpdateBodyPlayer` `0x43a6a0`), in order: w0, w0 with x mirrored, w2, w2
/// mirrored (`wheels[0]` and `wheels[2]`).
pub fn probe_segments(
    wheels: &[[i32; 3]],
    in_world: &InWorld,
    params: &PoseParameters,
) -> Option<[([f32; 3], [f32; 3]); 4]> {
    if wheels.len() < 3 {
        return None;
    }
    let q = |v: i32| v as f32 / FIXED_ONE as f32;
    let half = params.suspension_window * 0.5;
    let top = half;
    let axis = in_world.suspension_axis;
    let y = q(wheels[0][1]);
    let probe = |x: f32, z: f32| {
        let c = in_world.point_in_world([x, y, z]);
        (
            [
                c[0] - axis[0] * top,
                c[1] - axis[1] * top,
                c[2] - axis[2] * top,
            ],
            [
                c[0] + axis[0] * half,
                c[1] + axis[1] * half,
                c[2] + axis[2] * half,
            ],
        )
    };
    let (x0, z0) = (q(wheels[0][0]), q(wheels[0][2]));
    let (x2, z2) = (q(wheels[2][0]), q(wheels[2][2]));
    Some([probe(x0, z0), probe(-x0, z0), probe(x2, z2), probe(-x2, z2)])
}

/// Whether [`probe_segments`] uses the original's `B.y` height: the probes come from the original's
/// integer points (`car+0xa4`, `pos>>6`, `0x474adb`).
pub const USE_B_Y_MEASURED: bool = true;

/// `B.y` of the 4 probe segments (`CarUpdateBodyPlayer` `0x43a751..0x43a861`): `(20f4 + 20ec −
/// 20fc) − i16(w0+0x134) − 0xb9`, in integer game units.
pub fn probe_height_b(c20f4: i32, c20ec: i32, c20fc: i32, w0_134: i16) -> i32 {
    c20f4
        .wrapping_add(c20ec)
        .wrapping_sub(c20fc)
        .wrapping_sub(i32::from(w0_134))
        .wrapping_sub(0xb9)
}

/// Per-car constants of `B.y`: `car+0x20f4/0x20ec/0x20fc/0x2100` + `i16(w0+0x134)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProbeHeights {
    pub c20f4: i32,
    pub c20ec: i32,
    pub c20fc: i32,
    pub c2100: i32,
    pub w0_134: i16,
}

impl ProbeHeights {
    /// `FUN_00486360` on the 27-value tuning (`p[3..5]`) plus `wheel0_24` (`+0x20ec = wheel0+0x24`)
    /// and `w0+0x134`.
    pub fn from_tuning(p: &[i32; 27], wheel0_24: i32, w0_134: i16) -> Self {
        Self {
            c20f4: p[3].wrapping_neg() >> 12,
            c20fc: p[4] >> 12,
            c2100: p[5].clamp(p[4].wrapping_sub(0x8000), p[4].wrapping_add(0x8000)) >> 12,
            c20ec: wheel0_24,
            w0_134,
        }
    }

    /// `B.y` in integer body units ([`probe_height_b`]).
    pub fn b_y(&self) -> i32 {
        probe_height_b(self.c20f4, self.c20ec, self.c20fc, self.w0_134)
    }
}

/// `A.y = ((miny+maxy)>>1) − sy − (vy<0 ? vy>>6 : 0)`, in body units; `vy_raw` in `u×64` (`<0` =
/// falling). `bounds_y` = `[miny − sy, maxy − sy]`.
pub fn probe_height(bounds_y: [i16; 2], vy_raw: i32) -> i32 {
    ((i32::from(bounds_y[0]) + i32::from(bounds_y[1])) >> 1)
        - if vy_raw < 0 { vy_raw >> 6 } else { 0 }
}

/// Like [`probe_segments`], but with the original's `A.y`/`B.y` when `use_` is set and `measure` is
/// `Some((heights, bounds_y, vy_raw))`.
pub fn probe_segments_with(
    wheels: &[[i32; 3]],
    in_world: &InWorld,
    params: &PoseParameters,
    use_: bool,
    measure: Option<(&ProbeHeights, [i16; 2], i32)>,
) -> Option<[([f32; 3], [f32; 3]); 4]> {
    let (Some((alt, by, vy)), true) = (measure, use_) else {
        return probe_segments(wheels, in_world, params);
    };
    if wheels.len() < 3 {
        return None;
    }
    let q = |v: i32| v as f32 / FIXED_ONE as f32;
    let (ay, b_y) = (q(probe_height(by, vy)), q(alt.b_y()));
    let probe = |x: f32, z: f32| {
        (
            in_world.point_in_world([x, ay, z]),
            in_world.point_in_world([x, b_y, z]),
        )
    };
    let (x0, z0) = (q(wheels[0][0]), q(wheels[0][2]));
    let (x2, z2) = (q(wheels[2][0]), q(wheels[2][2]));
    Some([probe(x0, z0), probe(-x0, z0), probe(x2, z2), probe(-x2, z2)])
}

/// The 4 probes in integer `u`, as `CarUpdateBodyPlayer` passes them to `WheelGroundContact`: local
/// points `(±x, A.y | B.y, z)` of wheels 0 and 2 (same order as [`probe_segments_with`]).
pub fn probes_u_segments(
    wheels: &[[i32; 3]],
    orient: &[i16; 9],
    pos_raw: [i32; 3],
    alt: &ProbeHeights,
    bounds_y: [i16; 2],
    vy_raw: i32,
) -> Option<[([i32; 3], [i32; 3]); 4]> {
    if wheels.len() < 3 {
        return None;
    }
    let (ay, by) = (probe_height(bounds_y, vy_raw), alt.b_y());
    let base = pos_raw.map(|v| v >> 6);
    let world = |l: [i32; 3]| {
        let r = lm24_data::car_detection::rotate_location_to_world(l, *orient);
        [0, 1, 2].map(|k| r[k].wrapping_add(base[k]))
    };
    let probe = |x: i32, z: i32| (world([x, ay, z]), world([x, by, z]));
    let (x0, z0) = (wheels[0][0], wheels[0][2]);
    let (x2, z2) = (wheels[2][0], wheels[2][2]);
    Some([probe(x0, z0), probe(-x0, z0), probe(x2, z2), probe(-x2, z2)])
}



/// Pose LOD: `car+0x550` of `CarBuildPoseAi`/`CarBuildPosePlayer` (`0x436717..0x43674f`,
/// `0x441397..0x4413cf`), which decides how often the pose is recomputed. With `DAT_006fd414 != 0`
/// it is always recomputed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PoseLod {
    /// `car+0x550 == 0`.
    #[default]
    Always,
    /// `1`: on the parity of `car+0x14 + DAT_004bc828`.
    Cada2,
    /// `2`: `DAT_004bc828 & 3 == 0`.
    Cada4,
    /// `3`: `DAT_004bc828 & 7 == 0`.
    Cada8,
    /// Any other value (5 in `FUN_00421470`).
    Never,
}

impl PoseLod {
    /// Raw field value (`car+0x550`, a `byte`).
    pub fn from_level(level: u8) -> Self {
        match level {
            0 => Self::Always,
            1 => Self::Cada2,
            2 => Self::Cada4,
            3 => Self::Cada8,
            _ => Self::Never,
        }
    }
}


/// Transparency mode of the car textures (`CAR_MASK` in the viewer).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransparencyMode {
    /// All opaque (`CAR_MASK=0`).
    Opaque,
    /// Cutout by the colour key (`CAR_MASK=1`, as on the track).
    Crop,
    /// Alpha blending (`CAR_MASK=2`).
    #[default]
    Mix,
}

/// Suggested mode for a texture: with a colour key → cutout, without one → opaque.
pub fn mode_per_key_color(has_color_key: Option<bool>) -> TransparencyMode {
    match has_color_key {
        Some(true) => TransparencyMode::Crop,
        _ => TransparencyMode::Opaque,
    }
}

/// Suggested mode for texture `index` of `lmcars.tex`.
pub fn transparency_mode(tex: &CarTexFile, index: usize) -> TransparencyMode {
    mode_per_key_color(tex.textures.get(index).map(|t| t.has_color_key()))
}


fn i16_in(b: &[u8], at: usize) -> i16 {
    i16::from_le_bytes([b[at], b[at + 1]])
}

fn f32_in(b: &[u8], at: usize) -> f32 {
    f32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

fn normalize(v: [f32; 3]) -> [f32; 3] {
    let n = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if n <= 1e-9 {
        [0.0, 1.0, 0.0]
    } else {
        [v[0] / n, v[1] / n, v[2] / n]
    }
}


#[cfg(test)]
mod tests {
    #[test]
    fn light_under_footbridge_and_from_ce() {
        let k = |v: i32| (v * 255) >> 8;
        let light = [[k(13248), 0, 768], [k(13248), 0, 768], [k(13248), 0, 768]];
        let base = [-1278, -2713, 0];
        let (l, b, f) = object_light_by_regions(0xa000, light, base, 191);
        assert_eq!(l, [[3299, 0, 768]; 3]);
        assert_eq!(b, [0, -4096, 0]);
        assert_eq!(f, 47);
        assert_eq!(object_light_by_regions(0, light, base, 191), (light, base, 191));
        assert_eq!(object_light_by_regions(0x4000, light, base, 191).2, 200);
        assert_eq!(object_light_by_regions(0x10000, light, base, 191), (light, base, 191));
    }

    #[test]
    fn object_light_by_headlight_check() {
        let light = [[13248, 0, 16320]; 3];
        let (l, d) = object_light_by_headlight(light, 255, None);
        assert_eq!(l, [[13196, 0, 0x300]; 3]);
        assert_eq!(d, None);
        assert_eq!(object_light_by_regions(0xa000, l, [0; 3], 191).0, [[3299, 0, 768]; 3]);
        let id = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        let (l, d) = object_light_by_headlight(light, 0x80, Some(&id));
        assert_eq!(l, [[6624, 0, 8160]; 3]);
        assert_eq!(d, Some([0, -1000, 3000]));
    }

    use super::*;
    use crate::ground::Plane;

    fn ground(height: f32) -> Vec<GroundTriangle> {
        let plane_q12 = [
            0i16,
            FIXED_ONE as i16,
            0,
            (height * FIXED_ONE as f32) as i16,
        ];
        let plane = Plane::da_q12(plane_q12);
        let v = |x: f32, z: f32| [x, height, z];
        let tri = |a: [f32; 3], b: [f32; 3], c: [f32; 3], face: usize| GroundTriangle {
            vertices: [a, b, c],
            indices: [0, 1, 2],
            plane,
            plane_q12,
            material: 3,
            material_code: 0,
            local: None,
            flags: 0,
            face,
            face_node: 0,
        };
        vec![
            tri(v(-1.0, -1.0), v(1.0, -1.0), v(1.0, 1.0), 0),
            tri(v(-1.0, -1.0), v(1.0, 1.0), v(-1.0, 1.0), 1),
        ]
    }

    fn first_wheels() -> Vec<[i32; 3]> {
        vec![
            [136, -33, 207],
            [-137, -33, 207],
            [120, -33, -231],
            [-122, -33, -231],
        ]
    }

    #[test]
    fn material_class_follows_table_dat_004a7900() {
        for c in [6u8, 7, 8, 9, 13, 15, 16, 17, 18] {
            assert_eq!(
                MaterialClass::from_code(c),
                MaterialClass::Textured,
                "code {c}"
            );
        }
        assert_eq!(
            MaterialClass::from_code(10),
            MaterialClass::Transparent
        );
        for c in [0u8, 1, 2, 3, 4, 5, 11, 12, 14, 19, 20, 31] {
            assert_eq!(
                MaterialClass::from_code(c),
                MaterialClass::Smooth,
                "code {c}"
            );
        }
        for c in [32u8, 33, 200, 255] {
            assert_eq!(
                MaterialClass::from_code(c),
                MaterialClass::Smooth,
                "code {c}"
            );
        }
    }

    #[test]
    fn face_code_exits_from_byte_0xd() {
        let f = lm24_data::lmcars_body::BodyFace {
            first: 0,
            plane: [0; 4],
            extra: [0x0000_0900u32 as i32, 0],
        };
        assert_eq!(f.code(), 9);
        assert_eq!(
            MaterialClass::from_code(f.code()),
            MaterialClass::Textured
        );
    }

    #[test]
    fn sprite_and_square_in_yz_with_uvs_in_corners() {
        let mut data = [0u8; WHEEL_DATA_LEN];
        data[SPRITE_SIDE_MIDDLE..SPRITE_SIDE_MIDDLE + 2].copy_from_slice(&55i16.to_le_bytes());
        data[SPRITE_OFFSET[0]..SPRITE_OFFSET[0] + 2]
            .copy_from_slice(&(-18i16).to_le_bytes());
        data[SPRITE_OFFSET[1]..SPRITE_OFFSET[1] + 2]
            .copy_from_slice(&17i16.to_le_bytes());
        for (k, u) in [0.135f32, 0.236, 0.361, 0.416].iter().enumerate() {
            data[W_UVS[k]..W_UVS[k] + 4].copy_from_slice(&u.to_le_bytes());
        }
        let s = WheelSprite::from_payload(&data);
        assert_eq!(s.side_middle, 55);
        let c = s.corners();
        let l = 55.0 / 4096.0;
        assert!(c.iter().all(|p| p[0] == 0.0));
        assert!((c[0][1] + l).abs() < 1e-6 && (c[2][1] - l).abs() < 1e-6);
        assert!((c[0][2] + l).abs() < 1e-6 && (c[2][2] - l).abs() < 1e-6);
        assert!((s.offset_to_outside(136) - 17.0 / 4096.0).abs() < 1e-9);
        assert!((s.offset_to_outside(-137) + 18.0 / 4096.0).abs() < 1e-9);
        let uv = s.corner_uv();
        assert_eq!(uv[0], [0.135, 0.236]);
        assert_eq!(uv[1], [0.361, 0.236]);
        assert_eq!(uv[2], [0.361, 0.416]);
        assert_eq!(uv[3], [0.135, 0.416]);
    }

    #[test]
    fn b_y_panoz_example_minus_267() {
        let mut p = [0i32; 27];
        p[3] = 3 << 12;
        p[4] = 9 << 12;
        p[5] = 10 << 12;
        let alt = ProbeHeights::from_tuning(&p, -15, 55);
        assert_eq!((alt.c20f4, alt.c20fc, alt.c2100), (-3, 9, 10));
        assert_eq!(alt.b_y(), -267);
    }

    #[test]
    fn probe_height_b_follows_desassembly() {
        // (20f4+20ec−20fc) − i16(w0+0x134) − 0xb9
        assert_eq!(probe_height_b(1000, 500, 200, 10), 1300 - 10 - 0xb9);
        assert_eq!(probe_height_b(0, 0, 0, -5), 5 - 0xb9);
        assert!(USE_B_Y_MEASURED);
    }

    #[test]
    fn probes_measures_both_paths() {
        let wheels = first_wheels();
        let node = InWorld::standing([0.0, 0.06, 0.0]);
        let params = PoseParameters::default();
        let mut p = [0i32; 27];
        p[3] = -(5 << 12);
        p[4] = 2 << 12;
        p[5] = 100 << 12;
        let alt = ProbeHeights::from_tuning(&p, 0x30, 7);
        assert_eq!((alt.c20f4, alt.c20fc), (5, 2));
        assert_eq!(alt.c2100, ((2 << 12) + 0x8000) >> 12);
        assert_eq!(alt.b_y(), 5 + 0x30 - 2 - 7 - 0xb9);
        assert_eq!(probe_height([-10, 30], 0), 10);
        assert_eq!(probe_height([-3, 0], 0), -2);
        assert_eq!(probe_height([-10, 30], -128), 12);
        assert_eq!(probe_height([-10, 30], 128), 10);
        let old = probe_segments(&wheels, &node, &params);
        let m = Some((&alt, [-10i16, 30], 0));
        assert_eq!(
            probe_segments_with(&wheels, &node, &params, false, m),
            old
        );
        assert_eq!(
            probe_segments_with(&wheels, &node, &params, true, None),
            old
        );
        let s = probe_segments_with(&wheels, &node, &params, true, m).unwrap();
        assert!((s[0].0[1] - 0.06 - 10.0 / 4096.0).abs() < 1e-5);
        assert!((s[0].1[1] - 0.06 - alt.b_y() as f32 / 4096.0).abs() < 1e-5);
        assert_eq!(s[0].0[0], -s[1].0[0]);
    }

    #[test]
    fn pose_in_a_ground_plane_finds_4_wheels() {
        let terrain = ground(0.0);
        let node = InWorld::standing([0.0, 0.01, 0.0]);
        let params = PoseParameters::default();
        let pose = resolve_wheel_pose(&first_wheels(), &node, &terrain, &params);
        assert_eq!(pose.wheels_in_ground, 4);
        assert_eq!(pose.wheels_in_air(), 0);
        assert_eq!(pose.flag, 1);
        assert!((pose.ground_normal[1] - 1.0).abs() < 1e-6);
        assert!(pose.mean_value[1].abs() < 1e-6, "media {:?}", pose.mean_value);
        for c in &pose.wheels {
            assert!(c.found);
            assert!((c.travel - 0.002).abs() < 1e-3, "travel {}", c.travel);
            assert!(c.location_fixing[1] > first_wheels()[0][1] as i16 - 1);
            assert!(c.point[1].abs() < 1e-6);
        }
    }

    #[test]
    fn travel_is_limited_by_limit() {
        let terrain = ground(0.0);
        let node = InWorld::standing([0.0, 0.5, 0.0]);
        let params = PoseParameters {
            suspension_window: 4.0,
            limit: 0.01,
        };
        let pose = resolve_wheel_pose(&first_wheels(), &node, &terrain, &params);
        assert_eq!(pose.wheels_in_ground, 4);
        for c in &pose.wheels {
            assert!((c.travel - 0.01).abs() < 1e-6, "travel {}", c.travel);
            assert_eq!(c.travel_q12, 41); // 0,01 × 4096
        }
        assert!(pose.wheels[0].location_fixing[1] <= first_wheels()[0][1] as i16 + 41);
    }

    #[test]
    fn one_wheel_in_air_does_not_find_contact() {
        let plane_q12 = [0i16, FIXED_ONE as i16, 0, 0];
        let plane = Plane::da_q12(plane_q12);
        let ground = vec![GroundTriangle {
            vertices: [[-1.0, 0.0, -1.0], [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]],
            indices: [0, 1, 2],
            plane,
            plane_q12,
            material: 0,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        }];
        let node = InWorld::standing([0.0, 0.01, 0.0]);
        let pose = resolve_wheel_pose(
            &first_wheels(),
            &node,
            &ground,
            &PoseParameters::default(),
        );
        assert_eq!(pose.wheels_in_ground, 4, "the fallback covers the gap");
        assert!(pose.mean_value[1].abs() < 1e-6);
        let node = InWorld::standing([0.0, 0.2, 0.0]);
        let pose = resolve_wheel_pose(
            &first_wheels(),
            &node,
            &ground,
            &PoseParameters::default(),
        );
        assert_eq!(pose.wheels_in_ground, 0, "no contact in the air");
        assert!(pose.wheels.iter().all(|c| !c.found));
    }

    #[test]
    fn without_ground_no_pose_does_not_invent_contact() {
        let node = InWorld::standing([0.0, 0.01, 0.0]);
        let pose =
            resolve_wheel_pose(&first_wheels(), &node, &[], &PoseParameters::default());
        assert_eq!(pose.wheels_in_ground, 0);
        assert_eq!(pose.wheels_in_air(), 4);
        assert_eq!(pose.flag, 0);
        assert_eq!(pose.ground_normal, [0.0, 1.0, 0.0]);
        assert!(pose.wheels.iter().all(|c| !c.found));
    }

    #[test]
    fn ground_normal_comes_from_faces() {
        let n = [1.0f32 / 2f32.sqrt(), 1.0 / 2f32.sqrt(), 0.0];
        let plane = Plane { normal: n, d: 0.0 };
        let p = |x: f32| [x, -x, 0.0];
        let pz = |x: f32, z: f32| [x, -x, z];
        let ground = vec![GroundTriangle {
            vertices: [p(-1.0), p(1.0), pz(1.0, 1.0)],
            indices: [0, 1, 2],
            plane,
            plane_q12: [2896, 2896, 0, 0],
            material: 1,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        }];
        let node = InWorld::standing([0.0, 0.0, 0.0]);
        let pose = resolve_wheel_pose(
            &first_wheels(),
            &node,
            &ground,
            &PoseParameters::default(),
        );
        assert!(pose.wheels_in_ground > 0);
        assert!((pose.ground_normal[0] - n[0]).abs() < 1e-5);
        assert!((pose.ground_normal[1] - n[1]).abs() < 1e-5);
    }

    #[test]
    fn rolling_comes_from_fisica() {
        use lm24_data::car_sim::{CarConfig, CarState, StepInputs};
        use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, CosFile};

        let trig = CosFile {
            sin: (0..lm24_data::cos::ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..lm24_data::cos::ENTRIES).map(cos_of_sin_exact).collect(),
        };
        let mut car = CarState::at_rest();
        car.vel = [0, 0, 8_000];
        car.wheel_angle_inc = [0x1000, 0x800];
        let in_before = InWorld::from_state(&car);
        assert_eq!(in_before.rolling.angles, [0, 0]);
        let _ = crate::sim::step_only_dynamics(
            &mut car,
            &CarConfig::default(),
            &StepInputs::default(),
            &trig,
        );
        let node = InWorld::from_state(&car);
        assert_ne!(node.rolling.angles, [0, 0]);
        assert_eq!(node.rolling.angles[0], 4032); // 4096 − 64
        assert_eq!(node.rolling.angles[1], 4064); // 4096 − 32
    }

    #[test]
    fn in_world_reads_position_and_state_matrix() {
        let mut car = CarState::at_rest();
        car.pos = [
            (3 * UWORLD_PER_POS) as i32,
            (5 * UWORLD_PER_POS) as i32,
            (7 * UWORLD_PER_POS) as i32,
        ];
        car.steer = 123;
        let node = InWorld::from_state(&car);
        assert_eq!(node.origin, [3.0, 5.0, 7.0]);
        assert_eq!(node.orientation, IDENTITY);
        assert_eq!(node.suspension_axis, [0.0, -1.0, 0.0]);
        assert_eq!(node.rolling.manure, 123);
        assert_eq!(node.point_in_world([0.0, 0.0, 0.5]), [3.0, 5.0, 7.5]);
    }

    #[test]
    fn pose_of_one_tilted_car_does_not_lose_north() {
        let mut car = CarState::at_rest();
        car.orient = [0, 0, 4096, 0, 4096, 0, -4096, 0, 0];
        let node = InWorld::from_state(&car);
        assert!((node.suspension_axis[1] + 1.0).abs() < 1e-6);
        let terrain = ground(0.0);
        let pose = resolve_wheel_pose(
            &first_wheels(),
            &node,
            &terrain,
            &PoseParameters::default(),
        );
        assert_eq!(pose.wheels_in_ground, 4);
    }


    #[test]
    fn lod_thresholds_are_from_game() {
        assert_eq!(LOD_THRESHOLDS, [9000.0, 12000.0, 15000.0]);
        assert_eq!(thresholds_for_detail(0), LOD_LOW_PRESET);
        assert_eq!(thresholds_for_detail(1), LOD_MEAN_PRESET);
        assert_eq!(thresholds_for_detail(2), LOD_HIGH_PRESET);
        assert_eq!(LOD_LOW_PRESET, [4000.0, 7000.0, 10000.0]); // 0x0FA0 / 0x1B58 / 0x2710
        assert_eq!(LOD_MEAN_PRESET, [6000.0, 9000.0, 12000.0]); // 0x1770 / 0x2328 / 0x2EE0
        assert_eq!(LOD_HIGH_PRESET, [9000.0, 12000.0, 15000.0]); // 0x2328 / 0x2EE0 / 0x3A98
        assert_eq!(depth_in_ticks(1.0), 4096.0);
        assert_eq!(LOD_GUARD, 16.0 * 4096.0);
    }

    #[test]
    fn level_changes_exactly_in_thresholds() {
        let t = LOD_THRESHOLDS;
        assert_eq!(level_per_distance(t[0] - 1.0), 0);
        assert_eq!(level_per_distance(t[0] - 0.001), 0);
        assert_eq!(level_per_distance(t[0]), 1);
        assert_eq!(level_per_distance(t[1] - 1.0), 1);
        assert_eq!(level_per_distance(t[1]), 2);
        assert_eq!(level_per_distance(t[2] - 1.0), 2);
        assert_eq!(level_per_distance(t[2]), 3);
        assert_eq!(level_per_distance(0.0), 0);
        assert_eq!(level_per_distance(1.0), 0);
        assert_eq!(level_per_distance(1.0e6), 3);
        assert_eq!(level_per_distance(f32::INFINITY), 3);
        assert_eq!(level_per_distance(t[0] - 0.001), 0);
        assert_eq!(
            level_per_distance(-1.0),
            0,
            "negative depth = behind the camera"
        );
        assert_eq!(level_per_distance(f32::NAN), 0);
        assert_eq!(
            [
                level_per_distance(100.0),
                level_per_distance(10000.0),
                level_per_distance(13000.0),
                level_per_distance(20000.0)
            ],
            [0, 1, 2, 3]
        );
    }

    #[test]
    fn other_presets_match_right() {
        assert_eq!(level_per_distance_with(4000.0, LOD_MEAN_PRESET), 0);
        assert_eq!(level_per_distance_with(6000.0, LOD_MEAN_PRESET), 1);
        assert_eq!(level_per_distance_with(9000.0, LOD_MEAN_PRESET), 2);
        assert_eq!(level_per_distance_with(12000.0, LOD_MEAN_PRESET), 3);
        assert_eq!(level_per_distance_with(9000.0, LOD_HIGH_PRESET), 1);
        assert_eq!(level_per_distance_with(9000.0 - 1.0, LOD_HIGH_PRESET), 0);
    }

    #[test]
    fn app_camera_sees_lod_more_fine() {
        for u in [0.35_f32, 0.6] {
            let d = depth_in_ticks(u);
            assert_eq!(level_per_distance(d), 0, "a {u} u ({d:.0} ticks)");
        }
        assert!((LOD_THRESHOLDS[0] / 4096.0 - 2.1972656).abs() < 1e-6); // ~2.197 u
        assert!((LOD_THRESHOLDS[1] / 4096.0 - 2.9296875).abs() < 1e-6); // ~2.930 u
        assert!((LOD_THRESHOLDS[2] / 4096.0 - 3.6621094).abs() < 1e-6); // ~3.662 u
        assert_eq!(level_per_distance(depth_in_ticks(2.19)), 0);
        assert_eq!(level_per_distance(depth_in_ticks(2.2)), 1);
        assert_eq!(level_per_distance(depth_in_ticks(3.0)), 2);
        assert_eq!(level_per_distance(depth_in_ticks(3.7)), 3);
    }

    /// The geometry strip (`LM24_CAR_LOD` always wins over the car's 4 strips), tested through
    /// the pure function so the process environment is not touched.
    #[test]
    fn env_wins_and_the_4_strips_are_the_second_option() {
        assert_eq!(lod_level_with(Some("1"), None, true), Some(1));
        assert_eq!(lod_level_with(Some(" 2 "), None, false), Some(2));
        assert_eq!(lod_level_with(Some("9"), None, false), Some(3), "above 3 stays at 3");
        assert_eq!(lod_level_with(Some("all"), None, false), None);
        assert_eq!(lod_level_with(Some("garbage"), None, false), None);
        assert_eq!(lod_level_with(None, None, true), None);
        assert_eq!(lod_level_with(None, None, false), Some(0));
        // The forced strip (the viewer): wins over the 4 strips, loses to the env.
        assert_eq!(lod_level_with(None, Some(2), true), Some(2));
        assert_eq!(lod_level_with(None, Some(7), false), Some(3), "above 3 stays at 3");
        assert_eq!(lod_level_with(Some("1"), Some(2), false), Some(1));
    }

    #[test]
    fn transparency_is_suggested_by_color_key() {
        assert_eq!(mode_per_key_color(None), TransparencyMode::Opaque);
        assert_eq!(mode_per_key_color(Some(true)), TransparencyMode::Crop);
        assert_eq!(mode_per_key_color(Some(false)), TransparencyMode::Opaque);
        assert_eq!(TransparencyMode::default(), TransparencyMode::Mix);
    }
}

#[cfg(test)]
mod wheel_quad_tests {
    use super::*;

    fn wheel() -> Wheel {
        Wheel {
            name: "FLWHEEL".into(),
            number: 1,
            position_q12: [100, 0, 200],
            side: Side::Left,
            axis: Axis::Front,
            sprite: WheelSprite {
                texture: 97,
                side_middle: 400,
                offsets: [-100, 100],
                extra: [0, 0],
                uv: [0.0, 0.0, 1.0, 1.0],
            },
            wheel_134: 400,
            wheel_136: -100,
            wheel_138: 100,
        }
    }

    #[test]
    fn wheel_matrix_rotates_in_x_and_turns_in_y() {
        let m = wheel_matrix(0, 0);
        for i in 0..3 {
            for j in 0..3 {
                assert!((m[i][j] - if i == j { 1.0 } else { 0.0 }).abs() < 1e-6);
            }
        }
        let m = wheel_matrix(0x400, 0);
        assert!((m[2][1] + 1.0).abs() < 1e-6 && m[1][1].abs() < 1e-6);
        let m = wheel_matrix(0, 0x400);
        // Ry: M·(1,0,0) = (cos, 0, −sen) = (0, 0, −1)
        assert!((m[2][0] + 1.0).abs() < 1e-6);
    }

    #[test]
    fn five_pieces_choose_side_by_camera() {
        let r = wheel();
        let u = FIXED_ONE as f32;
        let q = wheel_quads(&r, [0.0; 3], wheel_matrix(0, 0), [-1.0, 0.0, 0.0]);
        assert_eq!(q.map(|x| x.piece), [
            WheelPiece::FarFace,
            WheelPiece::Interior,
            WheelPiece::Disc,
            WheelPiece::FaceNear,
            WheelPiece::Floor
        ]);
        assert!(q[0].corners.iter().all(|c| (c[0] - 100.0 / u).abs() < 1e-6));
        assert!(q[3].corners.iter().all(|c| (c[0] + 100.0 / u).abs() < 1e-6));
        assert!(q[2].corners.iter().all(|c| (c[0] + 98.0 / u).abs() < 1e-6));
        assert!(q[1].corners.iter().all(|c| (c[0] - 102.0 / u).abs() < 1e-6));
        assert!((q[4].corners[0][2] + 400.0 / u).abs() < 1e-6);
        let s = (2896.0 / 4096.0) * 400.0 / u - 4.0 / u;
        assert!((q[1].corners[2][1] - s).abs() < 1e-5);
        let q = wheel_quads(&r, [0.0; 3], wheel_matrix(0, 0), [1.0, 0.0, 0.0]);
        assert!(q[3].corners.iter().all(|c| (c[0] - 100.0 / u).abs() < 1e-6));
    }

    #[test]
    fn face_rotates_with_angle() {
        let r = wheel();
        let a = wheel_quads(&r, [0.0; 3], wheel_matrix(0, 0), [-1.0, 0.0, 0.0]);
        let b = wheel_quads(&r, [0.0; 3], wheel_matrix(0x400, 0), [-1.0, 0.0, 0.0]);
        assert!((b[3].corners[0][1] - a[3].corners[0][1]).abs() < 1e-6);
        assert!((b[3].corners[0][2] + a[3].corners[0][2]).abs() < 1e-6);
    }
}
