//! The wheel particles in the window (dust, smoke, spray): a camera-facing quad with the texture of
//! the record, as in the original (`FUN_004062d0`).
//!
//! What each particle needs comes computed from [`lm24_engine::particles::drawings`] (position in
//! u, half width, faded colour, alpha, alpha mode, UV and angle).

use bevy::prelude::*;

use crate::drawing_bevy::FrameDrawing;
use crate::car_lights::{load_record_sprites, LightSprite};

/// The fixed particle records: dark smoke `0x68`, smoke `0x6a`, spray `0x6b`.
const FIXED_RECORDS: [usize; 3] = [0x68, 0x6a, 0x6b];

/// Marks the particle quads (reused every frame).
#[derive(Component)]
pub struct BevyParticle;

/// The pool of quads already created and the sprites of the loaded track.
#[derive(Default)]
pub struct ParticleReserve {
    items: Vec<(Entity, Handle<StandardMaterial>)>,
    track: Option<Option<u32>>,
    sprites: std::collections::HashMap<usize, LightSprite>,
    mesh: Option<Handle<Mesh>>,
    logged: bool,
}

/// The `AlphaMode` and colour (linear, alpha included) of a `SetAlpha` mode.
pub fn mode_mix(mode: i32, color: [u8; 3], alpha: u8) -> (AlphaMode, Color) {
    let c = color.map(|v| v as f32 / 255.0);
    let a = alpha as f32 / 255.0;
    match mode {
        // `SRCALPHA/ONE`: adds colour × alpha.
        2 => (AlphaMode::Add, lm24_render_bevy::raw_color::rgba(c[0], c[1], c[2], a)),
        // `ZERO/INVSRCCOLOR`: background × (1 − colour).
        3 => (
            AlphaMode::Multiply,
            lm24_render_bevy::raw_color::rgb(1.0 - c[0] * a, 1.0 - c[1] * a, 1.0 - c[2] * a),
        ),
        _ => (AlphaMode::Blend, lm24_render_bevy::raw_color::rgba(c[0], c[1], c[2], a)),
    }
}

/// Draws the particles of all cars.
#[allow(clippy::too_many_arguments)]
pub fn draw_particles(
    drawing: Option<Res<FrameDrawing>>,
    race: Option<Res<crate::Race>>,
    mut commands: Commands,
    camera: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    mut reserve: Local<ParticleReserve>,
    (game, choice, images): (
        Option<Res<crate::Game>>,
        Option<Res<crate::menus::Choice>>,
        Option<ResMut<Assets<Image>>>,
    ),
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let (Some(d), Some(race)) = (drawing, race) else {
        // No race: drop the quads (the return to the menus already deleted them).
        for (e, _) in reserve.items.drain(..) {
            commands.entity(e).try_despawn();
        }
        reserve.track = None;
        return;
    };
    // The sprites of the track (once per track): the fixed ones and the `TextureId` of each cloud.
    let number = choice.as_deref().and_then(|e| e.track);
    if reserve.track != Some(number) {
        reserve.track = Some(number);
        let mut records: Vec<usize> = FIXED_RECORDS.to_vec();
        for t in 0..12 {
            if let Some(n) = race.0.smoke.clouds.get(t) {
                if let Ok(r) = usize::try_from(n.texture) {
                    if !records.contains(&r) {
                        records.push(r);
                    }
                }
            }
        }
        reserve.sprites = match (game.as_deref(), images) {
            (Some(j), Some(mut img)) => {
                load_record_sprites(j, number, &records, &mut img, &mut meshes)
            }
            _ => Default::default(),
        };
        println!(
            "particles: sprites {:?} of {:?}",
            {
                let mut k: Vec<_> = reserve.sprites.keys().copied().collect();
                k.sort();
                k
            },
            records
        );
    }
    let Ok(cam) = camera.single() else { return };
    let cam_pos = cam.translation();
    let particles: Vec<_> = d.smoke.iter().flatten().collect();
    if !reserve.logged && !particles.is_empty() {
        reserve.logged = true;
        println!(
            "particles: drawing ({} in this frame; 1st type {} uv {:#x} mode {})",
            particles.len(),
            particles[0].kind,
            particles[0].uv,
            particles[0].alpha_mode
        );
    }
    let mesh = reserve
        .mesh
        .get_or_insert_with(|| meshes.add(Rectangle::new(1.0, 1.0)))
        .clone();
    while reserve.items.len() < particles.len() {
        let m = materials.add(StandardMaterial {
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            // `AddToAlphaBucket` (without `AndFog`): the fog does not touch it.
            fog_enabled: false,
            ..default()
        });
        let e = commands
            .spawn((
                BevyParticle,
                Mesh3d(mesh.clone()),
                MeshMaterial3d(m.clone()),
                Transform::default(),
                Visibility::Hidden,
            ))
            .id();
        reserve.items.push((e, m));
    }
    for (i, (e, m)) in reserve.items.iter().enumerate() {
        let Some(p) = particles.get(i) else {
            commands.entity(*e).try_insert(Visibility::Hidden);
            continue;
        };
        let sprite = usize::try_from(p.uv)
            .ok()
            .and_then(|r| reserve.sprites.get(&r))
            .cloned();
        let (mode, color) = mode_mix(p.alpha_mode, p.color, p.alpha);
        if let Some(mut mat) = materials.get_mut(m) {
            mat.alpha_mode = mode;
            mat.base_color = color;
            mat.base_color_texture = sprite.as_ref().map(|s| s.image.clone());
        }
        let mesh_data = sprite.map_or_else(|| mesh.clone(), |s| s.mesh);
        let center = Vec3::new(
            p.position[0] as f32,
            p.position[1] as f32,
            p.position[2] as f32,
        ) / 4096.0;
        let side = 2.0 * p.width_half.max(1) as f32 / 4096.0;
        let angle = (p.angle & 0xfff) as f32 / 4096.0 * std::f32::consts::TAU;
        let t = Transform::from_translation(center)
            .looking_at(cam_pos, Vec3::Y)
            .with_scale(Vec3::splat(side));
        let t = Transform {
            rotation: t.rotation * Quat::from_rotation_z(angle),
            ..t
        };
        commands
            .entity(*e)
            .try_insert((Mesh3d(mesh_data), t, Visibility::Inherited));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_alpha_modes() {
        assert!(matches!(mode_mix(2, [43, 32, 17], 255).0, AlphaMode::Add));
        assert!(matches!(mode_mix(1, [0; 3], 128).0, AlphaMode::Blend));
        let (m, c) = mode_mix(3, [255, 0, 0], 255);
        assert!(matches!(m, AlphaMode::Multiply));
        let s = c.to_srgba();
        assert!(s.red < 0.01 && s.green > 0.99);
    }
}
