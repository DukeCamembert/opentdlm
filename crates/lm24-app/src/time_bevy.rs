//! The rain and the fog in the window.
//!
//! The rain (`DrawAmbientLayer` `0x45b530`), with the streaks and splashes that
//! [`crate::race_drawing::draw_rain`] put in the frame's list:
//! - streak (`g_dwGfxDrawLine`): the top end (`h + 500`) seen by the camera of the previous frame
//!   (`0x6fe220`), the bottom one (`h`) by the current camera;
//! - splash: a small sprite on the ground.
//!
//! The fog is linear, like `SetFogMode`, and is measured by depth, not by distance to the eye.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::drawing_bevy::FrameDrawing;
use crate::drawing_binding::Primitive;

/// `0x706770`: the alpha of the streaks.
const STREAK_ALPHA: f32 = 100.0 / 255.0;
/// `SetAlpha(2, 0xf)` (`0x45d15d`): the alpha of the splashes.
const SPLASH_ALPHA: f32 = 15.0 / 255.0;
/// The splash record in table `0x6f43d0` (`0x6f53e8`).
const SPLASH_RECORD: usize = 103;
/// `0x6c9f60` in E: the minimum depth of a streak.
const NEAR_E: f32 = 128.0 / 4096.0;

/// The colours of both ends of the streak (`0x45c7cb..0x45c84b`), with `light` = `0x6fd79c`.
pub fn streak_colors(light: u8) -> [u8; 2] {
    [0x1e, 0x96].map(|c: i32| (c * i32::from(light) / 255).max(0x20) as u8)
}

/// The distance (u) at which the fog covers everything: `1.5 · 0x6c9f80 · dist`, with the `0.01`
/// minimum of `SetFogMode`. `far` is the `0x6c9f80` ([`crate::object_visibility::far_for_lod`]):
/// [`FAR`](crate::object_visibility::FAR) (17 cells) in the normal game, and the whole-map range with
/// the *Max Draw Distance* improvement, as in the original when the range changes.
pub fn fog_end(dist: f32, far: f32) -> f32 {
    1.5 * far * dist.max(0.01)
}

/// Sets, changes or removes the fog of the camera.
pub fn apply_fog(
    drawing: Option<Res<FrameDrawing>>,
    mut commands: Commands,
    cameras: Query<(Entity, Option<&DistanceFog>), lm24_render_bevy::MainCamera>,
    mut logged: Local<bool>,
) {
    let target = drawing.as_deref().and_then(|dr| {
        let far = crate::object_visibility::far_for_lod(dr.link.data_track.grid.lod);
        dr.frame_fog().map(|(c, d)| {
            let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
            (lm24_render_bevy::raw_color::rgb(r, g, b), fog_end(d, far) / 4096.0)
        })
    });
    if target.is_some() != *logged {
        *logged = target.is_some();
        println!("fog: {target:?} (colour, end in E)");
    }
    for (e, current) in &cameras {
        match target {
            Some((color, stop_at)) => {
                let equal = current.is_some_and(|f| {
                    f.color == color && matches!(f.falloff, FogFalloff::Linear { end, .. } if end == stop_at)
                });
                if !equal {
                    commands.entity(e).try_insert(DistanceFog {
                        color: color,
                        falloff: FogFalloff::Linear { start: 0.0, end: stop_at },
                        ..default()
                    });
                }
            }
            None if current.is_some() => {
                commands.entity(e).try_remove::<DistanceFog>();
            }
            None => {}
        }
    }
}

/// The text in Bevy's `pbr_functions.wesl` (`apply_fog`) that passes the distance to the eye to the
/// linear fog.
const FOG_BY_DISTANCE: &str =
    "package::render::fog::linear_fog(fog_params, input_color, distance, scattering)";
/// The same with the depth of `SetFogMode`: `view_z` is the fragment's `z` in view space (the
/// camera looks along −z).
const FOG_BY_DEPTH: &str =
    "package::render::fog::linear_fog(fog_params, input_color, -view_z, scattering)";

/// The shader source with the linear fog measured by depth, or `None` if there is nothing to
/// replace.
pub fn swap_distance_by_depth(code: &str) -> Option<String> {
    code
        .contains(FOG_BY_DISTANCE)
        .then(|| code.replace(FOG_BY_DISTANCE, FOG_BY_DEPTH))
}

/// When Bevy's `pbr_functions.wesl` loads, replaces the distance to the eye with the depth in the
/// linear fog.
pub fn fog_by_depth(
    events: Option<Res<Messages<AssetEvent<Shader>>>>,
    mut cursor: Local<bevy::ecs::message::MessageCursor<AssetEvent<Shader>>>,
    shaders: Option<ResMut<Assets<Shader>>>,
) {
    // Without a graphics card (the tests) there are no shaders.
    let (Some(events), Some(mut shaders)) = (events, shaders) else { return };
    for ev in cursor.read(&events) {
        let AssetEvent::Added { id } = ev else { continue };
        let Some(s) = shaders.get(*id) else { continue };
        if !s.path.ends_with("pbr_functions.wesl") {
            continue;
        }
        let code = s.source.as_str().to_owned();
        match swap_distance_by_depth(&code) {
            Some(new) => {
                if let Some(mut s) = shaders.get_mut(*id) {
                    s.source = bevy::shader::Source::Wesl(new.into());
                }
                println!("fog: pbr_functions.wesl measures the depth (-view_z)");
            }
            None => println!("fog: WARNING, Bevy's apply_fog changed; the fog stays by distance"),
        }
    }
}

/// The view of a frame: the eye, the axes (right, up, front) and the half tangents.
#[derive(Clone, Copy, Debug)]
pub struct RainView {
    pub t: Transform,
    pub tan: Vec2,
}

impl RainView {
    /// The world point at `(right, top, depth)`.
    fn local(&self, p: Vec3) -> Vec3 {
        let r = self.t.rotation.inverse() * (p - self.t.translation);
        Vec3::new(r.x, r.y, -r.z)
    }
    fn world(&self, l: Vec3) -> Vec3 {
        self.t.translation + self.t.rotation * Vec3::new(l.x, l.y, -l.z)
    }
    fn inside(&self, l: Vec3) -> bool {
        l.z > NEAR_E && l.x.abs() <= self.tan.x * l.z && l.y.abs() <= self.tan.y * l.z
    }
}

/// The 4 corners of a streak (tail, tail, head, head), as thick as one pixel of 480 lines; `None`
/// if it is not in front of the camera.
pub fn streak_ribbon(
    tail: Vec3,
    head: Vec3,
    previous: &RainView,
    current: &RainView,
) -> Option<[Vec3; 4]> {
    let (a, b) = (previous.local(tail), current.local(head));
    if !previous.inside(a) || !current.inside(b) {
        return None;
    }
    let dir = (b.truncate() / b.z - a.truncate() / a.z).normalize_or(Vec2::Y);
    let side = Vec2::new(-dir.y, dir.x) * (current.tan.y / 480.0);
    let corner = |l: Vec3, s: f32| current.world(l + (side * (s * l.z)).extend(0.0));
    Some([corner(a, -1.0), corner(a, 1.0), corner(b, 1.0), corner(b, -1.0)])
}

/// The mesh and entity of the rain and the splashes, and the cameras of the last two game frames.
#[derive(Default)]
pub struct RainState {
    streaks: Option<(Entity, Handle<Mesh>)>,
    splashs: Option<(Entity, Handle<Mesh>)>,
    /// `(game frame, its camera, previous camera)`.
    cameras: Option<(i64, RainView, RainView)>,
    track: Option<Option<u32>>,
    uv: [f32; 4],
    image: Option<Handle<Image>>,
    logged: bool,
}

/// Quads with vertex colours.
#[derive(Default)]
struct Square {
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    color: Vec<[f32; 4]>,
}

impl Square {
    fn join(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], color: [u8; 4], alpha: f32) {
        self.pos.extend(p.map(|v| v.to_array()));
        self.uv.extend(uv);
        self.color.extend(color.map(|c| {
            let c = f32::from(c) / 255.0;
            [c, c, c, alpha]
        }));
    }
    fn mesh(self) -> Mesh {
        let n = self.pos.len() as u32 / 4;
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; self.pos.len()]);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.color);
        m.insert_indices(Indices::U32(
            (0..n).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect(),
        ));
        m
    }
}

/// Draws the streaks and splashes of the frame.
#[allow(clippy::too_many_arguments)]
pub fn draw_rain(
    drawing: Option<Res<FrameDrawing>>,
    mut commands: Commands,
    camera: Query<(&Transform, &Projection), lm24_render_bevy::MainCamera>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    images: Option<ResMut<Assets<Image>>>,
    game: Option<Res<crate::Game>>,
    choice: Option<Res<crate::menus::Choice>>,
    mut state: Local<RainState>,
) {
    let (Some(mut meshes), Some(mut materials)) = (meshes, materials) else {
        return;
    };
    let s = &mut *state;
    let Some(d) = drawing else {
        for (e, _) in [s.streaks.take(), s.splashs.take()].into_iter().flatten() {
            commands.entity(e).try_despawn();
        }
        s.cameras = None;
        return;
    };
    let Ok((t, Projection::Perspective(p))) = camera.single() else {
        return;
    };
    let ty = (p.fov * 0.5).tan();
    let current = RainView { t: *t, tan: Vec2::new(ty * p.aspect_ratio, ty) };
    // The previous camera is that of the previous game frame (30 per second), not of the window's.
    let previous = match s.cameras {
        Some((f, _, before)) if f == d.frame => before,
        Some((_, its, _)) => its,
        None => current,
    };
    s.cameras = Some((d.frame, current, previous));
    let cut = d.cut_in_this_frame;
    let stop = d.link.rain.as_ref().is_some_and(|c| c.pause);
    let previous = if cut || stop { current } else { previous };
    let base = if cut { 0.0 } else { current.t.translation.y * 0.5 };
    let colors = streak_colors(d.frame_link.clock.dark);

    // The splash image, once per track and only with rain.
    let rain = d.link.rain.is_some();
    let number = choice.as_deref().and_then(|e| e.track);
    if rain && s.track != Some(number) {
        s.track = Some(number);
        if let (Some(j), Some(mut img)) = (game.as_deref(), images) {
            let mut r = crate::car_lights::load_record_sprites(
                j,
                number,
                &[SPLASH_RECORD],
                &mut img,
                &mut meshes,
            );
            let sprite = r.remove(&SPLASH_RECORD);
            s.uv = sprite.as_ref().map_or([0.0; 4], |k| k.uv);
            s.image = sprite.map(|k| k.image);
        }
        // The material holds the track image: rebuilt.
        if let Some((e, _)) = s.splashs.take() {
            commands.entity(e).try_despawn();
        }
    }

    let (mut streaks, mut splashs) = (Square::default(), Square::default());
    // In front of everything (`w = 1`): right after the near plane.
    let prof = p.near * 1.5;
    let [u0, v0, u1, v1] = s.uv;
    for q in &d.link.output {
        match *q {
            Primitive::StreakRain { x, z, h } => {
                let at = |h: i32| {
                    Vec3::new(x as f32 / 4096.0, h as f32 / 4096.0 + base, z as f32 / 4096.0)
                };
                if let Some(f) = streak_ribbon(at(h + 500), at(h), &previous, &current) {
                    let [a, b] = colors;
                    streaks.join(f, [[0.0; 2]; 4], [a, a, b, b], STREAK_ALPHA);
                }
            }
            Primitive::SplashRain { x, y, deviation, color } => {
                let k = 2.0 * current.tan.y / 480.0 * prof;
                let cx = (x as f32 / 320.0 - 1.0) * current.tan.x * prof;
                let cy = (1.0 - y as f32 / 240.0) * current.tan.y * prof;
                let o = deviation as f32 * k;
                let c = [(-o, -o), (o, -o), (o, o), (-o, o)]
                    .map(|(dx, dy)| current.world(Vec3::new(cx + dx, cy + dy, prof)));
                splashs.join(c, [[u0, v0], [u1, v0], [u1, v1], [u0, v1]], [color; 4], SPLASH_ALPHA);
            }
            _ => {}
        }
    }
    if !rain && s.streaks.is_none() {
        return;
    }
    if !s.logged && !streaks.pos.is_empty() {
        s.logged = true;
        println!(
            "rain: drawing ({} streaks on screen, step {:?} u, splash {})",
            streaks.pos.len() / 4,
            d.link.rain.as_ref().map(|c| c.density),
            if s.image.is_some() { "with texture" } else { "WITHOUT texture" }
        );
    }
    let mut put = |target: &mut Option<(Entity, Handle<Mesh>)>,
                   q: Square,
                   image: Option<Handle<Image>>,
                   in_screen: bool| {
        let v = if q.pos.is_empty() { Visibility::Hidden } else { Visibility::Inherited };
        let mesh = q.mesh();
        if let Some((e, h)) = target {
            if let Some(mut m) = meshes.get_mut(&*h) {
                *m = mesh;
            }
            commands.entity(*e).try_insert(v);
            return;
        }
        let h = meshes.add(mesh);
        let m = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: image,
            unlit: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            depth_bias: 2.0 * lm24_render_bevy::SUM_ORDER,
            // The splash has `w = 1`: the fog does not reach it.
            fog_enabled: !in_screen,
            ..default()
        });
        let e = commands
            .spawn((
                Mesh3d(h.clone()),
                MeshMaterial3d(m),
                Transform::default(),
                bevy::camera::visibility::NoFrustumCulling,
                v,
            ))
            .id();
        *target = Some((e, h));
    };
    put(&mut s.streaks, streaks, None, false);
    if s.image.is_some() {
        put(&mut s.splashs, splashs, s.image.clone(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(eye: Vec3) -> RainView {
        RainView {
            t: Transform::from_translation(eye).looking_to(Vec3::NEG_Z, Vec3::Y),
            tan: Vec2::new(1.0, 0.5),
        }
    }

    #[test]
    fn streak_colors_has_0x20_minimum() {
        assert_eq!(streak_colors(255), [0x20, 150]);
        assert_eq!(streak_colors(4), [0x20, 0x20]);
    }

    #[test]
    fn fog_linear_passes_measure_depth() {
        let code = "let view_z = view_pos.z;
    return package::render::fog::linear_fog(fog_params, input_color, distance, scattering);
    exponential_fog(fog_params, input_color, distance, scattering)";
        let new = swap_distance_by_depth(code).unwrap();
        assert!(new.contains("linear_fog(fog_params, input_color, -view_z, scattering)"));
        assert!(new.contains("exponential_fog(fog_params, input_color, distance, scattering)"));
        assert_eq!(swap_distance_by_depth(&new), None);
    }

    #[test]
    fn fog_end_and_from_dll() {
        use crate::object_visibility::FAR;
        assert!((fog_end(0.15, FAR) - 31_334.4).abs() < 1.0);
        assert!((fog_end(0.5, FAR) - 104_448.0).abs() < 1.0);
        assert_eq!(fog_end(0.0, FAR), fog_end(0.01, FAR));
        // Max Draw Distance (138 cells): the end follows the range.
        let far = (138 << 13) as f32;
        assert!((fog_end(0.5, far) - 0.75 * far).abs() < 1.0);
    }

    #[test]
    fn streak_needs_from_two_tips_and_follows_previous_camera() {
        let v = view(Vec3::ZERO);
        let (tail, head) = (Vec3::new(0.0, 0.1, -1.0), Vec3::new(0.0, 0.0, -1.0));
        let f = streak_ribbon(tail, head, &v, &v).unwrap();
        assert!(((f[0] + f[1]) * 0.5 - tail).length() < 1e-5);
        assert!(((f[2] + f[3]) * 0.5 - head).length() < 1e-5);
        assert!(streak_ribbon(Vec3::new(0.0, 0.9, -1.0), head, &v, &v).is_none());
        assert!(streak_ribbon(tail, Vec3::new(0.0, 0.0, 1.0), &v, &v).is_none());
        let f = streak_ribbon(tail, head, &view(Vec3::new(0.0, 0.0, 0.2)), &v).unwrap();
        assert!(((f[0] + f[1]) * 0.5 - Vec3::new(0.0, 0.1, -1.2)).length() < 1e-5);
    }
}
