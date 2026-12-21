//! The car glow: the 2nd pass of the objects in `RaceRender` (`0x458eea`), with the video option
//! «Car Specular» (`0x6eadd8`, on by default).
//!
//! - `FUN_0045e4e0` walks the `c4c` list (`model+0xb8`) and writes in the palette `(u, intensity,
//!   v)`
//!   of an environment reflection: the view direction reflected on the normal
//!   ([`lm24_engine::car::environment_reflection`]).
//! - The pass draws the glossy faces again with the glow texture, added to the screen, with the
//!   alpha of the daylight.
//! - Only with `model+0xe0 == 0` (the closest LOD, `0x458f2e`): the mesh is the one of strip 0 and
//!   is hidden on cars at another level (`FrameDrawing::lod_level`).

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use lm24_engine::car::{Car, InWorld, ReflectionView, DEFAULT_REFLECTION_SLOTS};

/// The record of the track table with the glow texture (`0x6f4c90 = 0x6f43d0 + 0x38·0x28`).
pub const TEXTURE_RECORD: usize = 0x38;
/// The material codes of the 2nd pass (`DAT_004a7900[c] & 0x608`: 3, 9 and 10).
pub const GLOW_MASK: u32 = 0x608;
/// The divisor of the UV (`0x49e7b8` = 64.0).
pub const UV_DIVIDER: f32 = 64.0;

/// A corner of a glow face, in the car frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlowCorner {
    pub local: [f32; 3],
    /// The colour index of the face vertex (the pass reads `index + 1`).
    pub index: u16,
    /// The colour of the material record (`*(group+0x10)`, `×4` saturated).
    pub color: [u8; 3],
    /// The model vertex (`+0x54`): the glow is dented with the body (`dents_bevy`).
    pub vertex: u16,
}

/// The colour (bytes 0..2, `×4` saturated) of material record `k`, as it is in the engine's memory.
pub fn material_color_in_engine(car: &Car, k: i32) -> [u8; 3] {
    car
        .material(k)
        .map(|m| m.color.map(|c| (c as u16 * 4).min(0xff) as u8))
        .unwrap_or([0, 0, 0])
}

/// The glow faces of the LOD 0 range, already as triangles (3 corners each).
pub fn glow_corners(car: &Car) -> Vec<GlowCorner> {
    let mut out = Vec::new();
    // With the 4 strips in the geometry, only the LOD 0 one: `RaceRender` only calls
    // `DrawModelBlend*` with `model+0xe0 == 0` (`0x458f2e`).
    for (k, f) in car.geometry().into_iter().enumerate() {
        if car.face_strip(k) != 0 {
            continue;
        }
        if (1u32 << (f.code & 0x1f)) & GLOW_MASK == 0 {
            continue;
        }
        let color = material_color_in_engine(car, f.triangle.index);
        for t in std::iter::once(&f.triangle).chain(f.second.as_ref()) {
            for k in 0..3 {
                out.push(GlowCorner {
                    local: t.positions[k],
                    index: t.color_indices[k],
                    color,
                    vertex: t.vertices[k],
                });
            }
        }
    }
    out
}

/// The UV and colour (linear, with the alpha of the daylight) of each corner, from the reflection
/// entries.
pub fn attributes(
    corners: &[GlowCorner],
    inputs: &[(u16, [u8; 3])],
    light: u8,
) -> (Vec<[f32; 2]>, Vec<[f32; 4]>) {
    let mut palette: std::collections::HashMap<u16, [u8; 3]> = Default::default();
    for (d, c) in inputs {
        palette.insert(*d, *c);
    }
    let mut uv = Vec::with_capacity(corners.len());
    let mut color = Vec::with_capacity(corners.len());
    for c in corners {
        let e = palette
            .get(&c.index.wrapping_add(1))
            .copied()
            .unwrap_or([0, 0, 0]);
        uv.push([e[0] as f32 / UV_DIVIDER, e[2] as f32 / UV_DIVIDER]);
        let g = e[1] as u32;
        let rgb = c.color.map(|m| ((m as u32 * g) >> 8) as u8);
        // The colour is a screen value: it goes raw to the gamma target (`raw_color`).
        color.push(lm24_render_bevy::raw_color::vertex_u8(rgb[0], rgb[1], rgb[2], light));
    }
    (uv, color)
}

/// The current pose: the mesh was born in world space in the `start` pose and the `Transform` moves
/// it.
pub fn now_pose(start: &InWorld, t: &Transform) -> InWorld {
    let r = Mat3::from_quat(t.rotation);
    let o = Mat3::from_cols_array_2d(&start.orientation).transpose();
    let now = (r * o).transpose().to_cols_array_2d();
    let origin = r * Vec3::from(start.origin) + t.translation;
    InWorld {
        origin: origin.to_array(),
        orientation: now,
        ..*start
    }
}

/// The state of the glow of the race.
#[derive(Resource)]
pub struct CarsGlow {
    /// The model of each car (`0` = the player).
    pub cars: Vec<Car>,
    /// The glow corners of each model.
    pub corners: Vec<Vec<GlowCorner>>,
    /// The pose in which each mesh was born (that of `render::mount`).
    pub starts: Vec<InWorld>,
    /// The race number of the car of each mesh (`0` = the player).
    pub indices: Vec<usize>,
    /// Slots 23..26 of the `.coN`.
    pub slots: [i32; 4],
    pub meshes: Vec<Handle<Mesh>>,
    pub frame: u64,
    logged: bool,
    /// The [`crate::drawing_bevy::FrameDrawing::drawings`] of the last pass.
    seen_drawing: u64,
}

/// Marks the glow mesh `i` (position in the list; the car is [`CarsGlow::indices`]).
#[derive(Component)]
pub struct CarGlow(pub usize);

/// Creates the meshes (one per car, in world space in the start pose) and the resource.
#[allow(clippy::too_many_arguments)]
pub fn mount(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    game: &crate::Game,
    track: Option<u32>,
    cars: Vec<Car>,
    starts: Vec<InWorld>,
    indices: Vec<usize>,
    slots: Option<[i32; 4]>,
) -> Vec<(
    Mesh3d,
    MeshMaterial3d<StandardMaterial>,
    lm24_render_bevy::BodyVertices,
)> {
    let corners: Vec<Vec<GlowCorner>> = cars.iter().map(glow_corners).collect();
    let sprites = crate::car_lights::load_record_sprites(
        game,
        track,
        &[TEXTURE_RECORD],
        images,
        meshes,
    );
    let texture = sprites.get(&TEXTURE_RECORD).map(|s| s.image.clone());
    if let Some(mut img) = texture.as_ref().and_then(|h| images.get_mut(h)) {
        // `SetWrap(1)`: the UVs go from 0 to ~4.
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            ..ImageSamplerDescriptor::linear()
        });
    }
    let material = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: texture.clone(),
        unlit: true,
        alpha_mode: AlphaMode::Add,
        cull_mode: Some(bevy::render::render_resource::Face::Front),
        // The body has `depth_bias` 1.0 (`LM24_CAR_DEPTH`): the glow, on the same faces, goes above
        // it.
        depth_bias: 2.0,
        ..default()
    });
    let mut mesh_list = Vec::new();
    let mut out = Vec::new();
    for (i, p) in starts.iter().enumerate() {
        let Some(cs) = corners.get(i).or(corners.first()) else {
            continue;
        };
        let pos: Vec<[f32; 3]> = cs.iter().map(|c| p.point_in_world(c.local)).collect();
        let n = pos.len();
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; n]);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; n]);
        m.insert_indices(Indices::U32((0..n as u32).collect()));
        let h = meshes.add(m);
        mesh_list.push(h.clone());
        // The world vector of a step of 1 in the model's `x` and `z`, in the pose in which the mesh
        // was born.
        let o = p.point_in_world([0.0; 3]);
        let axis = |l: [f32; 3]| {
            let q = p.point_in_world(l);
            [q[0] - o[0], q[1] - o[1], q[2] - o[2]]
        };
        let vertices = lm24_render_bevy::BodyVertices {
            car: indices.get(i).copied().unwrap_or(i),
            model: cs.iter().map(|c| u32::from(c.vertex)).collect(),
            axis_x: axis([1.0 / 4096.0, 0.0, 0.0]),
            axis_z: axis([0.0, 0.0, 1.0 / 4096.0]),
        };
        out.push((Mesh3d(h), MeshMaterial3d(material.clone()), vertices));
    }
    println!(
        "car glow: {} glow corners in the player's, {} car(s), texture {} (record 0x{:x}), slots {:?}",
        corners.first().map_or(0, Vec::len),
        starts.len(),
        if texture.is_some() { "HIGHLIGHT" } else { "MISSING" },
        TEXTURE_RECORD,
        slots
    );
    commands.insert_resource(CarsGlow {
        cars,
        corners,
        starts,
        indices,
        slots: slots.unwrap_or(DEFAULT_REFLECTION_SLOTS),
        meshes: mesh_list,
        frame: 0,
        logged: false,
        seen_drawing: 0,
    });
    out
}

/// Per frame: recomputes the reflection (car 0 always, the others every 4 frames) and writes UV and
/// colour in the mesh.
pub fn update_glow(
    glow: Option<ResMut<CarsGlow>>,
    race: Option<Res<crate::Race>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    cars: Query<(&CarGlow, &Transform, &mut Visibility)>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    menus: Option<Res<crate::menus::AppMenus>>,
) {
    let (Some(mut glow), Some(race), Some(mut meshes)) = (glow, race, meshes) else {
        return;
    };
    let Ok(cam) = camera.single() else { return };
    // `RaceRender` (the 2nd phase of the models): only without fog (`0x6fd856 == 0`) and with the
    // video menu option "Car Specular" (`0x6eadd8` = `+0x20e24`, detail index 2; `0x458eea`).
    let fog =
        drawing.as_deref().is_some_and(|d| crate::branch_binding::has_fog(&d.frame_link));
    let option = menus.is_none_or(|m| m.0.menus.options.detail.values[2] == 1);
    let on =
        !fog && option && std::env::var("LM24_BRIGHTNESS").ok().as_deref() != Some("0");
    // `object+0xf8` = `clamp(0x6fd79c, 0, 255)`: the daylight.
    let light = drawing
        .as_deref()
        .map_or(255, |d| d.frame_link.clock.dark);
    let lines = [
        cam.right().to_array(),
        cam.up().to_array(),
        // `0x6fd428`: the 3rd row is the backward one (−front).
        cam.back().to_array(),
    ];
    let view = ReflectionView::new(cam.translation().to_array(), lines, glow.slots);
    let f = glow.frame;
    // The cars the object loop of this frame's drawing asked to recompute (`i` = the position in
    // the visible list, `(i + 0x6fd860) & 3 == 0`); without a new drawing, the rule by car number.
    let glow_cars = drawing
        .as_deref()
        .filter(|d| d.drawings != glow.seen_drawing)
        .map(|d| d.last.glow_cars.clone());
    if let Some(d) = drawing.as_deref() {
        glow.seen_drawing = d.drawings;
    }
    let mut written = 0usize;
    let mut cars = cars;
    for (b, t, mut vis) in &mut cars {
        // `b.0` is the mesh; `n` the car in the race (`0` = the player).
        let i = b.0;
        let n = glow.indices.get(i).copied().unwrap_or(i);
        // Only at LOD 0 (`0x458f2e`: `DrawModelBlend*` asks for `model+0xe0 == 0`).
        let on = on
            && drawing.as_deref().is_none_or(|d| !d.not_if_draws(n) && d.lod_level(n) == 0);
        let target = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != target {
            *vis = target;
        }
        let compute = match &glow_cars {
            Some(v) => v.contains(&n),
            None => n == 0 || (n as u64 + f) & 3 == 0,
        };
        if !on || !compute {
            continue;
        }
        // `obj+0xf8` by region (`SetupObjectRender`): `>> 2` under the bridges.
        let light = {
            let c = &race.0;
            let car = if n == 0 { Some(&c.player.car) } else { c.ai.get(n - 1).map(|x| &x.car) };
            let regions = c.path.node_track.as_ref().map(|p| p.regions.as_slice()).unwrap_or(&[]);
            let bits = car.map_or(0, |car| {
                crate::car_light::region_bits(regions, car.pos.map(|v| v >> 6))
            });
            lm24_engine::car::object_light_by_regions(bits, [[0; 3]; 3], [0; 3], i32::from(light))
                .2
                .clamp(0, 255) as u8
        };
        let (Some(start), Some(h)) = (glow.starts.get(i), glow.meshes.get(i)) else {
            continue;
        };
        let now = now_pose(start, t);
        let (Some(vehicle), Some(corners)) = (glow.cars.get(i), glow.corners.get(i)) else {
            continue;
        };
        let inputs = vehicle.reflection_inputs(&now, &view);
        written += inputs.len();
        let (uv, color) = attributes(corners, &inputs, light);
        if let Some(mut m) = meshes.get_mut(h) {
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
        }
    }
    if !glow.logged && written > 0 {
        glow.logged = true;
        println!("car glow: 1st calculation ({written} palette writes), light {light}");
    }
    glow.frame = f + 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(index: u16, color: [u8; 3]) -> GlowCorner {
        GlowCorner {
            local: [0.0; 3],
            index,
            color,
            vertex: 0,
        }
    }

    #[test]
    fn corner_reads_next_input() {
        let corners = [corner(5, [200, 100, 255])];
        let inputs = [(5u16, [255, 255, 255]), (6u16, [128, 128, 64])];
        let (uv, color) = attributes(&corners, &inputs, 255);
        assert_eq!(uv[0], [2.0, 1.0]);
        let expected = lm24_render_bevy::raw_color::vertex_u8(100, 50, 127, 255);
        assert_eq!(color[0], expected);
        let (_, color) = attributes(&corners, &inputs, 0);
        assert_eq!(color[0][3], 0.0);
    }

    #[test]
    fn material_color_and_that_engine_has_in_memory() {
        let root = lm24_core::game_dir::root();
        let Ok(b) = std::fs::read(lm24_core::game_dir::cars_trk(&root)) else {
            eprintln!("[skip] no game installation");
            return;
        };
        let c = Car::from_bytes(&b, "LMCAR02").unwrap();
        let measured: [(i32, u8); 8] = [
            (0, 0), (15, 255), (16, 0), (19, 255), (20, 255), (28, 255), (29, 0), (48, 255),
        ];
        for (k, v) in measured {
            assert_eq!(material_color_in_engine(&c, k), [v; 3], "material {k}");
        }
        let corners = glow_corners(&c);
        let lit = corners.iter().filter(|k| k.color != [0; 3]).count();
        assert!(lit * 10 > corners.len() * 9, "{lit}/{}", corners.len());
    }

    #[test]
    fn now_pose_without_transform_and_from_start() {
        let p = InWorld::standing([1.0, 2.0, 3.0]);
        let a = now_pose(&p, &Transform::default());
        assert_eq!(a.origin, p.origin);
        assert_eq!(a.orientation, p.orientation);
    }

    #[test]
    fn now_wheel_pose_with_transform() {
        let p = InWorld::standing([0.0; 3]);
        let t = Transform::from_rotation(Quat::from_rotation_y(std::f32::consts::FRAC_PI_2));
        let a = now_pose(&p, &t);
        let x = a.direction_in_world([1.0, 0.0, 0.0]);
        assert!((x[0]).abs() < 1e-5 && (x[2] + 1.0).abs() < 1e-5, "{x:?}");
    }
}
