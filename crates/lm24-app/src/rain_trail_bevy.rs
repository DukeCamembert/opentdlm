//! **The rain trail on screen** (`FUN_00414380`, `[0x6fd7d0]`): a single mesh, rebuilt every
//! frame, with one quad per entry that the ring's last draw picked
//! ([`crate::rain_trail::RainTrail::to_draw`]).
//!
//! - **Blending:** `SetAlpha(2, a)` = SRCALPHA/ONE, additive weighted by alpha → `AlphaMode::Add`,
//!   with each entry's alpha in the vertices (`trunc(life/5 · 64 · level factor)`).
//! - **Colour:** `(0x40, 0x40, 0x40)` on every vertex, unlit.
//! - **Depth:** tested and not written (`SetZBufferMode(1)`, `SetDepthMask(0)`).
//! - **Textured** (`+0x00`): `DrawClipPrimT` with record `0x69` (that of the tyre marks) and the
//!   same UVs `0x6f5448..54`, in the order `e0 (u0,v1)`, `e1 (u1,v1)`, `e3 (u1,v0)`, `e2 (u0,v0)`.
//! - On the track layer (`TRACK_LAYER`), like the marks: in `RaceRender` it comes right after them
//!   and before the light glow.
//! - The original drops the whole quad if a corner is behind the near plane and only draws it with
//!   a corner inside the screen horizontally; here Bevy clips, as with the marks.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::rain_trail::DropToDraw;

/// The texture record (that of the tyre marks, `0x69`).
const RECORD: usize = crate::tire_marks::TEXTURE_RECORD;
/// The vertex colour (`FUN_00414380` puts `0x40` in R, G and B; the alpha comes from `SetAlpha(2, a)`).
const COLOR: u8 = 0x40;

#[derive(Default)]
struct OneMesh {
    entity: Option<Entity>,
    mesh: Option<Handle<Mesh>>,
}

/// The two meshes and the loaded track texture.
#[derive(Default)]
pub struct TrailMesh {
    smooth: OneMesh,
    with_texture: OneMesh,
    sprite: Option<(Option<u32>, Option<(Handle<Image>, [f32; 4])>)>,
    logged: bool,
}

/// Positions (E), colours (with alpha), UVs and indices.
pub type Geometry = (Vec<[f32; 3]>, Vec<[f32; 4]>, Vec<[f32; 2]>, Vec<u32>);

/// Builds the entries: without `uv` the plain ones, with `uv = [u0, v0, u1, v1]` the textured ones.
pub fn geometry(drops: &[DropToDraw], uv: Option<[f32; 4]>) -> Geometry {
    let mut pos = Vec::new();
    let mut col = Vec::new();
    let mut uvs = Vec::new();
    let mut idx = Vec::new();
    let [u0, v0, u1, v1] = uv.unwrap_or_default();
    let corners = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
    for g in drops.iter().filter(|g| g.texture == uv.is_some()) {
        let c = lm24_render_bevy::raw_color::vertex_u8(COLOR, COLOR, COLOR, g.alpha);
        let base = pos.len() as u32;
        for (v, t) in g.vertices.into_iter().zip(corners) {
            pos.push(v.map(|x| x as f32 / 4096.0));
            col.push(c);
            uvs.push(t);
        }
        idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (pos, col, uvs, idx)
}

fn update(
    mesh: &mut OneMesh,
    g: Geometry,
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    material: impl FnOnce() -> Handle<StandardMaterial>,
) {
    let (pos, col, uvs, idx) = g;
    let handle = mesh
        .mesh
        .get_or_insert_with(|| {
            meshes.add(Mesh::new(
                PrimitiveTopology::TriangleList,
                RenderAssetUsages::default(),
            ))
        })
        .clone();
    let visible = if pos.is_empty() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    if let Some(mut m) = meshes.get_mut(&handle) {
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; pos.len()]);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        m.insert_indices(Indices::U32(idx));
    }
    match mesh.entity {
        Some(e) => {
            commands.entity(e).try_insert(visible);
        }
        None => {
            let e = commands
                .spawn((
                    Mesh3d(handle),
                    MeshMaterial3d(material()),
                    Transform::default(),
                    visible,
                    bevy::camera::visibility::NoFrustumCulling,
                    // `[0x6fd7d0]` in `RaceRender`: after the marks, before the light glow.
                    bevy::camera::visibility::RenderLayers::layer(lm24_render_bevy::TRACK_LAYER),
                ))
                .id();
            mesh.entity = Some(e);
        }
    }
}

/// Unlit, both faces, additive blending.
fn trail_material(texture: Option<Handle<Image>>) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::WHITE,
        base_color_texture: texture,
        unlit: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        depth_bias: 1.0,
        ..default()
    }
}

/// Draws the race's rain trail.
#[allow(clippy::too_many_arguments)]
pub fn draw_trail(
    race: Option<Res<crate::Race>>,
    mut commands: Commands,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    images: Option<ResMut<Assets<Image>>>,
    game: Option<Res<crate::Game>>,
    choice: Option<Res<crate::menus::Choice>>,
    mut mesh: Local<TrailMesh>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let Some(race) = race else {
        let m = &mut *mesh;
        for m in [&mut m.smooth, &mut m.with_texture] {
            if let Some(e) = m.entity.take() {
                commands.entity(e).try_despawn();
            }
        }
        mesh.sprite = None;
        return;
    };
    let drops = &race.0.rain_trail.to_draw;

    let number = choice.as_deref().and_then(|e| e.track);
    let has_texture = drops.iter().any(|g| g.texture);
    if has_texture && mesh.sprite.as_ref().map(|s| s.0) != Some(number) {
        let sprite = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => crate::car_lights::load_record_sprites(
                j,
                number,
                &[RECORD],
                &mut img,
                &mut meshes,
            )
            .remove(&RECORD)
            .map(|k| (k.image, k.uv)),
            _ => None,
        };
        println!(
            "rain trail: texture of record 0x69 {}",
            if sprite.is_some() { "loaded" } else { "missing" }
        );
        if let Some(e) = mesh.with_texture.entity.take() {
            commands.entity(e).try_despawn();
        }
        mesh.sprite = Some((number, sprite));
    }

    let smooth = geometry(drops, None);
    if !mesh.logged && !drops.is_empty() {
        mesh.logged = true;
        println!("rain trail: drawing ({} in this frame)", drops.len());
    }
    let m = &mut *mesh;
    update(&mut m.smooth, smooth, &mut commands, &mut meshes, || {
        materials.add(trail_material(None))
    });
    match m.sprite.clone() {
        Some((_, Some((image, uv)))) => {
            let g = geometry(drops, Some(uv));
            update(&mut m.with_texture, g, &mut commands, &mut meshes, || {
                materials.add(trail_material(Some(image)))
            });
        }
        _ => {
            if let Some(e) = m.with_texture.entity {
                commands.entity(e).try_insert(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grey `0x40` with the entry's alpha; plain and textured in separate meshes, with the UVs in
    /// the original's order.
    #[test]
    fn colour_alpha_and_uv() {
        let g = DropToDraw {
            vertices: [[0, 0, 0], [4096, 0, 0], [4096, 0, 4096], [0, 0, 4096]],
            alpha: 64,
            texture: false,
        };
        let (p, c, _, i) = geometry(&[g], None);
        assert_eq!(p.len(), 4);
        assert_eq!(p[2], [1.0, 0.0, 1.0]);
        assert_eq!(i, vec![0, 1, 2, 0, 2, 3]);
        assert!((c[0][0] - 64.0 / 255.0).abs() < 1e-6);
        assert!((c[0][3] - 64.0 / 255.0).abs() < 1e-6);
        assert!(geometry(&[g], Some([0.0; 4])).0.is_empty());
        let t = DropToDraw { texture: true, ..g };
        let (_, _, uv, _) = geometry(&[t], Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(uv, vec![[0.1, 0.4], [0.3, 0.4], [0.3, 0.2], [0.1, 0.2]]);
    }
}
