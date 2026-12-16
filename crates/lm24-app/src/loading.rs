//! The loading screen of the race: `Data\Gfx\Loading\<N>.tga`.
//!
//! The graphics DLL draws it. `DLLOpen` (`d3ddll.dll` `0x1000287a`) calls `FUN_10002180(-1)`, which
//! opens `..\data\gfx\loading\%d.tga` with the track number `[game+0x20c7c]` (−20 if ≥ 20) and
//! reads the `640×480×3` bytes after the 18-byte header. `UpdateProgress` (`0x10008340`) draws the
//! bar over it. Here the race is built behind the image, which stays until the renderer is ready.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, PipelineCache, TextureDimension};
use bevy::render::{Render, RenderApp};

use crate::menus::{Choice, Phase};
use crate::Game;

/// The image number for the track `number` (`FUN_10002180`: `≥ 0x14` ⇒ `− 0x14`).
pub fn image_number(track_number: u32) -> u32 {
    if track_number >= 0x14 {
        track_number - 0x14
    } else {
        track_number
    }
}

/// The path of the image (`..\data\gfx\loading\%d.tga`, from the `Bin` folder).
pub fn image_path(root: &std::path::Path, track_number: u32) -> std::path::PathBuf {
    root.join("Data")
        .join("Gfx")
        .join("Loading")
        .join(format!("{}.tga", image_number(track_number)))
}

/// How many pipelines the renderer still has to compile (written in the render world).
#[derive(Resource, Clone, Default)]
pub struct PipelinesPerCompile(pub Arc<AtomicUsize>);

/// The stage of the screen.
#[derive(Resource, Default, Debug, PartialEq, Eq)]
pub enum LoadingScreen {
    /// Nothing to show.
    #[default]
    Nil,
    /// The image was set; `frames` since then (`mount_scene` waits 1).
    Shown {
        camera: Entity,
        image: Entity,
        frames: u32,
        /// Consecutive frames already in the race without pipelines to compile.
        ready: u32,
    },
    /// The renderer is ready: the image stays and the flag appears over it (the end of
    /// `RaceLoadTrackAndCars`).
    Flag { camera: Entity, image: Entity },
    /// There was no image (track without a `.tga`): `mount_scene` runs at once.
    WithoutImage,
}

impl LoadingScreen {
    /// The image is still on screen: the race (the frame) waits.
    pub fn loading(&self) -> bool {
        matches!(self, Self::Shown { .. } | Self::Flag { .. })
    }

    /// The phase of the flag over the image.
    pub fn showing_flag(&self) -> bool {
        matches!(self, Self::Flag { .. })
    }
}

/// The extra condition of `mount_scene`: the image was already presented (or there is none).
pub fn ready_screen(e: Option<Res<LoadingScreen>>) -> bool {
    let Some(e) = e else { return true };
    match *e {
        LoadingScreen::Shown { frames, .. } => frames >= 1,
        LoadingScreen::Flag { .. } | LoadingScreen::WithoutImage => true,
        LoadingScreen::Nil => false,
    }
}

/// In the 1st frame of `RunningMounting`: shows the track image full screen (a 2D camera on top).
pub(crate) fn show(
    mut commands: Commands,
    phase: Res<Phase>,
    mut state: ResMut<LoadingScreen>,
    game: Option<Res<Game>>,
    choice: Option<Res<Choice>>,
    mut images: ResMut<Assets<Image>>,
) {
    if *phase != Phase::RunningMounting {
        return;
    }
    match &mut *state {
        LoadingScreen::Shown { frames, .. } => {
            *frames += 1;
            return;
        }
        LoadingScreen::WithoutImage | LoadingScreen::Flag { .. } => return,
        LoadingScreen::Nil => {}
    }
    let number = choice
        .as_deref()
        .and_then(|e| e.track)
        .or_else(|| game.as_deref().and_then(|j| j.runtime.tracks.first()).map(|t| t.number));
    let tga = match (game.as_deref(), number) {
        (Some(j), Some(n)) => lm24_data::tga::TgaImage::open(image_path(&j.runtime.root, n)).ok(),
        _ => None,
    };
    let Some(tga) = tga else {
        println!("loading: no image for track {number:?} — mounting at once");
        *state = LoadingScreen::WithoutImage;
        return;
    };
    println!(
        "loading: Data\\Gfx\\Loading\\{}.tga ({}x{}) on screen",
        number.map_or(0, image_number),
        tga.width,
        tga.height
    );
    let h = images.add(Image::new(
        Extent3d {
            width: tga.width,
            height: tga.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        tga.rgba,
        // Raw: the camera draws to the gamma target (`lm24_render_bevy::raw_color`).
        lm24_render_bevy::raw_color::FORMAT,
        RenderAssetUsages::default(),
    ));
    let camera = commands
        .spawn((
            Camera2d,
            // The same stack as the race's 3D camera, in gamma (`lm24_render_bevy::raw_color`).
            bevy::camera::CompositingSpace::Srgb,
            Camera {
                order: 1000,
                // `UpdateProgress` clears the screen (`ClearBuffers`) before copying the image:
                // black around it.
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
        ))
        .id();
    let image = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                // Placed by `position` (640×480 scaled, centred; never stretched).
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(0.0),
                height: Val::Px(0.0),
                ..default()
            },
            ImageNode {
                image: h,
                image_mode: NodeImageMode::Stretch,
                ..default()
            },
            GlobalZIndex(i32::MAX),
            UiTargetCamera(camera),
        ))
        .id();
    *state = LoadingScreen::Shown {
        camera,
        image,
        frames: 0,
        ready: 0,
    };
}

/// In the race: once the renderer has compiled everything (3 frames in a row) the flag starts over
/// the image.
fn take(
    mut commands: Commands,
    phase: Res<Phase>,
    mut state: ResMut<LoadingScreen>,
    pending: Res<PipelinesPerCompile>,
    intro: Option<Res<crate::race_intro::RaceIntro>>,
) {
    if *phase != Phase::Race {
        return;
    }
    if let LoadingScreen::Flag { camera, image } = *state {
        if !intro.as_deref().is_some_and(|i| i.active && !i.finished_loading()) {
            println!(
                "loading: the flag reached t={} — the image leaves and the race starts",
                intro.as_deref().map_or(0, |i| i.t)
            );
            commands.entity(image).despawn();
            commands.entity(camera).despawn();
            *state = LoadingScreen::Nil;
        }
        return;
    }
    let LoadingScreen::Shown {
        camera,
        image,
        ready,
        ..
    } = &mut *state
    else {
        if *state == LoadingScreen::WithoutImage {
            *state = LoadingScreen::Nil;
        }
        return;
    };
    if pending.0.load(Ordering::Relaxed) == 0 {
        *ready += 1;
    } else {
        *ready = 0;
    }
    if *ready >= 3 {
        println!("loading: renderer ready — the flag appears over the image");
        *state = LoadingScreen::Flag {
            camera: *camera,
            image: *image,
        };
    }
}

/// The scale of the loading screen: the original draws in screen pixels (the 640×480 image
/// unstretched); here it is scaled to the window.
pub fn screen_scale(width: f32, height: f32) -> f32 {
    (width / 800.0).min(height / 600.0).max(0.0)
}

/// The rectangle of the image (x, y, width, height) in window pixels, y down: `((W − 640)/2, (H −
/// 480)/2)`, scaled.
pub fn image_rectangle(width: f32, height: f32) -> [f32; 4] {
    let k = screen_scale(width, height);
    let (w, h) = (640.0 * k, 480.0 * k);
    [(width - w) * 0.5, (height - h) * 0.5, w, h]
}

/// A vertex of the bar: position (window pixels, y down) and RGB colour.
pub type BarVertex = ([f32; 2], [u8; 3]);

/// The bar of `UpdateProgress(p)` (d3ddll `0x10008340`): three fans of 4 vertices, in the original
/// order.
pub fn bar_geometry(width: f32, height: f32, p: f32) -> [[BarVertex; 4]; 3] {
    let k = screen_scale(width, height);
    let x0 = width * 0.5 - 200.0 * k;
    let y0 = height - 50.0 * k;
    let x = |d: f32| x0 + d * k;
    let y = |d: f32| y0 + d * k;
    const B: [u8; 3] = [0xff, 0xff, 0xff];
    const C: [u8; 3] = [0x20, 0x20, 0x20];
    const P: [u8; 3] = [0, 0, 0];
    let right = (32.0 + 223.0 * p).clamp(0.0, 255.0) as u8;
    let r0 = [0x20, 0, 0];
    let r1 = [right, 0, 0];
    let end = 400.0 * p;
    [
        [
            ([x(-1.0), y(26.0)], C),
            ([x(-1.0), y(-1.0)], B),
            ([x(401.0), y(-1.0)], C),
            ([x(401.0), y(26.0)], B),
        ],
        [
            ([x(0.0), y(25.0)], P),
            ([x(0.0), y(0.0)], P),
            ([x(400.0), y(0.0)], P),
            ([x(400.0), y(25.0)], P),
        ],
        [
            ([x(0.0), y(25.0)], r0),
            ([x(0.0), y(0.0)], r0),
            ([x(end), y(0.0)], r1),
            ([x(end), y(25.0)], r1),
        ],
    ]
}

/// The progress shown by the bar (`UpdateProgress` in `RaceLoadTrackAndCars`: 0.5 after the track,
/// then
/// rising with each car).
pub fn bar_progress(e: &LoadingScreen, mounted: bool) -> Option<f32> {
    match e {
        LoadingScreen::Flag { .. } => Some(1.01),
        LoadingScreen::Shown { .. } if mounted => Some(1.0),
        _ => None,
    }
}

/// The pieces of the bar (2D camera and mesh), rebuilt every frame.
#[derive(Component)]
struct BarPiece;

/// Places the image (640×480 scaled, centred) and draws the bar over it.
#[allow(clippy::too_many_arguments)]
fn position(
    mut commands: Commands,
    phase: Res<Phase>,
    state: Res<LoadingScreen>,
    window: Query<&Window>,
    mut nodes: Query<&mut Node>,
    pieces: Query<Entity, With<BarPiece>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for e in &pieces {
        commands.entity(e).despawn();
    }
    let image = match *state {
        LoadingScreen::Shown { image, .. }
        | LoadingScreen::Flag { image, .. } => image,
        _ => return,
    };
    let Some(w) = window.iter().next() else { return };
    let (lw, lh) = (w.width(), w.height());
    if let Ok(mut n) = nodes.get_mut(image) {
        let [x, y, rw, rh] = image_rectangle(lw, lh);
        n.left = Val::Px(x);
        n.top = Val::Px(y);
        n.width = Val::Px(rw);
        n.height = Val::Px(rh);
    }
    let Some(p) = bar_progress(&state, *phase == Phase::Race) else {
        return;
    };
    let mut pos = Vec::with_capacity(12);
    let mut color = Vec::with_capacity(12);
    let mut idx = Vec::with_capacity(18);
    for fan in bar_geometry(lw, lh, p) {
        let base = pos.len() as u32;
        for ([x, y], c) in fan {
            pos.push([x - lw / 2.0, lh / 2.0 - y, 0.0]);
            color.push(Color::srgb_u8(c[0], c[1], c[2]).to_linear().to_f32_array());
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut m = Mesh::new(
        bevy::render::mesh::PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
    m.insert_indices(bevy::render::mesh::Indices::U32(idx));
    commands.spawn((
        BarPiece,
        Camera2d,
        // The same stack as the race's 3D camera, in gamma (`lm24_render_bevy::raw_color`).
        bevy::camera::CompositingSpace::Srgb,
        Camera {
            // Over the image (1000), under the flag (1100).
            order: 1001,
            clear_color: ClearColorConfig::None,
            ..default()
        },
    ));
    commands.spawn((
        BarPiece,
        Mesh2d(meshes.add(m)),
        MeshMaterial2d(materials.add(ColorMaterial::default())),
        Transform::default(),
    ));
}

/// In the render world: how many pipelines wait for compilation.
fn count_pipelines(cache: Res<PipelineCache>, p: Res<PipelinesPerCompile>) {
    p.0.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
}

/// Registers the loading screen (called in `main`).
pub fn log(app: &mut App) {
    let pending = PipelinesPerCompile::default();
    app.insert_resource(pending.clone())
        .init_resource::<LoadingScreen>()
        .add_systems(Update, (show, take, position).chain());
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .insert_resource(pending)
            .add_systems(Render, count_pipelines);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_number_takes_20_tracks_20_to_top() {
        assert_eq!(image_number(2), 2);
        assert_eq!(image_number(19), 19);
        assert_eq!(image_number(0x14), 0);
        assert_eq!(image_number(22), 2);
    }

    #[test]
    fn install_images_open_with_640x480() {
        let root = std::path::PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours");
        let Ok(t) = lm24_data::tga::TgaImage::open(image_path(&root, 2)) else {
            eprintln!("NOTE: no installation; test skipped");
            return;
        };
        assert_eq!((t.width, t.height), (640, 480));
    }

    #[test]
    fn mount_scene_wait_one_frame_with_image() {
        let mut app = App::new();
        app.init_resource::<LoadingScreen>();
        let system = app
            .world_mut()
            .register_system(|e: Option<Res<LoadingScreen>>| ready_screen(e));
        assert!(!app.world_mut().run_system(system).unwrap());
        *app.world_mut().resource_mut::<LoadingScreen>() = LoadingScreen::WithoutImage;
        assert!(app.world_mut().run_system(system).unwrap());
    }

    #[test]
    fn image_keeps_4_3_and_bar_and_from_original() {
        assert_eq!(image_rectangle(800.0, 600.0), [80.0, 60.0, 640.0, 480.0]);
        let [_, _, w, h] = image_rectangle(1920.0, 1080.0);
        assert!((w / h - 4.0 / 3.0).abs() < 1e-4 && (h - 864.0).abs() < 1e-3);
        let b = bar_geometry(800.0, 600.0, 1.0);
        assert_eq!(b[0][1], ([199.0, 549.0], [0xff; 3]));
        assert_eq!(b[1][3].0, [600.0, 575.0]);
        assert_eq!(b[2][2], ([600.0, 550.0], [255, 0, 0]));
        assert_eq!(bar_geometry(800.0, 600.0, 1.01)[2][2].0[0], 604.0);
        assert_eq!(bar_progress(&LoadingScreen::WithoutImage, true), None);
    }
}
