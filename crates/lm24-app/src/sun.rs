//! The sun: the disc, the lens flare and the glare (`RaceRender` `0x458538..0x4585a7` and
//! `0x45903e..0x4593c1`, `FUN_0045aab0`; `TestPointDrawn` of `d3ddll` `0x10008190`).
//!
//! - The disc: the sprite [`RECORD`] of the `.trk` (a quarter of the sun, mirrored in the 4
//!   quadrants), added right after the sky. It does not depend on the *Lens Flare* option.
//! - The flare: 8 hexagons on the line from the sun to the centre of the screen.
//! - The glare: a white veil over the scene that follows the sun's intensity slowly.

use bevy::prelude::*;
use lm24_render_bevy::raw_color;
use lm24_render_bevy::points_in_view::{self, SunQuestion, ViewPoints};

use crate::lens_reflection::{Hexagon, COLORS};

/// The record of the disc sprite in table `0x6f43e0` of the `.trk` (`0x6f4fd8`).
const RECORD: usize = 77;
/// `0x49fe4c`: the half side of the disc, in pixels at 640×480.
const SIDE_MIDDLE: f32 = 150.0;
/// `0x70674c`: the fraction of the line from the sun to the centre of the screen.
const FRACTIONS: [f32; 8] = [0.35, 0.45, 0.60, 0.90, 1.30, 1.70, 2.00, 2.50];
/// `0x70672c`: the radius of the hexagon (pixels at a width of 640).
const RADII: [f32; 8] = [28.0, 34.0, 38.0, 28.0, 46.0, 38.0, 34.0, 28.0];
/// `0x49fdf0`: the flare is only drawn with `t >= 0.6` (the sun less than ~35° from the centre).
const REFLECTION_T: f32 = 0.6;
/// The frames that the card's answer may take; before that it is still that of the previous
/// question.
const RESPONSE_WAIT: u32 = 4;

/// The level cap (`0x6fe218`) and whether there is a sun (`0x6fd7d4`), by weather code
/// (`FUN_00465710`).
pub fn code_time(code: Option<i32>) -> (i32, bool) {
    match code {
        Some(5..=0x0a) => (0x40, true),
        Some(0x0b) => (0xff, false),
        Some(0x0c..=0x14 | 0x1b..=0x21) => (0, false),
        Some(0x15..=0x1a) => (0x20, true),
        _ => (0xff, true),
    }
}

/// The state of the glare between frames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Dazzle {
    /// `0x7062d4`: the intensity of the sun in the last drawing.
    pub intensity: i32,
    /// `0x6fd784`: follows the intensity slowly.
    tracker: i32,
    /// `0x6c9b70`: the level of this frame (0..255).
    pub level: i32,
}

impl Dazzle {
    /// One game frame (`0x458538..0x4585a7`). `base` = `slot 1` of the `.coN` (`0x6fd8e8`).
    pub fn run_step(&mut self, base: i32, cap: i32, cut: bool) {
        if cut {
            (self.tracker, self.intensity) = (0, 0);
        }
        let this_step = (1 + cap.abs() / 50).min(5);
        self.tracker += (self.intensity - self.tracker).clamp(-this_step, this_step);
        self.level = (base + self.tracker).min(cap);
    }
}

/// The projected sun (`FUN_0045aab0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunInScreen {
    /// The position, in pixels (y down).
    pub pos: [f32; 2],
    /// The dot product with the camera's front (at most ~0.73).
    pub t: f32,
    /// The centre is on screen (the function returns 1): only then there is flare and glare.
    pub inside: bool,
}

/// `sun` in the camera axes (right, up, front). `None` behind the camera or with the whole disc
/// outside.
pub fn project(sun: [f32; 3], focal: f32, tam: [f32; 2]) -> Option<SunInScreen> {
    let [x, y, t] = sun;
    if t <= 0.0 {
        return None;
    }
    let pos = [tam[0] * 0.5 + focal * x / t, tam[1] * 0.5 - focal * y / t];
    let play = |m: f32| (0..2).all(|i| pos[i] + m >= 0.0 && pos[i] - m <= tam[i]);
    play(SIDE_MIDDLE).then(|| SunInScreen { pos, t, inside: play(0.0) })
}

/// `0x7062d4` (`0x45931f..0x4593c1`): with the sun at `dist` from the centre and `points` (0..5)
/// visible.
pub fn intensity(sun: [f32; 2], tam: [f32; 2], points: i32) -> i32 {
    let (dx, dy) = (tam[0] * 0.5 - sun[0], tam[1] * 0.5 - sun[1]);
    let radius = (tam[0] * 0.5).hypot(tam[1] * 0.5);
    let f = 1.0 - dx.hypot(dy) / radius - 0.4;
    if points < 1 || f < 0.0 {
        return 0;
    }
    (points as f32 / 5.0 * 255.0 * f).floor() as i32 & 0xff
}

/// The 8 hexagons and their alpha (`0x4590f4..0x459312`); empty with the sun far from the centre.
pub fn reflection(s: &SunInScreen, tam: [f32; 2]) -> (i32, Vec<Hexagon>) {
    if s.t < REFLECTION_T {
        return (0, Vec::new());
    }
    let d = [tam[0] * 0.5 - s.pos[0], tam[1] * 0.5 - s.pos[1]];
    let v = (0..8)
        .map(|i| Hexagon {
            center: [0, 1].map(|k| (FRACTIONS[i] * d[k] + s.pos[k]).floor()),
            radius: RADII[i],
            color: COLORS[i],
        })
        .collect();
    (((s.t - REFLECTION_T) * 255.0).floor() as i32, v)
}

/// The rotation of the disc by its horizontal position (`x` at a width of 640), in radians,
/// clockwise.
fn rotation(x: f32) -> f32 {
    let a = (x.floor() as i32 >> 1) + 0x140;
    a as f32 * std::f32::consts::TAU / 4096.0
}

/// The colour of the disc, from the clock's sunlight (`0x6fd8f8/8fe/904`).
fn disc_color(sky: [u16; 3]) -> [u8; 3] {
    let c = sky.map(|v| i32::from(v as i16));
    [c[0] >> 5, c[1] >> 5, c[2] >> 6].map(|v| v.clamp(0, 255) as u8)
}

/// The quad of the disc: the texture is a quarter of the sun, with the corner `(u0, v0)` outwards.
fn disc_mesh([u0, v0, u1, v1]: [f32; 4]) -> Mesh {
    use bevy::render::mesh::{Indices, PrimitiveTopology};
    let (mut pos, mut uv, mut idx) = (Vec::new(), Vec::new(), Vec::new());
    for y in [1.0f32, 0.0, -1.0] {
        for x in [-1.0f32, 0.0, 1.0] {
            pos.push([x, y, 0.0]);
            uv.push([if x == 0.0 { u1 } else { u0 }, if y == 0.0 { v1 } else { v0 }]);
        }
    }
    for i in [0u32, 1, 3, 4] {
        idx.extend([i, i + 3, i + 4, i, i + 4, i + 1]);
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; pos.len()]);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(Indices::U32(idx));
    m
}

/// A piece added to the scene: the entity, the material and the last colour.
type Piece = (Entity, Handle<StandardMaterial>);

/// The pieces reused from frame to frame: the disc, the veil and the 8 hexagons.
#[derive(Default)]
pub struct SunReserve {
    pieces: Vec<Piece>,
    /// The track of the loaded sprite (`None` = not loaded).
    track: Option<Option<u32>>,
    /// For how many frames the card has been asked whether the sun is visible.
    asking: u32,
}

const DISC: usize = 0;
const VEIL: usize = 1;
const HEXAGONS: usize = 2;

/// Marks the pieces of the sun.
#[derive(Component)]
pub struct SunPiece;

/// Per frame: projects the sun, asks whether it is visible, draws the disc, the flare and the veil.
#[allow(clippy::too_many_arguments)]
pub fn draw_sun(
    drawing: Option<ResMut<crate::drawing_bevy::FrameDrawing>>,
    mut commands: Commands,
    camera: Query<(&Camera, &Transform, &Projection), lm24_render_bevy::MainCamera>,
    sky: Query<&lm24_render_bevy::SkyScale>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<StandardMaterial>>>,
    images: Option<ResMut<Assets<Image>>>,
    (game, choice, menus): (
        Option<Res<crate::Game>>,
        Option<Res<crate::menus::Choice>>,
        Option<Res<crate::menus::AppMenus>>,
    ),
    (question, points): (Option<ResMut<SunQuestion>>, Option<Res<ViewPoints>>),
    mut r: Local<SunReserve>,
) {
    let (Some(mut meshes), Some(mut materials), Some(mut images)) = (meshes, materials, images) else {
        return;
    };
    let mut new_question = None;
    let mut pieces: [Option<(Transform, Color)>; HEXAGONS + 8] = [None; HEXAGONS + 8];
    let Some(mut d) = drawing else {
        // Outside the race the pieces are removed.
        for (e, _) in r.pieces.drain(..) {
            commands.entity(e).try_despawn();
        }
        (r.track, r.asking) = (None, 0);
        if let Some(mut p) = question {
            p.0 = None;
        }
        return;
    };
    if r.pieces.is_empty() {
        let hexagon = meshes.add(crate::lens_reflection::hexagon_mesh());
        let veil = meshes.add(Rectangle::new(2.0, 2.0));
        for i in 0..pieces.len() {
            let m = materials.add(StandardMaterial {
                base_color: Color::NONE,
                unlit: true,
                cull_mode: None,
                // `SetAlpha(2, a)`: `SRCALPHA / ONE`.
                alpha_mode: AlphaMode::Add,
                fog_enabled: false,
                ..default()
            });
            let e = commands
                .spawn((
                    SunPiece,
                    Mesh3d(if i == VEIL { veil.clone() } else { hexagon.clone() }),
                    MeshMaterial3d(m.clone()),
                    Transform::default(),
                    Visibility::Hidden,
                    bevy::camera::visibility::NoFrustumCulling,
                ))
                .id();
            if i == DISC {
                // The disc comes right after the sky, before the grid and the light glow.
                commands
                    .entity(e)
                    .insert(bevy::camera::visibility::RenderLayers::layer(lm24_render_bevy::TRACK_LAYER));
            }
            r.pieces.push((e, m));
        }
    }
    // The disc sprite, once per track.
    let number = choice.as_deref().and_then(|e| e.track);
    if r.track != Some(number) {
        r.track = Some(number);
        let sprite = game.as_deref().and_then(|j| {
            crate::car_lights::load_record_sprites(j, number, &[RECORD], &mut images, &mut meshes)
                .remove(&RECORD)
        });
        println!("sun: sprite {RECORD} of track {number:?}: {}", sprite.is_some());
        let (e, m) = &r.pieces[DISC];
        if let Some(s) = &sprite {
            commands.entity(*e).try_insert(Mesh3d(meshes.add(disc_mesh(s.uv))));
        }
        if let Some(mut m) = materials.get_mut(m) {
            m.base_color_texture = sprite.map(|s| s.image);
        }
    }
    let mut force = 0;
    if let Ok((cam, t, Projection::Perspective(pp))) = camera.single() {
        let half = (pp.fov * 0.5).tan();
        let view = cam.logical_viewport_size().unwrap_or(Vec2::new(640.0, 480.0));
        let window = cam.logical_target_size().unwrap_or(view);
        // The pixels of the reference screen, and the focal length in them.
        let scale = crate::lens_reflection::REFERENCE_HEIGHT / window.y.max(1.0);
        let tam = [view.x * scale, view.y * scale];
        let focal = tam[1] * 0.5 / half;
        // A point of the reference screen at the depth `prof`.
        let in_world = |p: [f32; 2], prof: f32| {
            let k = prof / focal;
            t.translation
                + t.right() * ((p[0] - tam[0] * 0.5) * k)
                + t.up() * ((tam[1] * 0.5 - p[1]) * k)
                + t.forward() * prof
        };
        let near = pp.near * 4.0;
        let (_, has_sun) = d.sun_time();
        let rel = d.clock.as_ref().filter(|r| has_sun && r.fog_ok);
        let sun = rel.and_then(|r| {
            let s = Vec3::from(r.sun.map(|v| -f32::from(v) / 4096.0));
            let in_axes = [s.dot(*t.right()), s.dot(*t.up()), s.dot(*t.forward())];
            project(in_axes, focal, tam).map(|p| (p, disc_color(r.sky)))
        });
        if let (Some((s, color)), Some(sky)) = (sun, sky.iter().next()) {
            // Between the track (less than 3 radii) and the top of the sky box (10 radii).
            let far = sky.k * lm24_engine::render::SKY_HW as f32 / 4.0;
            let spin = rotation(320.0 + s.pos[0] - tam[0] * 0.5);
            if r.track.is_some() && materials.get(&r.pieces[DISC].1).is_some_and(|m| m.base_color_texture.is_some()) {
                pieces[DISC] = Some((
                    Transform::from_translation(in_world(s.pos, far))
                        .with_rotation(t.rotation * Quat::from_rotation_z(-spin))
                        .with_scale(Vec3::splat(SIDE_MIDDLE / focal * far)),
                    raw_color::rgba_u8(color[0], color[1], color[2], 255),
                ));
            }
            // `0x6eade0 == 1`: the *Lens Flare* option.
            if s.inside && menus.is_none_or(|m| m.0.menus.options.detail.values[3] == 1) {
                let in_fraction = |[dx, dy]: [f32; 2]| Vec2::new((s.pos[0] + dx) / tam[0], (s.pos[1] + dy) / tam[1]);
                new_question = Some((points_in_view::DEVIATIONS.map(in_fraction), pp.near / far));
                r.asking += 1;
                let in_sight = points.as_deref().filter(|_| r.asking > RESPONSE_WAIT).map_or(0, |p| p.0);
                if in_sight >= 1 {
                    force = intensity(s.pos, tam, in_sight);
                    let (alpha, hexagons) = reflection(&s, tam);
                    for (p, h) in pieces[HEXAGONS..].iter_mut().zip(&hexagons) {
                        *p = Some((
                            Transform::from_translation(in_world(h.center, near))
                                .with_rotation(t.rotation)
                                .with_scale(Vec3::splat(h.radius / focal * near)),
                            raw_color::rgba_u8(h.color[0], h.color[1], h.color[2], alpha.clamp(0, 255) as u8),
                        ));
                    }
                }
            }
        }
        let level = d.dazzle.level.clamp(0, 255) as u8;
        if level > 0 {
            let prof = pp.near * 2.0;
            let high = prof * half;
            pieces[VEIL] = Some((
                Transform::from_translation(t.translation + t.forward() * prof)
                    .with_rotation(t.rotation)
                    .with_scale(Vec3::new(high * view.x / view.y.max(1.0) * 1.01, high * 1.01, 1.0)),
                raw_color::rgb_u8(level, level, level),
            ));
        }
    }
    if new_question.is_none() {
        r.asking = 0;
    }
    if let Some(mut p) = question {
        p.0 = new_question;
    }
    d.dazzle.intensity = force;
    for ((e, m), p) in r.pieces.iter().zip(pieces) {
        let Some((t, color)) = p else {
            commands.entity(*e).try_insert(Visibility::Hidden);
            continue;
        };
        if materials.get(m).is_some_and(|m| m.base_color != color) {
            if let Some(mut m) = materials.get_mut(m) {
                m.base_color = color;
            }
        }
        commands.entity(*e).try_insert((t, Visibility::Inherited));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: [f32; 2] = [640.0, 480.0];

    #[test]
    fn level_follows_intensity_in_steps_and_to_in_cap() {
        let mut e = Dazzle { intensity: 100, ..Default::default() };
        for k in 1..=20 {
            e.run_step(0, 0xff, false);
            assert_eq!(e.level, 5 * k);
        }
        e.run_step(0, 0xff, false);
        assert_eq!(e.level, 100);
        e.intensity = 0;
        e.run_step(0, 0xff, false);
        assert_eq!(e.level, 95);
        let mut e = Dazzle { intensity: 200, ..Default::default() };
        e.run_step(0, 0x40, false);
        assert_eq!(e.level, 2);
        for _ in 0..200 {
            e.run_step(0, 0x40, false);
        }
        assert_eq!(e.level, 0x40);
        e.run_step(65, 0xff, true);
        assert_eq!((e.level, e.intensity), (65, 0));
    }

    #[test]
    fn sun_projects_if_with_disc_margin() {
        let s = project([0.0, 0.0, 0.73], 512.0, SCREEN).unwrap();
        assert_eq!((s.pos, s.inside), ([320.0, 240.0], true));
        let s = project([0.1, 0.2, 0.5], 512.0, SCREEN).unwrap();
        assert!((s.pos[0] - 422.4).abs() < 0.01 && (s.pos[1] - 35.2).abs() < 0.01, "{s:?}");
        assert!(!project([0.0, 0.3, 0.5], 512.0, SCREEN).unwrap().inside);
        assert!(project([0.0, 0.5, 0.5], 512.0, SCREEN).is_none());
        assert!(project([0.0, 0.0, -0.7], 512.0, SCREEN).is_none());
    }

    #[test]
    fn intensity_falls_from_center_to_outside_and_with_covered_points() {
        assert_eq!(intensity([320.0, 240.0], SCREEN, 5), 153); // 255 · 0,6
        assert_eq!(intensity([320.0, 240.0], SCREEN, 2), 61);
        assert_eq!(intensity([320.0, 240.0], SCREEN, 0), 0);
        assert_eq!(intensity([120.0, 240.0], SCREEN, 5), 25);
        assert_eq!(intensity([20.0, 240.0], SCREEN, 5), 0);
    }

    #[test]
    fn reflection_has_8_hexagons_in_center_line() {
        let s = SunInScreen { pos: [120.0, 40.0], t: 0.7, inside: true };
        let (a, h) = reflection(&s, SCREEN);
        assert_eq!((a, h.len()), (25, 8));
        assert_eq!((h[6].center, h[6].radius), ([520.0, 440.0], 34.0));
        assert!(reflection(&SunInScreen { t: 0.59, ..s }, SCREEN).1.is_empty());
    }

    #[test]
    fn time_and_color() {
        assert_eq!(code_time(None), (0xff, true));
        assert_eq!(code_time(Some(1)), (0xff, true));
        assert_eq!(code_time(Some(7)), (0x40, true));
        assert_eq!(code_time(Some(0x0b)), (0xff, false));
        assert_eq!(code_time(Some(0x1b)), (0, false));
        assert_eq!(code_time(Some(0x15)), (0x20, true));
        assert_eq!(disc_color([255 << 6, 200 << 5, 100 << 6]), [255, 200, 100]);
        assert_eq!(disc_color([0xffff; 3]), [0; 3]);
    }

    #[test]
    fn all_tracks_has_sun_sprite() {
        let root = lm24_core::game_dir::root();
        let mut seen = 0;
        for n in 2..=15 {
            let name = format!("track{n:02}");
            let Ok(trk) = lm24_data::trk::TrkFile::open(
                lm24_core::game_dir::data_dir(&root).join(&name).join(format!("{name}.trk")),
            ) else {
                continue;
            };
            seen += 1;
            let t = crate::race_hud::track_table(&trk);
            let r = t.get(RECORD).and_then(|r| r.index_in_tex().map(|i| (i, r.uv)));
            println!("{name}: {r:?}");
            assert!(r.is_some(), "{name}");
        }
        println!("{seen} tracks");
    }

    #[test]
    #[ignore = "needs a GPU (drawing without a window)"]
    fn sun_dazzles_and_that_this_front_covers() {
        use crate::drawing_bevy::FrameDrawing;
        use bevy::camera::RenderTarget;
        use bevy::core_pipeline::tonemapping::Tonemapping;
        use bevy::render::gpu_readback::{Readback, ReadbackComplete};
        use bevy::render::render_resource::{TextureFormat, TextureUsages};
        #[derive(Resource, Default)]
        struct Read(Vec<u8>);
        const L: u32 = 64;
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    ..default()
                })
                .disable::<bevy::winit::WinitPlugin>(),
        )
        .add_plugins((raw_color::MixInGamaPlugin, points_in_view::ViewPointsPlugin))
        .insert_resource(ClearColor(Color::srgb_u8(50, 50, 50)))
        .init_resource::<Read>()
        .add_systems(Update, draw_sun);
        let mut d = FrameDrawing::with_data(crate::drawing_bevy::tests::test_scene(), Default::default());
        d.clock = Some(crate::frame::ClockOutput {
            sun: [0, 0, 3000],
            fog_ok: true,
            sky: [255 << 6; 3],
            ..Default::default()
        });
        app.insert_resource(d);
        app.finish();
        app.cleanup();
        let mut img = Image::new_target_texture(L, L, TextureFormat::Rgba8UnormSrgb, None);
        img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
        let w = app.world_mut();
        let h = w.resource_mut::<Assets<Image>>().add(img);
        w.spawn(lm24_render_bevy::SkyScale { k: 20.0 / lm24_engine::render::SKY_HW as f32, d: 0 });
        w.spawn((
            points_in_view::camera_that_if_leaves_read(),
            RenderTarget::Image(h.clone().into()),
            Tonemapping::None,
            bevy::camera::CompositingSpace::Srgb,
            Projection::Perspective(PerspectiveProjection { near: 1.0 / 32.0, ..default() }),
            Transform::default(),
        ));
        w.spawn(Readback::texture(h)).observe(|e: On<ReadbackComplete>, mut l: ResMut<Read>| l.0 = e.data.clone());
        let run = |app: &mut App, expected: (i32, u8)| {
            let mut seen = (-1, 0);
            for _ in 0..5000 {
                let mut d = app.world_mut().resource_mut::<FrameDrawing>();
                let (cap, _) = d.sun_time();
                d.dazzle.run_step(0, cap, false);
                app.update();
                let level = app.world().resource::<FrameDrawing>().dazzle.level;
                let corner = app.world().resource::<Read>().0.get(((2 * L + 2) * 4) as usize);
                seen = (level, corner.copied().unwrap_or(0));
                if seen == expected {
                    break;
                }
            }
            assert_eq!(seen, expected);
        };
        run(&mut app, (153, 50 + 153));
        let w = app.world_mut();
        let hub = w.resource_mut::<Assets<Mesh>>().add(Cuboid::default());
        let mat = w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        w.spawn((Mesh3d(hub), MeshMaterial3d(mat), Transform::from_xyz(0.0, 0.0, -3.0)));
        run(&mut app, (0, 50));
    }
}
