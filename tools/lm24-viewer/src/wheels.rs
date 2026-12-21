//! **The wheels as the game draws them**: the 5 pieces of `DrawObjectQuads` (`0x45fba0`) per wheel:
//! far face in black, black interior, disc (track sprite 108), near face with the livery and the
//! black tread, chosen by the camera's side. This is `lm24-app`'s `car_wheels.rs` with the car
//! **standing on the grid**:
//!
//! - **the position** of each wheel is the file's (`Wheel::position_q12`), which the game uses before
//!   the body has run;
//! - **the matrix** is `wheel_matrix(0, 0)`: not spinning, not steering;
//! - **the near face colour** is the body light along the car's `x` axis (`wheel_face_color`,
//!   `FUN_0045f850`), with the same light and matrix `render::mount` uses for the body;
//! - **the disc** has the brake temperature colour (`disc_color`, `RaceRender`
//!   `0x458da8..0x458e46`), against the daylight `0x6fd79c = 255 − DAT_006c9c7c` (the scene
//!   darkness). At the start the temperature is 0 (`brake_heat: 0` in `car_sim`) and the disc is
//!   black; the panel lets you choose the temperature (0..`0x1000`, the game's cap) to see it hot.
//!
//! The single square from `lm24-render-bevy` (`RenderWheel`) is hidden, as in the game. The pieces
//! are rebuilt when the camera moves (the side and the tread depend on it).

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use lm24_data::lmcars_body::FIXED_ONE;
use lm24_data::tex::TexFile;
use lm24_data::trk::{TrkFile, TABLE_RECORD_SIZE};
use lm24_engine::car::{
    drawing_sun, wheel_face_color, wheel_matrix, wheel_quads, Car, InWorld, WheelPiece, CAR_BASE,
};
use lm24_engine::world::World;

/// The 5 pieces, in `wheel_quads` order.
const PIECES: [WheelPiece; 5] = [
    WheelPiece::FarFace,
    WheelPiece::Interior,
    WheelPiece::Disc,
    WheelPiece::FaceNear,
    WheelPiece::Floor,
];

/// The track sprite record of the disc (`0x6f54b0 = 0x6f43d0 + 108·0x28`).
const DISC_RECORD: usize = 108;

/// The engine texture id of the first index of the track `.tex` (`handle − 99`).
const TEX_ID_BASE: u16 = 99;

/// The wheel meshes, by material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    /// The far (black) and near (body light) faces, with the livery of the given texture.
    Faces(usize),
    /// The interior and the tread: untextured black.
    Black,
    /// The disc (sprite 108).
    Disc,
}

impl Group {
    fn has(self, piece: WheelPiece, texture: usize) -> bool {
        match self {
            Group::Faces(t) => {
                t == texture && matches!(piece, WheelPiece::FarFace | WheelPiece::FaceNear)
            }
            Group::Black => matches!(piece, WheelPiece::Interior | WheelPiece::Floor),
            Group::Disc => piece == WheelPiece::Disc,
        }
    }
}

/// The wheels of the scene's car.
pub struct Wheels {
    car: Car,
    in_world: InWorld,
    /// The near face colour on even and odd wheels.
    faces: [[u8; 3]; 2],
    /// The disc grey.
    disc: u8,
    /// The temperature the disc was painted with, and the scene darkness.
    temperature: i32,
    darkness: u8,
    meshes: Vec<(Group, Handle<Mesh>)>,
    /// The camera (in the body frame) the last time the pieces were rebuilt.
    last: Option<[f32; 3]>,
}

/// The wheels of the built scene (`None` with no car).
#[derive(Resource, Default)]
pub struct SceneWheels(pub Option<Wheels>);

/// A sprite from the `.trk` table (`0x6f43d0 + n·0x28`): the whole `.tex` texture and the record's
/// UVs. `None` if the record does not point into the `.tex`.
pub fn track_sprite(trk: &TrkFile, tex: &TexFile, record: usize) -> Option<(Image, [f32; 4])> {
    let start = trk.table_start + record * TABLE_RECORD_SIZE;
    let b = trk.bytes().get(start..start + TABLE_RECORD_SIZE)?;
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let f32_at = |i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let index = usize::from(u16_at(0).checked_sub(TEX_ID_BASE)?);
    let uv = [f32_at(0xc), f32_at(0x10), f32_at(0x14), f32_at(0x18)];
    let t = tex.textures.get(index)?;
    let rgba = tex.decode_base_rgba8(t)?;
    let image = Image::new(
        bevy::render::render_resource::Extent3d {
            width: t.width,
            height: t.height,
            depth_or_array_layers: 1,
        },
        bevy::render::render_resource::TextureDimension::D2,
        rgba,
        lm24_render_bevy::raw_color::FORMAT,
        RenderAssetUsages::default(),
    );
    Some((image, uv))
}

/// The UVs of a piece (the corner order of `wheel_quads`: `(−r,−r)`, `(r,−r)`, `(r,r)`, `(−r,r)`).
fn piece_uv(piece: WheelPiece, uv: [f32; 4], disc: [f32; 4]) -> [[f32; 2]; 4] {
    let corners = |[u0, v0, u1, v1]: [f32; 4]| [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    match piece {
        WheelPiece::FarFace | WheelPiece::FaceNear => corners(uv),
        WheelPiece::Disc => corners(disc),
        WheelPiece::Interior | WheelPiece::Floor => [[0.0; 2]; 4],
    }
}

/// A group's mesh: 4 corners per piece, all at the origin until the first frame.
fn group_mesh(group: Group, car: &Car, disc_uv: [f32; 4]) -> Mesh {
    let mut uv: Vec<[f32; 2]> = Vec::new();
    for w in &car.wheels {
        for piece in PIECES.into_iter().filter(|p| group.has(*p, w.sprite.texture as usize)) {
            uv.extend(piece_uv(piece, w.sprite.uv, disc_uv));
        }
    }
    let n = uv.len();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32, 0.0, 0.0, 1.0]; n]);
    m.insert_indices(Indices::U32(
        (0..n as u32 / 4).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect(),
    ));
    m
}

/// A group's material: unlit, double-sided, with the vertex colour (the game's).
fn group_material(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        alpha_mode: if texture.is_some() { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
        base_color_texture: texture,
        unlit: true,
        cull_mode: None,
        ..default()
    }
}

/// Creates the car's wheel meshes and returns what is needed to rebuild them.
#[allow(clippy::too_many_arguments)]
pub fn build(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    world: &World,
    darkness: u8,
    trk: &TrkFile,
    tex: &TexFile,
    car: &Car,
    car_textures: &lm24_data::tex_cars::CarTexFile,
    in_world: &InWorld,
    temperature: i32,
) -> Wheels {
    let disc = track_sprite(trk, tex, DISC_RECORD);
    if disc.is_none() {
        warn!("wheels: the track has no sprite {DISC_RECORD} (the disc is untextured)");
    }
    let disc_uv = disc.as_ref().map_or([0.0, 0.0, 1.0, 1.0], |d| d.1);
    let black = materials.add(group_material(None));
    let disc_material = materials.add(group_material(disc.map(|(img, _)| images.add(img))));
    let mut groups = vec![(Group::Black, black), (Group::Disc, disc_material)];
    for w in &car.wheels {
        let idx = w.sprite.texture as usize;
        if groups.iter().any(|(g, _)| *g == Group::Faces(idx)) {
            continue;
        }
        let livery = images.add(lm24_render_bevy::car_image(car_textures, idx, None));
        groups.push((Group::Faces(idx), materials.add(group_material(Some(livery)))));
    }
    let mut out = Vec::new();
    for (group, material) in groups {
        let mesh = meshes.add(group_mesh(group, car, disc_uv));
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::Inherited,
            // The corners change with the camera; a box computed with them at the origin would cut
            // the wheels off.
            bevy::camera::visibility::NoFrustumCulling,
        ));
        out.push((group, mesh));
    }
    // The body light (the one `render::mount` uses), along the car's `x` axis.
    let (light, direction) = lm24_engine::render::light_is_object_direction(world, darkness);
    let m = Car::matrix_to_sun(in_world, drawing_sun(direction));
    let faces = [0, 1].map(|k| wheel_face_color(k, &m, &light, CAR_BASE));
    Wheels {
        car: car.clone(),
        in_world: in_world.clone(),
        faces,
        disc: disc_grey(temperature, darkness),
        temperature,
        darkness,
        meshes: out,
        last: None,
    }
}

/// The disc grey: the temperature against the daylight `0x6fd79c = 255 − DAT_006c9c7c`.
fn disc_grey(temperature: i32, darkness: u8) -> u8 {
    lm24_data::car_sim::disc_color(temperature, 255 - darkness)
}

/// The world position `w` in the body frame: `Oᵀ·(w − origin)`.
fn in_body(p: &InWorld, w: [f32; 3]) -> [f32; 3] {
    let d = [w[0] - p.origin[0], w[1] - p.origin[1], w[2] - p.origin[2]];
    std::array::from_fn(|j| (0..3).map(|i| p.orientation[i][j] * d[i]).sum())
}

/// The pieces of all wheels, in world space: (livery texture, piece, corners, vertex colour).
fn pieces(w: &Wheels, camera_in_body: [f32; 3]) -> Vec<(usize, WheelPiece, [[f32; 3]; 4], [f32; 4])> {
    let q = FIXED_ONE as f32;
    let m = wheel_matrix(0, 0);
    let mut out = Vec::with_capacity(20);
    for (k, wheel) in w.car.wheels.iter().enumerate() {
        let center = wheel.position_q12.map(|v| v as f32 / q);
        for p in wheel_quads(wheel, center, m, camera_in_body) {
            let c = match p.piece {
                WheelPiece::FaceNear => w.faces[k & 1],
                WheelPiece::Disc => [w.disc; 3],
                _ => [0; 3],
            };
            out.push((
                wheel.sprite.texture as usize,
                p.piece,
                p.corners.map(|c| w.in_world.point_in_world(c)),
                lm24_render_bevy::vertex_color(c),
            ));
        }
    }
    out
}

/// Every frame: hides the single square from `lm24-render-bevy` and rebuilds the pieces when the
/// camera has moved.
pub fn update(
    state: Res<crate::state::State>,
    mut wheels: ResMut<SceneWheels>,
    camera: Query<&Transform, lm24_render_bevy::MainCamera>,
    mut squares: Query<&mut Visibility, With<lm24_render_bevy::RenderWheel>>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    for mut v in &mut squares {
        if *v != Visibility::Hidden {
            *v = Visibility::Hidden;
        }
    }
    let Some(w) = wheels.0.as_mut() else { return };
    let Ok(cam) = camera.single() else { return };
    // The panel temperature changes the disc colour without rebuilding the scene.
    if w.temperature != state.brakes {
        w.temperature = state.brakes;
        w.disc = disc_grey(w.temperature, w.darkness);
        w.last = None;
    }
    let cam = in_body(&w.in_world, cam.translation.to_array());
    if w.last == Some(cam) {
        return;
    }
    w.last = Some(cam);
    let all = pieces(w, cam);
    for (group, mesh) in &w.meshes {
        let of_this = || all.iter().filter(|(t, p, ..)| group.has(*p, *t));
        let positions: Vec<[f32; 3]> = of_this().flat_map(|p| p.2).collect();
        let colors: Vec<[f32; 4]> = of_this().flat_map(|p| [p.3; 4]).collect();
        if let Some(mut m) = meshes.get_mut(mesh) {
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The disc: cold is black; hot (`0x400`+) is 255 at night and nearly gone at noon.
    #[test]
    fn the_disc_heats_and_daylight_dims_it() {
        assert_eq!(disc_grey(0, 255), 0);
        assert_eq!(disc_grey(0x1000, 255), 255, "at night (darkness 255 = daylight 0)");
        assert!(disc_grey(0x1000, 0) < 64, "nearly gone at noon");
    }

    /// With the installation: LMCAR02 gives 20 pieces (5 × 4), the near face is on the camera's side
    /// of each wheel, and sprite 108 exists on every track.
    #[test]
    fn lmcar02_wheels_have_5_pieces_and_every_track_has_the_disc() {
        let root = crate::state::game_root();
        let Ok(car) = Car::from_install(&root, "LMCAR02") else {
            eprintln!("no installation at {}: test skipped", root.display());
            return;
        };
        let w = Wheels {
            car: car.clone(),
            in_world: InWorld::standing([0.0; 3]),
            faces: [[1; 3], [2; 3]],
            disc: 0,
            temperature: 0,
            darkness: 0,
            meshes: Vec::new(),
            last: None,
        };
        // The camera far to the car's left (negative x in the body frame).
        let all = pieces(&w, [-10.0, 0.5, 0.0]);
        assert_eq!(all.len(), 20);
        for k in 0..car.wheels.len() {
            let near = &all[k * 5 + 3];
            let far = &all[k * 5];
            assert_eq!(near.1, WheelPiece::FaceNear);
            assert_eq!(far.1, WheelPiece::FarFace);
            assert!(near.2[0][0] < far.2[0][0], "wheel {k}: {:?} / {:?}", near.2, far.2);
        }
        for p in lm24_core::game_dir::tracks(&root) {
            let trk = TrkFile::open(&p.trk).expect("trk");
            let tex = TexFile::open(p.trk.with_extension("tex")).expect("tex");
            let (_, uv) = track_sprite(&trk, &tex, DISC_RECORD)
                .unwrap_or_else(|| panic!("{}: no sprite {DISC_RECORD}", p.dir_name));
            assert!(uv[2] > uv[0] && uv[3] > uv[1], "{}: uv {uv:?}", p.dir_name);
        }
    }
}
