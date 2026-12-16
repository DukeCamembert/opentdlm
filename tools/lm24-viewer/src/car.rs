//! Car drawing of `lm24-viewer`: the tool's own path, separate from the game's renderer
//! (`lm24-render-bevy`).
//!
//! The viewer must be able to show a complete car whatever the game renderer does, with the 4 LOD
//! strips, a wireframe and the face normals. Reading comes from `lm24_engine::car`; the scene → GPU
//! step is done here.
//!
//! Faces have 3 or 4 corners. The original draws the whole face as a triangle fan (`DrawPrim` type
//! 6), so a 4-corner face gives 2 triangles.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};

use lm24_data::lmcars_body::{BodyMesh, BodyTriangle, FIXED_ONE};
use lm24_data::tex_cars::CarTexFile;
use lm24_engine::car::{
    scene_light, Car, MaterialClass, MatrixQ12, TextureResolution, WheelSprite,
};

/// How many LOD strips a car has.
pub const N_STRIPS: usize = 4;

/// Name of each strip. 0 is the finest (drawn when the car is close) and 3 the coarsest.
pub const STRIP_NAMES: [&str; N_STRIPS] = ["0 (fine)", "1", "2", "3 (wedge)"];

/// Colour of each strip in "colour per strip" mode.
pub const STRIP_COLORS: [Color; N_STRIPS] = [
    Color::srgb(0.85, 0.85, 0.88),
    Color::srgb(0.90, 0.28, 0.22),
    Color::srgb(0.25, 0.80, 0.32),
    Color::srgb(0.25, 0.45, 1.00),
];

/// The identity matrix in Q12: the car stands at the origin, without any world rotation. The
/// viewer's equivalent of [`Car::car_matrix`].
pub const IDENTITY_Q12: MatrixQ12 = [[4096, 0, 0], [0, 4096, 0], [0, 0, 4096]];

/// Drawing state of the car: which strips are on and which inspection mode is active.
///
/// A Bevy resource, written by the keys and read by the panel and the systems.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct CarView {
    /// One entry per strip (`true` = drawn). By default only 0; the others are toggled with
    /// `7`/`8`/`9`.
    pub strips: [bool; N_STRIPS],
    /// `true` = each strip in its own colour ([`STRIP_COLORS`]); `false` = the real textures of
    /// `lmcars.tex`. Toggled with `G`.
    pub color_per_strip: bool,
    /// `true` = edges only. Toggled with `X`.
    pub wireframe: bool,
    /// `true` = a short line out of each face along its normal. Toggled with `B`.
    pub normal: bool,
}

impl Default for CarView {
    fn default() -> Self {
        Self {
            strips: [true, false, false, false],
            color_per_strip: false,
            wireframe: false,
            normal: false,
        }
    }
}

impl CarView {
    /// Indices of the enabled strips, in order.
    pub fn strips_on(&self) -> Vec<u8> {
        (0..N_STRIPS)
            .filter(|i| self.strips[*i])
            .map(|i| i as u8)
            .collect()
    }

    /// Toggles strip `i` (does nothing when out of range).
    pub fn alternate_strip(&mut self, i: usize) {
        if let Some(f) = self.strips.get_mut(i) {
            *f = !*f;
        }
    }

    /// Turns all strips on or off.
    pub fn set_all(&mut self, turn_on: bool) {
        self.strips = [turn_on; N_STRIPS];
    }

    /// The panel line: enabled strips and drawing mode.
    pub fn state_line(&self) -> String {
        let strips = (0..N_STRIPS)
            .map(|i| {
                format!(
                    "{}:{}",
                    STRIP_NAMES[i],
                    if self.strips[i] { "ON" } else { "off" }
                )
            })
            .collect::<Vec<_>>()
            .join("  ");
        format!(
            "  strips: {strips}   {}   {}{}",
            if self.color_per_strip {
                "colour per strip [G = textures]"
            } else {
                "textures [G = colour per strip]"
            },
            if self.wireframe { "WIREFRAME " } else { "" },
            if self.normal { "NORMALS" } else { "" },
        )
    }
}

/// A group of triangles of one strip with the same material class and texture: one mesh and one
/// material.
pub struct StripGroup {
    /// The LOD strip (`0..N_STRIPS`).
    pub strip: u8,
    /// Material class of the group (textured / transparent / smooth).
    pub class: MaterialClass,
    /// Index into `lmcars.tex` (`None` = smooth group, no texture).
    pub texture: Option<usize>,
    /// The faces are `without_cull` (bit `0x80` of the face), which the original always draws. This
    /// group is opaque: some of these faces fall on the livery's colour key and would show as holes
    /// in `LMCAR01/02`.
    pub without_cull: bool,
    /// Positions (3 per triangle).
    pub positions: Vec<[f32; 3]>,
    /// Normal of each triangle (the face plane).
    pub normal: Vec<[f32; 3]>,
    /// UVs (one per corner).
    pub uvs: Vec<[f32; 2]>,
    /// Colour per corner (the rebuilt table `+0xc0`), linear.
    pub colors: Vec<[f32; 4]>,
    /// How many faces the group has (a 4-corner face counts once).
    pub faces: u32,
    /// How many triangles the group has (1 per 3-corner face, 2 per 4-corner face).
    pub triangles: u32,
}

/// A body face with 3 or 4 corners, as stored in the file.
///
/// `lm24_data::lmcars_body::BodyMesh::triangles` returns only 3 corners per face; the original
/// draws the whole face as a triangle fan. Without the fourth corner there are holes.
pub struct ViewFace {
    /// First triangle of the face (corners `0,1,2`).
    pub first: BodyTriangle,
    /// Second triangle (corners `0,2,3`) when the face has 4 corners.
    pub second: Option<BodyTriangle>,
    /// How the face resolves its texture.
    pub texture: TextureResolution,
    /// Bit `0x80` of `+0xd` (no culling).
    pub without_cull: bool,
    /// Material class (how the original draws it).
    pub class: MaterialClass,
}

/// A body face reduced to what the inspection modes need.
pub struct TriFace {
    pub strip: u8,
    /// The face corners (3 or 4; missing ones are zero).
    pub pos: [[f32; 3]; 4],
    /// How many corners are filled (`3` or `4`).
    pub n: u8,
    pub normal: [f32; 3],
    /// Whether the face has bit `0x80` of `+0x0d` (no culling, always drawn).
    pub without_cull: bool,
}

/// The car as assembled by the tool: groups per strip, the box and the raw faces for inspection.
#[derive(Resource)]
pub struct StripMesh {
    /// Car name (the `LMCARnn` section).
    pub name: String,
    /// Groups by strip and texture, in a stable order.
    pub groups: Vec<StripGroup>,
    /// Mesh box (`min`, `max`) in world units.
    pub min: Vec3,
    pub max: Vec3,
    /// Radius (half diagonal of the box); sets the length of the normal lines.
    pub radius: f32,
    /// How many faces each strip has.
    pub faces_per_strip: [usize; N_STRIPS],
    /// All the faces of the 4 strips (for the wireframe and the normals).
    pub triangles: Vec<TriFace>,
}

/// Order of the class for the group key ([`MaterialClass`] is not `Ord`).
fn class_order(c: MaterialClass) -> u8 {
    match c {
        MaterialClass::Textured => 0,
        MaterialClass::Transparent => 1,
        MaterialClass::Smooth => 2,
    }
}

impl StripMesh {
    /// Face count of each strip, in the panel's short format: `0=474  1=328  2=163  3=53`.
    pub fn strip_summary(&self) -> String {
        (0..N_STRIPS)
            .map(|i| format!("{i}={}", self.faces_per_strip[i]))
            .collect::<Vec<_>>()
            .join("  ")
    }

    /// Classes of a strip: `(smooth, textured, transparent)`.
    ///
    /// The class comes from the face code (`+0x0d & 0x1f` → `DAT_004a7900`), not from the material
    /// record.
    pub fn strip_classes(&self, i: usize) -> (u32, u32, u32) {
        let (mut smooth, mut tex, mut trp) = (0, 0, 0);
        for g in self.groups.iter().filter(|g| g.strip as usize == i) {
            match g.class {
                MaterialClass::Smooth => smooth += g.faces,
                MaterialClass::Textured => tex += g.faces,
                MaterialClass::Transparent => trp += g.faces,
            }
        }
        (smooth, tex, trp)
    }

    /// How many faces of strip `i` have the no-cull bit (`+0x0d & 0x80`).
    pub fn without_strip_cull(&self, i: usize) -> usize {
        self.triangles
            .iter()
            .filter(|t| t.strip as usize == i && t.without_cull)
            .count()
    }
}

/// Which side the wheel part's name says it is on: `+1` (left, `L`) or `−1` (right, `R`), from the
/// second character of `FLWHEEL`/`BRWHEEL`/…
///
/// This is only the name. Drawing uses the position, because in `LMCAR10`/`11`/`12` the two
/// disagree.
pub fn name_side(name: &str) -> Option<i32> {
    let b = name.as_bytes();
    if b.len() < 2 || !matches!(b[0], b'F' | b'B' | b'f' | b'b') {
        return None;
    }
    match b[1] {
        b'L' | b'l' => Some(1),
        b'R' | b'r' => Some(-1),
        _ => None,
    }
}

/// The wheels whose name disagrees with their position: all 4 in `LMCAR10`, `LMCAR11` and
/// `LMCAR12`, none in the other 46 cars. Only a panel warning; drawing uses the position.
pub fn wheels_with_name_to_opposite(car: &Car) -> Vec<String> {
    car
        .wheels
        .iter()
        .filter(|r| name_side(&r.name).is_some_and(|s| s != r.side.sign()))
        .map(|r| r.name.clone())
        .collect()
}

/// Material records that no face uses. Most cars have one, `LMCAR72` has two (15 and 69).
pub fn records_without_face(car: &Car) -> Vec<usize> {
    let n = car.materials.len();
    let mut used = vec![false; n];
    for f in &car.mesh.faces {
        let i = f.index();
        if i >= 0 && (i as usize) < n {
            used[i as usize] = true;
        }
    }
    (0..n).filter(|i| !used[*i]).collect()
}

/// An sRGB `u8` colour → the linear `[f32;4]` that Bevy's `ATTRIBUTE_COLOR` expects.
pub fn linear_color(c: [u8; 3]) -> [f32; 4] {
    let l = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
    [l.red, l.green, l.blue, 1.0]
}

/// The body faces with 3 or 4 corners, in the same order and with the same rejections as
/// `lm24_data::lmcars_body::BodyMesh::triangles`.
///
/// The count must match the engine's: [`Car::lod_strip`] gives ranges over that list.
pub fn car_faces(car: &Car) -> Vec<ViewFace> {
    let m: &BodyMesh = &car.mesh;
    let mut out = Vec::with_capacity(m.faces.len());
    for (i, f) in m.faces.iter().enumerate() {
        if f.first < 0 {
            continue;
        }
        let first = f.first as usize;
        // The corner count comes from the next face's `first` (the last one runs to the end of the
        // list).
        let end = m
            .faces
            .get(i + 1)
            .map(|g| g.first)
            .filter(|g| *g >= 0)
            .map(|g| g as usize)
            .filter(|g| *g > first)
            .unwrap_or(m.face_vertices.len())
            .min(m.face_vertices.len());
        let n = (end - first).clamp(3, 4);
        let Some(fv) = m.face_vertices.get(first..first + n) else {
            continue;
        };
        // The first 3 corners must be valid; if the fourth is not, the face stays a triangle.
        let mut corners = Vec::with_capacity(n);
        let mut ok = true;
        for v in fv {
            match m.vertex_f32(v.position()) {
                Some(p) => corners.push((
                    p,
                    [v.uv[0], v.uv[1]],
                    v.color_index(),
                    m.color(v.color_index()),
                    v.position() as u16,
                )),
                None => {
                    if corners.len() < 3 {
                        ok = false;
                    }
                    break;
                }
            }
        }
        if !ok || corners.len() < 3 {
            continue;
        }
        let corner = |k: usize| corners[k];
        let tri = |a: usize, b: usize, c: usize| BodyTriangle {
            positions: [corner(a).0, corner(b).0, corner(c).0],
            normal: f.normal(),
            distance: f.plane[3] as f32 / FIXED_ONE as f32,
            uvs: [corner(a).1, corner(b).1, corner(c).1],
            color_index: corner(a).2,
            color_indices: [corner(a).2, corner(b).2, corner(c).2],
            index: f.index(),
            code: f.code(),
            without_cull: f.without_cull(),
            colors: [corner(a).3, corner(b).3, corner(c).3],
            vertices: [corner(a).4, corner(b).4, corner(c).4],
        };
        out.push(ViewFace {
            first: tri(0, 1, 2),
            // A 4-corner face is the fan the original draws: `(0,1,2)` + `(0,2,3)`.
            second: (corners.len() == 4).then(|| tri(0, 2, 3)),
            texture: car.texture(f.index()),
            without_cull: f.without_cull(),
            class: MaterialClass::from_code(f.code()),
        });
    }
    out
}

/// Groups the faces of a strip by (class, texture) and returns the groups with their geometry and
/// per-vertex colour.
///
/// Pure function: takes the faces and the colour table (`color_table`, indexed by each corner's
/// colour index).
pub fn group(strip: u8, faces: &[ViewFace], table: &[[u8; 3]]) -> Vec<StripGroup> {
    let mut map: std::collections::BTreeMap<(u8, i32, bool), StripGroup> =
        std::collections::BTreeMap::new();
    for f in faces {
        let t = &f.first;
        // Smooth groups are drawn without a texture (`DrawPrim`), even if the face's `+0x10`
        // resolves a material; hence the key `-1`.
        let tex = if f.class == MaterialClass::Smooth {
            -1
        } else {
            f.texture.index_in_tex().map(|i| i as i32).unwrap_or(-1)
        };
        // `without_cull` is part of the key: those faces use an opaque material.
        let key = (class_order(f.class), tex, f.without_cull);
        let group = map.entry(key).or_insert_with(|| StripGroup {
            strip,
            class: f.class,
            texture: (tex >= 0).then_some(tex as usize),
            without_cull: f.without_cull,
            positions: Vec::new(),
            normal: Vec::new(),
            uvs: Vec::new(),
            colors: Vec::new(),
            faces: 0,
            triangles: 0,
        });
        for tri in std::iter::once(t).chain(f.second.as_ref()) {
            for k in 0..3 {
                group.positions.push(tri.positions[k]);
                group.normal.push(tri.normal);
                group.uvs.push(tri.uvs[k]);
                // The corner colour is the rebuilt table's entry (as in `DrawModelMeshDirect`:
                // `colors[color_indices[k]]`). Outside the table, the face's raw colour is used.
                let c = tri
                    .color_indices
                    .get(k)
                    .and_then(|i| table.get(*i as usize))
                    .copied()
                    .unwrap_or_else(|| tri.colors[k]);
                group.colors.push(linear_color(c));
            }
            group.triangles += 1;
        }
        group.faces += 1;
    }
    map.into_values().collect()
}

/// Assembles the whole car (all 4 strips) from the engine's [`Car`].
///
/// Independent of `LM24_CAR_LOD` and `LM24_CAR_GROUPS`: the tool always builds the 4 strips.
pub fn mount(car: &Car) -> StripMesh {
    let all = car_faces(car);
    // The per-vertex colour table (`FUN_0045efc0`) rebuilt with the view matrix (identity) and the
    // scene light.
    let table = car.color_table(&IDENTITY_Q12, &scene_light());

    let mut groups: Vec<StripGroup> = Vec::new();
    let mut faces_per_strip = [0usize; N_STRIPS];
    let mut triangles: Vec<TriFace> = Vec::new();
    let (mut mn, mut mx) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let n = all.len();
    for strip in 0..N_STRIPS {
        let (from, until) = car.lod_strip(strip as u32);
        let from = from.min(n);
        let until = until.min(n).max(from);
        let faces = &all[from..until];
        faces_per_strip[strip] = faces.len();
        for f in faces {
            let mut pos = [[0.0f32; 3]; 4];
            pos[0] = f.first.positions[0];
            pos[1] = f.first.positions[1];
            pos[2] = f.first.positions[2];
            let corners = match &f.second {
                Some(s) => {
                    pos[3] = s.positions[2];
                    4
                }
                None => 3,
            };
            for p in &pos[..corners] {
                mn = mn.min(Vec3::from(*p));
                mx = mx.max(Vec3::from(*p));
            }
            triangles.push(TriFace {
                strip: strip as u8,
                pos,
                n: corners as u8,
                normal: f.first.normal,
                without_cull: f.without_cull,
            });
        }
        groups.extend(group(strip as u8, faces, &table));
    }
    if !mn.is_finite() || !mx.is_finite() {
        mn = Vec3::ZERO;
        mx = Vec3::ZERO;
    }
    let radius = ((mx - mn).length() * 0.5).max(0.05);
    StripMesh {
        name: car.name.clone(),
        groups,
        min: mn,
        max: mx,
        radius,
        faces_per_strip,
        triangles,
    }
}

/// Bevy mesh of a group. `with_color` adds the per-vertex colour; "colour per strip" mode does not
/// want it.
pub fn group_mesh(g: &StripGroup, with_color: bool) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, g.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, g.normal.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, g.uvs.clone());
    if with_color {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, g.colors.clone());
    }
    mesh
}

/// Material of "colour per strip" mode: flat, unlit and not culled.
pub fn strip_material(strip: usize) -> StandardMaterial {
    StandardMaterial {
        base_color: STRIP_COLORS[strip.min(N_STRIPS - 1)],
        unlit: true,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

/// Material of "textures" mode.
///
/// - smooth (no texture): unlit, the per-vertex colour already carries the light;
/// - textured / transparent: the `lmcars.tex` texture times the per-vertex colour, as in Glide.
pub fn group_material(
    g: &StripGroup,
    tex: Option<&CarTexFile>,
    image: Option<Handle<Image>>,
    mask_mode: &str,
) -> StandardMaterial {
    // No answer (index outside the list or material outside the `.tex`): dark, as in the game
    // renderer.
    let dark = || StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.06),
        perceptual_roughness: 0.9,
        metallic: 0.0,
        cull_mode: None,
        double_sided: true,
        ..default()
    };

    match (g.class, tex, g.texture, image) {
        (MaterialClass::Smooth, _, _, _) => StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            cull_mode: None,
            double_sided: true,
            ..default()
        },
        (class, Some(t), Some(i), Some(handle)) => {
            let has_color_key = t
                .textures
                .get(i)
                .map(|x| x.has_color_key())
                .unwrap_or(false);
            // Alpha: class `10` (transparent) uses the original's `0x80`; a colour key uses cutout
            // (`Mask`) or blending, depending on `CAR_MASK`. `without_cull` faces are opaque.
            let alpha_mode = if class == MaterialClass::Transparent {
                AlphaMode::Blend
            } else if g.without_cull {
                AlphaMode::Opaque
            } else if has_color_key && mask_mode != "0" {
                if mask_mode == "2" {
                    AlphaMode::Blend
                } else {
                    AlphaMode::Mask(0.5)
                }
            } else {
                AlphaMode::Opaque
            };
            let alpha = if class == MaterialClass::Transparent {
                0.5
            } else {
                1.0
            };
            StandardMaterial {
                base_color: Color::srgba(1.0, 1.0, 1.0, alpha),
                base_color_texture: Some(handle),
                unlit: true,
                perceptual_roughness: 0.6,
                metallic: 0.2,
                cull_mode: None,
                double_sided: true,
                alpha_mode,
                ..default()
            }
        }
        _ => dark(),
    }
}

/// Mesh of a wheel quad (YZ plane, `DrawObjectQuads` `0x45fba0`): corners and UVs come from
/// [`WheelSprite`]; `scale` multiplies the side.
pub fn wheel_mesh(sprite: &WheelSprite, scale: f32) -> Mesh {
    let scale = scale.max(1e-3);
    let pos: Vec<[f32; 3]> = sprite
        .corners()
        .iter()
        .map(|c| [c[0] * scale, c[1] * scale, c[2] * scale])
        .collect();
    let uv: Vec<[f32; 2]> = sprite.corner_uv().to_vec();
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[1.0, 0.0, 0.0]; 4]);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// Draws the wireframe (the edges of each face of the enabled strips) and the normals, with Bevy
/// gizmos.
pub fn draw_lines(
    view: Option<Res<CarView>>,
    mesh: Option<Res<StripMesh>>,
    mut gizmos: Gizmos,
) {
    let (Some(view), Some(mesh)) = (view, mesh) else {
        return;
    };
    if !view.wireframe && !view.normal {
        return;
    }
    // Normal length is proportional to the car, so they are visible at any zoom.
    let length = (mesh.radius * 0.12).max(1e-4);
    for t in &mesh.triangles {
        if !view.strips.get(t.strip as usize).copied().unwrap_or(false) {
            continue;
        }
        let p: Vec<Vec3> = (0..t.n as usize).map(|k| Vec3::from(t.pos[k])).collect();
        if view.wireframe {
            let color = STRIP_COLORS[(t.strip as usize).min(N_STRIPS - 1)];
            // A 4-corner face gets its 4 edges, not a triangle's diagonal.
            for k in 0..p.len() {
                gizmos.line(p[k], p[(k + 1) % p.len()], color);
            }
        }
        if view.normal {
            let center = p.iter().copied().sum::<Vec3>() / p.len() as f32;
            let n = Vec3::from(t.normal).normalize_or_zero();
            gizmos.line(center, center + n * length, Color::srgb(1.0, 1.0, 0.25));
        }
    }
}

/// Marker: a group of car triangles (one strip + one texture).
///
/// Keeps both versions (colour per strip and textures), so `G` can switch without rebuilding the
/// scene.
#[derive(Component)]
pub struct CarGroup {
    /// LOD strip of the group.
    pub strip: u8,
    /// Mesh without per-vertex colour ("colour per strip" mode).
    pub mesh_strip: Handle<Mesh>,
    /// Mesh with per-vertex colour ("textures" mode).
    pub mesh_texture: Handle<Mesh>,
    /// Strip colour material (unlit).
    pub strip_material: Handle<StandardMaterial>,
    /// Material with the `lmcars.tex` texture.
    pub texture_material: Handle<StandardMaterial>,
}

/// Marker: this entity is a wheel sprite. Hidden in wireframe mode.
#[derive(Component)]
pub struct CarWheel;

/// Applies [`CarView`] to the groups: visible strips, colour mode, and wireframe (which hides the
/// solid; edges are drawn by [`draw_lines`]).
pub fn apply_car_view(
    view: Option<Res<CarView>>,
    mut groups: Query<(
        &CarGroup,
        &mut Mesh3d,
        &mut MeshMaterial3d<StandardMaterial>,
        &mut Visibility,
    )>,
) {
    let Some(view) = view else {
        return;
    };
    if !view.is_changed() {
        return;
    }
    for (g, mut mesh, mut material, mut vis) in &mut groups {
        let on = view.strips.get(g.strip as usize).copied().unwrap_or(false);
        *vis = if on && !view.wireframe {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if view.color_per_strip {
            mesh.0 = g.mesh_strip.clone();
            material.0 = g.strip_material.clone();
        } else {
            mesh.0 = g.mesh_texture.clone();
            material.0 = g.texture_material.clone();
        }
    }
}

pub fn apply_wheels(
    view: Option<Res<CarView>>,
    mut wheels: Query<&mut Visibility, With<CarWheel>>,
) {
    let Some(view) = view else {
        return;
    };
    if !view.is_changed() {
        return;
    }
    for mut vis in &mut wheels {
        *vis = if view.wireframe {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::lmcars_body::BodyTriangle;
    use lm24_engine::car::TextureResolution;

    fn triangle(index: i32, code: u8) -> BodyTriangle {
        BodyTriangle {
            positions: [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
            normal: [0.0, 0.0, 1.0],
            distance: 0.0,
            uvs: [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
            color_index: 0,
            color_indices: [0, 1, 2],
            index: index,
            code: code,
            without_cull: false,
            vertices: [0, 1, 2],
            colors: [[10, 20, 30]; 3],
        }
    }

    fn face(index: i32, code: u8, texture: TextureResolution) -> ViewFace {
        ViewFace {
            first: triangle(index, code),
            second: None,
            texture,
            without_cull: false,
            class: MaterialClass::from_code(code),
        }
    }

    fn n4_corner_face(index: i32, code: u8, texture: TextureResolution) -> ViewFace {
        let mut f = face(index, code, texture);
        let p = f.first.positions;
        let mut s = f.first;
        s.positions = [p[0], p[2], [1.0, 1.0, 0.0]];
        s.color_indices = [0, 2, 3];
        f.second = Some(s);
        f
    }

    fn tex(i: u16) -> TextureResolution {
        TextureResolution::Index {
            material: i as usize,
            texture: i,
        }
    }

    /// The default is strip 0 with textures: the car as the game draws it up close.
    #[test]
    fn by_default_only_strip_0_and_textures() {
        let v = CarView::default();
        assert_eq!(v.strips, [true, false, false, false]);
        assert_eq!(v.strips_on(), vec![0]);
        assert!(!v.wireframe && !v.normal);
        assert!(!v.color_per_strip, "textures are shown by default");
    }

    #[test]
    fn alternate_strip_moves_only_in_chosen() {
        let mut v = CarView::default();
        v.alternate_strip(2);
        assert_eq!(v.strips, [true, false, true, false]);
        assert_eq!(v.strips_on(), vec![0, 2]);
        v.alternate_strip(1);
        assert_eq!(v.strips_on(), vec![0, 1, 2]);
        v.alternate_strip(2);
        assert_eq!(v.strips_on(), vec![0, 1]);
        v.alternate_strip(9);
        assert_eq!(v.strips_on(), vec![0, 1]);
    }

    #[test]
    fn set_all_turns_on_and_turns_off_four() {
        let mut v = CarView::default();
        v.set_all(false);
        assert!(v.strips_on().is_empty());
        v.set_all(true);
        assert_eq!(v.strips_on(), vec![0, 1, 2, 3]);
    }

    #[test]
    fn panel_line_shows_strip_state() {
        let mut v = CarView::default();
        let line = v.state_line();
        assert!(line.contains("0 (fine):ON") && line.contains("3 (wedge):off"));
        assert!(line.contains("textures"), "the default is textures mode");
        v.alternate_strip(3);
        let line = v.state_line();
        assert!(line.contains("0 (fine):ON") && line.contains("3 (wedge):ON"));
        v.alternate_strip(0);
        let line = v.state_line();
        assert!(line.contains("0 (fine):off") && line.contains("3 (wedge):ON"));
    }

    /// Grouping separates by class and texture.
    #[test]
    fn group_separates_per_class_and_texture() {
        let faces = vec![
            face(0, 6, tex(5)),  // textured, tex 5
            face(1, 8, tex(5)),  // // textured, tex 5 (same group)
            face(2, 0, tex(5)),  // // smooth (code 0), no texture
        ];
        let table = vec![[255u8, 255, 255]];
        let groups = group(0, &faces, &table);
        assert_eq!(groups.len(), 2, "one textured group (tex 5) + one smooth");
        let textured = groups
            .iter()
            .find(|g| g.class == MaterialClass::Textured)
            .expect("the textured group");
        assert_eq!(textured.texture, Some(5));
        assert_eq!(textured.faces, 2);
        assert_eq!(textured.triangles, 2);
        assert_eq!(textured.positions.len(), 6); // // 3 per triangle
        let smooth = groups
            .iter()
            .find(|g| g.class == MaterialClass::Smooth)
            .expect("the smooth group");
        assert_eq!(smooth.texture, None);
        assert_eq!(smooth.faces, 1);
        assert_eq!(smooth.triangles, 1);
    }

    /// `without_cull` faces go to their own group, so they can be opaque.
    #[test]
    fn faces_without_cull_gap_to_one_own_group() {
        let mut a = face(0, 6, tex(5));
        let mut b = face(1, 6, tex(5));
        a.without_cull = false;
        b.without_cull = true;
        let g = group(0, &[a, b], &[[255u8, 255, 255]]);
        assert_eq!(g.len(), 2, "without_cull is separate from the body");
        assert_eq!(g.iter().filter(|x| x.without_cull).count(), 1);
        assert_eq!(g.iter().filter(|x| !x.without_cull).count(), 1);
    }

    /// A 4-corner face gives 2 triangles (6 vertices) but counts as one face.
    #[test]
    fn the_4_corner_face_carries_two_triangles() {
        let faces = vec![n4_corner_face(0, 6, tex(5))];
        let table = vec![[255u8, 255, 255]];
        let g = &group(0, &faces, &table)[0];
        assert_eq!(g.faces, 1);
        assert_eq!(g.triangles, 2);
        assert_eq!(g.positions.len(), 6);
        assert_eq!(g.uvs.len(), 6);
        assert_eq!(g.colors.len(), 6);
        assert_eq!(g.positions[3], faces[0].first.positions[0]);
        assert_eq!(g.positions[5], [1.0, 1.0, 0.0]);
    }

    #[test]
    fn color_per_vertex_comes_from_table() {
        let faces = vec![face(0, 0, tex(1))];
        // Table index 0 is red; indices 1 and 2 do not exist, so the raw colour is used.
        let table = vec![[255u8, 0, 0]];
        let g = &group(0, &faces, &table)[0];
        assert_eq!(g.colors.len(), 3);
        assert!((g.colors[0][0] - 1.0).abs() < 1e-4);
        assert!(g.colors[0][1].abs() < 1e-4);
        assert!(g.colors[1][0] < 0.01);
    }

    /// The mesh only gets the colour attribute when asked.
    #[test]
    fn mesh_has_color_only_when_requested() {
        let faces = vec![face(0, 0, tex(1))];
        let table = vec![[255u8, 255, 255]];
        let g = &group(0, &faces, &table)[0];
        assert!(group_mesh(g, true)
            .attribute(Mesh::ATTRIBUTE_COLOR)
            .is_some());
        assert!(group_mesh(g, false)
            .attribute(Mesh::ATTRIBUTE_COLOR)
            .is_none());
    }

    #[test]
    fn each_strip_has_name_and_own_color() {
        assert_eq!(STRIP_NAMES.len(), N_STRIPS);
        assert_eq!(STRIP_COLORS.len(), N_STRIPS);
        assert_ne!(STRIP_COLORS[0], STRIP_COLORS[3]);
    }

    /// Side from the wheel name: `L` = left (+1), `R` = right (−1); other names give no side.
    #[test]
    fn wheel_name_side() {
        assert_eq!(name_side("FLWHEEL"), Some(1));
        assert_eq!(name_side("BLWHEEL"), Some(1));
        assert_eq!(name_side("FRWHEEL"), Some(-1));
        assert_eq!(name_side("BRWHEEL"), Some(-1));
        assert_eq!(name_side("flwheel"), Some(1));
        assert_eq!(name_side(""), None);
        assert_eq!(name_side("X"), None);
        assert_eq!(name_side("WHEEL"), None);
        assert_eq!(name_side("FXWHEEL"), None);
    }

    /// Against the real `lmcars.trk`: the 4 strips partition the car's faces, strip 0 is the
    /// largest, and each group is homogeneous. Skipped without a game installation.
    #[test]
    fn four_strips_leave_faces_of_each_real_car() {
        let root = std::env::var_os("LM24_GAME_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours")
            });
        let path = root.join("Data").join("lmcars").join("lmcars.trk");
        let Ok(b) = std::fs::read(&path) else {
            eprintln!("[skip] {} not found", path.display());
            return;
        };
        let names = Car::names(&b);
        assert_eq!(names.len(), 49, "the 49 cars of lmcars.trk");
        let mut total_with_4 = 0usize;
        for name in &names {
            let car = Car::from_bytes(&b, name).expect("the car is assembled");
            let mesh = mount(&car);
            let total: usize = mesh.faces_per_strip.iter().sum();
            let n = car.triangles().len();
            assert_eq!(
                total, n,
                "{name}: the 4 strips must partition the {n} faces (got {total})"
            );
            let all = car_faces(&car);
            assert_eq!(
                all.len(),
                n,
                "{name}: car_faces must give the engine's {n} faces"
            );
            let with_4 = all.iter().filter(|f| f.second.is_some()).count();
            total_with_4 += with_4;
            assert_eq!(
                mesh.triangles.len(),
                n,
                "{name}: one TriFace per face"
            );
            let vertex_sum: usize = mesh.groups.iter().map(|g| g.positions.len()).sum();
            assert_eq!(
                vertex_sum,
                3 * n + 3 * with_4,
                "{name}: the {with_4} 4-corner faces give 2 triangles (6 vertices)"
            );
            assert!(
                mesh.faces_per_strip[0] >= mesh.faces_per_strip[3],
                "{name}: strip 0 (finest) must have at least as many faces as strip 3"
            );
            assert!(mesh.faces_per_strip[0] > 0, "{name}: strip 0 cannot be empty");
            let summary = mesh.strip_summary();
            for i in 0..N_STRIPS {
                assert!(
                    summary.contains(&format!("{i}={}", mesh.faces_per_strip[i])),
                    "{name}: the summary should mention strip {i}"
                );
                let (l, t, r) = mesh.strip_classes(i);
                assert_eq!(
                    (l + t + r) as usize,
                    mesh.faces_per_strip[i],
                    "{name}: the classes of strip {i} must add up to its faces"
                );
                assert!(
                    mesh.without_strip_cull(i) <= mesh.faces_per_strip[i],
                    "{name}: without_cull of strip {i} cannot exceed its faces"
                );
            }
            // All 4 wheel names disagree with the position only in cars 10/11/12.
            let swapped = wheels_with_name_to_opposite(&car);
            match name.as_str() {
                "LMCAR10" | "LMCAR11" | "LMCAR12" => assert_eq!(
                    swapped.len(),
                    4,
                    "{name}: these three have all 4 wheel names swapped"
                ),
                _ => assert!(
                    swapped.is_empty(),
                    "{name}: 46 of the 49 cars have correct wheel names (got {swapped:?})"
                ),
            }
            let without_face = records_without_face(&car);
            match name.as_str() {
                "LMCAR72" => assert_eq!(without_face, vec![15, 69], "{name}: two records without faces"),
                "LMCAR74" => assert_eq!(without_face, vec![69], "{name}: the last record without faces"),
                _ => assert_eq!(
                    without_face.len(),
                    1,
                    "{name}: normally one record has no face (got {without_face:?})"
                ),
            }
            for g in &mesh.groups {
                assert!(g.strip < N_STRIPS as u8);
                assert_eq!(g.positions.len(), g.triangles as usize * 3);
                assert!(g.faces <= g.triangles);
                assert_eq!(g.uvs.len(), g.positions.len());
                assert_eq!(g.normal.len(), g.positions.len());
                assert_eq!(g.colors.len(), g.positions.len());
                assert!(
                    g.texture.is_none() || g.class != MaterialClass::Smooth,
                    "a smooth group is drawn without a texture"
                );
            }
        }
        assert!(
            total_with_4 > 0,
            "the file has 4-corner faces (drawn as fans)"
        );
        eprintln!(
            "[ok] 49 cars: the 4 strips partition the faces and groups are homogeneous \
             ({total_with_4} 4-corner faces = 2 triangles)"
        );
    }
}
