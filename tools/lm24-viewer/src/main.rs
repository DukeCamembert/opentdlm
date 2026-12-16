//! `lm24-viewer`: the project's debugging viewers. This is not the game (that is `lm24-app`).
//!
//! Opens a game file and shows what the data readers produce:
//!
//! - `.trk`: the track in 3D, with the textures of the `.tex` beside it;
//! - `lmcars.trk`: a car, with its 4 LOD strips (`CAR=<LMCARnn|number>` selects it);
//! - `.ls`: the script positions as a 2D scene;
//! - `.tga`, `.f24`, `.tex`, `.pck`: images.
//!
//! Usage: `cargo run -p lm24-viewer -- <file> [overlay]`. Press `H` in the window for the key list.

use std::path::{Path, PathBuf};

use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::schedule::Core3d;
use bevy::ecs::message::MessageReader;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::input::mouse::{MouseMotion, MouseWheel};
use bevy::prelude::*;
use bevy::render::camera::CameraRenderGraph;
use bevy::render::mesh::PrimitiveTopology;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::text::Font;

use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::ls::LevelScript;
use lm24_data::pck::{fnv1a, PckFile};
use lm24_data::tex::{TexFile, Texture};
use lm24_data::tga::TgaImage;
use lm24_data::trk::MeshFace;

use lm24_data::car_fields;
use lm24_data::car_settings::{self, CarSettings};
use lm24_data::car_table::{FrontendCar, CarTable};

/// The viewer's own car drawing path (`src/car.rs`).
mod car;

/// Root folder of the game installation.
fn game_root() -> PathBuf {
    std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"))
}

// ---------------------------------------------------------------------------
// Images (f24, tex, tga)
// ---------------------------------------------------------------------------

/// An image ready for the GPU, with a description.
struct LoadedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    label: String,
    note: String,
}

/// Creates a sprite with an RGBA image at `pos`, with size `size`.
fn spawn_rgba(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    pos: Vec2,
    size: Vec2,
    z: f32,
) -> Entity {
    let image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    let handle = images.add(image);
    commands
        .spawn((
            Sprite {
                image: handle,
                custom_size: Some(size),
                ..default()
            },
            Transform::from_xyz(pos.x, pos.y, z),
        ))
        .id()
}


/// A scene point (world `x`,`z`) and the command it came from.
struct Marker {
    x: f32,
    z: f32,
    kind: &'static str,
}

fn collect_markers(ls: &LevelScript) -> Vec<Marker> {
    let mut out = Vec::new();
    for c in &ls.commands {
        let (base, kind) = match c.keyword.as_str() {
            "CAMERAFOLLOW" => (0, "CAMERAFOLLOW"),
            "CAMERAFIXED" => (0, "CAMERAFIXED"),
            "FIREWORKS" => (0, "FIREWORKS"),
            "POINTSOUND" => (1, "POINTSOUND"),
            "LOADMOVER" => (1, "LOADMOVER"),
            _ => continue,
        };
        if let (Some(x), Some(z)) = (c.arg_f64(base), c.arg_f64(base + 2)) {
            out.push(Marker {
                x: x as f32,
                z: z as f32,
                kind,
            });
        }
    }
    out
}

fn color_for(kind: &str) -> Color {
    match kind {
        "CAMERAFOLLOW" => Color::srgb(0.25, 0.45, 1.0),
        "CAMERAFIXED" => Color::srgb(0.20, 0.85, 0.90),
        "FIREWORKS" => Color::srgb(1.0, 0.85, 0.20),
        "POINTSOUND" => Color::srgb(0.55, 0.55, 0.60),
        "LOADMOVER" => Color::srgb(1.0, 0.25, 0.25),
        _ => Color::WHITE,
    }
}

/// Maps world positions to the screen (auto scale, centred).
struct SceneMap {
    min_x: f32,
    min_z: f32,
    scale: f32,
    scene_w: f32,
    scene_h: f32,
}

impl SceneMap {
    fn fit(markers: &[Marker], box_w: f32, box_h: f32) -> Self {
        let (mut min_x, mut max_x) = (f32::MAX, f32::MIN);
        let (mut min_z, mut max_z) = (f32::MAX, f32::MIN);
        for m in markers {
            min_x = min_x.min(m.x);
            max_x = max_x.max(m.x);
            min_z = min_z.min(m.z);
            max_z = max_z.max(m.z);
        }
        let span_x = (max_x - min_x).max(1.0);
        let span_z = (max_z - min_z).max(1.0);
        let scale = (box_w / span_x).min(box_h / span_z);
        Self {
            min_x,
            min_z,
            scale,
            scene_w: span_x * scale,
            scene_h: span_z * scale,
        }
    }

    fn to_screen(&self, x: f32, z: f32) -> Vec2 {
        Vec2::new(
            (x - self.min_x) * self.scale - self.scene_w / 2.0,
            -((z - self.min_z) * self.scale - self.scene_h / 2.0),
        )
    }
}

/// Draws the points and the path line. Returns `(points, segments)`.
fn draw_scene(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    ls: &LevelScript,
    markers: &[Marker],
    map: &SceneMap,
) -> (usize, usize) {
    let white = images.add(Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[255, 255, 255, 255],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));

    for m in markers {
        let p = map.to_screen(m.x, m.z);
        commands.spawn((
            Sprite {
                image: white.clone(),
                color: color_for(m.kind),
                custom_size: Some(Vec2::splat(6.0)),
                ..default()
            },
            Transform::from_xyz(p.x, p.y, 0.0),
        ));
    }

    let cam: Vec<Vec2> = ls
        .with("CAMERAFOLLOW")
        .filter_map(|c| match (c.arg_f64(0), c.arg_f64(2)) {
            (Some(x), Some(z)) => Some(map.to_screen(x as f32, z as f32)),
            _ => None,
        })
        .collect();
    let mut segments = 0usize;
    for w in cam.windows(2) {
        spawn_segment(
            commands,
            &white,
            w[0],
            w[1],
            Color::srgb(0.25, 0.45, 1.0),
            2.0,
        );
        segments += 1;
    }
    (markers.len(), segments)
}

/// Draws a line segment between two screen points (a stretched, rotated sprite).
fn spawn_segment(
    commands: &mut Commands,
    white: &Handle<Image>,
    a: Vec2,
    b: Vec2,
    color: Color,
    thickness: f32,
) {
    let d = b - a;
    let len = d.length();
    if len <= f32::EPSILON {
        return;
    }
    let mid = (a + b) * 0.5;
    let angle = d.y.atan2(d.x);
    commands.spawn((
        Sprite {
            image: white.clone(),
            color,
            custom_size: Some(Vec2::new(len, thickness)),
            ..default()
        },
        Transform {
            translation: Vec3::new(mid.x, mid.y, -0.5),
            rotation: Quat::from_rotation_z(angle),
            scale: Vec3::ONE,
        },
    ));
}

/// `.ls` mode: a 2D scene (with the `LOADMOVER` textures if `tex_path` is given).
fn show_scene(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    ls_path: &Path,
    tex_path: Option<&Path>,
) {
    let ls = match LevelScript::open(ls_path) {
        Ok(ls) => ls,
        Err(e) => {
            error!("Could not read {}: {e}", ls_path.display());
            return;
        }
    };
    let markers = collect_markers(&ls);
    if markers.is_empty() {
        error!("{}: no command with a position", ls_path.display());
        return;
    }
    let map = SceneMap::fit(&markers, 900.0, 650.0);
    let (points, segments) = draw_scene(commands, images, &ls, &markers, &map);

    let mut drawn_textures = 0usize;
    if let Some(tp) = tex_path {
        if let Ok(tex) = TexFile::open(tp) {
            for lm in ls.load_movers().unwrap_or_default() {
                let needle = lm.name.to_ascii_lowercase();
                let hit = tex.textures.iter().find(|t| {
                    t.format.bits().is_some()
                        && tex.base_level_has_data(t)
                        && t.name().to_ascii_lowercase().contains(&needle)
                });
                if let Some(t) = hit {
                    if let Some(rgba) = tex.decode_base_rgba8(t) {
                        let p = map.to_screen(lm.x, lm.z);
                        spawn_rgba(
                            commands,
                            images,
                            t.width,
                            t.height,
                            rgba,
                            p,
                            Vec2::splat(64.0),
                            1.0,
                        );
                        drawn_textures += 1;
                    }
                }
            }
        } else {
            warn!("Could not open {} as .tex", tp.display());
        }
    }

    info!(
        "Scene of {}: {} points, {} segments, {} LOADMOVER textures.",
        ls_path.display(),
        points,
        segments,
        drawn_textures
    );
}

/// `.tga` mode: shows the image and, if `overlay_ls` is given, draws the scene over it.
fn show_tga(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    tga_path: &Path,
    overlay_ls: Option<&Path>,
) {
    let img = match TgaImage::open(tga_path) {
        Ok(img) => img,
        Err(e) => {
            error!("Could not read {}: {e}", tga_path.display());
            return;
        }
    };
    let (w, h) = (img.width as f32, img.height as f32);
    let factor = (640.0 / w).min(480.0 / h);
    let (disp_w, disp_h) = (w * factor, h * factor);

    spawn_rgba(
        commands,
        images,
        img.width,
        img.height,
        img.rgba,
        Vec2::ZERO,
        Vec2::new(disp_w, disp_h),
        -10.0,
    );

    if let Some(ls_p) = overlay_ls {
        match LevelScript::open(ls_p) {
            Ok(ls) => {
                let markers = collect_markers(&ls);
                if !markers.is_empty() {
                    let map = SceneMap::fit(&markers, disp_w, disp_h);
                    let (points, segments) = draw_scene(commands, images, &ls, &markers, &map);
                    info!(
                        "Overlay of {}: {points} points, {segments} segments.",
                        ls_p.display()
                    );
                }
            }
            Err(e) => warn!("Could not open {} as .ls: {e}", ls_p.display()),
        }
    }
    info!("Showing {}", tga_path.display());
}

/// `.pck` mode: shows one resource of the package (default `car.f24`), lists the resources and logs
/// an FNV-1a hash of the pixels.
fn show_pck(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    pck_path: &Path,
    wanted: Option<&str>,
) {
    let pck = match PckFile::open(pck_path) {
        Ok(p) => p,
        Err(e) => {
            error!("Could not read {}: {e}", pck_path.display());
            return;
        }
    };
    info!(
        "{}: {} resources ({} bytes)",
        pck_path.display(),
        pck.entries.len(),
        pck.bytes().len()
    );
    for e in &pck.entries {
        info!("  {:<3} {:<28} {:>9}", e.type_code, e.name, e.size);
    }

    let name = wanted.unwrap_or("car.f24");
    let Some(entry) = pck.entry(name) else {
        error!("resource '{name}' is not in the package");
        return;
    };
    let data = pck.data_of(entry);
    match entry.extension().unwrap_or_default().as_str() {
        "f24" => match F24Image::parse(data) {
            Ok(img) => {
                let (w, h) = (img.width(), img.height());
                let rgba = img.to_rgba8(ChannelOrder::Rgb);
                info!(
                    "resource '{}': .f24 {w}x{h}, {} data bytes, hash={:#018X}",
                    entry.name,
                    data.len(),
                    fnv1a(&rgba)
                );
                let _ = image_show(
                    commands,
                    images,
                    Ok(LoadedImage {
                        width: w,
                        height: h,
                        rgba,
                        label: format!("{} :: '{}'", pck_path.display(), entry.name),
                        note: format!(".f24 {w}x{h} (do .pck)"),
                    }),
                );
            }
            Err(e) => error!("'{}' is not a valid .f24: {e}", entry.name),
        },
        other => error!(
            "resource '{}' has type '{other}' (not an image; the package holds .f24, .lmf and .wav)",
            entry.name
        ),
    }
}


/// Grid step in world units (`0x2000` = 2.0 per column). Override with `TRK_STEP`.
fn grid_step() -> f32 {
    std::env::var("TRK_STEP")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(2.0)
}

/// A group of triangles sharing a texture. Index `-1` means no known texture.
struct TextureGroup {
    /// Texture index in the track's `.tex` (`-1` = unknown).
    index: i32,
    positions: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    triangles: u32,
}

/// The track ready to draw: triangles grouped by texture, plus the box.
struct DrawnTrack {
    groups: Vec<TextureGroup>,
    cells: Vec<InfoCell>,
    min: Vec3,
    max: Vec3,
    triangles: u32,
    vertices: usize,
}

/// The number of corners of a track face: 3, 4 or 5.
///
/// It is the next face's `first` minus its own; the last face of a cell runs to the end of the face
/// vertex list. The original draws the face as a fan of `n` vertices.
fn face_corners(faces: &[MeshFace], i: usize, face_n_vertices: usize) -> usize {
    let first = faces[i].first;
    let end = faces
        .get(i + 1)
        .map(|g| g.first)
        .unwrap_or(face_n_vertices);
    end.saturating_sub(first).clamp(3, 5)
}

/// Triangles of an `n`-corner fan, as indices inside the face: `[0,1,2]`, `[0,2,3]`, …
fn face_fan(n: usize) -> impl Iterator<Item = [usize; 3]> {
    (1..n.saturating_sub(1)).map(|k| [0, k, k + 1])
}

/// Joins the faces of all cells (already in place) and groups them by texture index.
///
/// Mesh coordinates are local to the cell, so each cell is placed at `(step × row + x, y, step ×
/// column + z)`. Face normals come from the plane stored in the file.
fn mount_track(trk: &lm24_data::trk::TrkFile) -> DrawnTrack {
    let this_step = grid_step();
    let records = trk.cell_records();
    let meshes = trk.cell_meshes();
    // UVs come from the face vertex as `[u, v, u, v]` in tile units (`1.0` = the whole texture,
    // quantised to 1/512). The original passes them straight to the renderer with `wrap`, adding
    // only the material offset (`FUN_0044fa50`), so the texture must repeat.
    let invert_v = std::env::var("TRK_UV_FLIP").is_ok();
    let scale_uv: f32 = std::env::var("TRK_UV_SCALE")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);

    let mut by_texture: std::collections::HashMap<i32, TextureGroup> =
        std::collections::HashMap::new();
    let (mut mn, mut mx) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    let mut triangles = 0u32;
    let mut vertices = 0usize;
    let mut cells: Vec<InfoCell> = Vec::new();

    // A cell's position is its order in the stream (`reg.col`/`reg.row`), as in the original. The
    // record name (`"Z{col}-X{row}-T"`) is a lossy label.
    let mut max_column = i32::MIN;
    let mut max_line = 0;
    for m in &meshes {
        let Some(reg) = records.iter().find(|r| r.offset == m.record_offset) else {
            continue;
        };
        let column = reg.col as i32;
        let line = reg.row as i32;
        max_column = max_column.max(column);
        max_line = max_line.max(line);
        let (dx, dz) = (this_step * line as f32, this_step * column as f32);
        let verts: Vec<[f32; 3]> = m
            .world_vertices()
            .map(|v| [v[0] + dx, v[1], v[2] + dz])
            .collect();
        let (mut tri_cell, mut sum, mut n_verts, mut n_cell_corners, mut used) =
            (0u32, Vec3::ZERO, 0usize, 0usize, Vec::new());
        for (i, f) in m.faces.iter().enumerate() {
            // Each face is a fan of 3..5 corners: `n = next first − first`.
            let n_corners = face_corners(&m.faces, i, m.face_vertices.len());
            let Some(fv) = m.face_vertices.get(f.first..f.first + n_corners) else {
                continue;
            };
            if fv.iter().any(|v| v.position >= verts.len()) {
                continue;
            }
            let n = [
                f.plane[0] as f32 / 4096.0,
                f.plane[1] as f32 / 4096.0,
                f.plane[2] as f32 / 4096.0,
            ];
            let group = by_texture
                .entry(f.extra[1])
                .or_insert_with(|| TextureGroup {
                    index: f.extra[1],
                    positions: Vec::new(),
                    normal: Vec::new(),
                    uvs: Vec::new(),
                    triangles: 0,
                });
            // The cell centre counts each corner once, so corner 0 (shared by the fan) does not
            // bias it.
            for v in fv {
                sum += Vec3::from(verts[v.position]);
                n_cell_corners += 1;
            }
            for tri in face_fan(n_corners) {
                for &k in &tri {
                    let p = verts[fv[k].position];
                    mn = mn.min(Vec3::from(p));
                    mx = mx.max(Vec3::from(p));
                    group.positions.push(p);
                    group.normal.push(n);
                    let (u, v) = (fv[k].uv[0], fv[k].uv[1]);
                    let v = if invert_v { 1.0 - v } else { v };
                    group.uvs.push([u * scale_uv, v * scale_uv]);
                    vertices += 1;
                    n_verts += 1;
                }
                group.triangles += 1;
                triangles += 1;
                tri_cell += 1;
            }
            if !used.contains(&f.extra[1]) {
                used.push(f.extra[1]);
            }
        }
        if n_verts > 0 {
            cells.push(InfoCell {
                row: reg.row,
                col: reg.col,
                center: sum / n_cell_corners as f32,
                vertices: n_verts,
                triangles: tri_cell,
                textures: used,
            });
        }
    }

    let mut groups: Vec<TextureGroup> = by_texture.into_values().collect();
    // Stable order (by index), so logs can be compared.
    groups.sort_by_key(|g| g.index);
    info!(
        "panel: placement: max column {max_column}, max row {max_line}, grid {:?}",
        trk.dims
    );
    DrawnTrack {
        groups,
        cells,
        min: mn,
        max: mx,
        triangles,
        vertices,
    }
}

/// Reads an environment variable as `f32`.
fn env_f32(name: &str) -> Option<f32> {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
}

/// Marks trackside panels (signs, walls), which [`panels_turn_to_camera`] turns.
#[derive(Component)]
struct EdgePanel;

/// Quad of a trackside panel: a vertical rectangle `2 × width` wide on local `X` and its height on
/// `Y`, with the panel's UV rectangle.
///
/// The vertex order is the original's (`FUN_00457810`): vertex 0 is the bottom right corner with UV
/// `(u1, v1)`.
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
    mesh.insert_indices(bevy::render::mesh::Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    mesh
}

/// Trackside panels face the camera. The original draws them as vertical billboards, so each panel
/// is rotated around Y until its front (local `+z`) points at the camera.
fn panels_turn_to_camera(
    camera: Query<&GlobalTransform, With<Camera3d>>,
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

fn group_mesh(g: &TextureGroup) -> Mesh {
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, g.positions.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, g.normal.clone());
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, g.uvs.clone());
    mesh
}

/// Fits the `.ls` cameras (game coordinates) to the track: finds the offset `(dx, dz)` that puts
/// those points closest to cells with a mesh.
fn align_with_ls(points: &[(f32, f32)], cells: &[InfoCell]) -> Option<(f32, f32, f32)> {
    if points.is_empty() || cells.is_empty() {
        return None;
    }
    let cells_2d: Vec<(f32, f32)> = cells.iter().map(|c| (c.center.x, c.center.z)).collect();
    // Mean error (distance from each point to the nearest cell) for an offset.
    let error = |dx: f32, dz: f32| -> f32 {
        let mut sum = 0.0f32;
        for (px, pz) in points {
            let (x, z) = (px + dx, pz + dz);
            let mut d2 = f32::MAX;
            for (cx, cz) in &cells_2d {
                let d = (x - cx).powi(2) + (z - cz).powi(2);
                if d < d2 {
                    d2 = d;
                }
            }
            sum += d2.sqrt();
        }
        sum / points.len() as f32
    };

    // A coarse pass (step 10), then a fine one (step 1) around the best.
    let mut best = (0.0f32, 0.0f32, f32::MAX);
    let mut dx = -220.0f32;
    while dx <= 220.0 {
        let mut dz = -220.0f32;
        while dz <= 220.0 {
            let e = error(dx, dz);
            if e < best.2 {
                best = (dx, dz, e);
            }
            dz += 10.0;
        }
        dx += 10.0;
    }
    let (cx, cz) = (best.0, best.1);
    for i in -10..=10 {
        for j in -10..=10 {
            let (dx, dz) = (cx + i as f32, cz + j as f32);
            let e = error(dx, dz);
            if e < best.2 {
                best = (dx, dz, e);
            }
        }
    }
    Some(best)
}

/// Texture map: `.trk` id → `.tex` texture. Three sources, the last one wins:
///
/// 1. The original's rule (`lm24_data::tex_map::tex_rule_to_id`): `texture = table[id] − 99`, where
///   `table` is [`lm24_data::trk::TrkFile::ids_texture`].
/// 2. Manual observations, only where the rule has no answer.
/// 3. The `TRK_TEX_MAP` environment variable.
fn texture_map(
    track_name: &str,
    ids_table: &[Option<i32>],
    ids: impl Iterator<Item = i32>,
) -> std::collections::HashMap<i32, String> {
    let mut map = std::collections::HashMap::new();

    let mut by_rule = 0usize;
    for id in ids {
        if let Some(tex) = lm24_data::tex_map::tex_rule_to_id(ids_table, id) {
            map.insert(id, tex.to_string());
            by_rule += 1;
        }
    }

    let mut by_observations = 0usize;
    for (id, name) in lm24_data::tex_map::track_map(track_name) {
        if !map.contains_key(id) {
            map.insert(*id, (*name).to_string());
            by_observations += 1;
        }
    }
    info!(
        "panel: texture map: {by_rule} ids by the original's rule, {by_observations} by \
         observation (only where the rule has no answer; track '{track_name}')"
    );

    let Ok(spec) = std::env::var("TRK_TEX_MAP") else {
        return map;
    };
    for pair in spec.split(',') {
        let Some((id, target)) = pair.split_once('=') else {
            continue;
        };
        if let Ok(id) = id.trim().parse::<i32>() {
            map.insert(id, target.trim().to_string());
        }
    }
    map
}

/// Resolves the map target (name or index) to a position in the `.tex`. The name may omit its
/// extension and is case-insensitive.
fn resolve_texture(target: &str, tex: &TexFile) -> Option<usize> {
    if let Ok(i) = target.parse::<usize>() {
        return (i < tex.textures.len()).then_some(i);
    }
    tex.textures.iter().position(|t| {
        let name = t.name();
        let without_ext = name.split('.').next().unwrap_or(&name);
        name.eq_ignore_ascii_case(target) || without_ext.eq_ignore_ascii_case(target)
    })
}

/// Creates the image of a `.tex` texture for the track material, and tells whether it has a colour
/// key. The sampler is `Repeat` because track UVs repeat.
fn texture_image(tex: &TexFile, t: &lm24_data::tex::Texture) -> Option<(Image, bool)> {
    let rgba = tex.decode_base_rgba8(t)?;
    let mut image = Image::new(
        Extent3d {
            width: t.width,
            height: t.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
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
    Some((image, t.has_color_key()))
}

/// The same for a car `.tex` (`lmcars.tex`), which has its own reader and type.
fn car_texture_image(tex: &lm24_data::tex_cars::CarTexFile, i: usize) -> Option<Image> {
    let t = tex.textures.get(i)?;
    let rgba = tex.decode_base_rgba8(t)?;
    let mut image = Image::new(
        Extent3d {
            width: t.width,
            height: t.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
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
    Some(image)
}

/// Shows a car of `Data\lmcars\lmcars.trk` with the viewer's own drawing path ([`car`]). The car
/// model is read by `lm24-engine`.
fn show_car(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut Assets<Font>,
    path: &Path,
) {
    let b = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            error!("could not read {}: {e}", path.display());
            return;
        }
    };
    let names = lm24_engine::car::Car::names(&b);
    if names.is_empty() {
        error!(
            "{}: no LMCARnn/BODY sections, not the cars file",
            path.display()
        );
        return;
    }
    info!(
        "{}: {} cars, {:?}…",
        path.display(),
        names.len(),
        &names[..names.len().min(6)]
    );

    // Which car to draw: `CAR=<LMCARnn|number>`; default: the first.
    let idx = choose_car(std::env::var("CAR").ok().as_deref(), &names);
    let name = names[idx].clone();

    commands.insert_resource(CurrentCar {
        path: path.to_path_buf(),
        names: names.clone(),
        idx,
    });

    let car = match lm24_engine::car::Car::from_bytes(&b, &name) {
        Ok(c) => c,
        Err(e) => {
            error!("{name}: {e}");
            return;
        }
    };

    let tex_path = path.with_extension("tex");
    let tex = match lm24_data::tex_cars::CarTexFile::open(&tex_path) {
        Ok(t) => Some(t),
        Err(e) => {
            warn!(
                "could not read {} ({e}): the car will be grey (no textures)",
                tex_path.display()
            );
            None
        }
    };
    // `CAR_MASK=0` turns off colour-key cutout; `CAR_MASK=2` blends instead. Default: cutout (`1`).
    let mask_mode = std::env::var("CAR_MASK").unwrap_or_else(|_| "1".into());

    let car_view = car::CarView::default();
    let mesh = car::mount(&car);
    info!(
        "{}: {} groups in {} strips, faces per strip {:?} (on: {:?}); box x {:.3}..{:.3} \
         y {:.3}..{:.3} z {:.3}..{:.3}; transform pos {:?}",
        mesh.name,
        mesh.groups.len(),
        car::N_STRIPS,
        mesh.faces_per_strip,
        car_view.strips_on(),
        mesh.min.x,
        mesh.max.x,
        mesh.min.y,
        mesh.max.y,
        mesh.min.z,
        mesh.max.z,
        car.transformed.pos
    );

    // Car metadata for the panel (`H`).
    let ls = LevelScript::open(path.with_file_name("lmcars.ls")).ok();
    let team = ls.as_ref().and_then(|ls| ls_team(ls, &name));
    let librea_record_number = librea_record(&name);
    let (librea_name, librea_color) = librea_record_number
        .and_then(|i| tex.as_ref().map(|t| (i, t)))
        .and_then(|(i, t)| {
            let tex_ = t.textures.get(i)?;
            info!(
                "livery: record {i} = '{}' {}x{} {:?}, palette {}, colour key {}, {}",
                tex_.name(),
                tex_.width,
                tex_.height,
                tex_.format,
                tex_.palette_index,
                if tex_.has_color_key() {
                    format!("yes ({:?})", tex_.color_key_rgb())
                } else {
                    "no".to_string()
                },
                if t.base_level_has_data(tex_) {
                    "with data"
                } else {
                    "NO data"
                }
            );
            Some((Some(tex_.name()), t.average_color(tex_)))
        })
        .unwrap_or((None, None));
    let without_cull = car
        .mesh
        .faces
        .iter()
        .filter(|f| f.first >= 0 && f.without_cull())
        .count();
    let without_material = car
        .mesh
        .faces
        .iter()
        .filter(|f| car.texture(f.index()).is_without_response())
        .count();
    let mut textures: Vec<i32> = mesh
        .groups
        .iter()
        .filter_map(|g| g.texture.map(|i| i as i32))
        .collect();
    textures.sort_unstable();
    textures.dedup();
    // 4-vertex faces (quads), drawn with 2 triangles like the original's fan.
    let quads = n4_vertex_faces(&car.mesh.faces);
    // Triangles in the mesh: 1 per 3-corner face and 2 per 4-corner face.
    let drawing_triangles: u32 = mesh.groups.iter().map(|g| g.triangles).sum();
    let material_list = car.materials.len();
    // The car's data sheet: the `frontend.dll` row, the `default.cl` groups, the `.car` settings,
    // livery format, wheels and material records.
    let number = car_number(&name);
    // Installation root: three folders above `...\Data\lmcars\lmcars.trk`.
    let root = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .map(Path::to_path_buf)
        .unwrap_or_else(game_root);
    let table = CarTable::open(root.join("Bin").join("frontend.dll")).ok();
    let read_frontend = table.is_some();
    let frontend = match (&table, number) {
        (Some(t), Some(n)) => t.car(n).cloned(),
        _ => None,
    };
    if !read_frontend {
        warn!(
            "sheet: could not read {}: the frontend row stays empty",
            root.join("Bin").join("frontend.dll").display()
        );
    }
    let car_folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let list = lm24_data::car_settings::open_cl(car_folder.join("default.cl")).ok();
    let cl_read = list.is_some();
    let groups_cl: Vec<String> = match (&list, number) {
        (Some(l), Some(n)) => l
            .groups
            .iter()
            .enumerate()
            .filter(|(_, g)| g.cars.contains(&(n as u16)))
            .map(|(i, g)| {
                if g.label.is_empty() {
                    format!("g{i}")
                } else {
                    format!("g{i} {}", g.label)
                }
            })
            .collect(),
        _ => Vec::new(),
    };
    if !cl_read {
        warn!("sheet: could not read default.cl beside the .trk: grid unknown");
    }
    let car_path = car_folder
        .join("Settings")
        .join(format!("{name}.car"));
    let adjustments = std::fs::read(&car_path)
        .ok()
        .and_then(|b| CarSettings::parse(&b).ok())
        .map(|s| CarAdjustments {
            file: car_path
                .file_name()
                .map(|f| f.to_string_lossy().into_owned())
                .unwrap_or_default(),
            fields: s.len(),
            values: s.sanitized(),
        });
    let librea_format = librea_record_number
        .and_then(|i| tex.as_ref()?.textures.get(i))
        .map(|t| {
            let format = format!("{:?}", t.format);
            if t.palette_index == u32::MAX {
                format!("{format}, no palette")
            } else {
                format!("{format}, palette #{}", t.palette_index)
            }
        });
    let swapped_wheels = car::wheels_with_name_to_opposite(&car);
    let records_without_face = car::records_without_face(&car);
    info!(
        "sheet: frontend {:?}, groups {:?}, settings {:?}, livery {:?}, swapped wheels {:?}, \
         records without faces {:?}",
        frontend
            .as_ref()
            .map(|c| format!("{} / {}", c.team, c.model)),
        groups_cl,
        adjustments.as_ref().map(|a| a.file.clone()),
        librea_format,
        swapped_wheels,
        records_without_face
    );
    commands.insert_resource(MetaCar {
        team,
        file: path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
        librea_record_number,
        librea_name,
        librea_color,
        vertices: car.mesh.vertices.len(),
        faces: car.mesh.faces.len(),
        triangles: drawing_triangles as usize,
        without_material,
        without_cull,
        quads,
        materials: material_list,
        textures: textures.clone(),
        frontend,
        read_frontend,
        groups_cl,
        cl_read,
        adjustments,
        librea_format,
        swapped_wheels,
        records_without_face,
    });
    info!(
        "meta: {name}, file {}, livery {:?}, {} vertices, {} faces, {} triangles, \
         {} without material, {} not culled, textures {:?}",
        path.file_name()
            .map(|s| s.to_string_lossy())
            .unwrap_or_default(),
        librea_record_number,
        car.mesh.vertices.len(),
        car.mesh.faces.len(),
        drawing_triangles,
        without_material,
        without_cull,
        textures
    );

    let mut images_per_texture: std::collections::HashMap<usize, Handle<Image>> =
        std::collections::HashMap::new();
    if let Some(t) = tex.as_ref() {
        for g in &mesh.groups {
            let Some(i) = g.texture else { continue };
            if images_per_texture.contains_key(&i) {
                continue;
            }
            if let Some(img) = car_texture_image(t, i) {
                images_per_texture.insert(i, images.add(img));
            }
        }
    }
    if tex.is_none() {
        warn!(
            "{name}: no {}: textured groups will be grey (smooth ones use the per- \
             vertex colour)",
            tex_path.display()
        );
    }
    for g in &mesh.groups {
        let strip_material = materials.add(car::strip_material(g.strip as usize));
        let image = g.texture.and_then(|i| images_per_texture.get(&i).cloned());
        let texture_material =
            materials.add(car::group_material(g, tex.as_ref(), image, &mask_mode));
        let mesh_strip = meshes.add(car::group_mesh(g, false));
        let mesh_texture = meshes.add(car::group_mesh(g, true));
        let visible = car_view.strips[g.strip as usize] && !car_view.wireframe;
        commands.spawn((
            Mesh3d(mesh_texture.clone()),
            MeshMaterial3d(texture_material.clone()),
            Transform::IDENTITY,
            if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            },
            car::CarGroup {
                strip: g.strip,
                mesh_strip,
                mesh_texture,
                strip_material,
                texture_material,
            },
        ));
    }

    // The 4 wheels. Placement and geometry come from the engine (`Wheel::position_in_world`,
    // `WheelSprite`): a quad in YZ (`DrawObjectQuads`, `0x45fba0`) with the payload's UVs and the
    // car's livery texture (payload `+0x40` = `99 − n`).
    if std::env::var("CAR_WHEELS").map(|v| v != "0").unwrap_or(true) {
        let scale = env_f32("CAR_WHEEL_SCALE").unwrap_or(1.0);
        let forced = std::env::var("CAR_WHEEL_TEX")
            .ok()
            .and_then(|s| s.parse::<usize>().ok());
        let mut positions = Vec::new();
        for r in &car.wheels {
            let [lat, alt, lon] = r.position_in_world();
            let half = r.sprite.side_middle_in_world();
            // Diagnostic: how far the body reaches in x in the wheel's (y, z) window.
            let mut body_x = f32::MIN;
            for i in 0..car.mesh.vertices.len() {
                if let Some(p) = car.mesh.vertex_f32(i) {
                    if (p[1] - alt).abs() <= half && (p[2] - lon).abs() <= half {
                        body_x = body_x.max(p[0].abs());
                    }
                }
            }
            let af = env_f32("CAR_WHEEL_OFFSET")
                .unwrap_or_else(|| r.sprite.offset_to_outside(r.position_q12[0]));
            let x = lat + af.copysign(if lat == 0.0 { 1.0 } else { lat });
            let index = forced.unwrap_or(r.sprite.texture as usize);
            let image = images_per_texture.get(&index).cloned().or_else(|| {
                let t = tex.as_ref()?;
                let img = car_texture_image(t, index)?;
                Some(images.add(img))
            });
            let has_color_key = tex
                .as_ref()
                .and_then(|t| t.textures.get(index))
                .map(|t| t.has_color_key())
                .unwrap_or(false);
            let mat = materials.add(StandardMaterial {
                base_color: Color::srgb(0.75, 0.75, 0.75),
                base_color_texture: image,
                unlit: true,
                cull_mode: None,
                double_sided: true,
                // The sprite background is the `.tex` colour key: the cutout makes the tyre round.
                alpha_mode: if has_color_key {
                    AlphaMode::Mask(0.5)
                } else {
                    AlphaMode::Opaque
                },
                ..default()
            });
            positions.push(format!(
                "{}({lat:.3},{alt:.3},{lon:.3}) side {:.4} offset {af:.4} x {x:.4} body|x| up to \
                 {body_x:.4} (texture {}, UVs {:.4}/{:.4}/{:.4}/{:.4})",
                r.name,
                half,
                index,
                r.sprite.uv[0],
                r.sprite.uv[1],
                r.sprite.uv[2],
                r.sprite.uv[3]
            ));
            commands.spawn((
                Mesh3d(meshes.add(car::wheel_mesh(&r.sprite, scale))),
                MeshMaterial3d(mat),
                Transform::from_translation(Vec3::new(x, alt, lon)),
                car::CarWheel,
                Visibility::Inherited,
            ));
        }
        info!(
            "wheels: {} built (YZ sprite, livery texture, payload UVs): {}",
            car.wheels.len(),
            positions.join(" ")
        );
    }

    // Light: the same as for the track. Body materials are unlit; the light is for the wheels.
    commands.spawn((
        DirectionalLight {
            illuminance: 9000.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.0, 0.7, 0.0)),
    ));
    commands.spawn(AmbientLight {
        brightness: 500.0,
        ..default()
    });
    commands.insert_resource(ClearColor(Color::srgb(0.18, 0.20, 0.24)));

    let center = (mesh.min + mesh.max) * 0.5;
    let radius = mesh.radius;
    let mut view = View {
        focus: center,
        az: 0.9,
        el: 0.5,
        dist: radius * 2.6,
        radius,
        help: true,
    };
    view.frame(center, radius);
    view.dist = radius * 2.6;
    // `CAR_AZ`/`CAR_EL` (radians) fix the camera angle, e.g. for a front capture (`CAR_AZ=4.04`).
    if let Some(a) = std::env::var("CAR_AZ").ok().and_then(|v| v.parse().ok()) {
        view.az = a;
    }
    if let Some(a) = std::env::var("CAR_EL").ok().and_then(|v| v.parse().ok()) {
        view.el = a;
    }
    commands.insert_resource(view);
    commands.spawn((
        Camera3d::default(),
        CameraRenderGraph::new(Core3d),
        // Tells Bevy to draw the panel (UI) with this camera.
        IsDefaultUiCamera,
        Projection::Perspective(PerspectiveProjection {
            fov: 45.0f32.to_radians(),
            near: 0.001,
            far: radius * 50.0,
            ..default()
        }),
        Transform::from_translation(center + Vec3::new(radius * 2.0, radius * 1.4, radius * 2.0))
            .looking_at(center, Vec3::Y),
    ));
    info!(
        "camera: focus {center:?}, radius {radius:.4}, distance {:.4}",
        radius * 2.6
    );

    commands.insert_resource(car_view);
    commands.insert_resource(mesh);

    let hud = create_hud(commands, fonts);
    commands.insert_resource(Hud(hud));
}

/// How many body faces have 4 vertices. Face `i` spans `faces[i+1].first − faces[i].first`.
fn n4_vertex_faces(faces: &[lm24_data::lmcars_body::BodyFace]) -> usize {
    faces
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            if f.first < 0 {
                return false;
            }
            let n = match faces.get(i + 1) {
                Some(next) => next.first - f.first,
                None => f.first,
            };
            n == 4
        })
        .count()
}

/// Which car to draw: `CAR=<LMCARnn|number>`; default: the first. The returned index is always
/// valid for a non-empty list.
fn choose_car(choice: Option<&str>, names: &[String]) -> usize {
    if names.is_empty() {
        return 0;
    }
    choice
        .and_then(|s| {
            let s = s.trim();
            let target = s.to_ascii_uppercase();
            if let Some(i) = names.iter().position(|n| {
                let n = n.to_ascii_uppercase();
                n == target || n == format!("LMCAR{target}")
            }) {
                return Some(i);
            }
            s.parse::<usize>().ok().and_then(|n| n.checked_sub(1))
        })
        .unwrap_or(0)
        .min(names.len() - 1)
}

/// Shows a `.trk` track in 3D, textured with the `.tex` of the same name.
fn show_track(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    images: &mut Assets<Image>,
    fonts: &mut Assets<Font>,
    path: &Path,
) {
    let trk = match lm24_data::trk::TrkFile::open(path) {
        Ok(t) => t,
        Err(e) => {
            error!("could not read {}: {e}", path.display());
            return;
        }
    };
    let track = mount_track(&trk);
    let (n, m) = trk.dims;

    // Track name, which selects the texture map (`lm24_data::tex_map`): the first section name of
    // the `.trk`, or the file name.
    let track_name = trk
        .sections
        .first()
        .map(|s| s.name.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        });

    let tex_path = path.with_extension("tex");
    let tex = match TexFile::open(&tex_path) {
        Ok(t) => Some(t),
        Err(e) => {
            warn!(
                "could not read {} ({e}): the track will be grey, without textures",
                tex_path.display()
            );
            None
        }
    };
    let n_textures = tex.as_ref().map(|t| t.textures.len()).unwrap_or(0);

    info!(
        "{}: grid {n}×{m}, {} cells with a mesh, {} vertices, {} triangles in {} texture groups; \
         box x {:.1}..{:.1}  y {:.1}..{:.1}  z {:.1}..{:.1}; {} textures in {}",
        path.display(),
        trk.cell_meshes().len(),
        track.vertices,
        track.triangles,
        track.groups.len(),
        track.min.x,
        track.max.x,
        track.min.y,
        track.max.y,
        track.min.z,
        track.max.z,
        n_textures,
        tex_path.display()
    );

    let center = (track.min + track.max) * 0.5;
    let radius = ((track.max - track.min).length() * 0.5).max(1.0);

    let gray_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.62, 0.64, 0.68),
        perceptual_roughness: 0.85,
        metallic: 0.0,
        cull_mode: None,
        double_sided: true,
        emissive: LinearRgba::from(Color::srgb(0.18, 0.19, 0.21)),
        ..default()
    });
    // Highlight material: bright orange and unlit, to see a group in context.
    let highlight_material = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.42, 0.05),
        unlit: true,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    let mut drawn_groups = Vec::new();
    let mut with_texture = 0usize;
    let mut min_i = i32::MAX;
    let mut max_i = i32::MIN;
    let map = texture_map(
        &track_name,
        &trk.ids_texture(),
        track.groups.iter().map(|g| g.index),
    );
    let mut corrected = 0usize;
    // Ids left without a texture: drawn grey.
    let mut without_response: Vec<i32> = Vec::new();
    for g in &track.groups {
        let target: Option<usize> = match map.get(&g.index) {
            Some(name) => match tex.as_ref().and_then(|t| resolve_texture(name, t)) {
                Some(i) => {
                    corrected += 1;
                    Some(i)
                }
                None => {
                    warn!("texture map: '{}' is not in the .tex", name);
                    None
                }
            },
            // Without any map the identity is used. With a map, an id without an answer stays grey
            // rather than getting a made-up texture.
            None if map.is_empty() => (g.index >= 0).then_some(g.index as usize),
            None => {
                without_response.push(g.index);
                None
            }
        };
        let texture = tex
            .as_ref()
            .filter(|t| target.is_some_and(|i| i < t.textures.len()))
            .and_then(|t| {
                let i = target?;
                texture_image(t, &t.textures[i])
            });
        let texture_material = match texture {
            Some((image, with_key_color)) => {
                with_texture += 1;
                min_i = min_i.min(g.index);
                max_i = max_i.max(g.index);
                let handle = images.add(image);
                materials.add(StandardMaterial {
                    base_color: Color::WHITE,
                    base_color_texture: Some(handle),
                    perceptual_roughness: 0.9,
                    metallic: 0.0,
                    cull_mode: None,
                    double_sided: true,
                    // Colour-keyed textures (trees, signs, walls) have alpha 0 on those pixels and
                    // are cut out with `Mask`; the rest are opaque.
                    alpha_mode: if with_key_color {
                        AlphaMode::Mask(0.5)
                    } else {
                        AlphaMode::Opaque
                    },
                    ..default()
                })
            }
            None => gray_material.clone(),
        };
        let mesh = meshes.add(group_mesh(g));
        let entity = commands
            .spawn((
                Mesh3d(mesh),
                MeshMaterial3d(texture_material.clone()),
                Visibility::Inherited,
            ))
            .id();
        drawn_groups.push(DrawnGroup {
            index: g.index,
            entity,
            texture_material,
            triangles: g.triangles,
        });
    }
    // Trackside objects (signs, walls). Each is a vertical panel drawn as a billboard
    // (`FUN_00457810`): the width (`+0x06`) applies to both sides and the height (`+0x08`) is a
    // length on the vertical axis.
    if std::env::var("TRK_PANELS").map(|v| v != "0").unwrap_or(true) {
        let boards = lm24_data::edge_objects::boards(&trk);
        let mut by_texture: std::collections::HashMap<i32, Handle<StandardMaterial>> =
            std::collections::HashMap::new();
        let mut drawn = 0usize;
        let mut without_tex = 0usize;
        let mut opaque = 0usize;
        let mut with_key = 0usize;
        for q in &boards {
            let id = q.texture.unwrap_or(-1);
            let material = if let Some(m) = by_texture.get(&id) {
                m.clone()
            } else {
                // A panel's id is already the engine id (`material + 8` = `99 + .tex index`,
                // `0x457a95`), so it does not go through the `.trk` material table (that is for
                // face ids).
                let target: Option<usize> = q
                    .texture
                    .filter(|t| *t >= 99)
                    .map(|t| (t - 99) as usize)
                    .filter(|i| *i < n_textures);
                let m = match (tex.as_ref(), target) {
                    (Some(t), Some(i)) => match texture_image(t, &t.textures[i]) {
                        Some((image, with_key_color)) => {
                            if with_key_color {
                                with_key += 1;
                            }
                            materials.add(StandardMaterial {
                                base_color: Color::WHITE,
                                base_color_texture: Some(images.add(image)),
                                perceptual_roughness: 0.9,
                                metallic: 0.0,
                                cull_mode: None,
                                double_sided: true,
                                // Two things decide the alpha: the texture's colour key (→ cutout)
                                // and the material mode (`+0x07`), where only `0` is opaque.
                                alpha_mode: match (with_key_color, q.opaque()) {
                                    (true, true) => AlphaMode::Mask(0.5),
                                    (true, false) | (false, false) => AlphaMode::Blend,
                                    (false, true) => AlphaMode::Opaque,
                                },
                                ..default()
                            })
                        }
                        None => {
                            without_tex += 1;
                            gray_material.clone()
                        }
                    },
                    _ => {
                        without_tex += 1;
                        gray_material.clone()
                    }
                };
                by_texture.insert(id, m.clone());
                m
            };
            if q.opaque() {
                opaque += 1;
            }
            commands.spawn((
                Mesh3d(meshes.add(panel_mesh(q.width, q.height, q.uv))),
                MeshMaterial3d(material),
                Transform::from_translation(Vec3::from(q.position)),
                EdgePanel,
                Visibility::Inherited,
            ));
            drawn += 1;
        }
        info!(
            "trackside objects: {drawn} panels ({opaque} opaque, {} blended), \
             {without_tex} without texture, {with_key} with a colour key (cut out), {} distinct ids",
            drawn - opaque,
            by_texture.len()
        );
    }

    info!(
        "{with_texture} of {} groups textured (indices {}..{} of {n_textures}); \
         the others are grey{}{}",
        track.groups.len(),
        if min_i == i32::MAX { 0 } else { min_i },
        if max_i == i32::MIN { 0 } else { max_i },
        if corrected > 0 {
            format!("; {corrected} corrected by the texture map (code + TRK_TEX_MAP)")
        } else {
            String::new()
        },
        if map.is_empty() {
            ""
        } else {
            "; (texture map active)"
        }
    );
    if !without_response.is_empty() {
        without_response.sort_unstable();
        without_response.dedup();
        warn!(
            "panel: {} id(s) WITHOUT a texture (no rule or observation): {:?}, \
             left grey on purpose",
            without_response.len(),
            without_response
        );
    }

    // Diagnostic: the track's most used textures and their names.
    let name_of = |i: i32| -> String {
        // If `TRK_TEX_MAP` changes this id, show the name of the texture really drawn.
        if let Some(target) = map.get(&i) {
            if let (Some(t), Some(j)) = (
                tex.as_ref(),
                tex.as_ref().and_then(|t| resolve_texture(target, t)),
            ) {
                return t.textures[j].name();
            }
        }
        tex.as_ref()
            .filter(|t| i >= 0 && (i as usize) < t.textures.len())
            .map(|t| t.textures[i as usize].name())
            .unwrap_or_else(|| "(no texture)".to_string())
    };
    for (title, filter_check) in [
        ("MOST USED", 0u8),
        ("FLAT (ground)", 1),
        ("STANDING (walls/objects)", 2),
    ] {
        let mut list: Vec<(&TextureGroup, usize)> = track
            .groups
            .iter()
            .map(|g| {
                let n = g
                    .normal
                    .iter()
                    .filter(|n| match filter_check {
                        1 => n[1].abs() > 0.9,
                        2 => n[1].abs() < 0.3,
                        _ => true,
                    })
                    .count();
                (g, n)
            })
            .filter(|(_, n)| *n > 0)
            .collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        println!("  {title}:");
        for (g, n) in list.iter().take(6) {
            let (mut umin, mut umax, mut vmin, mut vmax) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            for uv in &g.uvs {
                umin = umin.min(uv[0]);
                umax = umax.max(uv[0]);
                vmin = vmin.min(uv[1]);
                vmax = vmax.max(uv[1]);
            }
            println!(
                // `n` counts face vertices (3 per triangle).
                "    index {:>3}: {:>5} triangles  u {:.2}..{:.2}  v {:.2}..{:.2}  {}",
                g.index,
                n / 3,
                umin,
                umax,
                vmin,
                vmax,
                name_of(g.index)
            );
        }
    }

    commands.spawn((
        DirectionalLight {
            illuminance: 6500.0,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -1.15, 0.55, 0.0)),
    ));
    commands.spawn(AmbientLight {
        brightness: 350.0,
        ..default()
    });

    // Sky and fog from the weather (switched at run time with `C`/`V`).
    //
    // - Fog: `FogR`, `FogG`, `FogB` and `FogDist` of the `WCOND` that `RunLevelScript` (`0x48a430`)
    //   passes to `g_dwGfxSetFogColour`/`g_dwGfxSetFogDistance`.
    // - Sky: the clear colour (`slot 31`) of the `.coN` named in `colours.txt`.
    let data = path.parent().and_then(|p| p.parent());
    let set = data
        .map(|d| d.join("Colour"))
        .filter(|p| p.is_dir())
        .and_then(
            |dir| match lm24_data::colour::ColourSet::load(&dir) {
                Ok(s) => Some(s),
                Err(e) => {
                    warn!("sky: could not read {} ({e})", dir.display());
                    None
                }
            },
        );
    let mut conditions: Vec<WeatherCondition> = Vec::new();
    let ws_path = data
        .map(|d| d.join("Weather").join("june.ws"))
        .filter(|p| p.is_file());
    match ws_path {
        Some(ws_path) => match lm24_data::ws::WeatherScript::open(&ws_path) {
            Ok(ws) => {
                for c in &ws.conditions {
                    let name = c
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("condition {}", c.index));
                    let sky = set.as_ref().and_then(|s| {
                        let target = name.to_ascii_lowercase();
                        let i = s.indices().into_iter().find(|i| {
                            s.name(*i)
                                .map(|n| n.to_ascii_lowercase().contains(&target))
                                .unwrap_or(false)
                        })?;
                        let rgb = s.get(i)?.rgb_at(31)?;
                        info!(
                            "sky: \"{name}\" → track.co{i} \"{}\" — slot 31 rgb({}, {}, {})",
                            s.name(i).unwrap_or("?"),
                            rgb.r,
                            rgb.g,
                            rgb.b
                        );
                        Some(Color::srgb_u8(rgb.r, rgb.g, rgb.b))
                    });
                    conditions.push(WeatherCondition {
                        name,
                        fog: (c.fog_r, c.fog_g, c.fog_b),
                        dist: c.fog_distance.max(1.0),
                        // Without a `.coN` the sky takes the fog colour.
                        sky: sky.unwrap_or(Color::srgb_u8(c.fog_r, c.fog_g, c.fog_b)),
                    });
                }
            }
            Err(e) => warn!("weather: could not read {} ({e})", ws_path.display()),
        },
        None => info!("weather: no Data\\Weather\\june.ws beside the track"),
    }

    if conditions.is_empty() {
        warn!("weather: no conditions: fixed sky and no fog");
        commands.insert_resource(ClearColor(Color::srgb(0.35, 0.55, 0.85)));
        commands.insert_resource(Weather::default());
    } else {
        let idx = std::env::var("TRK_WEATHER")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            .min(conditions.len() - 1);
        // `TRK_WEATHER_STEP=<n>` advances `n` conditions at startup, with the same arithmetic as
        // `C`/`V`.
        let idx = match std::env::var("TRK_WEATHER_STEP")
            .ok()
            .and_then(|v| v.parse::<isize>().ok())
        {
            Some(this_step) => {
                let new = (idx as isize + this_step).rem_euclid(conditions.len() as isize) as usize;
                info!(
                    "weather: TRK_WEATHER_STEP={this_step} → {idx} + {this_step} = {new} (wraps around)"
                );
                new
            }
            None => idx,
        };
        let c = conditions[idx].clone();
        info!(
            "weather: condition {}/{n} \"{}\", fog rgb({}, {}, {}) at {:.2} u; \
             C = next, V = previous",
            idx + 1,
            c.name,
            c.fog.0,
            c.fog.1,
            c.fog.2,
            c.dist,
            n = conditions.len()
        );
        commands.insert_resource(ClearColor(c.sky));
        let fog = commands
            .spawn(DistanceFog {
                color: Color::srgb_u8(c.fog.0, c.fog.1, c.fog.2),
                directional_light_color: Color::NONE,
                directional_light_exponent: 30.0,
                falloff: FogFalloff::Linear {
                    start: c.dist * 0.15,
                    end: c.dist,
                },
            })
            .id();
        commands.insert_resource(Weather {
            conditions,
            current: idx,
            fog: Some(fog),
        });
    }

    // Alignment with the `.ls` (script cameras): gives the starting point.
    let ls_path = path.with_extension("ls");
    let mut start = None;
    match LevelScript::open(&ls_path) {
        Ok(ls) => {
            let points: Vec<(f32, f32)> = ls
                .commands
                .iter()
                .filter(|c| c.keyword.starts_with("CAMERA"))
                .filter_map(|c| {
                    let x = c.args.first()?.parse::<f32>().ok()? / 4096.0;
                    let z = c.args.get(2)?.parse::<f32>().ok()? / 4096.0;
                    Some((x, z))
                })
                .collect();
            match align_with_ls(&points, &track.cells) {
                Some((dx, dz, error)) => {
                    info!(
                        "aligned with {}: offset ({dx:.1}, {dz:.1}), mean error {error:.1} \
                         units ({} script cameras)",
                        ls_path.display(),
                        points.len()
                    );
                    if points.len() >= 2 {
                        start = Some((
                            (points[0].0 + dx, points[0].1 + dz),
                            (points[1].0 + dx, points[1].1 + dz),
                        ));
                    }
                }
                None => warn!("the .ls has no cameras: no starting point"),
            }
        }
        Err(e) => warn!(
            "could not read {} ({e}): not aligned with the script",
            ls_path.display()
        ),
    }

    let mut view = View {
        focus: center,
        az: std::f32::consts::FRAC_PI_4,
        el: 0.7,
        dist: radius * 2.0,
        radius,
        help: true,
    };
    view.frame(center, radius);
    commands.insert_resource(view);
    let names: Vec<String> = {
        let mut v: Vec<String> = tex
            .as_ref()
            .map(|t| t.textures.iter().map(|x| x.name()).collect())
            .unwrap_or_default();
        // The `.trk` id is not the position in the `.tex`, so the texture map is applied here too
        // for the panel to show the right name.
        if let Some(t) = tex.as_ref() {
            for (id, target) in &map {
                if let (Some(j), true) = (resolve_texture(target, t), *id >= 0) {
                    let idx = *id as usize;
                    if idx >= v.len() {
                        v.resize(idx + 1, String::new());
                    }
                    v[idx] = t.textures[j].name();
                }
            }
        }
        v
    };
    commands.insert_resource(Debug {
        cells: track.cells,
        selected: 0,
        groups: drawn_groups,
        gray_material,
        highlight_material,
        highlight: true,
        isolated: None,
        only_geometry: false,
        names,
        start,
        by_update: false,
    });
    commands.spawn((
        Camera3d::default(),
        CameraRenderGraph::new(Core3d),
        // Tells Bevy to draw the panel (UI) with this camera.
        IsDefaultUiCamera,
        Transform::from_translation(center + Vec3::new(1.0, 0.8, 1.0).normalize() * radius * 2.0)
            .looking_at(center, Vec3::Y),
    ));

    let hud = create_hud(commands, fonts);
    commands.insert_resource(Hud(hud));
}

/// If `LM24_SCREENSHOT=<file>` is set, captures what Bevy drew after about 1 s and saves it as PNG.
fn capture_if_requested(mut commands: Commands, mut frames: Local<u32>) {
    let Ok(destination) = std::env::var("LM24_SCREENSHOT") else {
        return;
    };
    *frames += 1;
    if *frames == 300 {
        let destination = PathBuf::from(destination);
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(destination.clone()));
        info!("capture requested to {}", destination.display());
    }
}


/// View state (camera) and debug switches.
#[derive(Resource)]
struct View {
    /// The point the camera orbits.
    focus: Vec3,
    /// Azimuth and elevation (radians) and distance.
    az: f32,
    el: f32,
    dist: f32,
    /// Track radius, to limit the zoom and to frame the view.
    radius: f32,
    /// `false` hides the help panel.
    help: bool,
}

impl View {
    /// Frames the whole track.
    fn frame(&mut self, center: Vec3, radius: f32) {
        self.focus = center;
        self.radius = radius;
        self.dist = radius * 2.0;
        self.az = std::f32::consts::FRAC_PI_4;
        self.el = 0.7;
    }

    fn position(&self) -> Vec3 {
        let dir = Vec3::new(
            self.az.cos() * self.el.cos(),
            self.el.sin(),
            self.az.sin() * self.el.cos(),
        );
        self.focus + dir * self.dist
    }
}

/// A grid cell with a mesh.
struct InfoCell {
    row: u32,
    col: u32,
    center: Vec3,
    vertices: usize,
    triangles: u32,
    /// Texture indices used by this cell.
    textures: Vec<i32>,
}

/// A drawn group of triangles sharing a texture.
struct DrawnGroup {
    index: i32,
    entity: Entity,
    texture_material: Handle<StandardMaterial>,
    triangles: u32,
}

/// What the debug menu needs to know about the drawn track.
#[derive(Resource)]
struct Debug {
    cells: Vec<InfoCell>,
    selected: usize,
    groups: Vec<DrawnGroup>,
    gray_material: Handle<StandardMaterial>,
    /// Highlight material for the selected group.
    highlight_material: Handle<StandardMaterial>,
    /// `Some(k)` = only group `k` is drawn, or highlighted when `highlight` is on.
    isolated: Option<usize>,
    /// `true` = the isolated group is highlighted (orange) instead of hiding the others.
    highlight: bool,
    /// `true` = all grey, to see the geometry.
    only_geometry: bool,
    names: Vec<String>,
    /// The first and second cameras of the `.ls`, aligned with the track: start point and
    /// direction.
    start: Option<((f32, f32), (f32, f32))>,
    /// Materials and visibility need to be applied again.
    by_update: bool,
}

/// The loaded track and its neighbours (for `K`/`J`).
#[derive(Resource)]
struct CurrentTrack {
    path: std::path::PathBuf,
    /// Tracks found in the same `Data` folder (`Data\track*\track*.trk`), in order.
    list: Vec<std::path::PathBuf>,
    index: usize,
}

impl CurrentTrack {
    fn new(path: &std::path::Path) -> Self {
        let list = tracks_to_side(path);
        let index = list.iter().position(|p| p == path).unwrap_or(0);
        Self {
            path: path.to_path_buf(),
            list,
            index,
        }
    }

    /// The track `this_step` positions ahead (or behind), wrapping around.
    fn neighbor(&self, this_step: isize) -> Option<&std::path::Path> {
        if self.list.len() < 2 {
            return None;
        }
        let n = self.list.len() as isize;
        let i = (self.index as isize + this_step).rem_euclid(n) as usize;
        self.list.get(i).map(|p| p.as_path())
    }

    fn name(&self) -> String {
        self.path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// The cars of `lmcars.trk` and which one is drawn (car mode only, for `]`/`[`).
#[derive(Resource)]
struct CurrentCar {
    path: std::path::PathBuf,
    names: Vec<String>,
    idx: usize,
}

impl CurrentCar {
    fn name(&self) -> String {
        self.names
            .get(self.idx)
            .cloned()
            .unwrap_or_else(|| "(no name)".to_string())
    }

    /// Index of the car `this_step` positions ahead (wrapping around), or `None` without cars.
    fn neighbor(&self, this_step: isize) -> Option<usize> {
        if self.names.is_empty() {
            return None;
        }
        let n = self.names.len() as isize;
        Some((self.idx as isize + this_step).rem_euclid(n) as usize)
    }
}

/// Metadata of the drawn car for the panel (`H`). Car mode only, so the panel reads it as an
/// `Option`.
#[derive(Resource, Clone)]
struct MetaCar {
    /// Team/model from `lmcars.ls`, when filled in.
    team: Option<String>,
    file: String,
    /// Livery record in `lmcars.tex` (`99 − n`), texture name and mean colour.
    librea_record_number: Option<usize>,
    librea_name: Option<String>,
    librea_color: Option<(u8, u8, u8)>,
    /// Body counts: vertices, faces, triangles, faces without material, faces without culling, and
    /// the texture indices used.
    vertices: usize,
    faces: usize,
    triangles: usize,
    without_material: usize,
    without_cull: usize,
    quads: usize,
    materials: usize,
    textures: Vec<i32>,
    /// The car's row in the `frontend.dll` table (44 cars with team, model and 4 bars). `None` =
    /// not one of the 44.
    frontend: Option<FrontendCar>,
    /// Whether the `frontend.dll` table was read.
    read_frontend: bool,
    /// The `default.cl` groups that include this car. The original only reads g0 (`FUN_004478f0`).
    groups_cl: Vec<String>,
    cl_read: bool,
    /// The `.car` settings (27 fields, clamped like the original) and the file.
    adjustments: Option<CarAdjustments>,
    librea_format: Option<String>,
    /// Wheels whose name disagrees with their position.
    swapped_wheels: Vec<String>,
    /// Material records without any face.
    records_without_face: Vec<usize>,
}

/// A car's settings (`Settings\LMCARnn.car`) after the original's reading rule: 27 fields clamped
/// to `[MIN, MAX]` (see `lm24_data::car_settings`).
#[derive(Clone)]
struct CarAdjustments {
    file: String,
    /// How many fields the file had (27 = 108 B or 26 = 104 B).
    fields: usize,
    values: [i32; car_settings::FIELDS],
}

/// The car number in a section name: `LMCAR07` → `Some(7)`. This is the index used by the
/// `frontend.dll` table (`car × 0x10a`) and the `.cl` files.
fn car_number(name: &str) -> Option<u32> {
    name.strip_prefix("LMCAR")
        .or_else(|| name.strip_prefix("lmcar"))
        .and_then(|n| n.parse().ok())
}

/// Panel line for the frontend table: team/model and the 4 bars. `read` tells a missing `.dll` from
/// a car outside the 44 (20, 73, 75, 80, 81).
fn frontend_line(frontend: Option<&FrontendCar>, read: bool) -> String {
    match (read, frontend) {
        (false, _) => "frontend: (could not read Bin\\frontend.dll, the table of 44 cars)".to_string(),
        (true, Some(c)) => format!(
            "frontend: {} / {} - Speed {} / Accel {} / Handling {} / Brake {}",
            c.team, c.model, c.speed, c.acceleration, c.stability, c.braking
        ),
        (true, None) => {
            "frontend: not in the table of 44 (only 20, 73, 75, 80 and 81)".to_string()
        }
    }
}

/// Panel line for the grid: the `default.cl` groups with this car. The original only reads g0 (`LE
/// MANS RACE`, 24 cars).
fn grid_line(groups: &[String], read: bool) -> String {
    if !read {
        return "grid: (could not read default.cl)".to_string();
    }
    if groups.is_empty() {
        return "grid: in no default.cl group".to_string();
    }
    let no_g0 = groups.iter().any(|g| g.starts_with("g0 "));
    format!(
        "grid: {}{}",
        groups.join(", "),
        if no_g0 {
            "   (g0 = the group the game loads)"
        } else {
            "   (outside g0, the only group the game reads)"
        }
    )
}

/// Panel line for the `.car` settings, with the original's readings: `rpm = field >> 12`
/// (`car_fields::rpm`), power by `FUN_00486360` (`car_fields::power`), one gear less when field 20
/// is at its minimum (`LMCAR68`/`LMCAR72`) and the AI factor in Q12 (`field 26 / 4096`).
fn adjustment_line(adjustments: Option<&CarAdjustments>) -> String {
    let Some(a) = adjustments else {
        return "settings: no .car, the game uses default.car or the middle of [min,max]"
            .to_string();
    };
    let v = &a.values;
    let gears = if v[20] == car_settings::MIN[20] { 5 } else { 6 };
    let tire = ["HARD", "SOFT", "INTERS", "WETS"]
        .get(v[10].clamp(0, 3) as usize)
        .copied()
        .unwrap_or("?");
    format!(
        "settings: {} ({} fields), {} gears, tyre {}, brakes {}, rpm {}/{}/{}, power {} \
         (formula), AI {:.2}",
        a.file,
        a.fields,
        gears,
        tire,
        v[8],
        car_fields::rpm(v[22]),
        car_fields::rpm(v[23]),
        car_fields::rpm(v[24]),
        car_fields::power(v[12]),
        v[26] as f32 / 4096.0
    )
}

/// The readable name of a `CAR <LMCARnn> <name>` line of `lmcars.ls`. The file's default value is
/// the placeholder `< ... >`, which gives `None`.
fn car_ls_name(args: &[String]) -> Option<String> {
    let name = args.get(1)?;
    if name.is_empty() || name == "<" {
        None
    } else {
        Some(name.clone())
    }
}

/// A car's team/model, looked up in the `CAR` lines of `lmcars.ls`.
fn ls_team(ls: &LevelScript, car_name: &str) -> Option<String> {
    ls.with("CAR")
        .find(|c| {
            c.args
                .first()
                .is_some_and(|a| a.eq_ignore_ascii_case(car_name))
        })
        .and_then(|c| car_ls_name(&c.args))
}

/// The livery record of `LMCARnn` in `lmcars.tex`: `99 − n` (record names `CarGroup{n}` are in
/// descending order).
fn librea_record(car_name: &str) -> Option<usize> {
    let n: usize = car_name
        .strip_prefix("LMCAR")
        .or_else(|| car_name.strip_prefix("lmcar"))?
        .parse()
        .ok()?;
    Some(99usize.saturating_sub(n))
}

/// The active weather: the `.ws` conditions matched with their sky colour (`.coN`), switched with
/// `C`/`V`.
#[derive(Resource, Default)]
struct Weather {
    /// One entry per `.ws` condition, in order.
    conditions: Vec<WeatherCondition>,
    current: usize,
    /// The `DistanceFog` entity, updated rather than recreated.
    fog: Option<Entity>,
}

/// A weather condition, ready to draw.
#[derive(Clone)]
struct WeatherCondition {
    /// Condition name (`Sunny`, `Stormy`, …).
    name: String,
    /// Fog colour: `FogR`/`FogG`/`FogB` of the `WCOND`.
    fog: (u8, u8, u8),
    /// Fog distance: `FogDist` of the `WCOND`.
    dist: f32,
    /// Sky colour: the clear of the `.coN` (`slot 31`).
    sky: Color,
}

/// `C` / `V`: changes the weather condition (sky + fog).
fn weather_keys(
    keys: Res<ButtonInput<KeyCode>>,
    weather: Option<ResMut<Weather>>,
    mut background_color: ResMut<ClearColor>,
    mut fogs: Query<&mut DistanceFog>,
) {
    let Some(mut weather) = weather else { return };
    let n = weather.conditions.len();
    if n == 0 {
        return;
    }
    let this_step: isize = if keys.just_pressed(KeyCode::KeyC) {
        1
    } else if keys.just_pressed(KeyCode::KeyV) {
        -1
    } else {
        return;
    };
    weather.current = (weather.current as isize + this_step).rem_euclid(n as isize) as usize;
    let c = weather.conditions[weather.current].clone();
    background_color.0 = c.sky;
    if let Some(e) = weather.fog {
        if let Ok(mut f) = fogs.get_mut(e) {
            f.color = Color::srgb_u8(c.fog.0, c.fog.1, c.fog.2);
            f.falloff = FogFalloff::Linear {
                start: c.dist * 0.15,
                end: c.dist,
            };
        }
    }
    info!(
        "weather: condition {}/{n} \"{}\", fog rgb({}, {}, {}) at {:.2} u (C = next, V = previous)",
        weather.current + 1,
        c.name,
        c.fog.0,
        c.fog.1,
        c.fog.2,
        c.dist
    );
}

/// All tracks beside this one (`...\Data\track*\track*.trk`), in order.
fn tracks_to_side(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    if let Some(data) = path.parent().and_then(|p| p.parent()) {
        if let Ok(dir) = std::fs::read_dir(data) {
            for e in dir.flatten() {
                let folder = e.path();
                if !folder.is_dir() {
                    continue;
                }
                let name = folder
                    .file_name()
                    .map(|s| s.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !name.starts_with("track") {
                    continue;
                }
                if let Ok(inner) = std::fs::read_dir(&folder) {
                    for f in inner.flatten() {
                        let fp = f.path();
                        let is_trk = fp
                            .extension()
                            .map(|x| x.eq_ignore_ascii_case("trk"))
                            .unwrap_or(false);
                        if is_trk && fp.is_file() {
                            out.push(fp);
                        }
                    }
                }
            }
        }
    }
    out.sort();
    if out.is_empty() {
        out.push(path.to_path_buf());
    }
    out
}

/// Reopens the application with another track.
///
/// Rather than tearing down the scene in memory, it starts its own executable again with the new
/// track and exits.
fn swap_from_track(new: &std::path::Path, weather: usize) {
    match std::env::current_exe() {
        Ok(exe) => match std::process::Command::new(exe)
            .arg(new)
            .env("TRK_WEATHER", weather.to_string())
            .spawn()
        {
            Ok(_) => {
                info!("panel: opening {}, restarting the application", new.display());
                std::process::exit(0);
            }
            Err(e) => error!("panel: could not restart with the new track: {e}"),
        },
        Err(e) => error!("panel: could not find the executable path: {e}"),
    }
}

/// Reopens the application with another car of the same `lmcars.trk`, by starting its own
/// executable with `CAR=<name>`.
fn swap_from_car(path: &std::path::Path, name: &str) {
    match std::env::current_exe() {
        Ok(exe) => match std::process::Command::new(exe)
            .arg(path)
            .env("CAR", name)
            .spawn()
        {
            Ok(_) => {
                info!("panel: opening car {name}, restarting the application");
                std::process::exit(0);
            }
            Err(e) => error!("panel: could not restart with the new car: {e}"),
        },
        Err(e) => error!("panel: could not find the executable path: {e}"),
    }
}

#[derive(Resource)]
struct Hud(Entity);

/// Creates the panel (dark background + text) in the top left corner.
fn create_hud(commands: &mut Commands, fonts: &mut Assets<Font>) -> Entity {
    // A system font (no assets in the repository).
    let bytes = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\arial.ttf"));
    let font = match &bytes {
        Ok(b) => {
            info!("panel: system font, {} bytes", b.len());
            Some(fonts.add(Font::from_bytes(b.clone())))
        }
        Err(e) => {
            warn!("panel: could not read any system font ({e}): no panel text");
            None
        }
    };
    let entity = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(8.0),
                top: Val::Px(8.0),
                padding: UiRect::all(Val::Px(8.0)),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.72)),
            Text::new("lm24 — debug menu (H hides)"),
            TextFont {
                font: FontSource::Handle(font.unwrap_or_default()),
                font_size: FontSize::Px(13.0),
                ..default()
            },
            TextColor(Color::srgb(0.92, 0.95, 1.0)),
        ))
        .id();
    info!("panel: entity {entity:?} created");
    entity
}

/// Panel keys: help, textures, geometry, presets, cells. Menu resources only exist in `.trk` mode;
/// in other modes these systems must do nothing.
#[allow(clippy::too_many_arguments)]
fn panel_keys(
    keys: Res<ButtonInput<KeyCode>>,
    view: Option<ResMut<View>>,
    dep: Option<ResMut<Debug>>,
    track: Option<Res<CurrentTrack>>,
    weather: Option<Res<Weather>>,
    car: Option<Res<CurrentCar>>,
    view_car: Option<ResMut<car::CarView>>,
) {
    // `K` / `J`: change track.
    if let Some(track) = track {
        let this_step: isize = if keys.just_pressed(KeyCode::KeyK) {
            1
        } else if keys.just_pressed(KeyCode::KeyJ) {
            -1
        } else {
            0
        };
        if this_step != 0 {
            match track.neighbor(this_step) {
                Some(fresh) => {
                    let fresh = fresh.to_path_buf();
                    let weather = weather.as_ref().map(|c| c.current).unwrap_or(0);
                    swap_from_track(&fresh, weather);
                }
                None => info!("panel: only one track in the folder, no neighbour to open"),
            }
        }
    }

    // `]` / `[`: change car (car mode; in track mode these select cells).
    if let Some(car) = car {
        let this_step: isize = if keys.just_pressed(KeyCode::BracketRight) {
            1
        } else if keys.just_pressed(KeyCode::BracketLeft) {
            -1
        } else {
            0
        };
        if this_step != 0 {
            if let Some(new) = car.neighbor(this_step) {
                let name = car.names[new].clone();
                let path = car.path.clone();
                swap_from_car(&path, &name);
            }
        }
    }

    // Car drawing keys (car mode only): strips and inspection.
    if let Some(mut cv) = view_car {
        let mut moved = false;
        for (key, strip) in [
            (KeyCode::Digit6, 0usize),
            (KeyCode::Digit7, 1),
            (KeyCode::Digit8, 2),
            (KeyCode::Digit9, 3),
        ] {
            if keys.just_pressed(key) {
                cv.alternate_strip(strip);
                info!(
                    "car: strip {strip} {} — {}",
                    if cv.strips[strip] { "ON" } else { "off" },
                    cv.state_line()
                );
                moved = true;
            }
        }
        if keys.just_pressed(KeyCode::KeyE) {
            let turn_on = !cv.strips.iter().all(|f| *f);
            cv.set_all(turn_on);
            info!(
                "car: strips {} — {}",
                if turn_on { "ALL ON" } else { "all off" },
                cv.state_line()
            );
            moved = true;
        }
        if keys.just_pressed(KeyCode::KeyG) {
            cv.color_per_strip = !cv.color_per_strip;
            info!(
                "car: {} — {}",
                if cv.color_per_strip {
                    "COLOUR PER STRIP"
                } else {
                    "TEXTURES (`lmcars.tex`)"
                },
                cv.state_line()
            );
            moved = true;
        }
        if keys.just_pressed(KeyCode::KeyX) {
            cv.wireframe = !cv.wireframe;
            info!(
                "car: {}",
                if cv.wireframe {
                    "WIREFRAME (edges only)"
                } else {
                    "solid"
                }
            );
            moved = true;
        }
        if keys.just_pressed(KeyCode::KeyB) {
            cv.normal = !cv.normal;
            info!(
                "car: normals {}",
                if cv.normal { "ON" } else { "off" }
            );
            moved = true;
        }
        if moved {
            cv.set_changed();
        }
    }

    // Only the view is required here: it exists in both modes. `Debug` only exists in track mode,
    // so its guard comes after `H` and the camera presets.
    let Some(mut view) = view else {
        return;
    };

    // `H`: shows or hides the command menu.
    if keys.just_pressed(KeyCode::KeyH) {
        view.help = !view.help;
        info!(
            "panel: help {}",
            if view.help { "on" } else { "off" }
        );
    }

    // Camera presets (`1`/`2`/`3`/`0`/`R`), in both modes.
    if keys.just_pressed(KeyCode::Digit1) {
        view.el = 1.5;
    }
    if keys.just_pressed(KeyCode::Digit2) {
        view.el = 0.08;
    }
    if keys.just_pressed(KeyCode::Digit3) {
        view.el = 0.6;
        view.az = 0.785;
    }
    if keys.just_pressed(KeyCode::Digit0) || keys.just_pressed(KeyCode::KeyR) {
        let (c, r) = (view.focus, view.radius);
        view.frame(c, r);
    }

    // From here on, the track menu (textures, cells, isolation).
    let Some(mut dep) = dep else {
        return;
    };
    let more = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if keys.just_pressed(KeyCode::KeyU) {
        dep.only_geometry = !dep.only_geometry;
        dep.by_update = true;
        info!(
            "panel: textures {}",
            if dep.only_geometry {
                "OFF (geometry only)"
            } else {
                "on"
            }
        );
    }
    // L: switches between highlight (the selected group turns orange, the rest stays visible) and
    // isolation (only the selected group is drawn).
    if keys.just_pressed(KeyCode::KeyL) {
        dep.highlight = !dep.highlight;
        dep.by_update = true;
        info!(
            "panel: mode {}",
            if dep.highlight {
                "HIGHLIGHT (selection in orange, the rest visible)"
            } else {
                "ISOLATE (hides the rest)"
            }
        );
    }
    // T / Shift+T: isolate the next/previous texture and jump to a cell that uses it.
    if keys.just_pressed(KeyCode::KeyT) {
        if dep.groups.is_empty() {
            dep.isolated = None;
        } else {
            let n = dep.groups.len();
            dep.isolated = match dep.isolated {
                None => Some(if more { n - 1 } else { 0 }),
                Some(k) => {
                    let next = if more { (k + n - 1) % n } else { (k + 1) % n };
                    if next == 0 && !more {
                        None
                    } else if next == n - 1 && more {
                        None
                    } else {
                        Some(next)
                    }
                }
            };
            dep.by_update = true;
            match dep.isolated {
                Some(k) => {
                    if let Some(g) = dep.groups.get(k) {
                        let name = dep
                            .names
                            .get(g.index.max(0) as usize)
                            .cloned()
                            .unwrap_or_else(|| "(no name)".to_string());
                        info!(
                            "panel: isolated texture {} of {}, index {} '{}' ({} triangles)",
                            k + 1,
                            dep.groups.len(),
                            g.index,
                            name,
                            g.triangles
                        );
                    }
                }
                None => info!("panel: no isolation (all textures)"),
            }
            if let Some(k) = dep.isolated {
                if let Some(index) = dep.groups.get(k).map(|g| g.index) {
                    if let Some(c) = dep
                        .cells
                        .iter()
                        .position(|c| c.textures.contains(&index))
                    {
                        dep.selected = c;
                        view.focus = dep.cells[c].center;
                        view.dist = (view.radius * 0.5).max(6.0);
                    }
                }
            }
        }
    }
    // `,` and `.`: jump 10 groups.
    let skip_behind = keys.just_pressed(KeyCode::Comma);
    let skip_front = keys.just_pressed(KeyCode::Period);
    if (skip_behind || skip_front) && !dep.groups.is_empty() {
        let n = dep.groups.len();
        let current = dep.isolated.unwrap_or(0);
        let new = if skip_front {
            (current + 10).min(n - 1)
        } else {
            current.saturating_sub(10)
        };
        dep.isolated = Some(new);
        dep.by_update = true;
        if let Some(g) = dep.groups.get(new) {
            let name = dep
                .names
                .get(g.index.max(0) as usize)
                .cloned()
                .unwrap_or_else(|| "(no name)".to_string());
            info!(
                "panel: isolated texture {} of {}, index {} '{}' ({} triangles)",
                new + 1,
                n,
                g.index,
                name,
                g.triangles
            );
            if let Some(c) = dep
                .cells
                .iter()
                .position(|c| c.textures.contains(&g.index))
            {
                dep.selected = c;
                view.focus = dep.cells[c].center;
                view.dist = (view.radius * 0.5).max(6.0);
            }
        }
    }

    // Next (`N`) / previous (`M`) cell; `[`/`]` and `PageUp`/`PageDown` also work.
    let previous = keys.just_pressed(KeyCode::KeyM)
        || keys.just_pressed(KeyCode::BracketLeft)
        || keys.just_pressed(KeyCode::PageUp);
    let next = keys.just_pressed(KeyCode::KeyN)
        || keys.just_pressed(KeyCode::BracketRight)
        || keys.just_pressed(KeyCode::PageDown);
    if (previous || next) && !dep.cells.is_empty() {
        // With an isolated texture, only visit the cells that use it.
        let filter_check: Option<i32> = dep.isolated.and_then(|k| dep.groups.get(k)).map(|g| g.index);
        let mut list: Vec<usize> = dep
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| filter_check.map_or(true, |t| c.textures.contains(&t)))
            .map(|(i, _)| i)
            .collect();
        if list.is_empty() {
            list = (0..dep.cells.len()).collect();
        }
        let pos = list.iter().position(|&i| i == dep.selected).unwrap_or(0);
        let fresh = if previous {
            (pos + list.len() - 1) % list.len()
        } else {
            (pos + 1) % list.len()
        };
        dep.selected = list[fresh];
        if let Some(c) = dep.cells.get(dep.selected) {
            let names: Vec<String> = c
                .textures
                .iter()
                .map(|i| {
                    dep.names
                        .get((*i).max(0) as usize)
                        .cloned()
                        .unwrap_or_else(|| "?".to_string())
                })
                .collect();
            view.focus = c.center;
            view.dist = (view.radius * 0.35).max(4.0);
            info!(
                "panel: cell {} of {}, Z{}-X{} ({} triangles; textures: {}){}",
                dep.selected + 1,
                dep.cells.len(),
                c.col,
                c.row,
                c.triangles,
                names.join(", "),
                if filter_check.is_some() {
                    " [only cells using the isolated texture]"
                } else {
                    ""
                }
            );
        }
    }
    // F: focus the selected cell.
    if keys.just_pressed(KeyCode::KeyF) {
        if let Some(c) = dep.cells.get(dep.selected) {
            view.focus = c.center;
            view.dist = (view.radius * 0.35).max(4.0);
            info!(
                "panel: focus on cell Z{}-X{} at ({:.1}, {:.1}, {:.1})",
                c.col, c.row, c.center.x, c.center.y, c.center.z
            );
        }
    }
    // P: view from the start (first `.ls` camera), along the track at car height.
    if keys.just_pressed(KeyCode::KeyP) {
        if let Some((p0, p1)) = dep.start {
            let (fx, fz) = (p1.0 - p0.0, p1.1 - p0.1);
            let mut best = (p0, f32::MAX);
            for c in &dep.cells {
                let d = (c.center.x - p0.0).powi(2) + (c.center.z - p0.1).powi(2);
                if d < best.1 {
                    best = ((c.center.x, c.center.z), d);
                }
            }
            let ground = dep
                .cells
                .iter()
                .min_by(|a, b| {
                    let from = (a.center.x - p0.0).powi(2) + (a.center.z - p0.1).powi(2);
                    let db = (b.center.x - p0.0).powi(2) + (b.center.z - p0.1).powi(2);
                    from.total_cmp(&db)
                })
                .map(|c| c.center.y)
                .unwrap_or(-2.5);
            view.focus = Vec3::new(p0.0, ground, p0.1);
            view.az = (-fz).atan2(-fx);
            view.el = 0.12;
            view.dist = 9.0;
            info!(
                "panel: start view from ({:.1}, {:.1}) towards ({:.1}, {:.1}); ground y={:.2}",
                p0.0, p0.1, p1.0, p1.1, ground
            );
        } else {
            info!("panel: no starting point (the .ls gave no cameras)");
        }
    }
}

fn camera_keys(
    keys: Res<ButtonInput<KeyCode>>,
    time: Res<Time>,
    view: Option<ResMut<View>>,
) {
    let Some(mut view) = view else {
        return;
    };
    let dt = time.delta_secs();
    let fast = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        4.0
    } else {
        1.0
    };
    let vel_orbit = 1.6 * dt;
    if keys.pressed(KeyCode::ArrowLeft) {
        view.az -= vel_orbit;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        view.az += vel_orbit;
    }
    if keys.pressed(KeyCode::ArrowUp) {
        view.el = (view.el + vel_orbit).min(1.55);
    }
    if keys.pressed(KeyCode::ArrowDown) {
        view.el = (view.el - vel_orbit).max(0.02);
    }
    let vel_zoom = 0.9 * dt;
    if keys.pressed(KeyCode::Equal) || keys.pressed(KeyCode::NumpadAdd) {
        view.dist = (view.dist * (1.0 - vel_zoom)).max(view.radius * 0.02);
    }
    if keys.pressed(KeyCode::Minus) || keys.pressed(KeyCode::NumpadSubtract) {
        view.dist = (view.dist * (1.0 + vel_zoom)).min(view.radius * 40.0);
    }

    // WASD/Space/Ctrl move the target and the camera follows. `front` is the camera direction
    // flattened on the horizontal plane.
    let look = view.focus - view.position();
    let front = Vec3::new(look.x, 0.0, look.z).normalize_or_zero();
    let right = front.cross(Vec3::Y).normalize_or_zero();
    let vel = view.dist * 0.7 * dt * fast;
    let mut delta = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        delta += front * vel;
    }
    if keys.pressed(KeyCode::KeyS) {
        delta -= front * vel;
    }
    if keys.pressed(KeyCode::KeyD) {
        delta += right * vel;
    }
    if keys.pressed(KeyCode::KeyA) {
        delta -= right * vel;
    }
    if keys.pressed(KeyCode::Space) {
        delta.y += vel;
    }
    if keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight) {
        delta.y -= vel;
    }
    view.focus += delta;
}

/// Mouse: wheel = zoom, left drag = rotate.
fn camera_mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    mut motion: MessageReader<MouseMotion>,
    mut wheel: MessageReader<MouseWheel>,
    view: Option<ResMut<View>>,
) {
    let Some(mut view) = view else {
        return;
    };
    if buttons.pressed(MouseButton::Left) {
        for ev in motion.read() {
            view.az += ev.delta.x * 0.006;
            view.el = (view.el + ev.delta.y * 0.006).clamp(0.02, 1.55);
        }
    } else {
        // Consumed anyway, so it does not accumulate.
        motion.clear();
    }
    for ev in wheel.read() {
        view.dist = (view.dist * (1.0 - ev.y * 0.08)).clamp(view.radius * 0.02, view.radius * 40.0);
    }
}

fn apply_camera(view: Option<Res<View>>, mut cameras: Query<&mut Transform, With<Camera3d>>) {
    let Some(view) = view else {
        return;
    };
    if !view.is_changed() {
        return;
    }
    for mut t in &mut cameras {
        *t = Transform::from_translation(view.position()).looking_at(view.focus, Vec3::Y);
    }
}

/// Applies the switches (geometry only / isolation) to the drawn groups.
fn apply_materials(
    dep: Option<ResMut<Debug>>,
    mut textures: Query<(&mut MeshMaterial3d<StandardMaterial>, &mut Visibility)>,
) {
    let Some(mut dep) = dep else {
        return;
    };
    if !dep.by_update {
        return;
    }
    let isolated = dep.isolated;
    let only_geometry = dep.only_geometry;
    let highlight = dep.highlight;
    let gray = dep.gray_material.clone();
    let mat_highlight = dep.highlight_material.clone();
    for (k, g) in dep.groups.iter().enumerate() {
        let Ok((mut mat, mut vis)) = textures.get_mut(g.entity) else {
            continue;
        };
        // With highlight on, nothing is hidden and the selected group turns orange. With it off,
        // only the selected group is visible.
        let highlighted = isolated == Some(k);
        let with_texture = if only_geometry {
            gray.clone()
        } else {
            g.texture_material.clone()
        };
        let (visible, material) = if highlight && isolated.is_some() {
            (true, if highlighted { mat_highlight.clone() } else { with_texture })
        } else {
            (isolated.is_none() || highlighted, with_texture)
        };
        *vis = if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        mat.0 = material;
    }
    dep.by_update = false;
}

/// Heading of the command menu, in both modes.
const MENU_TITLE: &str = "DEBUG MENU (H hides)";

/// Keys of car mode, added to the panel's list.
const MENU_CAR: &str = "car:     ] = next car | [ = previous car\n\
     strips:  6/7/8/9 = toggle strip 0/1/2/3 (the 4 LOD strips) | E = all\n\
     colour:  G = colour per strip / lmcars.tex textures (default: strip 0 + textures)\n\
     inspect: X = wireframe (edges only) | B = normals (one line per face)\n\
     note:    4 vertices = 2 triangles (fan)\n\
     sheet:   frontend (44 cars) | grid (.cl) | settings (.car) | wheels and materials";

/// Writes the help panel and the current state.
fn write_hud(
    view: Option<Res<View>>,
    dep: Option<Res<Debug>>,
    track: Option<Res<CurrentTrack>>,
    weather: Option<Res<Weather>>,
    car: Option<Res<CurrentCar>>,
    meta: Option<Res<MetaCar>>,
    mesh: Option<Res<car::StripMesh>>,
    view_car: Option<Res<car::CarView>>,
    mut hud: Query<(&mut Text, &mut Visibility)>,
    hud_entity: Option<Res<Hud>>,
    mut times: Local<u32>,
) {
    // `dep` (the track menu) only exists in track mode; the panel must work in both.
    let (Some(view), Some(hud_entity)) = (view, hud_entity) else {
        return;
    };
    let Ok((mut text, mut vis)) = hud.get_mut(hud_entity.0) else {
        *times += 1;
        if *times % 600 == 1 {
            warn!(
                "panel: no text found on entity {:?}",
                hud_entity.0
            );
        }
        return;
    };
    *vis = if view.help {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if !view.help {
        return;
    }
    let mut s = String::new();
    if view.help {
        s.push_str(&format!(
            "{MENU_TITLE}\n\
             camera:  arrows = rotate/tilt | +/- or mouse wheel = zoom | left drag = rotate\n\
             look:    W A S D = move the target | Space/Ctrl = up/down | Shift = fast\n\
             views:   1 = top | 2 = side | 3 = isometric | 0/R = frame the track | P = start\n",
        ));
        if dep.is_some() {
            s.push_str(
                "cells:   N = next | M = previous (or PageUp/PageDown, or [ and ]) | F = focus\n\
                 textures: T (Shift+T) = isolate next/previous | , and . = jump 10 | U = no textures | L = highlight/isolate\n\
                 track:   K = next track | J = previous track\n\
                 weather: C = next condition | V = previous (sky + fog)\n",
            );
        }
        if car.is_some() {
            s.push_str(&format!("{MENU_CAR}\n"));
        }
    }
    s.push_str(&format!(
        "\nState:\n  target ({:.1}, {:.1}, {:.1})  distance {:.1}  azimuth {:.2}  elevation {:.2}\n",
        view.focus.x, view.focus.y, view.focus.z, view.dist, view.az, view.el
    ));
    if let Some(track) = track {
        s.push_str(&format!(
            "  track: {}  ({} of {})   K = next, J = previous\n",
            track.name(),
            track.index + 1,
            track.list.len()
        ));
    }
    if let Some(weather) = weather {
        if let Some(c) = weather.conditions.get(weather.current) {
            s.push_str(&format!(
                "  weather: {}  ({} of {})   C = next, V = previous   fog at {:.2} u\n",
                c.name,
                weather.current + 1,
                weather.conditions.len(),
                c.dist
            ));
        }
    }
    if let Some(car) = car {
        s.push_str(&format!(
            "  car: {}  ({} of {})   [ = previous, ] = next\n",
            car.name(),
            car.idx + 1,
            car.names.len()
        ));
    }
    if let Some(cv) = view_car {
        s.push_str(&cv.state_line());
        s.push('\n');
    }
    if let Some(mesh) = mesh {
        s.push_str(&format!(
            "  LOD (faces): {}   (total {})\n",
            mesh.strip_summary(),
            mesh.faces_per_strip.iter().sum::<usize>()
        ));
        let (smooth, tex, trp) = mesh.strip_classes(0);
        s.push_str(&format!(
            "  LOD0: {smooth} smooth / {tex} tex / {trp} trp   {} not culled (bit 0x80 of +0xd)\n",
            mesh.without_strip_cull(0)
        ));
    }
    // Car metadata (car mode only).
    if let Some(meta) = meta {
        s.push_str(&format!(
            "  team: {}   [source: lmcars.ls]\n",
            meta.team.clone().unwrap_or_else(|| {
                "(no readable name in lmcars.ls)".to_string()
            })
        ));
        let librea = match (meta.librea_record_number, &meta.librea_name, meta.librea_color) {
            (Some(reg), Some(name), Some((r, g, b))) => {
                format!("record {reg} = {name}, mean colour ({r}, {g}, {b})")
            }
            (Some(reg), Some(name), None) => format!("record {reg} = {name}"),
            (Some(reg), None, _) => format!("record {reg} (name not in the .tex)"),
            (None, _, _) => "(no livery record)".to_string(),
        };
        let format = meta
            .librea_format
            .as_ref()
            .map(|f| format!(" [{f}]"))
            .unwrap_or_default();
        s.push_str(&format!(
            "  file: {}   livery: {librea}{format}\n",
            meta.file
        ));
        s.push_str(&format!(
            "  {}\n",
            frontend_line(meta.frontend.as_ref(), meta.read_frontend)
        ));
        s.push_str(&format!(
            "  {}\n",
            grid_line(&meta.groups_cl, meta.cl_read)
        ));
        s.push_str(&format!(
            "  {}\n",
            adjustment_line(meta.adjustments.as_ref())
        ));
        s.push_str(&format!(
            "  body: {} vertices, {} faces ({} with 4 vertices), {} triangles, {} without material, {} not culled\n",
            meta.vertices, meta.faces, meta.quads, meta.triangles, meta.without_material, meta.without_cull
        ));
        if meta.swapped_wheels.is_empty() {
            s.push_str("  wheels: 4 with matching name and side\n");
        } else {
            s.push_str(&format!(
                "  wheels: {} with the WRONG SIDE IN THE NAME ({}), drawing uses the position\n",
                meta.swapped_wheels.len(),
                meta.swapped_wheels.join(", ")
            ));
        }
        let without_face = if meta.records_without_face.is_empty() {
            "none".to_string()
        } else {
            meta.records_without_face
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        s.push_str(&format!(
            "  materials: {} records, without any face: {without_face}\n",
            meta.materials
        ));
        s.push_str(&format!(
            "  textures used ({}): {}\n",
            meta.textures.len(),
            meta.textures
                .iter()
                .map(|i| i.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(dep) = dep {
        if let Some(c) = dep.cells.get(dep.selected) {
            s.push_str(&format!(
                "  cell {}/{}: Z{}-X{}  centre ({:.1}, {:.1}, {:.1})  {} vertices, {} triangles, {} textures\n",
                dep.selected + 1,
                dep.cells.len(),
                c.col,
                c.row,
                c.center.x,
                c.center.y,
                c.center.z,
                c.vertices,
                c.triangles,
                c.textures.len()
            ));
        }
        match dep.isolated.and_then(|k| dep.groups.get(k)) {
            Some(g) => {
                let name = dep
                    .names
                    .get(g.index.max(0) as usize)
                    .cloned()
                    .unwrap_or_else(|| "(no name)".to_string());
                s.push_str(&format!(
                    "  isolated texture: index {} of {}, '{}' ({} triangles)  [{} of {}]\n",
                    g.index,
                    dep.names.len(),
                    name,
                    g.triangles,
                    dep.isolated.map(|k| k + 1).unwrap_or(0),
                    dep.groups.len()
                ));
            }
            None => s.push_str(&format!(
                "  textures: {} groups (T isolates one) | U = no textures{}\n",
                dep.groups.len(),
                if dep.only_geometry {
                    " [GEOMETRY ONLY]"
                } else {
                    ""
                }
            )),
        }
    }
    text.0 = s;
    *times += 1;
    if *times == 1 {
        info!(
            "panel: first written ({} characters)",
            text.0.len()
        );
    }
}


fn main() {
    let title = match std::env::var("CAR") {
        Ok(c) if !c.trim().is_empty() => {
            format!("lm24 viewer: car {c}")
        }
        _ => "lm24 viewer".to_string(),
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: title,
                ..default()
            }),
            ..default()
        }))
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                panel_keys,
                camera_keys,
                weather_keys,
                camera_mouse,
                apply_camera,
                panels_turn_to_camera,
                apply_materials,
                car::apply_car_view,
                car::apply_wheels,
                car::draw_lines,
                write_hud,
                capture_if_requested,
            ),
        )
        .run();
}

fn setup(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    let args: Vec<String> = std::env::args().collect();
    let arg = args.get(1).map(PathBuf::from);
    let ext = arg.as_ref().and_then(|p| {
        p.extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
    });
    let arg2 = args.get(2).map(PathBuf::from);

    if ext.as_deref() == Some("trk") {
        let file_path = arg.clone().unwrap();
        // `lmcars.trk` is a `.trk` without a `TRACK` section, which `TrkFile::parse` rejects with
        // `NoTrackSection`. That selects the mode: with `TRACK` it is a track, without it (and with
        // `BODY`) a car.
        let cars = std::fs::read(&file_path)
            .map(|b| {
                lm24_data::lmcars::scan_car_sections(&b)
                    .iter()
                    .any(|s| s.kind == lm24_data::lmcars::CarSectionKind::Body)
            })
            .unwrap_or(false)
            && lm24_data::trk::TrkFile::open(&file_path).is_err();
        if cars {
            show_car(
                &mut commands,
                &mut meshes,
                &mut materials,
                &mut images,
                &mut fonts,
                &file_path,
            );
            return;
        }
        commands.insert_resource(CurrentTrack::new(&file_path));
        show_track(
            &mut commands,
            &mut meshes,
            &mut materials,
            &mut images,
            &mut fonts,
            &file_path,
        );
        return;
    }

    commands.spawn(Camera2d);

    let result: Result<(), String> = match ext.as_deref() {
        Some("ls") => {
            show_scene(
                &mut commands,
                &mut images,
                arg.as_deref().unwrap(),
                arg2.as_deref(),
            );
            Ok(())
        }
        Some("tga") => {
            show_tga(
                &mut commands,
                &mut images,
                arg.as_deref().unwrap(),
                arg2.as_deref()
                    .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("ls")),
            );
            Ok(())
        }
        Some("f24") => image_show(
            &mut commands,
            &mut images,
            F24Image::open(arg.as_deref().unwrap())
                .map(|i| {
                    let (w, h) = (i.width(), i.height());
                    LoadedImage {
                        width: w,
                        height: h,
                        rgba: i.to_rgba8(ChannelOrder::Rgb),
                        label: arg.as_deref().unwrap().display().to_string(),
                        note: format!(".f24 {w}x{h}"),
                    }
                })
                .map_err(|e| format!("{e}")),
        ),
        Some("tex") => image_show(
            &mut commands,
            &mut images,
            load_tex(arg.as_deref().unwrap(), args.get(2).map(String::as_str)),
        ),
        Some("pck") => {
            show_pck(
                &mut commands,
                &mut images,
                arg.as_deref().unwrap(),
                args.get(2).map(String::as_str),
            );
            Ok(())
        }
        Some(other) => Err(format!(
            "extension '{other}' not supported (use .f24, .tex, .tga, .ls, .pck or .trk)"
        )),
        None => {
            let path = game_root().join("Data").join("Frontend").join("int0.f24");
            if path.is_file() {
                image_show(
                    &mut commands,
                    &mut images,
                    F24Image::open(&path)
                        .map(|i| {
                            let (w, h) = (i.width(), i.height());
                            LoadedImage {
                                width: w,
                                height: h,
                                rgba: i.to_rgba8(ChannelOrder::Rgb),
                                label: path.display().to_string(),
                                note: format!(".f24 {w}x{h}"),
                            }
                        })
                        .map_err(|e| format!("{e}")),
                )
            } else {
                Err(format!(
                    "{} not found. Set LM24_GAME_DIR or pass a path.",
                    path.display()
                ))
            }
        }
    };

    if let Err(e) = result {
        error!("Nothing drawn: {e}");
    }
}

/// Loads a texture from a track or car `.tex`. The car variant has 99 palettes and a larger header,
/// so it has its own reader.
fn load_tex(path: &Path, wanted: Option<&str>) -> Result<LoadedImage, String> {
    if let Ok(tex) = TexFile::open(path) {
        let total = tex.textures.len();
        let t = pick_texture(&tex, wanted)
            .ok_or_else(|| format!("{total} textures, none in a known format"))?;
        let rgba = tex
            .decode_base_rgba8(t)
            .ok_or_else(|| format!("could not decode '{}'", t.name()))?;
        return Ok(LoadedImage {
            width: t.width,
            height: t.height,
            rgba,
            label: format!("{} :: '{}'", path.display(), t.name()),
            note: format!("{:?}, {} of {total} textures", t.format, t.name()),
        });
    }
    let car = lm24_data::tex_cars::CarTexFile::open(path).map_err(|e| format!("{e}"))?;
    let total = car.textures.len();
    let t = pick_car_texture(&car, wanted)
        .ok_or_else(|| format!("{total} car textures, none in a known format"))?;
    let rgba = car
        .decode_base_rgba8(t)
        .ok_or_else(|| format!("could not decode '{}'", t.name()))?;
    Ok(LoadedImage {
        width: t.width,
        height: t.height,
        rgba,
        label: format!("{} :: '{}'", path.display(), t.name()),
        note: format!(
            "{:?}, {} of {total} car textures ({} palettes)",
            t.format,
            t.name(),
            car.palette_count
        ),
    })
}

fn area(t: &Texture) -> u64 {
    u64::from(t.width) * u64::from(t.height)
}

fn pick_car_texture<'a>(
    car: &'a lm24_data::tex_cars::CarTexFile,
    wanted: Option<&str>,
) -> Option<&'a Texture> {
    let known = |t: &&Texture| t.format.bits().is_some();
    match wanted {
        Some(w) => {
            let w = w.to_ascii_lowercase();
            car.textures
                .iter()
                .filter(|t| t.name().to_ascii_lowercase().contains(&w))
                .max_by_key(|t| area(t))
        }
        None => car
            .textures
            .iter()
            .filter(|t| known(t) && car.base_level_has_data(t))
            .max_by_key(|t| area(t))
            .or_else(|| car.textures.iter().find(|t| known(t))),
    }
}

fn pick_texture<'a>(tex: &'a TexFile, wanted: Option<&str>) -> Option<&'a Texture> {
    let known = |t: &&Texture| t.format.bits().is_some();
    match wanted {
        Some(w) => {
            let w = w.to_ascii_lowercase();
            tex.textures
                .iter()
                .filter(|t| t.name().to_ascii_lowercase().contains(&w))
                .max_by_key(|t| area(t))
        }
        None => tex
            .textures
            .iter()
            .filter(|t| {
                known(t)
                    && tex.base_level_has_data(t)
                    && !t.name().to_ascii_lowercase().contains("composite")
            })
            .max_by_key(|t| area(t))
            .or_else(|| {
                tex.textures
                    .iter()
                    .filter(|t| known(t) && tex.base_level_has_data(t))
                    .max_by_key(|t| area(t))
            })
            .or_else(|| tex.textures.iter().find(|t| known(t))),
    }
}

/// Shows a plain image, scaled to fit.
fn image_show(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    loaded: Result<LoadedImage, String>,
) -> Result<(), String> {
    let img = loaded?;
    let factor = (640.0 / img.width as f32).min(480.0 / img.height as f32);
    spawn_rgba(
        commands,
        images,
        img.width,
        img.height,
        img.rgba,
        Vec2::ZERO,
        Vec2::new(img.width as f32 * factor, img.height as f32 * factor),
        0.0,
    );
    info!("Showing {}  ({})", img.label, img.note);
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;

    fn car(idx: usize, n: usize) -> CurrentCar {
        CurrentCar {
            path: PathBuf::from("lmcars.trk"),
            names: (1..=n).map(|i| format!("LMCAR{i:02}")).collect(),
            idx,
        }
    }

    /// `]` (step +1) and `[` (step −1) wrap around the car list.
    #[test]
    fn lap_car_neighbor() {
        let c = car(0, 3);
        assert_eq!(c.neighbor(1), Some(1)); // ] do 1.º → 2.º
        assert_eq!(c.neighbor(-1), Some(2)); // // [ from the first → last
        let c = car(2, 3);
        assert_eq!(c.neighbor(1), Some(0)); // // ] from the last → first
        assert_eq!(c.neighbor(-1), Some(1));
    }

    /// Without cars, `]`/`[` have nowhere to go (and must not panic).
    #[test]
    fn without_cars_neighbor_is_none() {
        let mut c = car(0, 1);
        c.names.clear();
        assert_eq!(c.neighbor(1), None);
        assert_eq!(c.neighbor(-1), None);
    }

    #[test]
    fn car_name_and_from_index() {
        assert_eq!(car(1, 3).name(), "LMCAR02");
        let mut c = car(0, 2);
        c.idx = 9;
        assert_eq!(c.name(), "(no name)");
    }

    /// The car mode menu shares the track's key map (`H` opens and closes the panel; `]`/`[` change
    /// car). Checks the menu text only; `panel_keys` needs a window.
    #[test]
    fn car_menu_has_h_and_brackets() {
        assert!(MENU_TITLE.contains('H'));
        assert!(MENU_CAR.contains('[') && MENU_CAR.contains(']'));
    }

    /// The car menu must list the strip keys (`6`..`9`, `E`, `G`) and the inspection keys (`X`,
    /// `B`).
    #[test]
    fn car_menu_announces_strips_and_inspection() {
        for t in ["6", "7", "8", "9", "E", "G"] {
            assert!(
                MENU_CAR.contains(t),
                "the car menu should mention key {t}"
            );
        }
        assert!(MENU_CAR.contains('X'), "`X` (wireframe) must be in the menu");
        assert!(MENU_CAR.contains('B'), "`B` (normals) must be in the menu");
        assert!(MENU_CAR.contains("strip"));
        assert!(MENU_CAR.contains("wireframe"));
        assert!(MENU_CAR.contains("normals"));
    }

    #[test]
    fn car_menu_explains_lod_and_faces_4() {
        assert!(MENU_CAR.contains("LOD"), "the strips are the 4 LOD ones");
        assert!(!MENU_CAR.contains("index N"), "index N no longer exists");
        assert!(
            MENU_CAR.contains("4 vertices"),
            "4-vertex faces note"
        );
    }

    fn face(first: i32) -> lm24_data::lmcars_body::BodyFace {
        lm24_data::lmcars_body::BodyFace {
            first,
            plane: [0; 4],
            extra: [0; 2],
        }
    }

    /// 4-vertex faces: `faces[i+1].first − faces[i].first`; the last face holds its own count in
    /// `first`.
    #[test]
    fn n4_vertex_count_faces() {
        assert_eq!(n4_vertex_faces(&[face(0), face(3), face(7), face(3)]), 1);
        assert_eq!(n4_vertex_faces(&[face(0), face(3), face(4)]), 1);
        assert_eq!(n4_vertex_faces(&[face(-1), face(0), face(3)]), 0);
        assert_eq!(n4_vertex_faces(&[]), 0);
    }

    /// `CAR=<name|number>` selects the right car and never leaves the list.
    #[test]
    fn car_chooses_car_and_never_exits_from_list() {
        let names: Vec<String> = vec!["LMCAR01".into(), "LMCAR02".into(), "LMCAR31".into()];
        assert_eq!(choose_car(None, &names), 0); // // default: the first
        assert_eq!(choose_car(Some("LMCAR02"), &names), 1);
        assert_eq!(choose_car(Some("lmcar31"), &names), 2); // // case-insensitive
        assert_eq!(choose_car(Some("02"), &names), 1); // // by the number in the name
        assert_eq!(choose_car(Some("3"), &names), 2); // // third car (1-based)
        assert_eq!(choose_car(Some("LMCAR99"), &names), 0); // // missing → first
        assert_eq!(choose_car(Some("99"), &names), 2); // // 1-based out of range → stays in the list
        assert_eq!(choose_car(Some("LMCAR01"), &[]), 0); // // an empty list must not panic
    }

    /// A `CAR` line of `lmcars.ls` only gives a name when filled in (the default is the placeholder
    /// `< ... >`).
    #[test]
    fn ls_team_only_comes_when_filled() {
        assert_eq!(
            car_ls_name(&["LMCAR01".into(), "PanozTeam45".into()]),
            Some("PanozTeam45".into())
        );
        assert_eq!(
            car_ls_name(&["LMCAR03".into(), "<".into(), "...".into(), ">".into()]),
            None
        );
        assert_eq!(car_ls_name(&["LMCAR03".into()]), None);
    }

    /// The livery record is `99 − n` (`LMCAR08` → `CarGroup8` @ 91, `LMCAR20` @ 79).
    #[test]
    fn car_librea_and_record_99_minus_n() {
        assert_eq!(librea_record("LMCAR01"), Some(98)); // CarGroup1 @ 98
        assert_eq!(librea_record("LMCAR08"), Some(91)); // CarGroup8 @ 91
        assert_eq!(librea_record("LMCAR20"), Some(79)); // CarGroup20 @ 79
        assert_eq!(librea_record("BODY"), None);
    }

    #[test]
    fn car_number_exits_from_section_name() {
        assert_eq!(car_number("LMCAR01"), Some(1));
        assert_eq!(car_number("LMCAR75"), Some(75));
        assert_eq!(car_number("lmcar08"), Some(8));
        assert_eq!(car_number("LMCAR"), None);
        assert_eq!(car_number("BODY"), None);
        assert_eq!(car_number("LMCARxx"), None);
    }

    /// The frontend line shows team/model and the 4 bars; a missing `.dll` and a car outside the 44
    /// give different messages.
    #[test]
    fn frontend_line_says_name_and_four_bars() {
        let c = FrontendCar {
            number: 3,
            team: "Toyota Motor Sports".into(),
            model: "Toyota GT-One".into(),
            speed: 5,
            acceleration: 5,
            stability: 5,
            braking: 5,
        };
        let line = frontend_line(Some(&c), true);
        assert!(line.contains("Toyota Motor Sports / Toyota GT-One"));
        assert!(line.contains("Speed 5 / Accel 5 / Handling 5 / Brake 5"));
        assert!(frontend_line(None, true).contains("not in the table of 44"));
        assert!(frontend_line(None, false).contains("could not read"));
    }

    #[test]
    fn grid_line_says_groups_and_if_and_from_g0() {
        let without = grid_line(&[], true);
        assert!(without.contains("in no default.cl group"));
        assert!(grid_line(&[], false).contains("could not read"));
        let g0 = grid_line(
            &["g0 LE MANS RACE".into(), "g3 ALL CARS IN GAME".into()],
            true,
        );
        assert!(g0.contains("g0 LE MANS RACE") && g0.contains("g3 ALL CARS IN GAME"));
        assert!(g0.contains("g0 = the group the game loads"));
        let outside = grid_line(&["g1 LE MANS RACE 2".into()], true);
        assert!(outside.contains("outside g0"));
        assert!(!outside.contains("g0 = the group the game loads"));
    }

    #[test]
    fn adjustment_line_reads_car_how_engine() {
        assert!(adjustment_line(None).contains("no .car"));
        let mut v = [0i32; car_settings::FIELDS];
        v[8] = 380; // // maximum brake
        v[10] = 1; // SOFT
        v[12] = 397_312; // // raw power
        v[20] = 3_072; // // sixth gear exists
        v[22] = 37_888_000; // 9 250 rpm
        v[23] = 33_792_000; // 8 250
        v[24] = 32_972_800; // 8 050
        v[26] = 4_096; // IA 1,0
        let a = CarAdjustments {
            file: "LMCAR74.car".into(),
            fields: 27,
            values: v,
        };
        let line = adjustment_line(Some(&a));
        assert!(line.contains("LMCAR74.car (27 fields)"));
        assert!(line.contains("6 gears"));
        assert!(line.contains("tyre SOFT"));
        assert!(line.contains("brakes 380"));
        assert!(line.contains("rpm 9250/8250/8050"), "got: {line}");
        assert!(
            line.contains("power 2736"),
            "the FUN_00486360 formula; got: {line}"
        );
        assert!(line.contains("AI 1.00"));
        let mut five = a.clone();
        five.values[20] = car_settings::MIN[20];
        assert!(adjustment_line(Some(&five)).contains("5 gears"));
    }

    /// A track face is a fan of 3..5 corners: `n−2` triangles, `(0,1,2)`, `(0,2,3)`, `(0,3,4)`.
    #[test]
    fn track_face_of_one_triangle_per_corner_after_second() {
        assert_eq!(face_fan(3).collect::<Vec<_>>(), vec![[0, 1, 2]]);
        assert_eq!(
            face_fan(4).collect::<Vec<_>>(),
            vec![[0, 1, 2], [0, 2, 3]]
        );
        assert_eq!(
            face_fan(5).collect::<Vec<_>>(),
            vec![[0, 1, 2], [0, 2, 3], [0, 3, 4]]
        );
    }

    /// The corner count comes from the next face's `first`; the last of each cell runs to the end
    /// of the list.
    #[test]
    fn face_corners_exit_from_next_first() {
        let face = |first| MeshFace {
            first,
            plane: [0; 4],
            extra: [0; 4],
        };
        let faces = vec![face(0), face(4), face(7)];
        assert_eq!(face_corners(&faces, 0, 10), 4);
        assert_eq!(face_corners(&faces, 1, 10), 3);
        assert_eq!(face_corners(&faces, 2, 10), 3); // // the last: 10 − 7
        let faces = vec![face(0), face(4)];
        assert_eq!(face_corners(&faces, 0, 9), 4);
        assert_eq!(face_corners(&faces, 1, 9), 5); // // the last: 9 − 4
    }
}
