//! The car lights (`FUN_004044c0`).
//!
//! * data: the `GLARE` of `lmcars.ls` ([`lm24_data::car_lights`]) become [`CarLight`] (type, local
//!   position in body units, size); * logic (pure, tested): `fVar16` = car axis · camera axis; type
//!   0 (rear) only with
//!   `fVar16 >= 0`, lit by the headlights OR by the smoothed value `+0x2654`; type 1 (headlight)
//!   only
//!   from the front; types 2/3/4 = exhaust flame;
//! * drawing: one camera-facing quad per lit light, added to the screen.

use bevy::prelude::*;
use lm24_data::car_lights::{GlareLight, HEADLIGHT_KIND, REAR_KIND};
use lm24_engine::particles::Random as _;

/// `DAT_004a93f0` (init in `FUN_0041e570`): sprite ids of the exhaust flame (`0x71..0x74`, 0 =
/// none).
const FLAME: [[u8; 13]; 4] = [
    [
        0, 0x74, 0x74, 0x73, 0x73, 0x72, 0x72, 0x71, 0x71, 0, 0x74, 0, 0x73,
    ],
    [0, 0x74, 0x73, 0x72, 0x71, 0x74, 0x73, 0, 0, 0, 0, 0, 0],
    [0, 0x74, 0x72, 0x74, 0x73, 0, 0x73, 0, 0, 0, 0, 0, 0],
    [0, 0x74, 0x73, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
];

/// The flame sprite (types 2/3/4): `0` = not drawn (counter 0 or outside the table).
pub fn flame_sprite(variant: i32, counter: i32) -> u8 {
    if counter <= 0 {
        return 0;
    }
    FLAME
        .get(variant as usize)
        .and_then(|l| l.get(counter as usize))
        .copied()
        .unwrap_or(0)
}

use crate::drawing_bevy::{FrameDrawing, HeadlightToDraw};

/// A car light: the `GLARE` with its local position already interpolated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CarLight {
    /// `car+0x1f88[i]`.
    pub kind: i32,
    /// `car+0x1fe8 + i*8` (3 × `i16`, body units = `u`).
    pub pos: [i16; 3],
    /// `car+0x1fb8[i]`.
    pub size: i32,
}

/// The lights of a model: the `glares` of the `.ls` + the `bounds` of the body mesh.
pub fn model_lights(glares: &[GlareLight], bounds: [i16; 6]) -> Vec<CarLight> {
    glares
        .iter()
        .map(|g| CarLight {
            kind: g.kind,
            pos: g.pos_local(bounds),
            size: g.size,
        })
        .collect()
}

/// Is the light intact? (`FUN_004044c0`.) `damage` are the 4 values of the light's group.
pub fn whole_light(x: i16, damage: &[i32], on: bool) -> bool {
    if !on {
        return true;
    }
    let s = |a: usize, b: usize| damage[a].wrapping_add(damage[b]);
    if x > 0x45 {
        s(2, 0) < 0x32
    } else if x > 0x1d {
        (s(2, 0).wrapping_add(damage[1]).wrapping_add(damage[3]) >> 1) < 0x32
    } else {
        s(3, 1) < 0x32
    }
}

/// The headlight colour (type 1): yellow (`B = 0`) with `car+0x5b4` in `0x1f..=0x3b`, else white.
pub fn headlight_color(number_5b4: i32) -> [f32; 3] {
    if (0x1f..=0x3b).contains(&number_5b4) {
        [1.0, 1.0, 0.0]
    } else {
        [1.0, 1.0, 1.0]
    }
}

/// `fVar16` (`0x4044e1..0x404544`): `m[2]·c[2] + m[5]·c[5] + m[8]·c[8]`, with `m` the car matrix
/// and `c` the camera axes.
pub fn axis_product(orient: &[i16; 9], camera_axes: &[i16; 9]) -> f32 {
    let c = [orient[2], orient[5], orient[8]].map(|v| v as f32 / 4096.0);
    let k = [
        f32::from(camera_axes[2]),
        f32::from(camera_axes[5]),
        -f32::from(camera_axes[8]),
    ]
    .map(|v| v / 4096.0);
    c[0] * k[0] + c[1] * k[1] + c[2] * k[2]
}

/// Alpha (0..=255) of the rear light (type 0), or `None` if not drawn. `brake` = `+0x2654`.
pub fn rear_alpha(headlight_on: bool, brake: i32, dot: f32) -> Option<u8> {
    if dot < 0.0 || !(headlight_on || brake != 0) {
        return None;
    }
    let f = dot * dot;
    let v = if headlight_on {
        (brake + 0x80) as f32
    } else {
        (2 * brake - 1) as f32
    };
    Some((v * f).clamp(0.0, 255.0) as u8)
}

/// The headlight noise (`0x404e48`: `0x4b03b8 = RandModulo(0x32)`, 0..49, drawn once per light and
/// not while paused).
pub const HEADLIGHT_NOISE: u32 = 0x32;

/// The alpha of the exhaust flame (types 2/3/4): `SetAlpha(2, −0x38)` at `0x404647` = `0xc8` (200).
pub const FLAME_ALPHA: u8 = 0xc8;

/// The headlight with the noise (`0x404e6c..0x404f23`): `v = f·(model+0x100) − noise`; `v < 0` =
/// black.
pub fn headlight_intensity_with_noise(
    headlight_on: bool,
    intensity: i32,
    dot: f32,
    noise: u32,
) -> Option<u8> {
    if dot >= 0.0 || !headlight_on {
        return None;
    }
    let v = intensity as f32 * dot * dot - noise as f32;
    Some(v.clamp(0.0, 255.0) as u8)
}

/// The headlight size is `f · 3 ·` that of the other lights (`0x404dd6`: `fVar9 · [0x49a75c] =
/// 3.0`).
pub const HEADLIGHT_SCALE: f32 = 3.0;
/// The pull of the headlight towards the camera: `FUN_004103b0(…, depth − [0x49a764] = 100.0)`.
pub const HEADLIGHT_PULL: f32 = 100.0 / 4096.0;

/// The rotation of the headlight sprite on screen (`0x40505b..0x405186`), in radians.
pub fn headlight_rotation(orient: &[i16; 9], camera_axes: &[i16; 9]) -> f32 {
    let q = |v: i16| f32::from(v) / 4096.0;
    // `c[8] = −e[8]`, `c[2] = e[2]` (the axes `0x6fd43a` from `0x6fd428`).
    let s = q(orient[2]) * -q(camera_axes[8]) - q(orient[8]) * q(camera_axes[2]);
    std::f32::consts::PI * s
}

/// Factor of the `GLARE` `size`: half width of the quad in `u`.
pub const SIZE_SCALE: f32 = 0.2;

/// The `− 40` of the depth (`0x49a468 = 40.0`): `depth = (v·cam_z_axis)/4096 − 40`.
pub const PULL_TO_CAMERA: f32 = 40.0 / 4096.0;

/// Where the sprite is drawn and its half side, with the pull towards the camera.
pub fn sprite_position(q: &LightQuad, cam_pos: Option<Vec3>, cam_front: Option<Vec3>) -> (Vec3, f32) {
    if q.kind == HEADLIGHT_KIND {
        if let Some(c) = cam_pos {
            let radius = c - q.center;
            let d = radius.length();
            if d > q.pull * 1.01 {
                let k = (d - q.pull) / d;
                return (q.center + radius * (1.0 - k), q.half * k);
            }
        }
        return (q.center, q.half);
    }
    match cam_front {
        Some(f) => (q.center - f * q.pull, q.half),
        None => (q.center, q.half),
    }
}

/// Sprite record of the rear light (`DAT_006f5370` = `0x6f43d0 + 100·0x28`).
pub const REAR_RECORD: usize = 100;
/// Sprite record of the headlight (UV at `DAT_006f53d0..dc` = record 102, `+0x10..+0x1c`).
pub const HEADLIGHT_RECORD: usize = 102;

/// A light quad ready to draw (world in E).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightQuad {
    pub car: usize,
    pub kind: i32,
    /// The record of the `.trk` sprite table (100, 102 or the flame id `0x71..0x74`).
    pub record: usize,
    pub center: Vec3,
    /// Half side in E.
    pub half: f32,
    /// RGBA colour (0..1).
    pub color: [f32; 4],
    /// The rotation of the sprite around the view axis (radians; only the headlight rotates).
    pub rotation: f32,
    /// How much the sprite is pulled towards the camera (E).
    pub pull: f32,
}

/// World position of the light (E): `pos>>6` (u) + orientation (columns = local axes) × local.
pub fn light_world(pos_q6: [i32; 3], orient: &[i16; 9], local: [i16; 3]) -> Vec3 {
    let l = local.map(|v| v as f32);
    let mut w = [0f32; 3];
    for (i, wi) in w.iter_mut().enumerate() {
        *wi = (pos_q6[i] >> 6) as f32
            + (orient[3 * i] as f32 * l[0]
                + orient[3 * i + 1] as f32 * l[1]
                + orient[3 * i + 2] as f32 * l[2])
                / 4096.0;
    }
    Vec3::new(w[0], w[1], w[2]) / 4096.0
}

/// The quads of all lights of all cars.
#[cfg(test)]
pub fn lights_quads(
    lights: &[CarLight],
    headlights: &[HeadlightToDraw],
    camera_axes: &[i16; 9],
) -> Vec<LightQuad> {
    lights_quads_with_noise(&|_| lights, headlights, camera_axes, &mut || 0)
}

/// [`lights_quads`] with the headlight noise: `noise()` is called once per drawn headlight.
pub fn lights_quads_with_noise<'a>(
    lights: &dyn Fn(usize) -> &'a [CarLight],
    headlights: &[HeadlightToDraw],
    camera_axes: &[i16; 9],
    noise: &mut dyn FnMut() -> u32,
) -> Vec<LightQuad> {
    let mut v = Vec::new();
    for (car, f) in headlights.iter().enumerate().filter(|(_, f)| !f.hidden) {
        let dot = axis_product(&f.orient, camera_axes);
        for l in lights(car) {
            let (a, color, record) = match l.kind {
                REAR_KIND => {
                    if !whole_light(l.pos[0], &f.body_damage[0..4], f.damage_on) {
                        continue;
                    }
                    match rear_alpha(f.on, f.brake, dot) {
                        Some(a) => (a, [1.0, 0.0, 0.0], REAR_RECORD),
                        None => continue,
                    }
                }
                HEADLIGHT_KIND => {
                    if dot >= 0.0
                        || !f.on
                        || !whole_light(l.pos[0], &f.body_damage[8..12], f.damage_on)
                    {
                        continue;
                    }
                    match headlight_intensity_with_noise(f.on, f.intensity, dot, noise()) {
                        Some(a) => (a, headlight_color(f.number_5b4), HEADLIGHT_RECORD),
                        None => continue,
                    }
                }
                2..=4 => match f.flame {
                    // Without `fVar16`: the flame is seen from any side (`FUN_004044c0`, types
                    // 2/3/4).
                    Some((v, c)) if flame_sprite(v, c) != 0 => {
                        (FLAME_ALPHA, [1.0, 1.0, 1.0], usize::from(flame_sprite(v, c)))
                    }
                    _ => continue,
                },
                _ => continue,
            };
            if a == 0 {
                continue;
            }
            let k = a as f32 / 255.0;
            let headlight = l.kind == HEADLIGHT_KIND;
            let base = l.size as f32 / 4096.0 * SIZE_SCALE;
            v.push(LightQuad {
                car,
                kind: l.kind,
                record,
                center: light_world(f.pos, &f.orient, l.pos),
                half: if headlight { base * dot * dot * HEADLIGHT_SCALE } else { base },
                color: [color[0], color[1], color[2], k],
                rotation: if headlight { headlight_rotation(&f.orient, camera_axes) } else { 0.0 },
                pull: if headlight { HEADLIGHT_PULL } else { PULL_TO_CAMERA },
            });
        }
    }
    v
}

// The 2nd pass of the lights (`FUN_004150f0`, `[0x6fd7c4]`, called in `RaceRender` `0x458ab8` per
// car): the glow on the ground.

/// The record of the headlight glow (`0x6f5370`, UV `0x6f5380..0x6f538c`).
pub const GLOW_RECORD_HEADLIGHT: usize = 100;
/// The record of the rear glow (`0x6f5348`, UV `0x6f5358..0x6f5364`).
pub const GLOW_RECORD_REAR: usize = 99;

/// The alpha of the pass (`0x415113..0x41514d`): `ftol(128 · min(1, (1 − level/2^24) / 0.15))`.
pub fn glow_alpha(level_6c1ab0: i32) -> Option<u8> {
    if level_6c1ab0 >= 0x100_0000 {
        return None;
    }
    let k = ((1.0f32 - level_6c1ab0 as f32 / 16_777_216.0) / 0.15).min(1.0);
    Some((k * 128.0) as i32 as u8)
}

/// A glow: a screen rectangle attached to the point `point_u` (the `x`/`z` of the light and the
/// ground height).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LightGlow {
    pub kind: i32,
    pub record: usize,
    pub point_u: [i32; 3],
    pub width_half: f32,
    pub height: f32,
    /// The vertex colour (the sum also takes [`glow_alpha`]).
    pub color: (u8, u8, u8),
}

/// The headlight glow is yellow with `car+0x5b4` in `0x1f..=0x3c` (`0x41538d`: `5b4 < 0x1f ||
/// 0x3c < 5b4` is white).
fn yellow_glow(number_5b4: i32) -> bool {
    (0x1f..=0x3c).contains(&number_5b4)
}

/// The glows of a car (`FUN_004150f0`). `ground_u` = the height of corners 0 and 2 of the shadow
/// (`body+0x9a`/`+0xaa`).
pub fn glows_of_one_car(
    lights: &[CarLight],
    f: &HeadlightToDraw,
    camera_axes: &[i16; 9],
    ground_u: (i32, i32),
    covered: bool,
) -> Vec<LightGlow> {
    let mut v = Vec::new();
    if covered || f.hidden {
        return v;
    }
    let dot = axis_product(&f.orient, camera_axes);
    let fq = dot.abs() * dot.abs();
    let m = |i: usize| i32::from(f.orient[i]);
    for l in lights {
        let p = l.pos.map(i32::from);
        let x = ((m(0) * p[0] + m(1) * p[1] + m(2) * p[2]) >> 12) + (f.pos[0] >> 6);
        let z = ((m(6) * p[0] + m(7) * p[1] + m(8) * p[2]) >> 12) + (f.pos[2] >> 6);
        let base = l.size as f32 / 4096.0 * SIZE_SCALE * fq;
        match l.kind {
            // `0x4151a4..`: the headlight, with the camera in front (`fVar4 <= 0`).
            HEADLIGHT_KIND => {
                if !f.on || dot > 0.0 || !whole_light(l.pos[0], &f.body_damage[8..12], f.damage_on) {
                    continue;
                }
                let c = (fq * 128.0).floor() as i32 as u8;
                v.push(LightGlow {
                    kind: HEADLIGHT_KIND,
                    record: GLOW_RECORD_HEADLIGHT,
                    point_u: [x, ground_u.0, z],
                    // `fVar9 = 3·k`; half width `fVar9 / 3`, height `fVar9 · 4`.
                    width_half: base,
                    height: base * 12.0,
                    color: (c, c, if yellow_glow(f.number_5b4) { 0 } else { c }),
                });
            }
            // `0x41566c..`: the rear one, with the camera behind (`fVar4 >= 0`).
            REAR_KIND => {
                if !(f.on || f.brake != 0)
                    || dot < 0.0
                    || !whole_light(l.pos[0], &f.body_damage[0..4], f.damage_on)
                {
                    continue;
                }
                let k = if f.on { f.brake + 0x80 } else { 2 * f.brake - 1 };
                // `FUN_00494d90` (the floor) and the low byte.
                let r = (k as f32 * fq).floor() as i32 as u8;
                v.push(LightGlow {
                    kind: REAR_KIND,
                    record: GLOW_RECORD_REAR,
                    point_u: [x, ground_u.1, z],
                    // `fVar9 = 3·k`; half width `fVar9 / 4`, height `fVar9 · 3`.
                    width_half: base * 0.75,
                    height: base * 9.0,
                    color: (r, 0, 0),
                });
            }
            _ => {}
        }
    }
    v
}

/// The `kind` of the flash quads (it is not a `GLARE`: it goes through the path of the other
/// lights).
pub const FLASH_KIND: i32 = -1;
/// The half side of the flash: `[0x49fe30] = 200.0` `u` at the pulled depth (`FUN_0045d380`).
pub const FLASH_SIDE_MIDDLE: f32 = 200.0 / 4096.0;
/// The pull of the flash towards the camera: `depth − [0x49fe34] = 100.0`, also in the centre.
pub const FLASH_PULL: f32 = 100.0 / 4096.0;

/// The quad of a crowd flash (`FUN_0045d380`): sprite 102 (`DAT_006f53c0`, the headlight's).
pub fn flash_quad(e: &crate::race_drawing::Effect) -> LightQuad {
    LightQuad {
        car: usize::MAX,
        kind: FLASH_KIND,
        record: HEADLIGHT_RECORD,
        center: Vec3::new(e.x as f32, e.y as f32, e.z as f32) / 4096.0,
        half: FLASH_SIDE_MIDDLE,
        color: [
            1.0,
            1.0,
            1.0,
            f32::from(lm24_data::race_drawing::EFFECT_QUAD_ALPHA) / 255.0,
        ],
        rotation: 0.0,
        pull: FLASH_PULL,
    }
}

/// Marks the light quads (reused every frame).
#[derive(Component)]
pub struct BevyCarLight;

/// A ready sprite: the texture (from the track's `.tex`) and the mesh with the record's UV.
#[derive(Clone)]
pub(crate) struct LightSprite {
    pub(crate) image: Handle<Image>,
    pub(crate) mesh: Handle<Mesh>,
    /// The UVs of the record (`[u0, v0, u1, v1]`) in the whole texture.
    pub(crate) uv: [f32; 4],
}

/// The pool of quads already created and the sprites of the loaded track.
#[derive(Default)]
pub struct LightsReserve {
    mesh: Option<Handle<Mesh>>,
    items: Vec<(Entity, Handle<StandardMaterial>)>,
    /// The track of the loaded sprites (`None` = not tried yet).
    track: Option<Option<u32>>,
    sprites: std::collections::HashMap<usize, LightSprite>,
    /// The headlight noise: (last frame `0x6fd860` seen, last value `0x4b03b8`).
    noise: (i64, u32),
}

/// A 1×1 quad with the UV `[u0, v0, u1, v1]` of the record (the record's `v` grows downwards).
fn quad_with_uv(uv: [f32; 4]) -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    let [u0, v0, u1, v1] = uv;
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    m.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]],
    );
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    m.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[u0, v1], [u1, v1], [u1, v0], [u0, v0]],
    );
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

/// The light sprites (100, 102, 0x71..0x74) of the `.trk`/`.tex` of track `number`.
fn load_sprites(
    game: &crate::Game,
    number: Option<u32>,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
) -> std::collections::HashMap<usize, LightSprite> {
    load_record_sprites(
        game,
        number,
        &[REAR_RECORD, HEADLIGHT_RECORD, 0x71, 0x72, 0x73, 0x74],
        images,
        meshes,
    )
}

/// The sprites of the `records` of table `0x6f43e0` (step `0x28`) of the `.trk`/`.tex` of track
/// `number`.
pub(crate) fn load_record_sprites(
    game: &crate::Game,
    number: Option<u32>,
    records: &[usize],
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
) -> std::collections::HashMap<usize, LightSprite> {
    use bevy::render::render_resource::{Extent3d, TextureDimension};
    let mut out = std::collections::HashMap::new();
    let track = match number {
        Some(n) => game.runtime.tracks.iter().find(|t| t.number == n),
        None => game.runtime.tracks.first(),
    };
    let Some(track) = track else { return out };
    let folder = game.runtime.root.join("Data").join(&track.dir_name);
    let (Ok(trk), Ok(tex)) = (
        lm24_data::trk::TrkFile::open(folder.join(format!("{}.trk", track.dir_name))),
        lm24_data::tex::TexFile::open(folder.join(format!("{}.tex", track.dir_name))),
    ) else {
        return out;
    };
    let table = crate::race_hud::track_table(&trk);
    let mut by_texture: std::collections::HashMap<usize, Handle<Image>> = Default::default();
    for &n in records {
        let Some(r) = table.get(n) else { continue };
        let Some(i) = r.index_in_tex() else { continue };
        let image = match by_texture.get(&i) {
            Some(h) => h.clone(),
            None => {
                let Some(t) = tex.textures.get(i) else { continue };
                let Some(rgba) = tex.decode_base_rgba8(t) else { continue };
                let h = images.add(Image::new(
                    Extent3d {
                        width: t.width,
                        height: t.height,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    rgba,
                    lm24_render_bevy::raw_color::FORMAT,
                    bevy::asset::RenderAssetUsages::default(),
                ));
                by_texture.insert(i, h.clone());
                h
            }
        };
        out.insert(
            n,
            LightSprite {
                image,
                mesh: meshes.add(quad_with_uv(r.uv)),
                uv: r.uv,
            },
        );
    }
    out
}

/// Draws the lights as billboards (one quad per lit light, facing the camera).
pub fn car_lights(
    drawing: Option<ResMut<FrameDrawing>>,
    mut commands: Commands,
    // The `Transform` (not the `GlobalTransform`, only propagated in `PostUpdate`): the eye must be
    // that of this frame.
    camera: Query<&Transform, lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut reserve: Local<LightsReserve>,
    (game, choice, images): (
        Option<Res<crate::Game>>,
        Option<Res<crate::menus::Choice>>,
        Option<ResMut<Assets<Image>>>,
    ),
    interpolation: Option<Res<crate::interpolation::Interpolation>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    // The sprites of the track (once per track).
    let number = choice.as_deref().and_then(|e| e.track);
    if reserve.track != Some(number) {
        reserve.track = Some(number);
        reserve.sprites = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => load_sprites(j, number, &mut img, &mut meshes),
            _ => Default::default(),
        };
    }
    let Some(mut d) = drawing else {
        for (e, _) in reserve.items.drain(..) {
            commands.entity(e).try_despawn();
        }
        return;
    };
    // The headlight noise: a new one only when `0x6fd860` advances (not while paused), like the
    // original.
    let pause = reserve.noise.0 == d.frame;
    reserve.noise.0 = d.frame;
    let d = &mut *d;
    let mut last = reserve.noise.1;
    // Each car's lights are its model's (`car+0x1fe8`).
    let per_car: Vec<Vec<CarLight>> =
        (0..d.headlights.len()).map(|n| d.car_lights(n).to_vec()).collect();
    let quads = match d.camera {
        Some(k) => {
            let rng = &mut d.frame_link.rng;
            let mut draw = || {
                if !pause {
                    last = rng.rand_module(HEADLIGHT_NOISE as i32) as u32;
                }
                last
            };
            let lights = |n: usize| per_car.get(n).map_or(&[][..], Vec::as_slice);
            lights_quads_with_noise(&lights, &d.headlights, &k.camera.axes, &mut draw)
        }
        None => Vec::new(),
    };
    reserve.noise.1 = last;
    // With *Interpolation* (improvement) each light goes with its car to this frame's pose.
    let mut quads = quads;
    if let Some(i) = interpolation.as_deref() {
        for q in &mut quads {
            q.center = i.point(q.car, q.center);
        }
    }
    // The crowd flashes (`FUN_0045d380`), through the same path as the sprites.
    quads.extend(d.link.output.iter().filter_map(|p| match p {
        crate::drawing_binding::Primitive::QuadEffect { e, .. } => Some(flash_quad(e)),
        _ => None,
    }));
    let cam_pos = camera.single().ok().map(|t| t.translation);
    let cam_front = camera.single().ok().map(|t| t.forward().as_vec3());
    let mesh = reserve
        .mesh
        .get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0)))
        .clone();
    while reserve.items.len() < quads.len() {
        let m = materials.add(StandardMaterial {
            base_color: lm24_render_bevy::raw_color::rgba(1.0, 1.0, 1.0, 0.0),
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            // `AddToAlphaBucket` (without `AndFog`): the fog does not touch it.
            fog_enabled: false,
            depth_bias: lm24_render_bevy::SUM_ORDER,
            ..default()
        });
        let e = commands
            .spawn((
                BevyCarLight,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(m.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id();
        reserve.items.push((e, m));
    }
    for (i, (e, m)) in reserve.items.iter().enumerate() {
        match quads.get(i) {
            Some(q) => {
                let sprite = reserve.sprites.get(&q.record).cloned();
                if let Some(mut mat) = materials.get_mut(m) {
                    mat.base_color = lm24_render_bevy::raw_color::rgba(q.color[0], q.color[1], q.color[2], q.color[3]);
                    mat.base_color_texture = sprite.as_ref().map(|s| s.image.clone());
                }
                let mesh_data = sprite.map_or_else(|| mesh.clone(), |s| s.mesh);
                commands.entity(*e).try_insert(Mesh3d(mesh_data));
                let (center, half) = sprite_position(q, cam_pos, cam_front);
                let mut t = Transform::from_translation(center)
                    .with_scale(Vec3::splat(2.0 * half.max(1e-5)));
                if let Some(c) = cam_pos {
                    t = t.looking_at(c, Vec3::Y);
                    // The original rotates `(dx, dy)` with `x' = c·dx − s·dy`, `y' = s·dx + c·dy`
                    // and y down.
                    t.rotate_local_z(q.rotation);
                    t.scale = Vec3::splat(2.0 * half.max(1e-5));
                }
                commands.entity(*e).try_insert((t, Visibility::Inherited));
            }
            None => {
                commands.entity(*e).try_insert(Visibility::Hidden);
            }
        }
    }
}

/// A 1×1 quad with the glow UVs (`FUN_004150f0`, `0x4157xx`): the sprite is rotated.
fn glow_quad(uv: [f32; 4]) -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    let [u0, v0, u1, v1] = uv;
    let mut m = Mesh::new(
        PrimitiveTopology::TriangleList,
        bevy::asset::RenderAssetUsages::default(),
    );
    m.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]],
    );
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    m.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[u0, v0], [u0, v1], [u1, v1], [u1, v0]],
    );
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

/// Marks the glow quads.
#[derive(Component)]
pub struct BevyLightGlow;

/// The pool of glows: the quads and, per record, the texture and the rotated mesh.
#[derive(Default)]
pub struct GlowReserve {
    items: Vec<(Entity, Handle<StandardMaterial>)>,
    track: Option<Option<u32>>,
    sprites: std::collections::HashMap<usize, (Handle<Image>, Handle<Mesh>)>,
    logged: bool,
}

/// The 2nd pass of the lights (`FUN_004150f0`): per visible car, one glow per headlight and rear
/// light, added without a z-buffer. They go on [`lm24_render_bevy::GLOW_LAYER`]: the glow camera
/// draws them after the track and before the objects, as `RaceRender` does; the objects cover
/// them.
#[allow(clippy::too_many_arguments)]
pub fn lights_glows(
    drawing: Option<Res<FrameDrawing>>,
    race: Option<Res<crate::Race>>,
    mut commands: Commands,
    camera: Query<(&Transform, &Projection), lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut reserve: Local<GlowReserve>,
    (game, choice, images): (
        Option<Res<crate::Game>>,
        Option<Res<crate::menus::Choice>>,
        Option<ResMut<Assets<Image>>>,
    ),
    interpolation: Option<Res<crate::interpolation::Interpolation>>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (Some(d), Some(race)) = (drawing.as_deref(), race.as_deref()) else {
        for (e, _) in reserve.items.drain(..) {
            commands.entity(e).try_despawn();
        }
        reserve.track = None;
        return;
    };
    let number = choice.as_deref().and_then(|e| e.track);
    if reserve.track != Some(number) {
        reserve.track = Some(number);
        reserve.sprites = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => load_record_sprites(
                j,
                number,
                &[GLOW_RECORD_REAR, GLOW_RECORD_HEADLIGHT],
                &mut img,
                &mut meshes,
            )
            .into_iter()
            .map(|(n, s)| (n, (s.image, meshes.add(glow_quad(s.uv)))))
            .collect(),
            _ => Default::default(),
        };
    }
    let c = &race.0;
    let mut pieces: Vec<(Vec3, Quat, Vec2, Color, usize)> = Vec::new();
    if let (Some(alpha), Some(k), Ok((t, Projection::Perspective(pp)))) =
        (glow_alpha(c.player.dat_6c1ab0), d.camera, camera.single())
    {
        let gt = &GlobalTransform::from(*t);
        let eye = gt.translation();
        let front = gt.forward().as_vec3();
        let top = gt.up().as_vec3();
        let dist = (pp.near * 4.0).max(1e-4);
        let sun = d.sun_direction();
        // The shadow already computed them this frame (the photo's `OnceLock`); here the object's
        // are read.
        let corners = crate::car_shadow_bevy::corners_of_all(
            c,
            sun,
            crate::car_shadow_bevy::WhichCorners::Object,
        );
        for (i, f) in d.headlights.iter().enumerate() {
            // `body+0x9a`/`+0xaa`: the height of corners 0 and 2 of the object (`FUN_004150f0` does
            // not look at `O+0xb8`: without a shadow in this step the earlier corners stay).
            let Some(Some(k4)) = corners.get(i) else { continue };
            let covered = if i == 0 {
                crate::simulation_step::outside_track(crate::car_shadow_bevy::car_bits(c, &c.player.car))
            } else {
                c.ai.get(i - 1).is_some_and(|a| a.c_21c4)
            };
            for b in glows_of_one_car(d.car_lights(i), f, &k.camera.axes, (k4[0][1], k4[2][1]), covered) {
                let p = Vec3::from_array(b.point_u.map(|v| v as f32)) / 4096.0;
                // With *Interpolation* (improvement), at this frame's pose of the car.
                let p = interpolation.as_deref().map_or(p, |interp| interp.point(i, p));
                // `DAT_006c9f60 < depth`: not drawn before the near plane.
                let prof = (p - eye).dot(front);
                if prof <= pp.near {
                    continue;
                }
                // The screen rectangle taken to the distance `dist` (the same size on screen).
                let e = dist / prof;
                let top_edge = eye + (p - eye) * e;
                let (half, alt) = (b.width_half * e, b.height * e);
                let center = top_edge - top * (alt * 0.5);
                let (r, g, bl) = b.color;
                let color = lm24_render_bevy::raw_color::rgba(
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(bl) / 255.0,
                    f32::from(alpha) / 255.0,
                );
                pieces.push((center, gt.rotation(), Vec2::new(2.0 * half, alt), color, b.record));
            }
        }
        if !reserve.logged && !pieces.is_empty() {
            reserve.logged = true;
            println!("light glow (FUN_004150f0): 1st frame with {} glow(s), alpha {alpha}", pieces.len());
        }
    }
    while reserve.items.len() < pieces.len() {
        let m = materials.add(StandardMaterial {
            base_color: Color::NONE,
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            fog_enabled: false,
            ..default()
        });
        let e = commands
            .spawn((
                BevyLightGlow,
                Mesh3d(Handle::<Mesh>::default()),
                MeshMaterial3d(m.clone()),
                Transform::default(),
                Visibility::Hidden,
                bevy::camera::visibility::NoFrustumCulling,
                // On the glow camera: above the track and below the objects, which the main camera
                // draws afterwards with the depth of the track.
                bevy::camera::visibility::RenderLayers::layer(lm24_render_bevy::GLOW_LAYER),
            ))
            .id();
        reserve.items.push((e, m));
    }
    for (i, (e, m)) in reserve.items.iter().enumerate() {
        let sprite = pieces.get(i).and_then(|p| reserve.sprites.get(&p.4));
        match (pieces.get(i), sprite) {
            (Some((center, rot, tam, color, _)), Some((image, mesh))) => {
                if let Some(mut mat) = materials.get_mut(m) {
                    mat.base_color = *color;
                    mat.base_color_texture = Some(image.clone());
                }
                let t = Transform::from_translation(*center)
                    .with_rotation(*rot)
                    .with_scale(Vec3::new(tam.x.max(1e-6), tam.y.max(1e-6), 1.0));
                commands
                    .entity(*e)
                    .try_insert((Mesh3d(mesh.clone()), t, Visibility::Inherited));
            }
            _ => {
                commands.entity(*e).try_insert(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore]
    fn lights_records() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
        let Ok(trk) = lm24_data::trk::TrkFile::open(root.join("Data/track02/track02.trk")) else {
            return;
        };
        let t = crate::race_hud::track_table(&trk);
        for n in [100usize, 101, 102, 103, 0x71, 0x72, 0x73, 0x74] {
            println!("record {n:#x}: {:?} tex {:?}", t[n], t[n].index_in_tex());
        }
    }

    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    const CAM_BEHIND: [i16; 9] = [0, 0, 0, 0, 0, 0, 0, 0, -0x1000];

    #[test]
    fn glow_alpha_follows_rain_level() {
        assert_eq!(glow_alpha(0xcd6000), Some(128));
        assert_eq!(glow_alpha(0xde4000), Some(112));
        assert_eq!(glow_alpha(0xef2000), Some(56));
        assert_eq!(glow_alpha(0x100_0000), None);
    }

    #[test]
    fn headlight_glows_is_from_rear() {
        let lights = [
            CarLight { kind: HEADLIGHT_KIND, pos: [0x50, 0x20, 0x100], size: 4096 },
            CarLight { kind: REAR_KIND, pos: [0x50, 0x20, -0x100], size: 4096 },
        ];
        let f = HeadlightToDraw {
            on: true,
            orient: ID,
            pos: [0x1000 << 6, 0, 0],
            brake: 0x40,
            number_5b4: 0x3c,
            ..Default::default()
        };
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        let b = glows_of_one_car(&lights, &f, &of_front, (-30, -40), false);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].record, GLOW_RECORD_HEADLIGHT);
        assert_eq!(b[0].point_u, [0x1050, -30, 0x100]);
        assert_eq!(b[0].color, (128, 128, 0), "0x3c is still yellow in this pass");
        assert!((b[0].height - 12.0 * b[0].width_half).abs() < 1e-6);
        let b = glows_of_one_car(&lights, &f, &CAM_BEHIND, (-30, -40), false);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].record, GLOW_RECORD_REAR);
        assert_eq!(b[0].point_u, [0x1050, -40, -0x100]);
        assert_eq!(b[0].color, (0xc0, 0, 0), "(brake + 0x80)·f with the headlight on");
        assert!((b[0].height - 12.0 * b[0].width_half).abs() < 1e-6, "9 / 0,75");
        assert!(glows_of_one_car(&lights, &f, &CAM_BEHIND, (0, 0), true).is_empty());
        let start = HeadlightToDraw { damage_on: true, body_damage: [50, 0, 50, 0, 0, 0, 0, 0, 0, 0, 0, 0], ..f };
        assert!(glows_of_one_car(&lights, &start, &CAM_BEHIND, (0, 0), false).is_empty());
    }

    #[test]
    fn camera_behind_is_positive_dot_and_front_negative() {
        assert_eq!(axis_product(&ID, &CAM_BEHIND), 1.0);
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        assert_eq!(axis_product(&ID, &of_front), -1.0);
    }

    #[test]
    fn flame_follows_game_table() {
        assert_eq!(flame_sprite(0, 0), 0);
        assert_eq!(flame_sprite(0, 12), 0x73);
        assert_eq!(flame_sprite(0, 11), 0);
        assert_eq!(flame_sprite(0, 7), 0x71);
        assert_eq!(flame_sprite(1, 6), 0x73);
        assert_eq!(flame_sprite(2, 5), 0);
        assert_eq!(flame_sprite(3, 2), 0x73);
        assert_eq!(flame_sprite(4, 2), 0);
        assert_eq!(flame_sprite(0, 99), 0);
    }

    #[test]
    fn headlight_is_yellow_in_models_31_59() {
        assert_eq!(headlight_color(0x1e), [1.0, 1.0, 1.0]);
        assert_eq!(headlight_color(0x1f), [1.0, 1.0, 0.0]);
        assert_eq!(headlight_color(0x3b), [1.0, 1.0, 0.0]);
        assert_eq!(headlight_color(0x3c), [1.0, 1.0, 1.0]);
        assert_eq!(headlight_color(2), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn damage_clear_light_by_side() {
        assert!(whole_light(0x50, &[100, 100, 100, 100], false));
        // x > 0x45: d[0] + d[2].
        assert!(whole_light(0x46, &[25, 99, 24, 99], true));
        assert!(!whole_light(0x46, &[25, 0, 25, 0], true));
        assert!(whole_light(0x1e, &[25, 24, 25, 25], true));
        assert!(!whole_light(0x45, &[25, 25, 25, 25], true));
        assert!(whole_light(0x1d, &[99, 25, 99, 24], true));
        assert!(!whole_light(-0x50, &[0, 25, 0, 25], true));
    }

    #[test]
    fn one_left_headlight_not_if_draws_and_one_yellow_exits_yellow() {
        let lights = [CarLight {
            kind: HEADLIGHT_KIND,
            pos: [0x50, 0, 0],
            size: 4096,
        }];
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        let f = HeadlightToDraw {
            on: true,
            intensity: 200,
            orient: ID,
            number_5b4: 0x20,
            ..Default::default()
        };
        let q = lights_quads_with_noise(&|_| &lights[..], &[f], &of_front, &mut || 0);
        assert_eq!(q.len(), 1);
        assert_eq!(&q[0].color[..3], &[1.0, 1.0, 0.0]);
        let mut left = f;
        left.damage_on = true;
        left.body_damage[8] = 0x32;
        assert!(lights_quads_with_noise(&|_| &lights[..], &[left], &of_front, &mut || 0).is_empty());
        let mut only_behind = f;
        only_behind.damage_on = true;
        only_behind.body_damage[0] = 0x32;
        assert_eq!(lights_quads_with_noise(&|_| &lights[..], &[only_behind], &of_front, &mut || 0).len(), 1);
    }

    #[test]
    fn flame_lights_kinds_2_4_of_any_side() {
        let lights = [CarLight {
            kind: 3,
            pos: [0; 3],
            size: 4096,
        }];
        let f = HeadlightToDraw {
            pos: [0; 3],
            orient: ID,
            flame: Some((0, 12)),
            ..Default::default()
        };
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        assert_eq!(lights_quads(&lights, &[f], &CAM_BEHIND).len(), 1);
        assert_eq!(lights_quads(&lights, &[f], &of_front).len(), 1);
        assert_eq!(lights_quads(&lights, &[f], &CAM_BEHIND)[0].record, 0x73);
        let stop = HeadlightToDraw {
            flame: Some((0, 11)),
            ..f
        };
        assert!(lights_quads(&lights, &[stop], &CAM_BEHIND).is_empty());
    }

    #[test]
    fn alpha_rear_with_is_without_brake() {
        assert_eq!(rear_alpha(true, 0, 1.0), Some(128));
        assert_eq!(rear_alpha(true, 100, 1.0), Some(228));
        assert_eq!(rear_alpha(true, 1000, 1.0), Some(255));
        assert_eq!(rear_alpha(false, 0, 1.0), None);
        assert_eq!(rear_alpha(false, 50, 1.0), Some(99));
        // f = dot²: dot 0,5 → ¼.
        assert_eq!(rear_alpha(true, 0, 0.5), Some(32));
        assert_eq!(rear_alpha(true, 100, -0.5), None);
    }

    #[test]
    fn headlight_of_front_is_3_largest_times_with_noise_and_pull_100() {
        assert_eq!(headlight_intensity_with_noise(true, 200, -1.0, 49), Some(151));
        assert_eq!(headlight_intensity_with_noise(true, 200, -0.3, 49), Some(0));
        let lights = [
            CarLight { kind: 0, pos: [0, 0, -50], size: 100 },
            CarLight { kind: 1, pos: [0, 0, 50], size: 100 },
        ];
        let f = HeadlightToDraw {
            on: true,
            intensity: 200,
            pos: [0; 3],
            orient: ID,
            brake: 0,
            flame: None,
            ..Default::default()
        };
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        let q = lights_quads_with_noise(&|_| &lights[..], &[f], &of_front, &mut || 10);
        assert_eq!(q.len(), 1);
        let base = 100.0 / 4096.0 * SIZE_SCALE;
        assert!((q[0].half - 3.0 * base).abs() < 1e-6, "{}", q[0].half);
        assert!((q[0].color[3] - 190.0 / 255.0).abs() < 1e-3);
        assert_eq!(q[0].pull, HEADLIGHT_PULL);
        assert!(q[0].rotation.abs() < 1e-6);
        let behind = lights_quads_with_noise(&|_| &lights[..], &[f], &CAM_BEHIND, &mut || 10);
        assert_eq!(behind[0].pull, PULL_TO_CAMERA);
        assert!((behind[0].half - base).abs() < 1e-6);
    }

    #[test]
    fn pulled_headlight_stays_in_screen_same_place() {
        let q = LightQuad {
            car: 0,
            kind: 1,
            record: HEADLIGHT_RECORD,
            center: Vec3::new(0.3, 0.0, -1.0),
            half: 0.05,
            color: [1.0; 4],
            rotation: 0.0,
            pull: HEADLIGHT_PULL,
        };
        let cam = Vec3::ZERO;
        let (p, m) = sprite_position(&q, Some(cam), Some(Vec3::NEG_Z));
        let before = (q.center - cam).normalize();
        let after = (p - cam).normalize();
        assert!((before - after).length() < 1e-5, "left the ray: {p:?}");
        assert!((p - cam).length() < (q.center - cam).length());
        let tam = |c: Vec3, m: f32| m / (c - cam).length();
        assert!((tam(p, m) - tam(q.center, q.half)).abs() < 1e-5);
    }

    #[test]
    fn quads_exit_only_from_kinds_0_and_1_according_to_camera() {
        let lights = [
            CarLight {
                kind: 0,
                pos: [10, 0, -50],
                size: 100,
            },
            CarLight {
                kind: 1,
                pos: [10, 0, 50],
                size: 100,
            },
            CarLight {
                kind: 2,
                pos: [0, 0, 0],
                size: 100,
            },
        ];
        let f = HeadlightToDraw {
            on: true,
            intensity: 200,
            pos: [0; 3],
            orient: ID,
            brake: 0,
            flame: None,
            ..Default::default()
        };
        let behind = lights_quads(&lights, &[f], &CAM_BEHIND);
        assert_eq!(behind.len(), 1);
        assert_eq!(behind[0].kind, 0);
        assert_eq!(behind[0].record, REAR_RECORD, "o sprite 0x6f5370");
        assert!((behind[0].color[3] - 128.0 / 255.0).abs() < 1e-6);
        let of_front = [0, 0, 0, 0, 0, 0, 0, 0, 0x1000];
        let front = lights_quads(&lights, &[f], &of_front);
        assert_eq!(front.len(), 1);
        assert_eq!(front[0].kind, 1);
        assert_eq!(front[0].record, HEADLIGHT_RECORD, "the sprite of UV 0x6f53d0");
        let off = HeadlightToDraw {
            on: false,
            intensity: 0,
            ..f
        };
        assert!(lights_quads(&lights, &[off], &CAM_BEHIND).is_empty());
        let brake = HeadlightToDraw { brake: 50, ..off };
        assert_eq!(lights_quads(&lights, &[brake], &CAM_BEHIND).len(), 1);
    }
}
