//! `lm24-render-bevy`: turns the engine's scene into GPU work.
//!
//! The engine (`lm24-engine`) produces a scene description ([`lm24_engine::render::Scene`]: the
//! ordered list of what to draw, with materials already resolved) and knows nothing about a GPU.
//! This crate takes that scene and creates the meshes, materials and camera in Bevy.
//!
//! It is a separate crate so that the engine stays pure Rust and can be tested without Bevy.

use std::collections::{HashMap, HashSet};

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::schedule::Core3d;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::camera::CameraRenderGraph;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::render::render_resource::{Extent3d, Face, TextureDimension};

use lm24_data::lmcars_body::BodyTriangle;
use lm24_data::tex::{TexFile, Texture};
use lm24_engine::car::{CarFace, Side};
use lm24_engine::render::{
    sky_faces, CarInScene, Scene, Phase, Geometry, Mode, Pass, Response, SKY_HW,
};
use lm24_engine::world::World;

pub mod raw_color;
pub mod points_in_view;
pub mod ui_add;
pub mod track_colors;

use track_colors::{TrackColors, TrackMaterial};

/// Marker: a trackside panel that turns to face the camera ([`billboard_system`] rotates it around
/// Y).
#[derive(Component)]
pub struct EdgePanel;

/// Marks the track entity of one cell (the index is `Geometry::Cell::cell`, the stream one);
/// `lm24-app` sets its `Visibility` from the frame's culling.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrackCell(pub usize);

/// The colour index of each vertex of a track mesh (in vertex order; empty = the cell has no
/// palette): the app repaints it with the cell palette on every frame where the clock light changes
/// (`DrawObjectSprites` rebuilds the palette per frame). The mesh vertices take places
/// `start .. start + count` of [`TrackColors`].
#[derive(Component, Debug, Clone)]
pub struct CellColor {
    pub cell: usize,
    pub indices: Vec<u16>,
    pub start: u32,
    pub count: u32,
}

/// Marks the track or panel mesh whose colour takes the night light (`· L >> 8`, `FUN_0044fa50` and
/// `FUN_00457810`): everything except codes 1 and 7, panels with mode ≠ 0 and the second pass.
#[derive(Component, Debug, Clone, Copy)]
pub struct Darken;

/// The materials of the **track's 2nd pass** (`Pass::Lit`: the lit windows and signs). The
/// original draws it every frame with `SetAlpha(1, 0x6c9c7c)` (`FUN_0044fa50`
/// `0x44fe87..0x44feb6`), only with `0x6c9c7c > 0`: the app sets their alpha every frame.
#[derive(Resource, Debug, Clone, Default)]
pub struct LitPassMaterials(pub Vec<Handle<StandardMaterial>>);

/// Materials of the [`Darken`] meshes (the app applies `0x6fd404`) and each cell's box in u.
#[derive(Resource, Debug, Clone, Default)]
pub struct MaterialsThatDarken {
    /// The track ones without the colour table (the old path, without rendering).
    pub track: Vec<Handle<StandardMaterial>>,
    /// The track ones with the colour table.
    pub track_table: Vec<Handle<TrackMaterial>>,
    pub boxes: Vec<[[i32; 2]; 3]>,
    /// The opaque panel ones: they take the tint `0x6fe23e` on all 4 vertices (`FUN_00457810`,
    /// `0x457823..0x45785b`, with material `+7 == 0`).
    pub opaque_panels: Vec<Handle<StandardMaterial>>,
}

/// Marker: this entity is part of the drawn car (body and wheels).
///
/// The car mesh is created with its vertices already in world space, at the initial pose, so
/// following the simulated position means applying a translation to all these entities.
#[derive(Component)]
pub struct DrawnCar;

/// The scene car with race number `index` (the `car` of `Geometry::CarBody` and `WheelSprite` is
/// [`lm24_engine::render::CarInScene::index`], not the list position).
fn car_of<'a, 'b>(cars: &'a [CarInScene<'b>], index: usize) -> Option<&'a CarInScene<'b>> {
    cars.iter().find(|c| c.index == index)
}

/// Which car this [`DrawnCar`] entity belongs to: [`lm24_engine::render::CarInScene::index`] (`0` =
/// the player, `k + 1` = opponent `k`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyCar(pub usize);

/// The LOD strip of the faces of this body mesh (`0..3`, the `model+0xe0` that draws it in
/// `DrawModelMeshDirect` `0x449a70`; [`lm24_engine::car::Car::face_strip`]). Only with the 4 strips
/// in the geometry ([`lm24_engine::car::Car::all_strips`]) are there meshes of several strips; the
/// drawing shows only the one of each car's level.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyStrip(pub u32);

/// The drawing plugin: adds the per-frame systems the scene needs. [`draw`] itself is a plain
/// function.
pub struct PluginSceneRender;

impl Plugin for PluginSceneRender {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, billboard_system);
        // The sky follows the camera before transform propagation, in the same frame the camera
        // moved.
        app.add_systems(
            PostUpdate,
            sky_follows_camera.before(bevy::transform::TransformSystems::Propagate),
        );
        // Before Bevy fits the projection to the window and the frusta are computed.
        app.add_systems(
            PostUpdate,
            layer_cameras_follow_main.before(bevy::camera::CameraUpdateSystems),
        );
        app.add_plugins(bevy::render::extract_component::ExtractComponentPlugin::<LayerCamera>::default());
        app.add_plugins((
            raw_color::MixInGamaPlugin,
            ui_add::SumInUiPlugin,
            points_in_view::ViewPointsPlugin,
            track_colors::TrackColorsPlugin,
        ));
    }
}

/// Turns every panel towards the camera, around Y only (a vertical billboard whose width is the
/// screen horizontal, as in the engine).
pub fn billboard_system(
    camera: Query<&GlobalTransform, MainCamera>,
    mut panels: Query<&mut Transform, With<EdgePanel>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let p = cam.translation();
    for mut t in &mut panels {
        let d = p - t.translation;
        if d.x * d.x + d.z * d.z > 1e-9 {
            t.rotation = Quat::from_rotation_y(d.x.atan2(d.z));
        }
    }
}

/// What the drawing produced, as numbers for the log.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Summary {
    /// How many track groups (one per texture) became a mesh.
    pub groups: usize,
    /// How many track faces were drawn.
    pub faces: usize,
    /// How many trackside panels were drawn.
    pub panels: usize,
    /// How many car faces were drawn.
    pub car_faces: usize,
    /// How many of those are body faces (index 0: the texture with the car's palette).
    pub paint_faces: usize,
    /// How many body faces were skipped as duplicate geometry.
    pub skipped_faces: usize,
    /// How many car triangles had the winding opposite to the stored normal and were flipped.
    pub flipped_triangles: usize,
    /// How many car faces belong to smooth groups (`DrawPrim` without texture, colour per vertex).
    pub smooth_faces: usize,
    /// How many car faces belong to transparent groups (`SetAlpha(1, 0x80)`).
    pub transparent_faces: usize,
    /// How many wheels (sprites) were drawn.
    pub wheels: usize,
    /// How many groups had no texture answer (a bug on our side).
    pub without_response: usize,
    /// Centre of the world box, for framing the camera.
    pub center: [f32; 3],
    /// Radius (half diagonal) of the world box.
    pub radius: f32,
    /// How many sky quads (bands + background) were created.
    pub sky: usize,
}

/// Draws a [`Scene`] and returns a summary.
///
/// `world` gives the geometry (faces already in world space) and the box; `tex` gives the textures;
/// `scene` says what to draw and in which order.
pub fn draw(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    world: &World,
    tex: &TexFile,
    scene: &Scene,
    cars: &[CarInScene<'_>],
) -> Summary {
    let mut summary = Summary::default();

    // Image cache: each texture is decoded only once; track and panels share it.
    let mut textures: HashMap<usize, Handle<Image>> = HashMap::new();
    // Panel material cache (by texture and transparency mode).
    let mut panel_materials: HashMap<(usize, u32), Handle<StandardMaterial>> = HashMap::new();

    // The background colour. The real clear is `slot 31` of the `.coN` file (`0x6FD95F`); `slot 28`
    // is the sky quad. Use `clear`, then `slot 28`, then the fog colour.
    let background_color = scene.clear.or(scene.sky).or(scene.fog.map(|n| n.color));
    if let Some(c) = background_color {
        // The clear colour stays in normal form: Bevy encodes it for the gamma target
        // (`raw_color`).
        commands.insert_resource(ClearColor(Color::srgb(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
        )));
    }

    // The ground: cell faces grouped by texture and cell. Each group becomes one entity marked with
    // [`TrackCell`], so cells can be culled per frame through `Visibility` without changing the
    // `Scene`. The mode is part of the key: the same texture can be opaque, colour-keyed (`Mask`)
    // or blended, and the material must respect it.
    // The 5th part of the key: the face belongs to the grid (`DrawTrackTiles`, before the light
    // glow) and not to the alpha bucket (`g_dwGfxDrawAlphas`, after the objects): it goes on
    // [`TRACK_LAYER`].
    let mut groups: HashMap<(usize, usize, Mode, u8, bool), Group> = HashMap::new();
    for d in &scene.drawables {
        let lit = d.pass == Pass::Lit;
        let from_grid = d.phase == Phase::Grid;
        let from_track = (d.phase == Phase::Grid && (d.pass == Pass::Base || lit))
            || (d.phase == Phase::Transparencies && d.pass == Pass::Accumulated);
        if !from_track {
            continue;
        }
        let Geometry::Cell { cell, faces } = &d.geometry else {
            continue;
        };
        let Some(index) = d.material.response.index() else {
            summary.without_response += 1;
            continue;
        };
        let Some(cel) = world.track.cells.get(*cell) else {
            continue;
        };
        // Per-vertex track colour (`FUN_0044fa50`: `palette[colour index]`, lit per frame by
        // `DrawObjectSprites`), multiplied by the texture in the shader as in Glide.
        // `LM24_TRACK_COLOR=0` turns it off.
        let table = scene
            .cell_colors
            .get(*cell)
            .filter(|t| !t.is_empty() && track_color());
        for &f in faces {
            let Some(face) = cel.faces.get(f) else {
                continue;
            };
            if lit {
                let g = groups.entry((index, *cell, d.mode, 2, from_grid)).or_default();
                g.push_face(face.vertices, face.uv2, None, [0; 3], [0; 3]);
                continue;
            }
            let class = u8::from(matches!(face.material_code, 1 | 7));
            let g = groups.entry((index, *cell, d.mode, class, from_grid)).or_default();
            let colors = table.map(|t| {
                face.color
                    .map(|i| t.get(i as usize).copied().unwrap_or([0, 0, 0]))
            });
            g.push_face(face.vertices, face.uv, colors, face.color, [0; 3]);
            summary.faces += 1;
        }
    }

    // Each group (texture) becomes a mesh and a material.
    let mut track_materials: HashMap<(usize, u32, u8), Handle<StandardMaterial>> =
        HashMap::new();
    let mut by_table: Vec<ByTable> = Vec::new();
    for ((index, cell, mode, class, from_grid), g) in groups {
        if g.count == 0 {
            continue;
        }
        let material = track_materials
            .entry((index, mode_key(&mode), class))
            .or_insert_with(|| {
                let image = textures
                    .entry(index)
                    .or_insert_with(|| images.add(texture_image(tex, index)))
                    .clone();
                summary.groups += 1;
                // Unlit and not culled; the alpha (colour key → `Mask`) comes from the face `Mode`.
                let mut m = panel_material(image, &mode);
                if class == 2 {
                    // Coplanar with the base: drawn over it and after it.
                    m.depth_bias = 1.0;
                }
                materials.add(m)
            })
            .clone();
        let mesh = meshes.add(g.mesh());
        let mut e = commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::IDENTITY,
            Visibility::Inherited,
            TrackCell(cell),
        ));
        if from_grid {
            e.insert(bevy::camera::visibility::RenderLayers::layer(TRACK_LAYER));
        }
        let with_palette = !g.colors.is_empty() && g.colors.len() == g.positions.len();
        let indices = if with_palette { g.color_indices.clone() } else { Vec::new() };
        if with_palette {
            e.insert(CellColor {
                cell,
                indices: indices.clone(),
                start: 0,
                count: g.positions.len() as u32,
            });
        }
        if class == 0 {
            e.insert(Darken);
        }
        if class < 2 {
            by_table.push(ByTable {
                entity: e.id(),
                mesh,
                material,
                cell,
                indices,
            });
        }
    }
    let that_darken: Vec<Handle<StandardMaterial>> = track_materials
        .iter()
        .filter(|(k, _)| k.2 == 0)
        .map(|(_, m)| m.clone())
        .collect();

    // Trackside panels: vertical billboards. Their width is the screen horizontal and their height
    // the world vertical. The quad is built locally (base at the origin) and [`billboard_system`]
    // rotates it.
    let mut panel_meshes: HashMap<(u32, u32, [u32; 4]), Handle<Mesh>> = HashMap::new();
    for d in &scene.drawables {
        // Panels with mode ≠ 0 go to the alpha bucket (third pass) and are also drawn.
        let from_panel = (d.phase == Phase::Objects && d.pass == Pass::Base)
            || (d.phase == Phase::Transparencies && d.pass == Pass::Accumulated);
        if !from_panel {
            continue;
        }
        let Geometry::Panel { index } = &d.geometry else {
            continue;
        };
        let Some(q) = world.track.panels.get(*index) else {
            continue;
        };
        let Some(tex_idx) = d.material.response.index() else {
            summary.without_response += 1;
            continue;
        };
        let key = (
            q.width.to_bits(),
            q.height.to_bits(),
            q.uv.map(f32::to_bits),
        );
        let mesh = panel_meshes
            .entry(key)
            .or_insert_with(|| meshes.add(panel_mesh(q.width, q.height, q.uv)))
            .clone();
        let material = panel_materials
            .entry((tex_idx, mode_key(&d.mode)))
            .or_insert_with(|| {
                let image = textures
                    .entry(tex_idx)
                    .or_insert_with(|| images.add(texture_image(tex, tex_idx)))
                    .clone();
                let mut m = panel_material(image, &d.mode);
                // Panels with a mode go through `AddToAlphaBucketT` (`0x4580c0`): no fog.
                m.fog_enabled = matches!(d.mode, Mode::Opaque | Mode::Crop);
                materials.add(m)
            })
            .clone();
        let mut e = commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_translation(Vec3::from(q.position)),
            Visibility::Inherited,
            EdgePanel,
        ));
        if matches!(d.mode, Mode::Opaque | Mode::Crop) {
            e.insert(Darken);
        }
        summary.panels += 1;
    }
    let opaque_panels: Vec<Handle<StandardMaterial>> = panel_materials
        .iter()
        .filter(|(k, _)| k.1 < 2)
        .map(|(_, m)| m.clone())
        .collect();
    let boxes = world
        .track
        .cells
        .iter()
        .map(|c| {
            let o = c.origin.map(|v| (v * 4096.0).round() as i32);
            [0, 1, 2].map(|k| [0, 1].map(|l| o[k] + i32::from(c.box_[2 * k + l])))
        })
        .collect();
    let darken = MaterialsThatDarken {
        track: that_darken,
        track_table: Vec::new(),
        boxes,
        opaque_panels,
    };
    commands.queue(move |w: &mut bevy::prelude::World| move_track_to_table(w, by_table, darken));
    commands.insert_resource(LitPassMaterials(
        track_materials
            .iter()
            .filter(|(k, _)| k.2 == 2)
            .map(|(_, m)| m.clone())
            .collect(),
    ));

    // Car body: faces grouped by texture, already in world space. Step 1: collect the keys of the
    // triangles that come textured (not index 0). `BODY` has duplicate geometry (in `LMCAR01`, 92
    // triangles exist with both texture 0 and 98), which would cause z-fighting.
    // With the 4 LOD strips in the geometry the strip is part of the key: a triangle only
    // duplicates another of the same strip (strips are never drawn together).
    let mut textured: HashSet<(u32, Key)> = HashSet::new();
    if without_dup() {
        for d in &scene.drawables {
            if d.phase != Phase::Objects || d.pass != Pass::Base {
                continue;
            }
            let Geometry::CarBody { car, faces, .. } = &d.geometry else {
                continue;
            };
            match d.material.response.index() {
                Some(0) | None => continue,
                _ => {}
            }
            let Some(c) = car_of(cars, *car) else {
                continue;
            };
            let in_world = d.transform.unwrap_or(c.pose.in_world);
            let geo = c.car.geometry();
            for &f in faces {
                if let Some(face) = geo.get(f) {
                    let strip = c.car.face_strip(f);
                    for t in face_triangles(face) {
                        textured.insert((strip, tri_key([
                            in_world.point_in_world(t.positions[0]),
                            in_world.point_in_world(t.positions[1]),
                            in_world.point_in_world(t.positions[2]),
                        ])));
                    }
                }
            }
        }
    }

    // There is no "skip the smooth twin" rule. For coincident pairs (one smooth and one textured
    // face on the same triangle) the original draws the one facing the camera and culls the other
    // by its stored plane, which matches the winding (625/625 and 455/455 in `LMCAR01`). Skipping
    // either one leaves holes.
    // The last part of the key is the LOD strip (`model+0xe0`) of the faces: one mesh per strip,
    // marked with [`BodyStrip`].
    let mut body: HashMap<(usize, Option<usize>, [u8; 3], Mode, bool, u32), Group> =
        HashMap::new();
    // Counters for the per-corner colour: how many body drawables carry the table (`colors: Some`),
    // how many faces and vertices received it, and the sRGB minimum and maximum.
    let mut ifaces_with_color = 0usize;
    let mut vertices_with_colour = 0usize;
    let mut icor_min = [255u8; 3];
    let mut icor_max = [0u8; 3];
    let mut idrawables_with_colors = 0usize;
    for d in &scene.drawables {
        if d.phase != Phase::Objects || d.pass != Pass::Base {
            continue;
        }
        let Geometry::CarBody {
            car,
            faces,
            colors,
        } = &d.geometry
        else {
            continue;
        };
        if colors.is_some() {
            idrawables_with_colors += 1;
        }
        let Some(c) = car_of(cars, *car) else {
            continue;
        };
        let tex_key = index_or_error(d.material.response, &mut summary);
        let in_world = d.transform.unwrap_or(c.pose.in_world);
        let geo = c.car.geometry();
        // `LM24_CAR_ONLY=<textured|smooth|transparent>` draws only that set (debugging).
        if let Some(only) = only_from_car() {
            let match_ = match (only.as_str(), d.mode) {
                ("textured", Mode::Smooth) | ("textured", Mode::FixedAlpha(_)) => false,
                ("smooth", Mode::Smooth) => true,
                ("smooth", _) => false,
                ("transparent", Mode::FixedAlpha(_)) => true,
                ("transparent", _) => false,
                _ => true,
            };
            if !match_ {
                continue;
            }
        }
        // The class (`Mode`) is part of the key: smooth and transparent groups have no texture (the
        // original uses `DrawPrim`).
        //
        // So is bit `+0xd & 0x80` (`CarFace::without_cull`): the original always draws those faces.
        // They go to a group with `cull_mode: None`; otherwise there would be holes.
        let mut second_order = 0usize;
        for (k, &f) in faces.iter().enumerate() {
            let Some(face) = geo.get(f) else {
                continue;
            };
            let strip = c.car.face_strip(f);
            let triangle_colors = [
                colors.as_ref().and_then(|v| v.get(k)).copied(),
                face.second.and_then(|_| {
                    let c = colors
                        .as_ref()
                        .and_then(|v| v.get(faces.len() + second_order))
                        .copied();
                    second_order += 1;
                    c
                }),
            ];
            let mut drawn = false;
            for (t, face_colors) in face_triangles(face)
                .into_iter()
                .zip(triangle_colors)
            {
                let vs = [
                    in_world.point_in_world(t.positions[0]),
                    in_world.point_in_world(t.positions[1]),
                    in_world.point_in_world(t.positions[2]),
                ];
                // Step 2: index 0 triangles that coincide with a textured one are duplicates and
                // can be skipped.
                if without_dup() && tex_key == Some(0) && textured.contains(&(strip, tri_key(vs))) {
                    summary.skipped_faces += 1;
                    continue;
                }
                // `LM24_CAR_TEX0=skip`: do not draw the index 0 faces.
                if tex0_skip() && tex_key == Some(0) {
                    summary.skipped_faces += 1;
                    continue;
                }

                let smooth = matches!(d.mode, Mode::Smooth);
                let g = body
                    .entry((
                        *car,
                        tex_key,
                        if smooth { [255; 3] } else { d.color },
                        d.mode,
                        face.without_cull,
                        strip,
                    ))
                    .or_default();
                // The per-corner colour only exists on textured faces with the rebuilt table; see
                // `Geometry::CarBody::colors` in `lm24-engine`.
                if let Some(cs) = face_colors {
                    ifaces_with_color += 1;
                    vertices_with_colour += 3;
                    for c0 in cs {
                        for ch in 0..3 {
                            icor_min[ch] = icor_min[ch].min(c0[ch]);
                            icor_max[ch] = icor_max[ch].max(c0[ch]);
                        }
                    }
                }
                let mut idx = if smooth { [t.color_index; 3] } else { t.color_indices };
                let mut face_colors = if smooth { Some([d.color; 3]) } else { face_colors };
                // **The visible side is the one of the stored plane**, not of the winding:
                // `CullModelGroups` (`0x459f20`) hides the face by the dot product of the camera
                // with the **stored** normal (`+4/+6/+8`, minus `+10`). In 74 triangles of 26 cars
                // (all the Porsche 993 GT2) the winding points against that normal, and the board's
                // cull showed the wrong side (black triangles on the LMCAR40 wing, faces 83 and
                // 86). On those, corners 1 and 2 are swapped.
                let (mut vs, mut uvs, mut vertices) = (vs, t.uvs, t.vertices);
                if opposite_winding(t.positions, face.triangle.normal) {
                    vs.swap(1, 2);
                    uvs.swap(1, 2);
                    vertices.swap(1, 2);
                    idx.swap(1, 2);
                    if let Some(c) = face_colors.as_mut() {
                        c.swap(1, 2);
                    }
                    summary.flipped_triangles += 1;
                }
                if g.axes.is_none() {
                    // The linear part of `in_world`: the world vector of a step of 1 in the model's
                    // `x` and `z` (`/4096`, the `vertex_f32` scale). Used to dent the mesh.
                    let o = in_world.point_in_world([0.0; 3]);
                    let d = |l: [f32; 3]| {
                        let p = in_world.point_in_world(l);
                        [p[0] - o[0], p[1] - o[1], p[2] - o[2]]
                    };
                    g.axes = Some((d([1.0 / 4096.0, 0.0, 0.0]), d([0.0, 0.0, 1.0 / 4096.0])));
                }
                g.push_face(vs, uvs, face_colors, idx, vertices);
                drawn = true;
            }
            if drawn {
                summary.car_faces += 1;
            }
        }
    }

    let mut car_textures: HashMap<(usize, usize), Handle<Image>> = HashMap::new();
    let mut mesh_vertices = 0usize;
    let mut smooth_materials: HashMap<bool, Handle<StandardMaterial>> = HashMap::new();
    for ((ci, tex_idx, color, mode, without_cull, strip), g) in body {
        if g.count == 0 {
            continue;
        }
        let Some(c) = car_of(cars, ci) else {
            continue;
        };
        // The car's race number (not the list position: without the player the list starts at 1).
        let index = c.index;
        // Whether `ATTRIBUTE_COLOR` really went into the mesh: it is only inserted when the colour
        // count matches the position count (see `Group::mesh`).
        if !g.colors.is_empty() && g.colors.len() == g.positions.len() {
            mesh_vertices += g.colors.len();
        }
        // Smooth and transparent groups have no texture: their colour is per vertex (table
        // `+0xc0`), black by default.
        if matches!(mode, Mode::Smooth) {
            summary.smooth_faces += g.count;
            let mesh = meshes.add(g.mesh());
            let material = smooth_materials
                .entry(without_cull)
                .or_insert_with(|| materials.add(with_cull(smooth_material(color), without_cull)))
                .clone();
            let mut e = commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                Visibility::Inherited,
                DrawnCar,
                BodyCar(index),
                BodyStrip(strip),
            ));
            e.insert(BodyColor { car: index, indices: g.color_indices.clone() });
            if let Some(v) = g.body_vertices(index) {
                e.insert(v);
            }
            continue;
        }
        if let Mode::FixedAlpha(a) = mode {
            summary.transparent_faces += g.count;
            let mesh = meshes.add(g.mesh());
            let mut e = commands.spawn((
                Mesh3d(mesh),
                MeshMaterial3d(materials.add(with_cull(alpha_material(color, a), without_cull))),
                Transform::IDENTITY,
                Visibility::Inherited,
                DrawnCar,
                BodyCar(index),
                BodyStrip(strip),
            ));
            if let Some(v) = g.body_vertices(index) {
                e.insert(v);
            }
            continue;
        }
        let mut tex_idx = tex_idx;
        // `LM24_CAR_TEX0=<n>`: forces the index 0 faces to use texture `<n>` (debugging).
        if tex_idx == Some(0) {
            if let Some(n) = tex0_forced() {
                tex_idx = Some(n);
            }
        }
        let material = if debug_cars() {
            // `LM24_CAR_DEBUG=1`: paints each source with a flat colour, to tell them apart on
            // screen.
            let color = match tex_idx {
                Some(0) if color == [0, 0, 0] => raw_color::rgb(1.0, 0.0, 0.0), // BLACK paint
                Some(0) => raw_color::rgb(0.0, 1.0, 0.0),                     // grey paint
                Some(_) => raw_color::rgb(0.0, 0.0, 1.0),                     // texture (decals)
                None => raw_color::rgb(1.0, 1.0, 0.0),                        // no answer
            };
            materials.add(with_cull(
                StandardMaterial {
                    base_color: color,
                    unlit: true,
                    cull_mode: car_cull(),
                    ..default()
                },
                without_cull,
            ))
        } else {
            match tex_idx {
                // Texture 0 is the car's own livery (`99 − n`), not `CarGroup99`: the latter is
                // never loaded (`LoadCarTextures` only loads `99 − n`), and the `u16 material+8`
                // that `DrawModelMeshDirect` passes to `DrawPrimT` is 0 in every record. All
                // textured faces therefore use the same texture.
                Some(0) if !tex0_with_palette() && car_number(&c.car.name).is_some() => {
                    summary.paint_faces += g.count;
                    let idx = 99 - car_number(&c.car.name).unwrap_or(1) as usize;
                    let key = c
                        .textures
                        .textures
                        .get(idx)
                        .map(|t| t.has_color_key())
                        .unwrap_or(false);
                    let image = car_textures
                        .entry((ci, idx))
                        .or_insert_with(|| images.add(car_image(c.textures, idx, None)))
                        .clone();
                    materials.add(with_cull(
                        textured_material(image, car_alpha(key), car_depth()),
                        without_cull,
                    ))
                }
                Some(idx) => {
                    let palette = if idx == 0 {
                        summary.paint_faces += g.count;
                        forced_palette().or_else(|| car_number(&c.car.name))
                    } else {
                        None
                    };
                    // The paint (index 0) gets a depth bias that pushes it back, so the coplanar
                    // decals win the depth tie.
                    let bias = if idx == 0 { car_depth() } else { 0.0 };
                    let key = c
                        .textures
                        .textures
                        .get(idx)
                        .map(|t| t.has_color_key())
                        .unwrap_or(false);
                    let image = car_textures
                        .entry((ci, idx))
                        .or_insert_with(|| images.add(car_image(c.textures, idx, palette)))
                        .clone();
                    materials.add(with_cull(
                        textured_material(image, car_alpha(key), bias),
                        without_cull,
                    ))
                }
                // No answer: does not happen with the 49 cars (`Car::from_bytes` rejects a material
                // outside the table). What the original would do is unknown, so no material is made
                // up.
                None => {
                    summary.skipped_faces += g.count;
                    continue;
                }
            }
        };
        let mesh = meshes.add(g.mesh());
        let mut e = commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::IDENTITY,
            Visibility::Inherited,
            DrawnCar,
            BodyCar(index),
            BodyStrip(strip),
        ));
        if !g.colors.is_empty() && g.colors.len() == g.positions.len() {
            e.insert(BodyColor {
                car: index,
                indices: g.color_indices.clone(),
            });
        }
        if let Some(v) = g.body_vertices(index) {
            e.insert(v);
        }
    }

    println!(
        "colour per vertex: {idrawables_with_colors} drawables with a table; {ifaces_with_color} faces / \
         {vertices_with_colour} vertices with colour; {mesh_vertices} vertices took \
         ATTRIBUTE_COLOR to the mesh; sRGB min {icor_min:?} max {icor_max:?}"
    );

    // The 4 wheels, one sprite each. The sprite is a plane, so both sides are needed (`cull_mode:
    // None`). The colour is per side (`object+0x130..0x132`): `(65,65,65)` on one side and
    // `(181,181,181)` on the other. The texture is the car's own livery (the id is in the wheel
    // payload at `+0x40` = `99 − n`).
    let mut wheel_materials: HashMap<(usize, u16, bool), Handle<StandardMaterial>> =
        HashMap::new();
    for d in &scene.drawables {
        if d.phase != Phase::Objects || d.pass != Pass::Base {
            continue;
        }
        let Geometry::WheelSprite { car, wheel } = &d.geometry else {
            continue;
        };
        let Some(c) = car_of(cars, *car) else {
            continue;
        };
        let Some(r) = c.car.wheels.get(*wheel) else {
            continue;
        };
        let left = r.side == Side::Left;
        let material = wheel_materials
            .entry((*car, r.sprite.texture, left))
            .or_insert_with(|| {
                let idx = r.sprite.texture as usize;
                let image = car_textures
                    .entry((*car, idx))
                    .or_insert_with(|| images.add(car_image(c.textures, idx, None)))
                    .clone();
                // A wheel is a disc drawn in a square whose corners hold the texture's colour key.
                // Same rule as the body (`transparency_mode`); otherwise the wheel would look
                // square.
                let crop = lm24_engine::car::transparency_mode(c.textures, idx)
                    == lm24_engine::car::TransparencyMode::Crop;
                materials.add(wheel_material_with_texture(
                    Some(image),
                    r.side,
                    car_lit(),
                    crop,
                ))
            })
            .clone();
        let in_world = d.transform.unwrap_or(c.pose.in_world);
        let center = Vec3::from(c.pose.sprite_center(r, *wheel));
        let corners = r.sprite.corners();
        let uv = r.sprite.corner_uv();
        let mut pos = [[0.0f32; 3]; 4];
        for k in 0..4 {
            let w = Vec3::from(in_world.direction_in_world(corners[k]));
            pos[k] = (center + w).to_array();
        }
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos.to_vec());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv.to_vec());
        mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::IDENTITY,
            Visibility::Inherited,
            DrawnCar,
            BodyCar(c.index),
            RenderWheel,
        ));
        summary.wheels += 1;
    }

    // Lighting: flat, like the original. The directional light is weak and the ambient strong.
    // Adjustable with `LM24_LIGHT_DIR` (directional) and `LM24_LIGHT_AMB` (ambient).
    let dir = env_f32("LM24_LIGHT_DIR").unwrap_or(0.0);
    let amb = env_f32("LM24_LIGHT_AMB").unwrap_or(9000.0);
    if dir > 0.0 {
        commands.spawn((
            DirectionalLight {
                illuminance: dir,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.9, 0.5, 0.0)),
        ));
    }
    commands.spawn(AmbientLight {
        brightness: amb,
        ..default()
    });
    println!("light: directional {dir:.0}, ambient {amb:.0}");

    // The camera, framed on the track.
    let (center, radius) = box_(world);
    summary.center = [center.x, center.y, center.z];
    summary.radius = radius;
    let projection = PerspectiveProjection {
        fov: 45.0f32.to_radians(),
        // The original's near plane (`0x6c9f60` = 128 u), in E.
        near: 128.0 / 4096.0,
        far: radius * 50.0,
        ..default()
    };
    let camera = commands
        .spawn((
            // With readable depth, for the hidden-sun test (`points_in_view`). The last of the
            // game's three cameras ([`LayerCamera`]): it clears neither the image nor the depth,
            // which the track camera left, and draws the objects (layer 0) over the light glow.
            Camera3d {
                depth_load_op: bevy::camera::Camera3dDepthLoadOp::Load,
                ..points_in_view::camera_that_if_leaves_read()
            },
            Camera {
                clear_color: ClearColorConfig::None,
                ..default()
            },
            // The 3D render graph: without it the camera draws nothing.
            CameraRenderGraph::new(Core3d),
            // The UI (the HUD of `lm24-app`) is not drawn here but by [`UiCamera`], a child of this
            // one, so that the game view can shrink to the pit window (`Camera::viewport`,
            // `FUN_0040b7f0`) without taking the HUD along. The original D3D has no tonemapping:
            // the byte written is the byte shown. Bevy's default TonyMcMapface compresses
            // highlights, so it is disabled.
            bevy::core_pipeline::tonemapping::Tonemapping::None,
            // `Rgba8Unorm` target, blended in gamma like D3D (see `raw_color`).
            bevy::camera::CompositingSpace::Srgb,
            // Dithering does nothing without tonemapping, and the original has none.
            bevy::core_pipeline::tonemapping::DebandDither::Disabled,
            Projection::Perspective(projection.clone()),
            Transform::from_translation(center + Vec3::new(radius * 1.4, radius * 1.1, radius * 1.4))
                .looking_at(center, Vec3::Y),
        ))
        .id();
    // The two cameras before the main one (the order of `RaceRender`): the track camera clears and
    // draws the sky, the grid and the tyre marks; the glow camera adds `FUN_004150f0` on top.
    // Children of the main camera, with its transform; [`layer_cameras_follow_main`] copies the rest.
    for (order, layer, depth) in [
        (
            TRACK_CAMERA_ORDER,
            TRACK_LAYER,
            bevy::camera::Camera3dDepthLoadOp::Clear(0.0),
        ),
        (GLOW_CAMERA_ORDER, GLOW_LAYER, bevy::camera::Camera3dDepthLoadOp::Load),
    ] {
        commands.spawn((
            LayerCamera,
            ChildOf(camera),
            Camera3d {
                depth_load_op: depth,
                ..points_in_view::camera_that_if_leaves_read()
            },
            CameraRenderGraph::new(Core3d),
            Camera {
                order,
                // The track camera clears with `ClearColor`; the glow camera draws over it.
                clear_color: if layer == TRACK_LAYER {
                    ClearColorConfig::Default
                } else {
                    ClearColorConfig::None
                },
                ..default()
            },
            bevy::core_pipeline::tonemapping::Tonemapping::None,
            bevy::camera::CompositingSpace::Srgb,
            bevy::core_pipeline::tonemapping::DebandDither::Disabled,
            Projection::Perspective(projection.clone()),
            Transform::IDENTITY,
            bevy::camera::visibility::RenderLayers::layer(layer),
        ));
    }
    commands.spawn((
        UiCamera,
        ChildOf(camera),
        Camera2d,
        // Without this the UI (the HUD of `lm24-app`) is not drawn.
        IsDefaultUiCamera,
        Camera {
            // Right after the 3D view (order 0), before the signal flag (50) and the loading screen
            // (1000).
            order: UI_CAMERA_ORDER,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        // The same gamma stack as the 3D camera (`raw_color`).
        bevy::camera::CompositingSpace::Srgb,
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
        // An empty layer: Bevy's UI ignores layers but `Mesh2d` and `Gizmos` do not. This way the
        // camera only draws the UI, and flag and lines do not appear twice.
        bevy::camera::visibility::RenderLayers::layer(LAYER_ONLY_FROM_UI),
    ));

    // The sky: the `DrawSky` box.
    summary.sky = draw_sky(
        commands,
        meshes,
        materials,
        images,
        &mut textures,
        Some(tex),
        scene,
        camera,
        radius,
    );

    summary
}

/// Marker: the 2D camera that draws the UI (HUD, pit panel) over the 3D camera, full screen. It is
/// a child of the 3D camera, separate so the latter can have a `Camera::viewport` (the pit window,
/// `FUN_0040b7f0`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiCamera;

/// Marker: the two 3D cameras that draw before the main one, its children: the track camera
/// ([`TRACK_LAYER`]) and the light glow camera ([`GLOW_LAYER`]).
///
/// `RaceRender` draws the sky, the grid (`DrawTrackTiles`) and the tyre marks (`[0x6fd7cc]`, and
/// `[0x6fd7d0]` with rain), then the light glow (`[0x6fd7c4]`, without a z-buffer) and only then
/// the objects (`0x458ac0..`), which cover the glow with the depth of the track. In Bevy each phase
/// is a camera: the three share the depth texture (the same target); only the track camera clears
/// it.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq, bevy::render::extract_component::ExtractComponent)]
#[extract_app(bevy::render::RenderApp)]
pub struct LayerCamera;

/// The filter for the game's 3D camera (the main one, the one that moves), without the
/// [`LayerCamera`]s.
pub type MainCamera = (With<Camera3d>, Without<LayerCamera>);

/// The layer of what the original draws before the light glow: the sky, the sun disc, the track
/// grid and the tyre marks.
pub const TRACK_LAYER: usize = 1;

/// The layer of the light glow on the ground (`FUN_004150f0`).
pub const GLOW_LAYER: usize = 2;

/// The order of the track camera: the first.
pub const TRACK_CAMERA_ORDER: isize = -2;

/// The order of the glow camera: between the track camera and the main one (0).
pub const GLOW_CAMERA_ORDER: isize = -1;

/// The [`LayerCamera`]s copy from the main camera (their parent) what the systems change on it: the
/// projection, the pit window (`viewport`), whether it is active, the MSAA and the fog.
pub fn layer_cameras_follow_main(
    mut commands: Commands,
    main: Query<(&Camera, &Projection, Option<&Msaa>, Option<&DistanceFog>), MainCamera>,
    mut layers: Query<
        (Entity, &ChildOf, &mut Camera, &mut Projection, Option<&Msaa>, Option<&DistanceFog>),
        With<LayerCamera>,
    >,
) {
    for (e, parent, mut c, mut p, m, fog) in &mut layers {
        let Ok((cp, pp, mp, fp)) = main.get(parent.parent()) else {
            continue;
        };
        if c.is_active != cp.is_active {
            c.is_active = cp.is_active;
        }
        let key = |v: &Option<bevy::camera::Viewport>| v.as_ref().map(|v| (v.physical_position, v.physical_size));
        if key(&c.viewport) != key(&cp.viewport) {
            c.viewport = cp.viewport.clone();
        }
        if !same_projection(&p, pp) {
            *p = pp.clone();
        }
        // The three share the depth only with the same MSAA (`prepare_core_3d_depth_textures`).
        if let Some(mp) = mp.filter(|mp| m != Some(*mp)) {
            commands.entity(e).try_insert(*mp);
        }
        match (fog, fp) {
            (_, Some(f)) if !fog.is_some_and(|a| same_fog(a, f)) => {
                commands.entity(e).try_insert(f.clone());
            }
            (Some(_), None) => {
                commands.entity(e).try_remove::<DistanceFog>();
            }
            _ => {}
        }
    }
}

/// `FogFalloff` has no `PartialEq`: the game only uses the linear one (`time_bevy`).
fn same_fog(a: &DistanceFog, b: &DistanceFog) -> bool {
    a.color == b.color
        && match (&a.falloff, &b.falloff) {
            (FogFalloff::Linear { start: s1, end: e1 }, FogFalloff::Linear { start: s2, end: e2 }) => {
                s1 == s2 && e1 == e2
            }
            _ => false,
        }
}

fn same_projection(a: &Projection, b: &Projection) -> bool {
    match (a, b) {
        (Projection::Perspective(a), Projection::Perspective(b)) => {
            a.fov == b.fov && a.near == b.near && a.far == b.far && a.aspect_ratio == b.aspect_ratio
        }
        _ => false,
    }
}

/// Order of [`UiCamera`]: right after the 3D camera (0).
pub const UI_CAMERA_ORDER: isize = 1;

/// The render layer of [`UiCamera`], where nothing else lives.
pub const LAYER_ONLY_FROM_UI: usize = 31;

/// Marker: a sky band quad (`0..N_BANDS_OF_SKY`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkyBand(pub usize);

/// Marker: the single wheel quad of this drawing (the app may replace it with the 5 pieces of
/// `DrawObjectQuads`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderWheel;

/// Marker: the flat background quad of the sky (`BACKGROUND_SKY`, colour of `slot 28`).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkyBackground;

/// The sky's uniform scale around the eye (see [`draw_sky`]) and the `d` (in `u`) the mesh was last
/// built with.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct SkyScale {
    pub k: f32,
    pub d: i32,
}

/// The 4 corners of a sky piece for the given `d`, in game units on the world axes (Bevy uses the
/// same axes as the track world: `+y` up).
fn sky_piece_corners(band: Option<usize>, d: i32) -> Option<[[f32; 3]; 4]> {
    let (bands, background) = sky_faces(d);
    match band {
        Some(b) => bands.get(b).copied(),
        None => Some(background),
    }
}

/// The sky follows the camera (`DrawSky` `0x45a130`): the box stays on the world axes, centred on
/// the eye without rotating with it, and `d` = `0x6fd41c` is the eye height in `u` (`y` in `E` ×
/// 4096). When `d` changes the meshes are rebuilt.
pub fn sky_follows_camera(
    camera: Query<&Transform, (With<Camera3d>, Without<LayerCamera>, Without<SkyScale>)>,
    mut sky: Query<(
        &mut Transform,
        &mut SkyScale,
        &Mesh3d,
        Option<&SkyBand>,
    )>,
    meshes: Option<ResMut<Assets<Mesh>>>,
) {
    let Ok(cam) = camera.single() else {
        return;
    };
    let Some(mut meshes) = meshes else {
        return;
    };
    let d = (cam.translation.y * GAME_UNITS_PER_E).round() as i32;
    for (mut t, mut e, mesh, band) in &mut sky {
        *t = Transform::from_translation(cam.translation).with_scale(Vec3::splat(e.k));
        if e.d == d {
            continue;
        }
        let (Some(mut m), Some(corners)) =
            (meshes.get_mut(&mesh.0), sky_piece_corners(band.map(|b| b.0), d))
        else {
            continue;
        };
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, corners.to_vec());
        e.d = d;
    }
}

/// Game units (`u`) per world unit of the rewrite (`E`).
const GAME_UNITS_PER_E: f32 = 4096.0;

/// Creates the sky. Returns how many quads were created (bands with a resolved texture, plus the
/// background if the `Scene` has `sky`).
///
/// Reference frame (`DrawSky` `0x45a130`): the box of `lm24_engine::render::sky_faces` is on the
/// world axes, in game units; [`sky_follows_camera`] places it on the eye every frame and updates
/// `d`. The box has a uniform scale `k` around the eye, which is visually neutral.
#[allow(clippy::too_many_arguments)]
pub fn draw_sky(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    textures: &mut HashMap<usize, Handle<Image>>,
    tex: Option<&TexFile>,
    scene: &Scene,
    camera: Entity,
    radius: f32,
) -> usize {
    let _ = camera;
    let (bands, background) = sky_faces(0);
    // The box fits in `far` (radius*50): corner = hw*√3*k ≈ 35·radius with hw*k = 20·radius.
    let k = (radius * 20.0 / SKY_HW as f32).max(f32::EPSILON);
    // The game's world axes are Bevy's (the track needs no axis swap).
    let to_bevy = |c: [f32; 3]| c;
    let mut n = 0;
    let mut quads: Vec<(Mesh, Handle<StandardMaterial>, Option<usize>)> = Vec::new();
    for d in &scene.drawables {
        if d.phase != Phase::Sky {
            continue;
        }
        let Geometry::SkyBand { band } = &d.geometry else {
            continue;
        };
        let Some(corners) = bands.get(*band) else {
            continue;
        };
        let Some(index) = d.material.response.index() else {
            continue;
        };
        // `DrawSky` calls `SetWrap(0)` before the bands: `SetRenderState(TEXTUREADDRESS, CLAMP)`
        // (`d3ddll` `0x10003510`). The sky image has its own clamped sampler; `Repeat` would mix in
        // the opposite edge at the box seams.
        let image = textures
            .entry(index)
            .or_insert_with(|| {
                images.add(match tex {
                    Some(t) => texture_image(t, index),
                    None => magenta_image(),
                })
            })
            .clone();
        if let Some(mut i) = images.get_mut(&image) {
            if let ImageSampler::Descriptor(s) = &mut i.sampler {
                s.address_mode_u = ImageAddressMode::ClampToEdge;
                s.address_mode_v = ImageAddressMode::ClampToEdge;
                s.address_mode_w = ImageAddressMode::ClampToEdge;
            }
        }
        // The band vertices take the clear colour (`0x6fd95f/60/61`, `0x45a242`), which multiplies
        // the texture: this is what darkens the sky at night and in storms.
        let k = scene.clear.map_or([1.0; 3], |c| [c.r, c.g, c.b].map(|v| v as f32 / 255.0));
        let material = materials.add(StandardMaterial {
            base_color: raw_color::rgb(k[0], k[1], k[2]),
            base_color_texture: Some(image),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        // The UVs of `DrawSky` (`0x45a130`, `0x6c9cb4/cd4/cf4/d14`): v0..v3 = (0,0),(1,0),(1,1),
        // (0,1). v0/v1 are on the lower edge and `v = 0` is the first pixel row, which in
        // `sky2.dat` (a TGA with its origin at the bottom) is the bottom of the image.
        let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        quads.push((
            quad_mesh(corners.map(to_bevy), uv),
            material,
            Some(*band),
        ));
    }
    if let Some(c) = scene.sky {
        let material = materials.add(StandardMaterial {
            base_color: raw_color::rgb(c.r as f32 / 255.0, c.g as f32 / 255.0, c.b as f32 / 255.0),
            unlit: true,
            cull_mode: None,
            ..default()
        });
        quads.push((
            quad_mesh(background.map(to_bevy), [[0.0; 2]; 4]),
            material,
            None,
        ));
    }
    for (mesh, material, band) in quads {
        let mut e = commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material),
            Transform::from_scale(Vec3::splat(k)),
            Visibility::Inherited,
            SkyScale { k, d: 0 },
            // `DrawSky` runs before the grid and the light glow.
            bevy::camera::visibility::RenderLayers::layer(TRACK_LAYER),
        ));
        match band {
            Some(b) => e.insert(SkyBand(b)),
            None => e.insert(SkyBackground),
        };
        n += 1;
    }
    n
}

/// A 4-corner quad (order v0..v3) with UVs; the triangles are `(0,1,2)` and `(0,2,3)`.
fn quad_mesh(p: [[f32; 3]; 4], uv: [[f32; 2]; 4]) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.to_vec());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv.to_vec());
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// The triangles of a car face: `(0,1,2)` and, with 4 corners, `(0,2,3)`.
fn face_triangles(face: &CarFace) -> Vec<BodyTriangle> {
    let mut v = vec![face.triangle];
    v.extend(face.second);
    v
}

/// A track mesh (class 0 or 1) that moves to [`TrackColors`].
struct ByTable {
    entity: Entity,
    mesh: Handle<Mesh>,
    material: Handle<StandardMaterial>,
    cell: usize,
    indices: Vec<u16>,
}

/// `LM24_TRACK_COLOR_TABLE=0` leaves the track colour in the mesh, as before (for comparison).
fn with_the_table() -> bool {
    std::env::var("LM24_TRACK_COLOR_TABLE").ok().as_deref() != Some("0")
}

/// Moves the track meshes to [`TrackColors`]: the colour of each vertex goes into the table, the mesh
/// keeps the vertex's place, and the material becomes the [`TrackMaterial`] with the same
/// `StandardMaterial`. Without the table material (without rendering, or with
/// `LM24_TRACK_COLOR_TABLE=0`) the table still exists, but meshes and materials stay as they were and
/// the colours go to the meshes ([`TrackColors::in_mesh`]).
fn move_track_to_table(
    w: &mut bevy::prelude::World,
    list: Vec<ByTable>,
    mut darken: MaterialsThatDarken,
) {
    use bevy::mesh::VertexAttributeValues as V;
    if list.is_empty()
        || !w.contains_resource::<Assets<Mesh>>()
        || !w.contains_resource::<Assets<StandardMaterial>>()
    {
        w.insert_resource(darken);
        return;
    }
    let with_shader = with_the_table()
        && w.contains_resource::<Assets<TrackMaterial>>()
        && w.contains_resource::<Assets<bevy::render::storage::ShaderBuffer>>();
    let mut base: Vec<[f32; 4]> = Vec::new();
    let mut positions: Vec<[i32; 3]> = Vec::new();
    let mut places: Vec<Option<(u32, u32)>> = Vec::with_capacity(list.len());
    {
        let mut meshes = w.resource_mut::<Assets<Mesh>>();
        for p in &list {
            let Some(mut m) = meshes.get_mut(&p.mesh) else {
                places.push(None);
                continue;
            };
            let n = m.count_vertices();
            let start = base.len() as u32;
            match m.attribute(Mesh::ATTRIBUTE_COLOR) {
                Some(V::Float32x4(v)) if v.len() == n => base.extend_from_slice(v),
                _ => base.extend(std::iter::repeat_n([1.0; 4], n)),
            }
            match m.attribute(Mesh::ATTRIBUTE_POSITION) {
                Some(V::Float32x3(v)) if v.len() == n => {
                    positions.extend(v.iter().map(|p| p.map(|c| (c * 4096.0).round() as i32)));
                }
                _ => positions.extend(std::iter::repeat_n([0; 3], n)),
            }
            if with_shader {
                let mesh_places: Vec<[f32; 4]> =
                    (start..start + n as u32).map(track_colors::place_in_color).collect();
                m.insert_attribute(Mesh::ATTRIBUTE_COLOR, mesh_places);
            }
            places.push(Some((start, n as u32)));
        }
    }
    let buffer = if with_shader {
        w.resource_mut::<Assets<bevy::render::storage::ShaderBuffer>>()
            .add(track_colors::table_buffer(&base))
    } else {
        Handle::default()
    };
    let mut new: HashMap<AssetId<StandardMaterial>, Handle<TrackMaterial>> = HashMap::new();
    for (p, place) in list.iter().zip(&places) {
        let Some((start, count)) = *place else { continue };
        let color = CellColor {
            cell: p.cell,
            indices: p.indices.clone(),
            start,
            count,
        };
        if !with_shader {
            if let Ok(mut e) = w.get_entity_mut(p.entity) {
                e.insert(color);
            }
            continue;
        }
        let h = match new.get(&p.material.id()) {
            Some(h) => h.clone(),
            None => {
                let Some(m) = w.resource::<Assets<StandardMaterial>>().get(&p.material).cloned() else {
                    continue;
                };
                let h = w.resource_mut::<Assets<TrackMaterial>>().add(TrackMaterial {
                    base: m,
                    extension: track_colors::ColorTable { colors: buffer.clone() },
                });
                new.insert(p.material.id(), h.clone());
                h
            }
        };
        if let Ok(mut e) = w.get_entity_mut(p.entity) {
            e.remove::<MeshMaterial3d<StandardMaterial>>();
            e.insert((MeshMaterial3d(h), color));
        }
    }
    darken.track_table = darken.track.iter().filter_map(|m| new.get(&m.id()).cloned()).collect();
    darken.track.retain(|m| !new.contains_key(&m.id()));
    println!(
        "track colour table: {} vertices, {} meshes, {} materials{}",
        base.len(),
        places.iter().flatten().count(),
        new.len(),
        if with_shader { "" } else { " (the colours go to the meshes)" }
    );
    w.insert_resource(darken);
    w.insert_resource(TrackColors {
        buffer,
        ratio: vec![1.0; base.len()],
        base,
        positions,
        dirty: false,
        in_mesh: !with_shader,
    });
}

/// A group of faces with the same texture (one mesh).
#[derive(Default)]
struct Group {
    positions: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    normal: Vec<[f32; 3]>,
    /// Per-corner colour (RGBA), only in the groups that carry it (textured car faces). Empty = the
    /// material decides the colour.
    colors: Vec<[f32; 4]>,
    /// Index into table `+0xc0` of each vertex (`color_indices` on textured faces, `color_index` on
    /// smooth ones), used by the app to relight the body ([`BodyColor`]).
    color_indices: Vec<u16>,
    /// The model vertex (`+0x54`) of each mesh vertex ([`BodyVertices`]).
    model_vertices: Vec<u32>,
    /// World vector of a step of 1 in the model's `x` and `z` ([`BodyVertices`]).
    axes: Option<([f32; 3], [f32; 3])>,
    indices: Vec<u32>,
    count: usize,
}

/// The body colour of a car, to be relit every frame (the original's `SetupObjectRender` runs per
/// object and per frame). `indices` = the `+0xc0` table index of each mesh vertex.
#[derive(Component, Debug, Clone)]
pub struct BodyColor {
    pub car: usize,
    pub indices: Vec<u16>,
}

/// The model vertices of each body mesh, for damage deformation (`FUN_00479c30`, added in
/// `ProjectModelVertices` `0x458188` to the vertex `x` and `z`): the car, the model vertex of each
/// mesh vertex (in `ATTRIBUTE_POSITION` order) and the world vector of a step of 1 in the model's
/// `x` and `z`.
#[derive(Component, Debug, Clone)]
pub struct BodyVertices {
    pub car: usize,
    pub model: Vec<u32>,
    pub axis_x: [f32; 3],
    pub axis_z: [f32; 3],
}

impl Group {
    fn body_vertices(&self, car: usize) -> Option<BodyVertices> {
        let (axis_x, axis_z) = self.axes?;
        (self.model_vertices.len() == self.positions.len()).then(|| BodyVertices {
            car,
            model: self.model_vertices.clone(),
            axis_x,
            axis_z,
        })
    }
}

/// The colour of a table index, converted the way the mesh receives it (RGBA).
pub fn vertex_color(c: [u8; 3]) -> [f32; 4] {
    [
        srgb_to_linear(c[0]),
        srgb_to_linear(c[1]),
        srgb_to_linear(c[2]),
        1.0,
    ]
}

impl Group {
    fn push_face(
        &mut self,
        vertices: [[f32; 3]; 3],
        uv: [[f32; 2]; 3],
        colors: Option<[[u8; 3]; 3]>,
        color_indices: [u16; 3],
        from_model: [u16; 3],
    ) {
        let base = self.positions.len() as u32;
        self.color_indices.extend_from_slice(&color_indices);
        self.model_vertices.extend(from_model.map(u32::from));
        let n = normal(vertices);
        for v in 0..3 {
            self.positions.push(vertices[v]);
            self.uvs.push(uv[v]);
            self.normal.push(n);
            if let Some(c) = colors {
                let [r, g, b] = c[v];
                self.colors.push([
                    srgb_to_linear(r),
                    srgb_to_linear(g),
                    srgb_to_linear(b),
                    1.0,
                ]);
            }
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
        self.count += 1;
    }

    fn mesh(&self) -> Mesh {
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uvs.clone());
        // The attribute enables `VERTEX_COLORS` in Bevy's shader, which does `vertex colour ×
        // base_color × texture`, the same as Glide's `grColorCombine(5,1,0,1)`. It is only inserted
        // if every corner of the group has it.
        if !self.colors.is_empty() && self.colors.len() == self.positions.len() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.colors.clone());
        }
        mesh.insert_indices(Indices::U32(self.indices.clone()));
        mesh
    }
}

/// `LM24_TRACK_COLOR=0` turns off the per-vertex track colour (for comparison).
fn track_color() -> bool {
    std::env::var("LM24_TRACK_COLOR").ok().as_deref() != Some("0")
}

/// One 8-bit channel of the vertex colour, raw (`raw_color`): the original multiplies the two 8-bit
/// values (texture × vertex colour) and shows the result as is. With the gamma target the texture
/// samples the byte and the colour enters as byte/255, so the product matches, also when blending.
fn srgb_to_linear(v: u8) -> f32 {
    f32::from(v) / 255.0
}

/// The geometric normal of a triangle.
fn normal(v: [[f32; 3]; 3]) -> [f32; 3] {
    let a = Vec3::from(v[0]);
    let b = Vec3::from(v[1]);
    let c = Vec3::from(v[2]);
    let n = (b - a).cross(c - a);
    let n = if n.length_squared() > 1e-12 {
        n.normalize()
    } else {
        Vec3::Y
    };
    [n.x, n.y, n.z]
}

/// Transparency mode of colour-keyed car textures. Default: cutout (`Mask`), which is stable with
/// the camera angle, while blending sorts faces by depth and makes some pop. `LM24_CAR_MASK=0`
/// (opaque), `1` (cutout), `2` (blend).
fn car_alpha(key: bool) -> AlphaMode {
    match std::env::var("LM24_CAR_MASK").ok().as_deref() {
        Some("0") => AlphaMode::Opaque,
        Some("2") if key => AlphaMode::Blend,
        _ if key => AlphaMode::Mask(0.5),
        _ => AlphaMode::Opaque,
    }
}

/// Reads an environment variable as `f32`.
fn env_f32(name: &str) -> Option<f32> {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok())
}

/// `LM24_CAR_DEBUG=1`: paints each source of car faces with a flat colour.
fn debug_cars() -> bool {
    matches!(std::env::var("LM24_CAR_DEBUG").ok().as_deref(), Some("1"))
}

/// `LM24_CAR_ONLY=<textured|smooth|transparent>`: draws only that set of car faces. Unset = draws
/// everything.
fn only_from_car() -> Option<String> {
    match std::env::var("LM24_CAR_ONLY").ok()?.as_str() {
        "textured" | "smooth" | "transparent" => std::env::var("LM24_CAR_ONLY").ok(),
        _ => None,
    }
}

/// `LM24_CAR_LIT=1`: uses a lit car material (the default is flat).
pub fn car_lit() -> bool {
    matches!(std::env::var("LM24_CAR_LIT").ok().as_deref(), Some("1"))
}

/// Forces the palette of the body texture (`LM24_CAR_PALETTE=<1..99>`).
fn forced_palette() -> Option<u32> {
    std::env::var("LM24_CAR_PALETTE")
        .ok()
        .and_then(|v| v.trim().parse().ok())
}

/// `LM24_CAR_TEX0=skip`: does not draw the index 0 faces.
fn tex0_skip() -> bool {
    matches!(
        std::env::var("LM24_CAR_TEX0").ok().as_deref(),
        Some("skip") | Some("-1")
    )
}

/// Forces the texture of the index 0 faces (`LM24_CAR_TEX0=<0..98>`).
fn tex0_forced() -> Option<usize> {
    std::env::var("LM24_CAR_TEX0")
        .ok()
        .and_then(|v| v.trim().parse().ok())
}

/// `LM24_CAR_NO_DUP=1` skips duplicate faces. Off by default: both layers are legitimate (paint
/// and decals) and what separates them is the depth bias.
fn without_dup() -> bool {
    matches!(std::env::var("LM24_CAR_NO_DUP").ok().as_deref(), Some("1"))
}

/// The depth bias separating the two coplanar body layers: the paint (index 0) is pushed back so
/// the decals win the depth tie. Tuned with `LM24_CAR_DEPTH`.
fn car_depth() -> f32 {
    env_f32("LM24_CAR_DEPTH").unwrap_or(1.0)
}

/// Quantised key of a triangle, to detect duplicate geometry. Vertices are sorted, so winding is
/// ignored.
type Key = [(i64, i64, i64); 3];

fn tri_key(v: [[f32; 3]; 3]) -> Key {
    let mut c: Vec<(i64, i64, i64)> = v
        .iter()
        .map(|q| {
            (
                (q[0] as f64 * 4096.0).round() as i64,
                (q[1] as f64 * 4096.0).round() as i64,
                (q[2] as f64 * 4096.0).round() as i64,
            )
        })
        .collect();
    c.sort();
    [c[0], c[1], c[2]]
}

/// Does the triangle's winding (`(v1-v0)x(v2-v0)`, in model space) point **against** the face's
/// stored normal? (The `CullModelGroups` normal.)
fn opposite_winding(p: [[f32; 3]; 3], normal: [f32; 3]) -> bool {
    let a = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
    let b = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    n[0] * normal[0] + n[1] * normal[1] + n[2] * normal[2] < 0.0
}

/// The texture index of an answer: `Some` when resolved, `None` when dark or not proven. Only
/// [`Response::Failed`] counts as an error.
fn index_or_error(r: Response, summary: &mut Summary) -> Option<usize> {
    match r {
        Response::Resolved { index } => Some(index),
        Response::Failed => {
            summary.without_response += 1;
            None
        }
        _ => None,
    }
}

/// Back-face culling of the car. `LM24_CAR_CULL=0` turns it off.
///
/// The side is `Front`, not `Back`: `BODY` triangles are clockwise (the original's Direct3D
/// convention) and Bevy's front is counter-clockwise, so its "front" side must be culled to hide
/// the inside of the car.
fn car_cull() -> Option<Face> {
    match std::env::var("LM24_CAR_CULL").ok().as_deref() {
        Some("0") => None,
        _ => Some(Face::Front),
    }
}

/// A textured car material, flat like the original (Glide draws the car with texture and colour,
/// without lighting). `LM24_CAR_LIT=1` uses the lit one. Faces with bit `+0xd & 0x80` in the
/// material group are always drawn (`CullModelGroups`), hence `cull_mode: None`.
fn with_cull(mut m: StandardMaterial, without_cull: bool) -> StandardMaterial {
    if without_cull {
        m.cull_mode = None;
    }
    m
}

fn textured_material(image: Handle<Image>, alpha_mode: AlphaMode, bias: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: Some(image),
        unlit: !car_lit(),
        perceptual_roughness: 0.6,
        metallic: 0.2,
        cull_mode: car_cull(),
        depth_bias: bias,
        alpha_mode,
        ..default()
    }
}

/// `LM24_CAR_TEX0_PALETTE=1`: texture 0 faces use `CarGroup99` with the car palette (debugging).
fn tex0_with_palette() -> bool {
    matches!(
        std::env::var("LM24_CAR_TEX0_PALETTE").ok().as_deref(),
        Some("1")
    )
}

/// Material of a smooth car group: `DrawPrim` without texture, unlit, with the per-vertex colour of
/// table `+0xc0`. The table is black by default (allocated as zeros).
fn smooth_material(color: [u8; 3]) -> StandardMaterial {
    StandardMaterial {
        base_color: raw_color::rgb(
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
        ),
        unlit: true,
        cull_mode: car_cull(),
        ..default()
    }
}

/// Material of a transparent car group (`SetAlpha(1, 0x80)` + `DrawPrim`): flat colour with a fixed
/// alpha, blended.
fn alpha_material(color: [u8; 3], alpha: u8) -> StandardMaterial {
    StandardMaterial {
        base_color: raw_color::rgba(
            color[0] as f32 / 255.0,
            color[1] as f32 / 255.0,
            color[2] as f32 / 255.0,
            alpha as f32 / 255.0,
        ),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        ..default()
    }
}

/// Colour of the wheel sprite per side (`object+0x130..0x132`): `(65,65,65)` on one side and
/// `(181,181,181)` on the other (wheels 0/2 vs 1/3). `Left` is wheels 0/2 (front left, rear left).
fn wheel_color(side: Side) -> [u8; 3] {
    match side {
        Side::Left => [65, 65, 65],
        Side::Right => [181, 181, 181],
    }
}

/// The wheel with the car's livery texture (`image`): the original passes the sprite texture as an
/// argument to `g_dwGfxDrawClipPrimT` (passes 1 and 4 of `DrawObjectQuads`), and its id is in the
/// wheel part payload at `+0x40` = `99 − n`. The per-side colour (65/181, `FUN_0045f850`) modulates
/// it.
pub fn wheel_material_with_texture(
    image: Option<Handle<Image>>,
    side: Side,
    lit: bool,
    crop: bool,
) -> StandardMaterial {
    let c = wheel_color(side);
    StandardMaterial {
        base_color_texture: image,
        base_color: raw_color::rgb(
            c[0] as f32 / 255.0,
            c[1] as f32 / 255.0,
            c[2] as f32 / 255.0,
        ),
        unlit: !lit,
        double_sided: true,
        cull_mode: None,
        alpha_mode: wheel_alpha(crop),
        ..default()
    }
}

/// Alpha mode of the wheel quad: with a colour key it is cut out (`Mask`) like the body.
fn wheel_alpha(crop: bool) -> AlphaMode {
    if crop {
        AlphaMode::Mask(0.5)
    } else {
        AlphaMode::Opaque
    }
}

/// The local quad of a panel: on the XY plane (front `+Z`), base at the origin, `x ∈ [-w, w]` (the
/// file width is the half width) and `y ∈ [0, h]`.
fn panel_mesh(width: f32, height: f32, uv: [f32; 4]) -> Mesh {
    let w = width.max(1e-4);
    let h = height.max(0.0);
    let [u0, v0, u1, v1] = uv;
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![[w, 0.0, 0.0], [-w, 0.0, 0.0], [-w, h, 0.0], [w, h, 0.0]],
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; 4]);
    mesh.insert_attribute(
        Mesh::ATTRIBUTE_UV_0,
        vec![[u1, v1], [u0, v1], [u0, v0], [u1, v0]],
    );
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// A key for the material cache (tells transparency modes apart, including the alpha).
fn mode_key(m: &Mode) -> u32 {
    match m {
        Mode::Opaque => 0,
        Mode::Crop => 1,
        Mode::FixedAlpha(a) => 0x100 | *a as u32,
        Mode::Mix => 2,
        Mode::Smooth => 4,
    }
}

/// A panel material: the texture plus its transparency, which has two sources: the mode and the
/// texture's colour key from the `.tex`. Trees and signs are keyed → `Mask`.
fn panel_material(image: Handle<Image>, mode: &Mode) -> StandardMaterial {
    let (alpha_mode, base_color) = match mode {
        Mode::Opaque => (AlphaMode::Opaque, Color::WHITE),
        Mode::Crop => (AlphaMode::Mask(0.5), Color::WHITE),
        Mode::FixedAlpha(a) => (
            AlphaMode::Blend,
            raw_color::rgba(1.0, 1.0, 1.0, *a as f32 / 255.0),
        ),
        // `SetAlpha(2, 0xff)` (`0x457810`, `0x44fa50`): adds the texture to the background.
        Mode::Mix => (AlphaMode::Add, Color::WHITE),
        // Panels are never a smooth car group; this only completes the `match`.
        Mode::Smooth => (AlphaMode::Opaque, Color::BLACK),
    };
    StandardMaterial {
        base_color_texture: Some(image),
        base_color,
        unlit: true,
        cull_mode: None,
        alpha_mode,
        // The alpha bucket is drawn after the whole track and its second pass.
        depth_bias: if alpha_mode == AlphaMode::Add {
            SUM_ORDER
        } else {
            0.0
        },
        ..default()
    }
}

/// `depth_bias` of the additive lights: in Bevy's transparency sorting (distance + bias, in E) it
/// puts them after the track's second pass, which would cover them. In z it is 100 ulp (~1e-5).
pub const SUM_ORDER: f32 = 100.0;

/// Decodes a texture of a track `.tex` into a Bevy `Image`.
fn texture_image(tex: &TexFile, index: usize) -> Image {
    let Some(t) = tex.textures.get(index) else {
        return magenta_image();
    };
    let Some(rgba) = tex.decode_base_rgba8(t) else {
        return magenta_image();
    };
    image_of(rgba, t.width, t.height)
}

/// Decodes a texture of a car `.tex` into a Bevy `Image`.
///
/// `palette` (1-based) overrides the record's palette, which the body needs: the record palette of
/// index 0 (99) is empty in the file and the right one is the car's. `LM24_CAR_PALETTE=<n>` forces
/// it.
pub fn car_image(
    tex: &lm24_data::tex_cars::CarTexFile,
    index: usize,
    palette: Option<u32>,
) -> Image {
    let Some(t) = tex.textures.get(index) else {
        return magenta_image();
    };
    let palette = forced_palette().or(palette);
    if let Some(p) = palette {
        if p != t.palette_index {
            let mut t2 = t.clone();
            t2.palette_index = p;
            return match tex.decode_base_rgba8(&t2) {
                Some(rgba) => image_of(rgba, t2.width, t2.height),
                None => magenta_image(),
            };
        }
    }
    let Some(rgba) = tex.decode_base_rgba8(t) else {
        return magenta_image();
    };
    image_of(rgba, t.width, t.height)
}

/// The car number from its name (`LMCAR01` → 1), which is also its palette.
fn car_number(name: &str) -> Option<u32> {
    let d: String = name.chars().filter(|c| c.is_ascii_digit()).collect();
    d.parse().ok().filter(|n| *n >= 1 && *n <= 99)
}

/// A Bevy `Image` with a `Repeat` sampler: track UVs go beyond `1.0` and the default sampler
/// clamps.
fn image_of(rgba: Vec<u8>, width: u32, height: u32) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        raw_color::FORMAT,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

/// A magenta image: marks an index that did not resolve (a bug on our side, never game data).
fn magenta_image() -> Image {
    let rgba = vec![255u8, 0, 255, 255];
    Image::new(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        raw_color::FORMAT,
        RenderAssetUsages::default(),
    )
}

/// Centre and "radius" (half diagonal) of the world box, for framing the camera.
fn box_(world: &World) -> (Vec3, f32) {
    let Some((min, max)) = world.track.world_box() else {
        return (Vec3::ZERO, 1.0);
    };
    let min = Vec3::from(min);
    let max = Vec3::from(max);
    let center = (min + max) * 0.5;
    let radius = ((max - min).length() * 0.5).max(0.001);
    (center, radius)
}

// Re-exports the essentials so users of this crate need not depend on `lm24-data`/`lm24-engine`
// just for type names.
pub use lm24_engine::render::Scene as EngineScene;
pub use lm24_engine::world::World as EngineWorld;

// Keeps `Texture` in the public documentation.
const _: fn() = || {
    let _f: fn(&TexFile, &Texture) -> Option<Vec<u8>> = |t, x| t.decode_base_rgba8(x);
};

#[cfg(test)]
mod tests_4_corners {
    use super::*;
    use lm24_engine::car::{MaterialClass, TextureResolution};

    fn tri(x: f32) -> BodyTriangle {
        BodyTriangle {
            positions: [[x, 0.0, 0.0], [x, 1.0, 0.0], [x, 1.0, 1.0]],
            normal: [1.0, 0.0, 0.0],
            distance: 0.0,
            uvs: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
            color_index: 0,
            color_indices: [0; 3],
            index: 0,
            code: 0,
            without_cull: false,
            colors: [[0; 3]; 3],
            vertices: [0, 1, 2],
        }
    }

    fn face(second: Option<BodyTriangle>) -> CarFace {
        CarFace {
            triangle: tri(0.0),
            second,
            texture: TextureResolution::Invalid { index: 0 },
            without_cull: false,
            code: 0,
            class: MaterialClass::Textured,
            colors: [[0; 3]; 3],
        }
    }

    #[test]
    fn triangle_and_quad_give_nine_vertices_with_aligned_attributes() {
        let faces = [face(None), face(Some(tri(2.0)))];
        let mut g = Group::default();
        for f in &faces {
            for t in face_triangles(f) {
                g.push_face(t.positions, t.uvs, Some(t.colors), t.color_indices, t.vertices);
            }
        }
        assert_eq!(g.positions.len(), 9);
        assert_eq!(g.uvs.len(), 9);
        assert_eq!(g.colors.len(), 9);
        assert_eq!(g.normal.len(), 9);
        assert_eq!(g.indices.len(), 9);
        assert_eq!(g.count, 3);
        let m = g.mesh();
        assert_eq!(m.count_vertices(), 9);
        assert!(m.attribute(Mesh::ATTRIBUTE_UV_0).is_some());
        assert!(m.attribute(Mesh::ATTRIBUTE_COLOR).is_some());
    }

    #[test]
    fn dedup_key_sees_second_triangle() {
        let f = face(Some(tri(2.0)));
        let keys: Vec<_> = face_triangles(&f)
            .iter()
            .map(|t| tri_key(t.positions))
            .collect();
        assert_eq!(keys.len(), 2);
        assert_ne!(keys[0], keys[1]);
    }
}

#[cfg(test)]
mod sky_tests {
    use super::*;
    use bevy::ecs::world::CommandQueue;
    use lm24_engine::render::{
        Drawable, TextureSource, IdRule, ResolvedTexture, SKY_N_BANDS,
    };

    fn band(b: usize) -> Drawable {
        Drawable {
            phase: Phase::Sky,
            pass: Pass::Base,
            geometry: Geometry::SkyBand { band: b },
            material: ResolvedTexture {
                response: Response::Resolved { index: b },
                ..ResolvedTexture::failed(TextureSource::Track, IdRule::Name)
            },
            second_texture: None,
            mode: Mode::Opaque,
            billboard: false,
            color: [255; 3],
            transform: None,
        }
    }

    /// The layer cameras copy the main camera's viewport, activity, projection, MSAA and fog.
    #[test]
    fn layer_cameras_copy_the_main_one() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, layer_cameras_follow_main);
        let vp = bevy::camera::Viewport {
            physical_position: UVec2::new(6, 5),
            physical_size: UVec2::new(625, 470),
            ..default()
        };
        let main = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Camera { viewport: Some(vp.clone()), is_active: false, ..default() },
                Projection::Perspective(PerspectiveProjection { fov: 0.7, ..default() }),
                Msaa::Off,
                DistanceFog {
                    color: Color::BLACK,
                    falloff: FogFalloff::Linear { start: 0.0, end: 9.0 },
                    ..default()
                },
            ))
            .id();
        let layer = app
            .world_mut()
            .spawn((LayerCamera, ChildOf(main), Camera3d::default(), Camera::default()))
            .id();
        app.update();
        let w = app.world_mut();
        let c = w.get::<Camera>(layer).unwrap();
        assert!(!c.is_active);
        assert_eq!(c.viewport.as_ref().map(|v| v.physical_size), Some(vp.physical_size));
        assert!(matches!(w.get::<Projection>(layer), Some(Projection::Perspective(p)) if p.fov == 0.7));
        assert_eq!(w.get::<Msaa>(layer), Some(&Msaa::Off));
        assert!(matches!(
            w.get::<DistanceFog>(layer).map(|f| &f.falloff),
            Some(FogFalloff::Linear { end, .. }) if *end == 9.0
        ));
        // Without fog on the main camera, it also leaves the layer.
        w.entity_mut(main).remove::<DistanceFog>();
        app.update();
        assert!(app.world().get::<DistanceFog>(layer).is_none());
        // The main camera filter does not catch the layer.
        let w = app.world_mut();
        assert_eq!(w.query_filtered::<Entity, MainCamera>().iter(w).collect::<Vec<_>>(), [main]);
    }

    /// A windowless Bevy `App`: 5 bands (plus the background when there is `sky`) that follow the
    /// camera on the world axes, with `d` = its height in `u`.
    #[test]
    fn app_without_window_creates_sky_5_bands_that_follow_camera() {
        let scene = Scene {
            sky: Some(lm24_data::colour::Rgb {
                r: 10,
                g: 20,
                b: 30,
            }),
            clear: None,
            fog: None,
            darkness: 0,
            drawables: (0..SKY_N_BANDS).map(band).collect(),
            cell_colors: Vec::new(),
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let cam = app.world_mut().spawn(Camera3d::default()).id();
        let (mut meshes, mut mats, mut imgs) = (
            Assets::<Mesh>::default(),
            Assets::<StandardMaterial>::default(),
            Assets::<Image>::default(),
        );
        let mut q = CommandQueue::default();
        let n = {
            let mut c = Commands::new(&mut q, app.world());
            draw_sky(
                &mut c,
                &mut meshes,
                &mut mats,
                &mut imgs,
                &mut HashMap::new(),
                None,
                &scene,
                cam,
                1000.0,
            )
        };
        q.apply(app.world_mut());
        assert_eq!(n, SKY_N_BANDS + 1);
        let w = app.world_mut();
        assert_eq!(w.query::<&SkyBand>().iter(w).count(), 5);
        assert_eq!(w.query::<&SkyBackground>().iter(w).count(), 1);
        // Not children of the camera (the box does not rotate with it).
        assert_eq!(w.get::<Children>(cam).map(|c| c.len()).unwrap_or(0), 0);
        // The UVs of the 5 bands are those of `DrawSky` (`0x6c9cb4..0x6c9d18`):
        // (0,0),(1,0),(1,1),(0,1).
        let drawsky_uv = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let with_uv = meshes
            .iter()
            .filter(|(_, m)| {
                matches!(
                    m.attribute(Mesh::ATTRIBUTE_UV_0),
                    Some(bevy::mesh::VertexAttributeValues::Float32x2(uv)) if uv[..] == drawsky_uv[..]
                )
            })
            .count();
        assert_eq!(with_uv, SKY_N_BANDS);

        // The camera at a height of 1578 u (`track02`), facing any direction.
        let eye = Vec3::new(-71.5, 1578.0 / 4096.0, -0.6);
        *w.get_mut::<Transform>(cam).unwrap() =
            Transform::from_translation(eye).looking_at(Vec3::new(0.0, 0.0, 30.0), Vec3::Y);
        w.insert_resource(meshes);
        app.add_systems(Update, sky_follows_camera);
        app.update();
        let w = app.world_mut();
        let mut q = w.query::<(&Transform, &SkyScale, &Mesh3d, Has<SkyBackground>)>();
        let pieces: Vec<_> = q
            .iter(w)
            .map(|(t, e, m, f)| (*t, *e, m.0.clone(), f))
            .collect();
        let meshes = w.resource::<Assets<Mesh>>();
        for (t, e, m, background) in pieces {
            assert_eq!(t.translation, eye);
            assert_eq!(t.rotation, Quat::IDENTITY, "the sky does not rotate with the camera");
            assert_eq!(e.d, 1578);
            if background {
                let Some(bevy::mesh::VertexAttributeValues::Float32x3(p)) =
                    meshes.get(&m).unwrap().attribute(Mesh::ATTRIBUTE_POSITION)
                else {
                    panic!("no positions");
                };
                for c in p {
                    let y = if c[2] > 0.0 { -1578.0 } else { 0.0 };
                    assert_eq!(c[1], y, "{c:?}");
                }
            }
        }
    }
}

#[cfg(test)]
mod wheel_tests {
    use super::*;

    /// `SetAlpha(2, 0xff)`: the lamp halo (`NLITE1`, mode 2) is added to the background.
    #[test]
    fn track_sum_mode_2_if_to_background() {
        let m = panel_material(Handle::default(), &Mode::Mix);
        assert_eq!((m.alpha_mode, m.depth_bias), (AlphaMode::Add, SUM_ORDER));
        let m = panel_material(Handle::default(), &Mode::FixedAlpha(0x80));
        assert_eq!((m.alpha_mode, m.depth_bias), (AlphaMode::Blend, 0.0));
    }

    /// A colour-keyed wheel cuts out its corners; without a colour key it is opaque.
    #[test]
    fn wheel_with_color_key_crops_corners() {
        let m = wheel_material_with_texture(None, Side::Left, false, true);
        assert_eq!(m.alpha_mode, AlphaMode::Mask(0.5));
        let m = wheel_material_with_texture(None, Side::Right, false, false);
        assert_eq!(m.alpha_mode, AlphaMode::Opaque);
    }

    /// The wheel texture of LMCAR02 (97) has a colour key, so it is cut out.
    #[test]
    fn lmcar02_wheel_texture_has_color_key() {
        let root = std::path::Path::new(r"C:\Infogrames Games\Le Mans 24 Hours");
        let Ok(c) = lm24_engine::car::Car::from_install(root, "LMCAR02") else {
            return;
        };
        let Ok(tex) = lm24_data::tex_cars::CarTexFile::open(root.join(r"Data\lmcars\lmcars.tex"))
        else {
            return;
        };
        for r in &c.wheels {
            assert_eq!(
                lm24_engine::car::transparency_mode(&tex, r.sprite.texture as usize),
                lm24_engine::car::TransparencyMode::Crop
            );
        }
    }
}
