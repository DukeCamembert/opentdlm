//! The wheels as the original draws them: the 5 pieces of `DrawObjectQuads` (`0x45fba0`) per wheel
//! (far face in black, black inside, disc = track sprite 108, near face with the livery, black
//! tread), chosen by the side of the camera and rotated with the matrix written by
//! `CarUpdateBodyPlayer` (`0x43ab14..0x43ac63`: `+0x25ac`/`+0x25b0` and the steering `+0x25b4`).
//! Pure geometry in `lm24_engine::car_wheels`.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use lm24_data::lmcars_body::FIXED_ONE;
use lm24_engine::car::{wheel_matrix, wheel_quads, Car, Axis, InWorld, WheelPiece};

use crate::car_glow::now_pose;

/// The 5 pieces, in the order of `wheel_quads`.
const PIECES: [WheelPiece; 5] = [
    WheelPiece::FarFace,
    WheelPiece::Interior,
    WheelPiece::Disc,
    WheelPiece::FaceNear,
    WheelPiece::Floor,
];

/// The track sprite record of the disc (`0x6f54b0 = 0x6f43d0 + 108·0x28`).
pub const DISC_RECORD: usize = 108;

/// The wheel meshes of a car, per material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PieceGroup {
    /// The far (black) and near (body light) faces, with the livery of the given texture.
    Faces(usize),
    /// The inside and the tread: black, no texture.
    Black,
    /// The disc (sprite 108), with the colour of the brake temperature.
    Disc,
}

impl PieceGroup {
    fn has(self, piece: WheelPiece, texture: usize) -> bool {
        match self {
            PieceGroup::Faces(t) => {
                t == texture && matches!(piece, WheelPiece::FarFace | WheelPiece::FaceNear)
            }
            PieceGroup::Black => matches!(piece, WheelPiece::Interior | WheelPiece::Floor),
            PieceGroup::Disc => piece == WheelPiece::Disc,
        }
    }
}

/// A mesh of a [`PieceGroup`] and what it holds now.
pub struct WheelMesh {
    group: PieceGroup,
    mesh: Handle<Mesh>,
    positions: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

/// The wheels of a car.
pub struct WheelsOfOneCar {
    /// The model of this car (its wheels).
    pub car: Car,
    /// The number of the car in the race (`0` = the player).
    pub index: usize,
    pub start: InWorld,
    /// The model offset (`FUN_004551e0`, in `E`) that `start` already has: the car's wheels come
    /// without it.
    pub deviation: [f32; 3],
    pub meshes: Vec<WheelMesh>,
}

/// The state of the wheels of the race.
#[derive(Resource)]
pub struct CarsWheels {
    pub cars: Vec<WheelsOfOneCar>,
    logged: bool,
}

/// Marks the wheel pieces of entry `i` of [`CarsWheels::cars`].
#[derive(Component)]
pub struct CarWheels(pub usize);

/// The mesh of a group: 4 corners per piece, all at the origin until the 1st frame.
fn group_mesh(group: PieceGroup, car: &Car, disc_uv: [f32; 4]) -> Mesh {
    let mut uv: Vec<[f32; 2]> = Vec::new();
    for r in &car.wheels {
        for piece in PIECES.into_iter().filter(|p| group.has(*p, r.sprite.texture as usize)) {
            uv.extend(piece_uv(piece, r.sprite.uv, disc_uv));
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

/// The material of a group: unlit and double sided, with vertex colours.
fn group_material(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: texture.clone(),
        unlit: true,
        cull_mode: None,
        alpha_mode: if texture.is_some() { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
        ..default()
    }
}

/// Creates the pieces (5 per wheel, per car) and the resource.
#[allow(clippy::too_many_arguments)]
pub fn mount(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    game: &crate::Game,
    track: Option<u32>,
    cars: &[lm24_engine::render::CarInScene],
    deviations: &[[f32; 3]],
) {
    let Some(first) = cars.first() else { return };
    let sprite = crate::car_lights::load_record_sprites(
        game,
        track,
        &[DISC_RECORD],
        images,
        meshes,
    );
    let sprite = sprite.get(&DISC_RECORD);
    // The image is the whole texture: the sprite area is given by the record's UVs.
    let disc = sprite.map(|s| s.image.clone());
    // The UVs of sprite 108 in the track texture (`0x6f54c0..cc`).
    let disc_uv = sprite.map_or([0.0, 0.0, 1.0, 1.0], |s| s.uv);
    let black_material = materials.add(group_material(None));
    let disc_material = materials.add(group_material(disc.clone()));
    let mut out = Vec::new();
    for (i, c) in cars.iter().enumerate() {
        let mut groups = vec![
            (PieceGroup::Black, black_material.clone()),
            (PieceGroup::Disc, disc_material.clone()),
        ];
        for r in &c.car.wheels {
            let idx = r.sprite.texture as usize;
            if groups.iter().any(|(g, _)| *g == PieceGroup::Faces(idx)) {
                continue;
            }
            let librea = images.add(lm24_render_bevy::car_image(c.textures, idx, None));
            groups.push((PieceGroup::Faces(idx), materials.add(group_material(Some(librea)))));
        }
        let mut mesh_list = Vec::new();
        for (group, material) in groups {
            let mesh = meshes.add(group_mesh(group, &c.car, disc_uv));
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material),
                Transform::default(),
                Visibility::Inherited,
                bevy::camera::visibility::NoFrustumCulling,
                crate::DrawnCarOf(c.index),
                CarWheels(i),
            ));
            mesh_list.push(WheelMesh { group, mesh, positions: Vec::new(), colors: Vec::new() });
        }
        out.push(WheelsOfOneCar {
            car: c.car.clone(),
            index: c.index,
            start: c.pose.in_world,
            deviation: deviations.get(i).copied().unwrap_or_default(),
            meshes: mesh_list,
        });
    }
    println!(
        "wheels: {} car(s) x {} wheels x 5 pieces (DrawObjectQuads); disc {}",
        out.len(),
        first.car.wheels.len(),
        if disc.is_some() { "sprite 108" } else { "MISSING" }
    );
    commands.insert_resource(CarsWheels {
        cars: out,
        logged: false,
    });
}

/// The position `w` (world) in the body frame of pose `p`: `Oᵀ·(w − origin)`.
pub fn in_body(p: &InWorld, w: [f32; 3]) -> [f32; 3] {
    let d = [w[0] - p.origin[0], w[1] - p.origin[1], w[2] - p.origin[2]];
    std::array::from_fn(|j| (0..3).map(|i| p.orientation[i][j] * d[i]).sum())
}

/// The UVs of a piece (corner order of `wheel_quads`: `(−r,−r)`, `(r,−r)`, `(r,r)`, `(−r,r)`).
fn piece_uv(piece: WheelPiece, uv: [f32; 4], disc: [f32; 4]) -> [[f32; 2]; 4] {
    let corners = |[u0, v0, u1, v1]: [f32; 4]| [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    match piece {
        WheelPiece::FarFace | WheelPiece::FaceNear => corners(uv),
        WheelPiece::Disc => corners(disc),
        WheelPiece::Interior | WheelPiece::Floor => [[0.0; 2]; 4],
    }
}

/// The centre of each wheel in the frame of the mesh (`start`), in `E`.
fn wheel_centers(
    blocks: Option<[[i32; 3]; 4]>,
    wheels: &[lm24_engine::car::Wheel],
    deviation: [f32; 3],
) -> Vec<[f32; 3]> {
    let q = FIXED_ONE as f32;
    let blocks = blocks.filter(|b| b.iter().all(|r| *r != [0; 3]));
    wheels
        .iter()
        .enumerate()
        .map(|(k, r)| match blocks.as_ref().and_then(|b| b.get(k)) {
            Some(b) => std::array::from_fn(|i| b[i] as f32 / q - deviation[i]),
            None => r.position_q12.map(|v| v as f32 / q),
        })
        .collect()
}

/// Per frame: the 5 pieces of each wheel, rotated and chosen by the side of the camera.
pub fn update_wheels(
    wheels: Option<ResMut<CarsWheels>>,
    race: Option<Res<crate::Race>>,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    cars: Query<(&CarWheels, &Transform)>,
    mut old: Query<&mut Visibility, With<lm24_render_bevy::RenderWheel>>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    car_light: Option<Res<crate::car_light::CarsLight>>,
) {
    let (Some(mut wheels), Some(race), Some(mut meshes)) = (wheels, race, meshes) else {
        return;
    };
    // `0x6fd79c`.
    let light = drawing.as_deref().map_or(255, |d| d.frame_link.clock.dark);
    for mut v in &mut old {
        if *v != Visibility::Hidden {
            *v = Visibility::Hidden;
        }
    }
    let Ok(cam) = camera.single() else { return };
    let cam = cam.translation().to_array();
    let mut done = vec![false; wheels.cars.len()];
    let mut n = 0usize;
    let wheels = &mut *wheels;
    for (rc, t) in &cars {
        let i = rc.0;
        if done.get(i).copied() != Some(false) {
            continue;
        }
        done[i] = true;
        let Some(uc) = wheels.cars.get_mut(i) else { continue };
        if uc.index != 0 && drawing.as_deref().is_some_and(|d| d.not_if_draws(uc.index)) {
            continue;
        }
        let Some((car, blocks)) = (if uc.index == 0 {
            Some((&race.0.player.car, race.0.player.wheel_blocks()))
        } else {
            let ai = race.0.ai.get(uc.index - 1);
            ai.map(|a| (&a.car, Some(a.wheel_blocks)))
        }) else {
            continue;
        };
        // The near face has the body light (`FUN_0045f850`): one colour for even wheels, another
        // for odd ones.
        let faces = car_light
            .as_deref()
            .and_then(|l| l.wheels.get(uc.index).copied())
            .unwrap_or_default();
        let centers = wheel_centers(blocks, &uc.car.wheels, uc.deviation);
        let color = lm24_data::car_sim::disc_color(car.brake_heat, light);
        let now = now_pose(&uc.start, t);
        let camera_in_body = in_body(&now, cam);
        let mut pieces: Vec<(usize, WheelPiece, [[f32; 3]; 4], [f32; 4])> = Vec::with_capacity(20);
        for (k, r) in uc.car.wheels.iter().enumerate() {
            let Some(center) = centers.get(k) else { continue };
            // Front: `+0x25ac` and the steering `+0x25b4`; rear: `+0x25b0` (`0x43aae1..0x43ac63`).
            let m = if r.axis == Axis::Front {
                wheel_matrix(car.wheel_angle[0], car.steer)
            } else {
                wheel_matrix(car.wheel_angle[1], 0)
            };
            for q in wheel_quads(r, *center, m, camera_in_body) {
                let c = match q.piece {
                    WheelPiece::FaceNear => faces[k & 1],
                    WheelPiece::Disc => [color; 3],
                    _ => [0; 3],
                };
                pieces.push((
                    r.sprite.texture as usize,
                    q.piece,
                    q.corners.map(|c| uc.start.point_in_world(c)),
                    lm24_render_bevy::vertex_color(c),
                ));
            }
        }
        n += pieces.len();
        for g in &mut uc.meshes {
            let this = || pieces.iter().filter(|(t, p, ..)| g.group.has(*p, *t));
            let positions: Vec<[f32; 3]> = this().flat_map(|p| p.2).collect();
            let colors: Vec<[f32; 4]> = this().flat_map(|p| [p.3; 4]).collect();
            let (moved, changed_color) = (positions != g.positions, colors != g.colors);
            if !moved && !changed_color {
                continue;
            }
            let Some(mut mesh) = meshes.get_mut(&g.mesh) else { continue };
            if moved {
                mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions.clone());
                g.positions = positions;
            }
            if changed_color {
                mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.clone());
                g.colors = colors;
            }
        }
    }
    if !wheels.logged && n > 0 {
        wheels.logged = true;
        println!("wheels: 1st frame, {n} pieces rebuilt");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn in_rest_wheels_stay_where_file_says() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let car = Car::from_install(&root, "LMCAR02").expect("car");
        let g = crate::simulation::player_geometry(&root, "LMCAR02", &car).expect("sources");
        let b = g.blocks.expect("blocks");
        let blocks = std::array::from_fn(|k| [b.x[k], b.y[k], b.z[k]]);
        let q = FIXED_ONE as f32;
        let r0 = car.wheels[0].position_q12;
        let deviation = [0.0, (b.y[0] - r0[1]) as f32 / q, (b.z[0] - r0[2]) as f32 / q];
        let c = wheel_centers(Some(blocks), &car.wheels, deviation);
        for (c, r) in c.iter().zip(&car.wheels) {
            for i in 0..3 {
                assert!((c[i] * q - r.position_q12[i] as f32).abs() < 0.01, "{c:?} {:?}", r.position_q12);
            }
        }
        let mut climb = blocks;
        climb[3][1] += 5;
        let d = wheel_centers(Some(climb), &car.wheels, deviation);
        assert_eq!(d[0], c[0]);
        assert!(((d[3][1] - c[3][1]) * q - 5.0).abs() < 0.01);
    }

    #[test]
    fn in_body_undoes_point_in_world() {
        let mut p = InWorld::standing([1.0, 2.0, 3.0]);
        let (s, c) = (0.6f32, 0.8f32);
        p.orientation = [[c, 0.0, s], [0.0, 1.0, 0.0], [-s, 0.0, c]];
        let l = [0.3, -0.2, 0.5];
        let w = p.point_in_world(l);
        let v = in_body(&p, w);
        for k in 0..3 {
            assert!((v[k] - l[k]).abs() < 1e-5);
        }
    }
}
