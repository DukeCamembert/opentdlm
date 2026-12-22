//! `lm24-viewer` — the project's **viewer** (a debug tool, **not the game**).
//!
//! Opens the installed tracks and puts a car on the grid, drawn by the **same code as the game**:
//! `lm24-engine` builds the world and the scene (`render::mount`) and `lm24-render-bevy` translates
//! it for the GPU (`draw`) — see `scene.rs`. The interface is egui (`ui.rs`): pick the track, sky,
//! darkness and car on the left; see what was drawn and the car sheet on the right. The «Images» tab
//! shows the textures, the frontend images and the track script map (`images.rs`). `H` hides the
//! menus. Changing the car keeps the camera where it is; changing the track resets it.
//!
//! Reads the game installation at run time (`LM24_GAME_DIR`, the saved root or the default path)
//! and never writes to it.
//!
//! ```text
//! cargo run --release -p lm24-viewer                                      # the first track
//! cargo run --release -p lm24-viewer -- "<game>\Data\track07\track07.trk"  # that track
//! $env:CAR = "LMCAR08"; cargo run --release -p lm24-viewer               # with that car on the grid
//! ```
//!
//! `LM24_SCREENSHOT=<path.png>` saves a screenshot once the scene is built, then exits.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::CameraOutputMode;
use bevy::prelude::*;
use bevy::render::render_resource::BlendState;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy_egui::{EguiGlobalSettings, EguiPlugin, EguiPrimaryContextPass, PrimaryEguiContext};

mod camera;
mod drawing;
mod effects;
mod images;
mod scene;
mod sheet;
mod state;
mod ui;
mod wheels;

use scene::UiOverlayCamera;
use state::State;

/// An empty layer (the interface camera only draws egui).
const INTERFACE_LAYER: usize = 31;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let state = State::at_startup(&args);
    info!(
        "viewer: {} tracks, {} cars, {} skies in {}",
        state.tracks.len(),
        state.cars.len(),
        state.skies.len(),
        state.root.display()
    );
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "lm24 · viewer".to_string(),
            resolution: (1600, 900).into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(EguiPlugin::default())
    .add_plugins(lm24_render_bevy::PluginSceneRender)
    // The triangle edges (`drawing.rs`). On a GPU without `POLYGON_MODE_LINE` the plugin does not
    // load and leaves a warning in the log.
    .add_plugins(bevy::pbr::wireframe::WireframePlugin::default())
    .insert_resource(state)
    .init_resource::<images::Images>()
    .init_resource::<wheels::SceneWheels>()
    .init_resource::<effects::SceneEffects>()
    .init_resource::<ui::HiddenMenus>()
    .add_systems(Startup, startup)
    .add_systems(EguiPrimaryContextPass, (ui::style, ui::panels).chain())
    .add_systems(Update, (scene::rebuild, cameras_for_tab, screenshot_if_asked))
    .add_systems(Update, (drawing::wireframe, drawing::filtering.after(scene::rebuild)))
    .add_systems(
        Update,
        ui::toggle_menus.run_if(not(bevy_egui::input::egui_wants_any_keyboard_input)),
    );
    camera::register(&mut app);
    // The wheels are rebuilt with this frame's camera (after `apply`).
    app.add_systems(
        Update,
        (wheels::update, effects::lights, effects::dent).after(camera::apply),
    );
    app.run();
}

/// The interface camera: draws only egui, on top of the scene, and is never removed.
///
/// **It is not on the 3D camera's gamma pipeline** (`CompositingSpace::Srgb`, `raw_color`): bevy_egui
/// 0.43 can only draw into an `Rgba8UnormSrgb` target, and with the gamma pipeline's `Rgba8Unorm`
/// target the GPU rejects the draw and the app closes ("Incompatible color attachments"). So it has
/// its own sRGB target, cleared to transparent, and Bevy lays it over the scene with premultiplied
/// alpha blending (what egui writes).
fn startup(mut commands: Commands, mut egui: ResMut<EguiGlobalSettings>) {
    egui.auto_create_primary_context = false;
    commands.spawn((
        UiOverlayCamera,
        PrimaryEguiContext,
        Camera2d,
        Camera {
            order: 100,
            clear_color: ClearColorConfig::Custom(Color::NONE),
            output_mode: CameraOutputMode::Write {
                blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                clear_color: ClearColorConfig::None,
            },
            ..default()
        },
        RenderLayers::layer(INTERFACE_LAYER),
        bevy::core_pipeline::tonemapping::Tonemapping::None,
        bevy::core_pipeline::tonemapping::DebandDither::Disabled,
    ));
}

/// In the «Images» tab the 3D camera is switched off and the interface camera clears to an opaque dark
/// colour; in the 3D scene it clears to transparent so the scene shows underneath (with no scene
/// built it also clears to dark, so no garbage is left in the window).
fn cameras_for_tab(
    images: Res<images::Images>,
    mut three_d: Query<&mut Camera, (With<Camera3d>, Without<UiOverlayCamera>, Without<lm24_render_bevy::LayerCamera>)>,
    mut interface: Query<&mut Camera, With<UiOverlayCamera>>,
) {
    let mut any_3d = false;
    for mut c in &mut three_d {
        let active = !images.open;
        if c.is_active != active {
            c.is_active = active;
        }
        any_3d |= active;
    }
    let clear = if any_3d {
        ClearColorConfig::Custom(Color::NONE)
    } else {
        ClearColorConfig::Custom(Color::srgb(0.09, 0.09, 0.09))
    };
    for mut c in &mut interface {
        let transparent = matches!(c.clear_color, ClearColorConfig::Custom(col) if col.alpha() == 0.0);
        if transparent != any_3d {
            c.clear_color = clear.clone();
        }
    }
}

/// `LM24_SCREENSHOT=<path>`: saves a screenshot after the scene is built, then exits.
fn screenshot_if_asked(
    mut commands: Commands,
    state: Res<State>,
    mut frames: Local<u32>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(path) = std::env::var_os("LM24_SCREENSHOT") else {
        return;
    };
    if state.info.is_none() && state.error.is_none() {
        return;
    }
    *frames += 1;
    if *frames == 30 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(std::path::PathBuf::from(path)));
    }
    if *frames == 60 {
        exit.write(AppExit::Success);
    }
}
