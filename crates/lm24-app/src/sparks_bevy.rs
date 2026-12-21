//! The collision sparks in the window (`FUN_004031c0`, the `DAT_006fd7ac` hook of `RaceRender`):
//! one line per live spark of [`lm24_engine::sparks`].
//!
//! Blending: `SetAlpha(2, 0x80)`, `SRCALPHA/ONE`; `DrawLine` of `d3ddll` (`0x10007470`) puts the
//! alpha `0x80` in each vertex. In Bevy it is `AlphaMode::Add` with the base colour `(1, 1, 1,
//! 0x80/255)` times the raw vertex colour.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;

use crate::drawing_bevy::FrameDrawing;

/// Marks the sparks mesh.
#[derive(Component)]
pub struct BevySparks;

/// The positions and colors of the vertices of a line mesh.
type LineVertices = (Vec<[f32; 3]>, Vec<[f32; 4]>);

/// The entity and mesh of the sparks, and the camera of the previous frame.
#[derive(Default)]
pub struct SparkState {
    entity: Option<(Entity, Handle<Mesh>)>,
    previous_camera: Option<GlobalTransform>,
    /// The vertices that are in the mesh: if equal, the mesh is not rewritten.
    in_mesh: Option<LineVertices>,
    logged: bool,
}

/// u → E (Bevy).
fn em_e(p: [i32; 3]) -> Vec3 {
    Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 4096.0
}

/// The raw colour of a vertex (`u8` → `[0, 1]`, no sRGB conversion, like the particles).
fn color(c: [u8; 3]) -> [f32; 4] {
    [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0]
}

/// The vertices and colours of the lines, two per spark. `reproject` takes the tail from the
/// previous camera to the current one.
pub fn spark_vertices(
    lines: &[lm24_engine::sparks::SparkLine],
    reproject: Option<Mat4>,
) -> (Vec<[f32; 3]>, Vec<[f32; 4]>) {
    let mut pos = Vec::with_capacity(lines.len() * 2);
    let mut colors = Vec::with_capacity(lines.len() * 2);
    for l in lines {
        let tail = em_e(l.tail);
        let tail = reproject.map_or(tail, |m| m.transform_point3(tail));
        pos.push(tail.to_array());
        colors.push(color(l.tail_color));
        pos.push(em_e(l.head).to_array());
        colors.push(color(lm24_engine::sparks::HEAD_COLOR));
    }
    (pos, colors)
}

/// Draws the sparks.
pub fn draw_sparks(
    drawing: Option<Res<FrameDrawing>>,
    mut commands: Commands,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut state: Local<SparkState>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(d) = drawing else {
        if let Some((e, _)) = state.entity.take() {
            commands.entity(e).try_despawn();
        }
        state.previous_camera = None;
        state.in_mesh = None;
        return;
    };
    let Ok(cam) = camera.single() else { return };
    let current = *cam;
    let reproject = match (state.previous_camera, d.cut_in_this_frame) {
        (Some(previous), false) => {
            Some(current.to_matrix() * previous.to_matrix().inverse())
        }
        _ => None,
    };
    state.previous_camera = Some(current);
    let (pos, colors) = spark_vertices(&d.sparks, reproject);
    if !state.logged && !pos.is_empty() {
        state.logged = true;
        println!("sparks: drawing ({} in this frame)", pos.len() / 2);
    }
    // The same mesh as the previous frame (no sparks, or no step and no new camera): it stays.
    if state.entity.is_some() && state.in_mesh.as_ref().is_some_and(|(p, c)| *p == pos && *c == colors) {
        return;
    }
    state.in_mesh = Some((pos.clone(), colors.clone()));
    let mut mesh = Mesh::new(PrimitiveTopology::LineList, RenderAssetUsages::default());
    let empty = pos.is_empty();
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    match &state.entity {
        Some((e, h)) => {
            if let Some(mut m) = meshes.get_mut(h) {
                *m = mesh;
            }
            let v = if empty { Visibility::Hidden } else { Visibility::Inherited };
            commands.entity(*e).try_insert(v);
        }
        None => {
            let h = meshes.add(mesh);
            let m = materials.add(StandardMaterial {
                base_color: lm24_render_bevy::raw_color::rgba(
                    1.0,
                    1.0,
                    1.0,
                    lm24_engine::sparks::ALPHA as f32 / 255.0,
                ),
                unlit: true,
                cull_mode: None,
                alpha_mode: AlphaMode::Add,
                ..default()
            });
            let e = commands
                .spawn((
                    BevySparks,
                    Mesh3d(h.clone()),
                    MeshMaterial3d(m),
                    Transform::default(),
                    // The mesh changes every frame: without Bevy's culling box.
                    bevy::camera::visibility::NoFrustumCulling,
                    if empty { Visibility::Hidden } else { Visibility::Inherited },
                ))
                .id();
            state.entity = Some((e, h));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::sparks::SparkLine;

    #[test]
    fn two_tips_per_spark_with_game_colors() {
        let l = SparkLine {
            tail: [4096, 0, 0],
            tail_color: [0xff, 0xff, 0],
            head: [8192, 0, 0],
        };
        let (p, c) = spark_vertices(&[l], None);
        assert_eq!(p, vec![[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]]);
        assert_eq!(c[0], [1.0, 1.0, 0.0, 1.0]);
        assert_eq!(c[1], [1.0, 1.0, 128.0 / 255.0, 1.0]);
        let m = Mat4::from_translation(Vec3::X);
        let (p, _) = spark_vertices(&[l], Some(m));
        assert_eq!(p[0], [2.0, 0.0, 0.0]);
    }
}
