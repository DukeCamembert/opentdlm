//! Open TDLM: a rewrite in Rust of *Le Mans 24 Hours* (1999), also known as *Test Drive Le Mans*.
//!
//! This crate is the game. The simulation, the world, the cars, the menus and the scene description
//! are in `lm24-engine`; here they are connected to the window, the graphics card, the sound and
//! the devices (Bevy + wgpu).
//!
//! The game starts in the menus. These variables help with development:
//!
//! - `LM24_GAME_DIR`: the folder of the original installation (only read, never written).
//! - `LM24_NO_MENUS=1`: goes straight to the race; `LM24_TRACK=<n>` and `LM24_CAR=<LMCARnn>` choose
//!   the track and the car.
//! - `LM24_CAM_FREE=1`: the debug camera (arrows and `WASD` move the view instead of the car).
//! - `LM24_AI_PLAYER=1` (debug): the AI drives the player's car for the whole session.
//! - `LM24_CAM_CAR=1` (debug): Page Down / Page Up make the TV cameras follow another car; Home goes
//!   back to the player's camera.
//! - `LM24_NO_HUD=1` (debug): the race starts without the HUD; F10 hides and shows it.
//!
//! The default keys are those of the original ([`input::GAME_KEYS`]): `A` accelerates, `Z` brakes,
//! the left and right arrows steer, `S`/`X` change gear and `Insert` changes the view.
//!
//! ```text
//! cargo run -p lm24-app
//! $env:LM24_GAME_DIR="D:\Le Mans 24 Hours"; cargo run -p lm24-app
//! ```

// The installer's build (`--features no-console`) opens no console window beside the game.
#![cfg_attr(feature = "no-console", windows_subsystem = "windows")]

use bevy::ecs::message::MessageReader;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::render::view::screenshot::{save_to_disk, Screenshot};
use bevy::window::{PresentMode, WindowResolution};
use lm24_data::race_drawing::PassState;
use lm24_data::tex::TexFile;
use std::path::PathBuf;

use lm24_engine::render;
use lm24_engine::runtime::Runtime;
use lm24_engine::video::ConfigVideo;
use lm24_engine::world::{World, Textures};

/// The window icon (the project's, resource 1 of the `.exe`).
mod window_icon;
/// **Interpolation** (improvement): the cars and the camera between the last two steps.
mod interpolation;
/// The introduction of the start (`int0.f24`, `info.avi`, `pc_LM_int.AVI`) before the menus.
mod introduction;
mod name_showcase;
/// The video mode (`LM24_VIDEO`), in its own file.
mod video_player;

mod race_constants;
/// The FPS counter (F12; `LM24_FPS=1`). See [`fps_counter`].
mod fps_counter;
mod drawing_bevy;
mod race_drawing;
mod screen_1_5;
mod screen_9_11;
mod model_names;
mod engine_screens;
mod frame;
/// The race HUD (records of the `.trk`, instruments, strip).
mod race_hud;
/// The Bevy system that draws the race HUD (sprites and strip).
mod race_hud_bevy;
mod drawing_binding;
mod frame_binding;
mod chase_camera;
// The notices in the middle of the HUD (`FUN_0041b240`). See [`race_notices`].
mod race_notices;
// The wrong way notice (`FUN_00474b90`). See [`wrong_way`].
mod wrong_way;
mod frame_link;
mod branch_binding;
mod simulation_binding;
mod sign_flag;
mod commentator;
mod end_camera;
#[cfg(test)]
mod frame_measure;
mod dents_bevy;
mod sparks_bevy;
// The fireworks (`FUN_00411340`/`FUN_004126c0`). See [`fireworks`].
mod fireworks;
mod particles_bevy;
mod tire_marks;
mod tire_marks_bevy;
mod rain_trail;
mod program_weather;
mod rain_trail_bevy;
mod car_shadow_bevy;
mod track_light;
mod car_light;
mod headlight_light;
mod time_bevy;
mod car_glow;
mod car_wheels;
mod gate_strip;
mod car_lights;
mod lens_reflection;
mod pit_panel;
mod pit_menu_layout;
mod branches;
mod step_session;
mod overlay_24h;
mod challenge_ribbon;
mod attract_credits;
mod demo_camera;
mod streak;
/// The playable loop: the physics with a fixed step connected to the game. Pure Rust (no Bevy).
mod track_collision;
mod simulation;
mod simulation_step;
mod object_visibility;

/// The race with N cars: the player + the opponents (the AI). See [`race`].
mod race;
/// The starting state of the AI body.
mod ai_body;
mod qualifying;
mod ai_model;

/// The laps and the start: the lap of the engine (the `CHECKPOINT` gates of the `.ls`,
/// `CarTrackProgress`).
mod laps;

/// The sound: the scene of the engine (`lm24_engine::audio`) connected to the session.
mod sun;
mod sound;

/// Headless diagnosis through Bevy: runs the same scene of the app in an `App` without a window and
/// prints its state.
mod diagnostics;
/// Saving the game (the `WriteCareerSave` of screen 20) in the profile folder, outside the game.
mod save_game;

/// The input: the keys of the GAME -> the car. The map is that of `keydll.dll` and
/// `Bin\lemans.ini`.
mod controller;
mod saved_controls;
mod steering_wheel;
mod glyphs;
mod input;

/// The front end: the game starts in the menus. The flow of the 50 screens is in
/// `lm24_engine::frontend`.
mod menus;

/// Pause menu of the race (pure logic). See [`pause_menu`].
mod pause_menu;
mod music;
mod app_music;

/// The saved options (`lemans.ini` in the profile folder, or `LM24_INI`; never that of the game)
/// and the first start.
mod profile;
mod recorded_race;
mod replay;
mod replays;

/// The text of the menus with the fonts of the game (the `.lmf` of `lemans.pck`). See [`lmf_text`].
mod lmf_text;
// The adapters and the modes of screen 1 (Video Options), and the window when leaving it.
mod menu_video;
// The texts of the menus in the chosen language, read from `frontend.dll`. See [`translations`].
/// Screen 7 (*Select Car* + *Car Setup* of the demonstration), drawn with the pieces of screen 11.
mod car_setup_7;
/// The yellow arrows of screen 13 (Championship).
mod championship;
/// Screen 15 (the standings of the championship).
mod standings;
/// The input box of the e-mail (screen 9), drawn like that of the original.
mod email;
/// Screen 11 (*Select Car* + *Car Setup*) with its drawing and the video of the car.
mod select_car;
mod select_track;
mod translations;
// Screens 30 (Season Results) and 31 (Le Mans Results): the table of 15 with other data.
mod results;
// Screen 33 (*Telemetry*): the drawing of the speed profile, the G diagram and the map.
mod telemetry;
// The trophy screens 29/34/35: the background of the branch, the text boxes and the video frame.
mod trophies;
// Entering the race: the name of the track, the car and the seed (`0x4471c0`).
mod start;
/// The loading screen of the race (`Data\Gfx\Loading\<N>.tga`, `d3ddll.dll` `DLLOpen`).
mod loading;
mod race_intro;
// Repositioning of the AI (`FUN_004205c0`) and hour of slot 3 of the `.coN`: pure functions.
mod repositioner;

/// The state of the race (the physics of the player's car and the AI opponents) is a Bevy resource.
#[derive(Resource)]
struct Race(race::Race);

/// The sound (the `Scene` + the card) as a Bevy resource. [`sound`] itself does not know Bevy.
#[derive(Resource)]
struct AppSound(sound::Sound);

/// The index of the CAR to which an entity of the drawn car belongs (`0` = the player, `k` =
/// `ai[k-1]`).
#[derive(Component)]
struct DrawnCarOf(usize);

/// The state kept in the app: the runtime of the engine and the video configuration.
#[derive(Resource)]
struct Game {
    runtime: Runtime,
    video: ConfigVideo,
}

/// The view (an orbit camera): orbits a focus at a distance, with an azimuth and an elevation.
#[derive(Resource)]
struct View {
    focus: Vec3,
    az: f32,
    el: f32,
    dist: f32,
    /// The radius of the track, to limit the zoom (never inside the track by mistake).
    radius: f32,
    /// Is the debug camera free (`LM24_CAM_FREE=1`)? `false` = the camera keys do nothing.
    free: bool,
    /// Does the camera frame the PACK (`LM24_CAM_PACK=1`)? `false` = it follows the car of the
    /// player.
    pack: bool,
    /// The focal length of the game camera when it is not that of the chase: `Some(1200)` in the
    /// end camera (`FUN_00401c20`).
    focal: Option<f32>,
    /// The "up" of the camera: `Vec3::Y`, or row 1 of the axes in views 1 and 2 of the player.
    top: Vec3,
}

impl View {
    fn position(&self) -> Vec3 {
        let dir = Vec3::new(
            self.az.cos() * self.el.cos(),
            self.el.sin(),
            self.az.sin() * self.el.cos(),
        );
        self.focus + dir * self.dist
    }

    fn limit_zoom(&mut self) {
        self.dist = self.dist.clamp(self.radius * 0.002, self.radius * 8.0);
    }
}

fn main() {
    // `LM24_VIDEO=<path|intro|info>` opens the full-screen video mode.
    if let Some(request) = video_player::request() {
        if video_player::run(&request) {
            return;
        }
    }

    // `LM24_SMOKE`: runs the loop for N seconds of simulated time without a window.
    if let Ok(v) = std::env::var("LM24_SMOKE") {
        let seconds: f32 = v.trim().parse().unwrap_or(5.0);
        let code = simulation::run_smoke(seconds);
        // The lines of the clock/light, the drawing and the branches.
        frame_link::smoke(seconds);
        drawing_binding::smoke();
        branch_binding::smoke();
        // The complete `RaceFrame` (`frame()` + `execute_frame`) on track02.
        frame_binding::smoke(seconds);
        std::process::exit(code);
    }

    // `LM24_SMOKE_AI`: the race with N cars (the player + the AI) without a window.
    if let Ok(v) = std::env::var("LM24_SMOKE_AI") {
        let seconds: f32 = v.trim().parse().unwrap_or(5.0);
        std::process::exit(race::run_smoke_ai(seconds));
    }

    // `LM24_SOUND`: runs N seconds of simulation and writes the sound to a `.wav`.
    if let Ok(v) = std::env::var("LM24_SOUND") {
        let seconds: f32 = v.trim().parse().unwrap_or(5.0);
        std::process::exit(sound::run_smoke_sound(seconds));
    }

    // `LM24_DIAG`: runs the scene in a Bevy `App` without a window and prints its state.
    if std::env::var("LM24_DIAG").is_ok() {
        std::process::exit(diagnostics::run());
    }

    // `LM24_MENUS=<seconds>`: runs the front end (the flow of the 50 screens) without a window.
    if let Ok(v) = std::env::var("LM24_MENUS") {
        let seconds: f32 = v.trim().parse().unwrap_or(10.0);
        std::process::exit(menus::run_headless(seconds));
    }

    // `LM24_INPUT=<seconds>`: injects a sequence of game keys (accelerate, steer, brake) without a
    // window.
    if let Ok(v) = std::env::var("LM24_INPUT") {
        let seconds: f32 = v.trim().parse().unwrap_or(input::PLANE_END);
        std::process::exit(input::run_headless(seconds));
    }

    // `LM24_LAPS=<seconds>`: runs the race without a window with the automatic pilot and prints the
    // laps.
    if let Ok(v) = std::env::var("LM24_LAPS") {
        let seconds: f32 = v.trim().parse().unwrap_or(240.0);
        std::process::exit(laps::run_headless(seconds));
    }

    // The engine first (pure Rust, runs before there is a window).
    let runtime = Runtime::boot();
    print!("{}", runtime.report());
    if !runtime.installed {
        eprintln!(
            "warning: no installation found in {}. Set LM24_GAME_DIR.",
            runtime.root.display()
        );
    }
    // If the user's `Bin\lemans.ini` has other keys, say so.
    if let Some(notice) = input::ini_notice(&runtime.root) {
        println!("{notice}");
    }

    // The video configuration. `LM24_RES=<WxH>` (or `LM24_RES=<scale>`) forces the resolution.
    let video = match std::env::var("LM24_RES").ok().map(|v| v.trim().to_string()) {
        Some(v) if v.contains('x') || v.contains('X') => {
            let (l, a) = v.split_once(['x', 'X']).unwrap();
            match (l.trim().parse::<u32>(), a.trim().parse::<u32>()) {
                (Ok(l), Ok(a)) => ConfigVideo::with_resolution(l, a),
                _ => {
                    eprintln!("warning: LM24_RES={v} is not <width>x<height>; using that of the original");
                    ConfigVideo::from_original()
                }
            }
        }
        Some(v) => match v.parse::<u32>() {
            // A single number = the scale of the original resolution (2 = 1280x960).
            Ok(scale) if (1..=8).contains(&scale) => {
                ConfigVideo::with_resolution(640 * scale, 480 * scale)
            }
            _ => {
                eprintln!("warning: LM24_RES={v} is neither <WxH> nor a scale 1..8; using that of the original");
                ConfigVideo::from_original()
            }
        },
        None => ConfigVideo::from_original(),
    };
    if let Err(e) = video.validate() {
        eprintln!("warning: invalid video configuration: {e:?}");
    }
    println!(
        "video: {}x{} | vsync {} | limit {} FPS | UI scale {:.3}",
        video.resolution.width,
        video.resolution.height,
        video.vsync,
        video
            .fps_limit
            .map(|v| v.to_string())
            .unwrap_or_else(|| "no".into()),
        video.ui_scale(),
    );

    // Where the game starts: in the menus (the front end) or, with the shortcut, straight in the
    // race.
    let shortcut = std::env::var("LM24_NO_MENUS").ok().as_deref() == Some("1");
    let phase = if shortcut {
        menus::Phase::RunningMounting
    } else {
        menus::Phase::Menus
    };
    let choice = menus::shortcut_choice();
    println!(
        "start: phase {} | to skip the menus: LM24_NO_MENUS=1 | track {:?}, car {} (if the menus open, they are the PRESELECTION)",
        phase.name(),
        choice.track,
        choice.car
    );

    // The options file of the rewrite (only read here; written on exit).
    let profile = profile::PlayerProfile::open(profile::profile_path(
        std::env::var(profile::VARIABLE).ok().as_deref(),
    ));
    println!(
        "profile: {}: {}",
        profile.path.display(),
        match &profile.reason {
            None => "read".to_string(),
            Some(m) => format!("not read ({m})"),
        }
    );

    // Improvement: the window starts in the saved *Display Mode* (borderless by default, at the
    // monitor's resolution); the menus then set the chosen resolution.
    let display_mode = profile::start_display_mode(&profile.path);
    println!("start: display mode {display_mode:?}");
    // Borderless is a centred window without borders, of the chosen size (`apply_resolution`).
    let borderless = display_mode == lm24_engine::frontend::DisplayMode::Borderless;
    let window_mode = {
        use bevy::window::{MonitorSelection, VideoModeSelection, WindowMode};
        match display_mode {
            lm24_engine::frontend::DisplayMode::Windowed | lm24_engine::frontend::DisplayMode::Borderless => {
                WindowMode::Windowed
            }
            lm24_engine::frontend::DisplayMode::Fullscreen => {
                WindowMode::Fullscreen(MonitorSelection::Primary, VideoModeSelection::Current)
            }
        }
    };

    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: format!(
                "Open TDLM ({}x{})",
                video.resolution.width, video.resolution.height
            ),
            resolution: WindowResolution::new(video.resolution.width, video.resolution.height),
            mode: window_mode,
            decorations: !borderless,
            position: if borderless {
                bevy::window::WindowPosition::Centered(bevy::window::MonitorSelection::Primary)
            } else {
                bevy::window::WindowPosition::Automatic
            },
            present_mode: if video.vsync {
                PresentMode::AutoVsync
            } else {
                PresentMode::AutoNoVsync
            },
            ..default()
        }),
        ..default()
    }))
    .add_plugins(window_icon::plugin)
    .insert_resource(Game { runtime, video })
    .insert_resource(profile)
    .insert_resource(phase)
    .insert_resource(choice)
    // The initial `View`: the race replaces it in `mount_scene`; in the menus it is an empty view.
    .insert_resource(View {
        focus: Vec3::ZERO,
        az: 0.0,
        el: 0.0,
        dist: 1.0,
        radius: 1.0,
        // The debug camera only answers with `LM24_CAM_FREE=1`.
        free: input::free_camera(std::env::var(input::VAR_FREE_CAMERA).ok().as_deref()),
        // The driving camera (the car of the player) is the default mode.
        pack: std::env::var("LM24_CAM_PACK")
            .ok()
            .as_deref()
            .map(str::trim)
            == Some("1"),
        focal: None,
        top: Vec3::Y,
    });
    // The systems are registered in `menus.rs` so that the test of the `App` builds the same
    // schedule.
    menus::log_systems(&mut app);
    // The wheel (improvement): only in the game, never in the tests (it opens the device).
    app.insert_resource(steering_wheel::SteeringWheelOn::open());
    loading::log(&mut app);
    race_intro::log(&mut app);
    fps_counter::register(&mut app);
    // The introduction of the start (only in the normal start; `LM24_NO_INTRO=1` skips it).
    if introduction::requested(std::env::var("LM24_NO_INTRO").ok().as_deref(), shortcut) {
        let root = app.world().resource::<Game>().runtime.root.clone();
        app.insert_resource(introduction::Intro::new(&root));
    } else {
        println!("introduction: off (LM24_NO_INTRO=1 or LM24_NO_MENUS=1)");
    }
    app.run();
}

/// The session keys: `Esc` closes the app and `R` restarts the session.
fn session_keys(
    keys: Res<ButtonInput<KeyCode>>,
    race: Option<ResMut<Race>>,
    mut view: ResMut<View>,
    mut cars: Query<&mut Transform, With<lm24_render_bevy::DrawnCar>>,
    mut new_frame: Local<Option<frame_link::FrameBinding>>,
) {
    if keys.just_pressed(KeyCode::KeyR) {
        let Some(mut race) = race else {
            return;
        };
        // Restarts through `restart_step`.
        let link = new_frame.get_or_insert_with(|| {
            frame_link::FrameBinding::new(
                frame_link::FrameConfig::default(),
                Default::default(),
            )
        });
        link.restart_step(&mut race.0);
        // The mesh was built at `initial_position`; its displacement goes back to 0.
        for mut t in &mut cars {
            t.translation = Vec3::ZERO;
        }
        let p = race.0.player.world_position();
        view.focus = Vec3::new(p[0], p[1], p[2]);
        println!("session: restart: the car went back to the start {p:?} (steps 0, 1st gear)");
    }
}

/// Screenshot: with `LM24_SCREENSHOT=<file>`, asks Bevy for a capture of what it drew and writes it
/// as PNG. The game does not close.
///
/// By default it fires at frame 300. `LM24_SCREENSHOT_SECONDS=<seconds>` fires after that many
/// seconds of simulation (`Race::steps / 30 Hz`), which does not depend on the machine; in the
/// menus the time is that of the front end (`AppMenus::frames / 30 Hz`).
fn capture_if_requested(
    mut commands: Commands,
    mut frames: Local<u32>,
    mut already_requested: Local<bool>,
    view: Res<View>,
    race: Option<Res<Race>>,
    menus: Option<Res<menus::AppMenus>>,
    cam: Query<&GlobalTransform, lm24_render_bevy::MainCamera>,
) {
    let Ok(destination) = std::env::var("LM24_SCREENSHOT") else {
        return;
    };
    // Only one capture per session: the trigger of the simulation seconds stays true in every later
    // frame.
    if *already_requested {
        return;
    }
    *frames += 1;
    // The trigger: in seconds of simulation (if asked) or frame 300.
    let seconds: Option<f32> = std::env::var("LM24_SCREENSHOT_SECONDS")
        .ok()
        .and_then(|v| v.trim().parse().ok());
    // In the menus the "step" is the frame of the front end.
    let steps = match (&race, &menus) {
        // With the grid locked `steps` stays at 0 (only `grid_steps` counts).
        (Some(c), _) => {
            steps_to_capture(c.0.released_start(), c.0.steps, c.0.grid_steps)
        }
        (None, Some(m)) => m.0.frames,
        _ => 0,
    };
    let now = must_take_capture(*frames, steps, seconds);
    if now {
        *already_requested = true;
        let destination = PathBuf::from(destination);
        let c = cam
            .iter()
            .next()
            .map(|t| t.translation())
            .unwrap_or_default();
        let (radius, how_many) = match &race {
            Some(c) => (c.0.pack_radius(), 1 + c.0.ai.len()),
            None => (0.0, 0),
        };
        let phase = match (&race, &menus) {
            (Some(_), _) => "race",
            (None, Some(_)) => "menus",
            _ => "start",
        };
        println!(
            "capture: {}  (phase {phase} | frame {} | steps {steps} = {:.2} s of sim | {how_many} cars | pack radius {radius:.3} E | view focus={:?} dist={:.2} radius={:.2} | camera={:?})",
            destination.display(),
            *frames,
            steps as f32 * lm24_core::fixed_timestep::SIM_STEP,
            view.focus,
            view.dist,
            view.radius,
            c
        );
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(destination.clone()));
        info!("capture requested to {}", destination.display());
    }
}

/// The "steps" that count for the trigger: those of the physics after the start; before it, those
/// of the locked grid.
fn steps_to_capture(released: bool, steps: u64, from_grid: u64) -> u64 {
    if released {
        steps
    } else {
        from_grid
    }
}

/// The trigger of the capture: pure (tested without a window).
fn must_take_capture(frame: u32, steps: u64, seconds: Option<f32>) -> bool {
    match seconds {
        None => frame == 300,
        Some(s) => steps as f32 >= s.max(0.0) * lm24_core::fixed_timestep::SIM_HZ as f32,
    }
}

/// Mounts the scene of the chosen track (that of the menu, or of the shortcut) and draws it through
/// `lm24-render-bevy`.
fn mount_scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
    game: Res<Game>,
    choice: Res<menus::Choice>,
    mut phase: ResMut<menus::Phase>,
    sound_options: Option<Res<sound::RaceSoundOptions>>,
    race_session: Option<Res<branch_binding::RaceSession>>,
    demo_camera: Option<Res<demo_camera::KeptDemoCamera>>,
    app_menus: Option<Res<menus::AppMenus>>,
) {
    // The phase goes to the race before anything else.
    *phase = menus::Phase::Race;
    // The track: the one the menu chose, otherwise the 1st installed.
    let requested: Option<u32> = choice.track;
    let track = match &requested {
        Some(n) => game.runtime.tracks.iter().find(|t| t.number == *n),
        None => game.runtime.tracks.first(),
    };
    let Some(track) = track else {
        eprintln!("no track to mount (requested: {requested:?}): nothing to draw");
        return;
    };
    let mut world = match World::from_install_with_index(
        &game.runtime.root,
        track.number,
        choice.sky_index,
    ) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("could not mount the world of {}: {e}", track.dir_name);
            return;
        }
    };
    // The base hour (`0x70625c`): that of the `.coN`, except with a time scale other than 0 (that
    // of the front end).
    let [hour_20e50, time_scale, condition_20e58] =
        choice.grid.as_ref().map_or([0, 0, 0], |g| g.hour_and_scale);
    if time_scale != 0 {
        world.weather.seconds_hour = hour_20e50 as u32;
    }
    let world = world;
    let tex_path = game
        .runtime
        .root
        .join("Data")
        .join(&track.dir_name)
        .join(format!("{}.tex", track.dir_name));
    let mut tex = match TexFile::open(&tex_path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("could not open {}: {e}", tex_path.display());
            return;
        }
    };
    // `LoadSky`: the `SKY1..SKY5` of the `.tex` are never seen in the original; the group of
    // `sky2.dat` replaces them.
    if let Some(g) = choice.sky_index.or(world.weather.color_index) {
        match lm24_engine::render::swap_sky_by_sky_dat(
            &mut tex,
            &lm24_core::game_dir::data_dir(&game.runtime.root),
            g,
            choice.hd_sky,
        ) {
            Ok(n) => println!(
                "sky: group {g} of {} in {n} SKY textures",
                if choice.hd_sky { "sky4.dat (HD Sky, improvement)" } else { "sky2.dat" }
            ),
            Err(e) => eprintln!("sky: group {g} not replaced: {e}"),
        }
    }
    let textures = Textures::new(&tex);
    let passes = PassState::default();

    // --- The car: the one the MENU chose (or the `LM24_CAR` of the shortcut) ---
    let car_name = choice.car.clone();
    // The centre of the box of the track: where the camera starts.
    let center = world
        .track
        .world_box()
        .map(|(min, max)| (Vec3::from(min) + Vec3::from(max)) * 0.5)
        .unwrap_or(Vec3::ZERO);
    let car = lm24_engine::car::Car::from_install(&game.runtime.root, &car_name).ok();
    if let Some(c) = &car {
        // The reference of the MODEL: the 4 wheels (front left, front right, rear left, rear
        // right).
        println!(
            "wheels of the model (u, Q12): {:?} | height of the origin above the road {:.4} u",
            c.wheel_positions(),
            c.origin_height_above_road()
        );
    }
    let car_tex =
        lm24_data::tex_cars::CarTexFile::open(lm24_core::game_dir::cars_tex(&game.runtime.root))
            .ok();
    // The starting point is DATA OF THE TRACK: it comes from the cameras of the `.ls`.
    let mut spot = center;
    match world.start {
        Some(p) => {
            // Settling: the `origin` goes to the SURFACE + the offset of the tyres.
            let go_up = car
                .as_ref()
                .map(|c| c.origin_height_above_road())
                .unwrap_or(0.0);
            spot = Vec3::new(p.point[0], p.point[1] + go_up, p.point[2]);
            println!(
                "start of this track (cameras of the .ls): point {:.2?}, direction {:.2?} ({} cameras, mean error {:.2} u) + height {:.4} u (tyre {:.4} - centre {:.4})",
                p.point,
                p.direction,
                p.cameras,
                p.error,
                go_up,
                car.as_ref().map(|c| c.tire_radius()).unwrap_or(0.0),
                car
                    .as_ref()
                    .map(|c| c.wheel_center_height())
                    .unwrap_or(0.0),
            );
        }
        None => println!(
            "WARNING: the .ls of this track gave no starting point (no cameras): the car stays at the centre of the box and FLOATS. Use `LM24_CAR_CELL=<n>`."
        ),
    }
    // `LM24_CAR_CELL=<n>` puts the car in cell n of the stream (it must have a mesh).
    if let Some(n) = std::env::var("LM24_CAR_CELL")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        match world.track.cells.get(n).filter(|c| c.has_mesh()) {
            Some(c) => {
                let (height, point) = c
                    .box_in_world()
                    .map(|(mn, mx)| {
                        (
                            mx[1] - mn[1],
                            Vec3::new((mn[0] + mx[0]) * 0.5, mx[1], (mn[2] + mx[2]) * 0.5),
                        )
                    })
                    .unwrap_or((0.0, Vec3::from(c.origin)));
                spot = point;
                println!(
                    "LM24_CAR_CELL={n}: the car goes to cell {} (row {}, column {}), top of the box ({height:.3} u) at {point:?}",
                    c.index, c.line, c.column
                );
            }
            None => eprintln!("LM24_CAR_CELL={n}: that cell does not exist or has no mesh"),
        }
    }
    let in_world = lm24_engine::car::InWorld::standing([spot.x, spot.y, spot.z]);

    // --- The state of the race: the physics of the player's car and the opponents ---
    let how_many = std::env::var("LM24_AI_CARS")
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(1)
        .clamp(1, 32);
    // A single construction (the same as the headless one): `Race::from_world` builds the player,
    // the AI and the ground.
    let mut grid =
        race::choice_grid(&game.runtime.root, choice.grid.as_ref(), how_many);
    // Pits/pro/Tyres/fuel of the front end (shortcut = Pits Off): they reach the load, which runs
    // the mode variant and the start from the pits with them before the settling.
    grid.race_options = Some(choice.race_options);
    let mut race = race::Race::from_grid_world(
        &world,
        &game.runtime.root,
        &car_name,
        &grid,
        choice.duration,
    );
    // The gearbox of the menu (automatic = option 0) reaches the player.
    race.player.input.automatic = choice.automatic;
    // The telemetry (`+0x210b4..`) belongs to the shared block, which only `Globals_BEGIN` zeroes,
    // once when the program opens: the race records over what the previous one left.
    if let Some(m) = app_menus.as_deref() {
        race.telemetry = lm24_engine::telemetry::TelemetryRecorder::from_block(&m.0.menus.telemetry);
    }
    // The `spot` above came from the cameras of the `.ls` (TV cameras). The real start is that of
    // the grid.
    spot = Vec3::from(race.start_positions()[0]);
    // The starting heading (so that the camera is born behind the car), kept before `race` is
    // moved.
    let initial_yaw = {
        let o = race.player.car.orient;
        (o[2] as f32).atan2(o[8] as f32)
    };
    println!(
        "starting orientation: car.orient {:?} (yaw {:.4}) | initial_direction {:?} (yaw {:.4}) | nose {:?}",
        race.player.car.orient,
        initial_yaw,
        race.initial_direction,
        race.initial_direction[0].atan2(race.initial_direction[1]),
        lm24_engine::ai::nose(&race.player.car.orient)
    );
    let has_laps = !race.player.laps.gates.is_empty();
    println!(
        "start: grid LOCKED (counting down); the signal is a KEY (DAT_006c15dc = 0); laps of the engine: {} | gates {:?} (in lap order {:?})",
        if has_laps {
            "YES (CHECKPOINT of the .ls)"
        } else {
            "NO (without .ls)"
        },
        race.player.laps.gates.from_ls,
        race
            .player
            .laps
            .gates
            .lap_order()
            .iter()
            .map(|&i| race
                .player
                .laps
                .gates
                .from_ls
                .get(i)
                .copied()
                .unwrap_or(-1))
            .collect::<Vec<_>>()
    );
    println!(
        "loop: state of the race built ({} wheels, {} ground triangles, fixed step {:.4} s = {} Hz)",
        race.player.wheels.len(),
        race.player.ground.len(),
        race.clock.step(),
        1.0 / race.clock.step(),
    );
    println!(
        "opponents: {} AI car(s) (grid of {} car(s); LM24_AI_CARS={how_many} only in the shortcut); path of {} nodes (from the .trk: {})",
        race.ai.len(),
        grid.n,
        race.path.nodes.len(),
        race.path.from_trk,
    );

    // --- The N cars to DRAW: one entry per car (0 = the player, then the AI) ---
    let list = race.cars_to_draw();
    // The recentring of the original (`FUN_004551e0`, `CG1` of `lmcars.ls`).
    println!(
        "car: recentring of the drawing (FUN_004551e0) {:?} local E = {:?} u",
        race.drawing_e_deviation,
        race.drawing_e_deviation.map(|v| (v * 4096.0).round())
    );
    // The REFERENCE pose, not the current one: `car_follows_simulation` moves the mesh from it.
    let wheel_deviations: Vec<[f32; 3]> =
        list.iter().map(|d| race.drawing_deviation_of(d.index)).collect();
    let poses: Vec<lm24_engine::car::Pose> = list
        .iter()
        .map(|d| {
            // The recentring and the probe of the model of each car.
            let start_deviation = drawing_deviation_in_world_in_start(&race, d.index);
            let mut in_world = drawing_reference_pose(&race, d.index);
            for k in 0..3 {
                in_world.origin[k] += start_deviation[k];
            }
            lm24_engine::car::resolve_wheel_pose(
                &d.wheels,
                &in_world,
                &race.player.ground,
                race.drawing_params(d.index),
            )
        })
        .collect();
    // The name and mesh of each opponent, for its lights (`GLARE`) once the race becomes a
    // resource.
    let ai_models: Vec<Option<(String, std::sync::Arc<lm24_engine::car::Car>)>> = race
        .ai
        .iter()
        .map(|i| i.pieces.as_ref().map(|p| (p.name.clone(), p.car.clone())))
        .collect();
    // The mesh of each opponent (the `+0x554` of its `CAR LMCARnn`); without pieces, that of the
    // player.
    // --- The car LOD (the `model+0xe0` of `PrepareObjectModel`, `0x45d620`) ---
    // Each car has 4 LODs of the whole car. With Car Detail Low/Medium/High the copies the scene
    // draws carry the 4 strips (`Car::all_strips`: one mesh per strip,
    // `lm24_render_bevy::BodyStrip`) and the frame shows the one of each car's level
    // (`FrameBinding::update_lod`); with Max (improvement) only strip 0. `LM24_CAR_LOD` always
    // takes precedence.
    let car_at_maximum = choice.car_detail == lm24_engine::frontend::CAR_MAXIMUM;
    let with_strips = |c: &lm24_engine::car::Car| lm24_engine::car::Car {
        all_strips: !car_at_maximum,
        ..c.clone()
    };
    println!(
        "Car LOD: Car Detail {} -> {}",
        choice.car_detail,
        if car_at_maximum {
            "Max (improvement): always LOD 0".to_string()
        } else {
            format!(
                "thresholds {:?} ticks, the 4 strips per car",
                lm24_engine::car::thresholds_for_detail(choice.car_detail)
            )
        }
    );
    let car = car.as_ref().map(with_strips);
    let ai_meshes: Vec<Option<std::sync::Arc<lm24_engine::car::Car>>> = race
        .ai
        .iter()
        .map(|i| i.pieces.as_ref().map(|p| std::sync::Arc::new(with_strips(&p.car))))
        .collect();
    let cars: Vec<lm24_engine::render::CarInScene<'_>> = match (&car, &car_tex) {
        (Some(c), Some(t)) => {
            // `LM24_NO_CAR=1`: does not draw the cars.
            if std::env::var("LM24_NO_CAR").ok().as_deref() == Some("1") {
                println!("LM24_NO_CAR=1: the car is NOT drawn");
                Vec::new()
            } else {
                list
                    .iter()
                    .zip(&poses)
                    .map(|(d, p)| lm24_engine::render::CarInScene {
                        car: d
                            .index
                            .checked_sub(1)
                            .and_then(|k| ai_meshes.get(k))
                            .and_then(|m| m.as_deref())
                            .unwrap_or(c),
                        pose: p,
                        textures: t,
                        index: d.index,
                    })
                    .collect()
            }
        }
        _ => {
            eprintln!("no car to draw (name {car_name:?}): only the track");
            Vec::new()
        }
    };
    println!(
        "drawing: {} car(s) in the list (1 player + {} of the AI); mesh baked with the starting pose and then moved in each frame",
        list.len(),
        race.ai.len(),
    );
    // The state and the input of the frame are born with the race (and leave with it).
    let mut frame_state = start::FrameState::from_mounting(
        start::MountingData {
            session_kind: race_session.map(|s| s.session_kind).unwrap_or(0),
            hour: world.weather.seconds_hour as i32,
            n_cars: 1 + race.ai.len() as i32,
            door: choice.from_menu,
        },
    );
    // The volumes that the pause menu shows (`0x6eac10/14/18 * 100`, `DoUserPauseMenu` 0x472090).
    let o = sound_options.as_deref().cloned().unwrap_or_default();
    frame_state.sound_volumes = [o.sound_volume, o.commentary_volume, o.music_volume]
        .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u32);
    println!(
        "race: session type {} (the pause opens on page {})",
        frame_state.session_kind,
        pause_menu::base_page(frame_state.session_kind.max(0) as u32)
    );
    commands.insert_resource(frame_state);
    // The start sequence: the opening (the flag) and, at its end, the released grid.
    commands.insert_resource(race_intro::RaceIntro::new());
    commands.insert_resource(start::FrameInput::default());
    commands.insert_resource(engine_screens::ScreenState::from_race());
    commands.insert_resource(Race(race));

    // The choice of the session in `stdout`, by the same function as the headless mode.
    println!(
        "{}",
        simulation::session_line(
            &track.dir_name,
            world.track.dims,
            world.track.this_step,
            cars.len(),
            &car_name,
        )
    );
    let env_f32 = |name: &str, fallback: f32| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(fallback)
    };

    if let Some(c) = &car {
        println!(
            "car: {}: {} vertices, {} faces, {} wheels (on the track, at the start)",
            c.name,
            c.mesh.vertices.len(),
            c.mesh.faces.len(),
            c.wheels.len()
        );
        // The pose of the player (the 1st of the drawing list), the same that its mesh uses.
        if let Some(p) = poses.first() {
            let (mn, mx) = c.box_();
            println!(
                "car: origin in the world {:?}; local box {:?}..{:?} (size {:?})",
                p.in_world.point_in_world([0.0, 0.0, 0.0]),
                mn,
                mx,
                [mx[0] - mn[0], mx[1] - mn[1], mx[2] - mn[2]]
            );
        }
        // What the engine classifies per face.
        use lm24_engine::car::MaterialClass;
        let geo = c.geometry();
        let count = |class| geo.iter().filter(|f| f.class == class).count();
        println!(
            "car: groups -> textured {} / flat {} / transparent {}   [LM24_CAR_GROUPS={:?} LM24_CAR_ONLY={:?}]",
            count(MaterialClass::Textured),
            count(MaterialClass::Smooth),
            count(MaterialClass::Transparent),
            std::env::var("LM24_CAR_GROUPS").ok(),
            std::env::var("LM24_CAR_ONLY").ok(),
        );
    }
    println!(
        "car switches: GROUPS={:?} ONLY={:?} MASK={:?} CULL={:?} PALETTE={:?} DEBUG={:?} TEX0={:?} DEPTH={:?}",
        std::env::var("LM24_CAR_GROUPS").ok(),
        std::env::var("LM24_CAR_ONLY").ok(),
        std::env::var("LM24_CAR_MASK").ok(),
        std::env::var("LM24_CAR_CULL").ok(),
        std::env::var("LM24_CAR_PALETTE").ok(),
        std::env::var("LM24_CAR_DEBUG").ok(),
        std::env::var("LM24_CAR_TEX0").ok(),
        std::env::var("LM24_CAR_DEPTH").ok(),
    );

    // The darkness (`0xFF - light level` = `DAT_006c9c7c`) comes from the hour: the day factor.
    let day_hour = lm24_engine::car::scene_hour(world.weather.seconds_hour);
    let day_factor = lm24_data::race_24h::day_factor(
        day_hour,
        lm24_data::race_24h::DEFAULT_SUNRISE,
        lm24_data::race_24h::DEFAULT_SUNSET,
    );
    let darkness = std::env::var("LM24_DARKNESS")
        .ok()
        .and_then(|v| v.trim().parse::<u8>().ok())
        .unwrap_or_else(|| {
            // `0x466da5..`: the rain cuts the light to half, the storm to a quarter; the minimum is
            // 4.
            let time = world
                .weather
                .color_index
                .filter(|_| time_scale == 0)
                .and_then(|i| branch_binding::code_weather(i as i32))
                .map_or(0, |k| k.v6eae00);
            let light = branch_binding::environment_light(
                lm24_data::race_24h::day_byte(day_factor),
                time,
            );
            lm24_data::race_24h::night_byte(light).clamp(0, 255) as u8
        });
    println!(
        "darkness: hour {:02}:{:02} -> day factor {:.3} -> darkness {darkness} (the car light uses factor {:.3}; LM24_DARKNESS takes precedence)",
        day_hour / 3600,
        (day_hour % 3600) / 60,
        day_factor,
        1.0 - darkness as f64 / 255.0
    );

    // The LIGHT of the car, measured BEFORE drawing.
    if let Some(c) = &car {
        use lm24_engine::car::{sun_base, light_of_one_track, Car};
        let dir_sun = render::weather_sun_direction(&world.weather);
        // The car light uses the `base[0]` of the engine (the mirror in `y` of the physical
        // direction).
        let base_sun = sun_base(dir_sun);
        let sun = world
            .weather
            .sun
            .map(|s| [s.r, s.g, s.b])
            .unwrap_or([255, 255, 255]);
        // `render::mount` uses the same factor: `1 - darkness/255` (`LM24_DARKNESS` takes
        // precedence).
        let light_factor = 1.0 - darkness as f64 / 255.0;
        let light = light_of_one_track(sun, lm24_data::colour_map::SKY_ENVIRONMENT, light_factor);
        let m = Car::matrix_to_sun(&in_world, base_sun);
        let table = c.color_table(&m, &light);
        let n = c.normal.len();
        let (mut sx, mut sy, mut sz, mut above, mut below) = (0i64, 0i64, 0i64, 0usize, 0usize);
        for v in &c.normal {
            sx += v[0] as i64;
            sy += v[1] as i64;
            sz += v[2] as i64;
            if v[1] > 2048 {
                above += 1;
            }
            if v[1] < -2048 {
                below += 1;
            }
        }
        let aligned = c
            .normal
            .iter()
            .filter(|v| {
                v[0] as i64 * base_sun[0] as i64
                    + v[1] as i64 * base_sun[1] as i64
                    + v[2] as i64 * base_sun[2] as i64
                    > 0
            })
            .count();
        let (mut corners, mut in_ground, mut lit) = (0usize, 0usize, 0usize);
        for f in &c.geometry() {
            for i in f.triangle.color_indices {
                let color = table.get(i as usize).copied().unwrap_or([0, 0, 0]);
                let g = (color[0] as u32 + color[1] as u32 + color[2] as u32) / 3;
                if g <= 100 {
                    in_ground += 1;
                } else if g >= 200 {
                    lit += 1;
                }
                corners += 1;
            }
        }
        // (c) the stored normal (the plane) against the geometric normal of the same 3 points
        let (mut p_y, mut g_y, mut opposite, mut nf) = (0.0f64, 0.0f64, 0usize, 0usize);
        let mut volume = 0.0f64;
        for f in &c.geometry() {
            let p = f.triangle.positions;
            let n = f.triangle.normal;
            let a = Vec3::from(p[0]);
            let b = Vec3::from(p[1]);
            let d = Vec3::from(p[2]);
            volume += a.dot(b.cross(d)) as f64 / 6.0;
            let geo = (b - a).cross(d - a);
            if geo.length_squared() > 1e-12 {
                let geo = geo.normalize();
                p_y += n[1] as f64;
                g_y += geo.y as f64;
                if (n[0] as f32 * geo.x + n[1] as f32 * geo.y + n[2] as f32 * geo.z) < 0.0 {
                    opposite += 1;
                }
                nf += 1;
            }
        }
        let nd = n.max(1) as f64;
        // The comparison: the SAME table with the physical direction of the sun.
        let fisica_table = c.color_table(&Car::matrix_to_sun(&in_world, dir_sun), &light);
        let (mut corners2, mut ground2, mut ace2) = (0usize, 0usize, 0usize);
        for f in &c.geometry() {
            for i in f.triangle.color_indices {
                let color = fisica_table.get(i as usize).copied().unwrap_or([0, 0, 0]);
                let g = (color[0] as u32 + color[1] as u32 + color[2] as u32) / 3;
                if g <= 100 {
                    ground2 += 1;
                } else if g >= 200 {
                    ace2 += 1;
                }
                corners2 += 1;
            }
        }
        println!(
            "light: sun {sun:?} physical dir {dir_sun:?} engine base {base_sun:?} factor {light_factor:.3} | pool normals: {n}, mean ({:.0},{:.0},{:.0}) (up +Y {above} / down -Y {below}), in favour of the base {aligned}/{n} | table (with the base): {corners} corners, {in_ground} at the ambient floor (<=100), {lit} lit (>=200) | stored normal y {:.3} vs geometric y {:.3}, opposite {opposite}/{nf}, volume {volume:.6} | WITH THE PHYSICAL DIRECTION: {corners2} corners, {ground2} at the floor, {ace2} lit",
            sx as f64 / nd,
            sy as f64 / nd,
            sz as f64 / nd,
            p_y / nf.max(1) as f64,
            g_y / nf.max(1) as f64,
        );
    }

    let mut scene = render::mount(&world, &textures, &cars, darkness, &passes);
    // The track's 2nd pass (the lit windows and signs) runs every frame with alpha `0x6c9c7c`
    // (`FUN_0044fa50` `0x44fe0b`): the scene is built once, so it always goes in and
    // `track_light::light_the_lit_pass` follows the hour. Built by day, the scene does not carry
    // it: it is taken from a dark build (the track only).
    if darkness == 0 {
        let night = render::mount(&world, &textures, &[], 0xff, &passes);
        scene.drawables.extend(
            night
                .drawables
                .into_iter()
                .filter(|d| d.pass == render::Pass::Lit),
        );
    }
    // The drawables go through the filter of the primitives of the drawing.
    let base_scene = scene.clone();
    let scene = {
        let (c, n) = drawing_binding::scene_by_binding(&scene, &world.track, spot.to_array());
        println!(
            "drawing: {n} primitives; drawables {} -> {}",
            scene.drawables.len(),
            c.drawables.len()
        );
        c
    };
    print!("{}", scene.summary());

    // The shared crate translates the scene for the GPU (the game and the tool use the SAME one).
    let r = lm24_render_bevy::draw(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut images,
        &world,
        &tex,
        &scene,
        &cars,
    );
    // The light of the body in each frame (`SetupObjectRender`): the same model, the same light.
    commands.insert_resource(track_light::TrackLight::new(&world));
    if let (Some(c), false) = (car.as_ref(), cars.is_empty()) {
        let (light, direction) = render::light_is_object_direction(&world, darkness);
        let mut l = car_light::CarsLight::new(c.clone(), light, direction);
        let n_ai = cars.iter().map(|k| k.index).max().unwrap_or(0);
        l.from_ai = (1..=n_ai)
            .map(|i| cars.iter().find(|k| k.index == i).map_or_else(|| c.clone(), |k| k.car.clone()))
            .collect();
        commands.insert_resource(l);
    }
    // The shine of the car (the 2nd pass of the objects, "Car Specular"): one mesh per car.
    if !cars.is_empty() {
        let starts: Vec<_> = cars.iter().map(|c| c.pose.in_world).collect();
        let models: Vec<_> = cars.iter().map(|c| c.car.clone()).collect();
        let indices: Vec<usize> = cars.iter().map(|c| c.index).collect();
        let pairs = car_glow::mount(
            &mut commands,
            &mut meshes,
            &mut materials,
            &mut images,
            &game,
            Some(track.number),
            models,
            starts,
            indices.clone(),
            world.weather.reflection,
        );
        for (i, (mesh, material, vertices)) in pairs.into_iter().enumerate() {
            commands.spawn((
                mesh,
                material,
                vertices,
                Transform::default(),
                Visibility::Inherited,
                bevy::camera::visibility::NoFrustumCulling,
                DrawnCarOf(indices[i]),
                car_glow::CarGlow(i),
            ));
        }
    }
    // The wheels: the 5 pieces of `DrawObjectQuads` per wheel, turning.
    car_wheels::mount(
        &mut commands,
        &mut meshes,
        &mut materials,
        &mut images,
        &game,
        Some(track.number),
        &cars,
        &wheel_deviations,
    );
    println!(
        "drawing: {} track groups, {} faces, {} panels, {} car faces ({} paint, {} flat, {} transparent, {} skipped as duplicates), {} wheels, {} unresolved (magenta)",
        r.groups, r.faces, r.panels, r.car_faces, r.paint_faces, r.smooth_faces,
        r.transparent_faces, r.skipped_faces, r.wheels, r.without_response
    );

    // The view: starts at the car (close), if there is one; otherwise it frames the track.
    let (focus, dist) = if cars.is_empty() {
        (Vec3::from(r.center), r.radius * 0.9)
    } else {
        // The chase camera with the geometry of the game (`FUN_00401c20`/`FUN_00412cd0`).
        (spot, 0.2317)
    };
    // The initial camera can be forced with `LM24_CAM_DIST`, `LM24_CAM_AZ` and `LM24_CAM_EL`.
    let az_behind = (-initial_yaw.cos()).atan2(-initial_yaw.sin());
    let (dist, az, el) = (
        env_f32("LM24_CAM_DIST", dist),
        env_f32("LM24_CAM_AZ", az_behind),
        // 206 u / 949 u = 0.218 rad (height / distance on the grid).
        env_f32("LM24_CAM_EL", 0.218),
    );
    // The camera mode is not lost when the scene is mounted: it comes from the initial `View`.
    let free = std::env::var(input::VAR_FREE_CAMERA).ok();
    commands.insert_resource(View {
        focus,
        az,
        el,
        dist,
        radius: r.radius,
        free: input::free_camera(free.as_deref()),
        // The pack mode is a variable too: mounting the scene must keep it.
        pack: std::env::var("LM24_CAM_PACK")
            .ok()
            .as_deref()
            .map(str::trim)
            == Some("1"),
        focal: None,
        top: Vec3::Y,
    });

    // The sound: the `Scene` (with the engine of `LeMans.sam`) and the output (the card, or a
    // silent game).
    let sound_options = sound_options.map(|o| o.clone()).unwrap_or_default();
    let sound = sound::Sound::open_with(&game.runtime.root, &sound_options);
    println!(
        "sound: device {:?} | volumes sound {:.2} music {:.2} commentary {:.2} | master volume of the scene {:.2}",
        sound_options.device,
        sound_options.sound_volume,
        sound_options.music_volume,
        sound_options.commentary_volume,
        sound.scene.master_volume
    );
    println!(
        "sound: {} | engine {} | speed 0..{} (+0x262c, the speed of the car)",
        sound.output_name(),
        if sound.has_engine {
            "do LeMans.sam"
        } else {
            "ABSENT (no engine sound)"
        },
        lm24_engine::audio::REGIME_IN_MEASURED_TOP,
    );
    // The `DLLOpen` of the original: the race music (the CD, the folder or the app), only with the
    // card open.
    let mut race_music = music::RaceMusic::open(
        sound_options.music_origin,
        sound_options.cd_reader.as_deref(),
        sound_options.device.as_deref(),
        sound_options.music_volume,
        sound.output.is_some(),
    );
    race_music.music_pause = sound_options.music_pause;
    commands.insert_resource(race_music);
    commands.insert_resource(AppSound(sound));

    // The drawing runs in each frame (`drawing_bevy`) over the mounted `Scene`.
    {
        let mut d = drawing_bevy::FrameDrawing::new(base_scene, &world.track);
        // *Max Draw Distance* (improvement of screen 8): the cells of the whole map and the cars at any
        // distance, instead of the original's 17 cells.
        if choice.max_draw_distance {
            let g = &mut d.link.data_track.grid;
            g.lod = race_drawing::whole_map_lod(g.width, g.height);
        }
        println!(
            "draw range: {} cells{}",
            race_drawing::lod_in_cells(d.link.data_track.grid.lod),
            if choice.max_draw_distance { " (Max Draw Distance, improvement)" } else { " (the original)" }
        );
        // The car LOD thresholds (`FUN_004235d0` from Car Detail); Max has none.
        d.lod_thresholds = (!car_at_maximum)
            .then(|| lm24_engine::car::thresholds_for_detail(choice.car_detail));
        // The clock of the race (`0x70625c`/`0x7062e4`) and the colours and the code of the `.coN`.
        d.frame_link.with_session_clock(
            choice.grid.as_ref().map_or(0, |g| g.session_kind as i32),
            world.weather.seconds_hour as i32,
            time_scale,
        );
        // `0x6eae00` = `+0x20e4c` (the *Weather* option of the menu): with the time running nobody
        // changes it.
        d.frame_link.cfg.weather_6eae00 =
            choice.grid.as_ref().map_or(0, |g| g.weather_20e4c.min(255) as u8);
        // `0x6eae14` until the 1st weather change: that of the `.coN` or the `+0x20e60` of the
        // front end.
        d.frame_link.cfg.rain_6eae14 = race::initial_rain_6eae14(
            &world,
            choice.grid.as_ref().and_then(|g| g.rain_20e60),
        )
        .map(|c| c.clamp(0, 255) as u8);
        if let Some(tc) = world.weather.color_index.and_then(|i| {
            lm24_data::colour::ColourSet::load(
                lm24_core::game_dir::data_dir(&game.runtime.root).join("Colour"),
            )
            .ok()?
            .get(i)
            .cloned()
        }) {
            d.with_palette(&lm24_data::weather_24h::SkyPalette { index: tc.index, words: tc.words });
        }
        // With the time running (the 24 Hours and the demonstration on track 7) the weather is the
        // list of `june.ws`.
        if time_scale != 0 {
            match lm24_data::ws::WeatherScript::open(
                lm24_core::game_dir::data_dir(&game.runtime.root).join("Weather").join("june.ws"),
            ) {
                Ok(ws) => {
                    d.frame_link.with_weather_list(&ws, condition_20e58.max(0) as usize);
                    println!(
                        "june.ws: {} conditions, running {condition_20e58}: {:?}",
                        ws.conditions.len(),
                        d.frame_link.weather.conditions.get(d.frame_link.weather.current)
                    );
                }
                Err(e) => println!("june.ws: could not open ({e}); the weather stays dry"),
            }
        }
        println!(
            "race clock: base hour {} scale {time_scale} (menu {}) sky {:?}",
            frame_link::hour_in_text(world.weather.seconds_hour as i32),
            frame_link::hour_in_text(hour_20e50),
            world.weather.color_index
        );
        // The camera of the demonstration comes from the previous race (`DAT_004a92a0` and its
        // neighbours).
        if let Some(g) = &demo_camera {
            d.demo = g.to_race();
        }
        // The triangles of the crowd (`FUN_00429340`): the `CROWDNAME` of the `.ls` against the
        // names of the `.tex`.
        {
            let name = world.track.name.to_lowercase();
            let folder = lm24_core::game_dir::data_dir(&game.runtime.root).join(&name);
            let crowd: Vec<String> = lm24_data::ls::LevelScript::open(&folder.join(format!("{name}.ls")))
                .map(|l| {
                    l.commands
                        .iter()
                        .filter(|c| c.keyword.eq_ignore_ascii_case("CROWDNAME"))
                        .filter_map(|c| c.args.first().cloned())
                        .collect()
                })
                .unwrap_or_default();
            let tex: Vec<String> = lm24_data::tex::TexFile::open(folder.join(format!("{name}.tex")))
                .map(|t| t.textures.iter().map(|x| x.name()).collect())
                .unwrap_or_default();
            let ids = drawing_binding::crowd_ids(&tex, &crowd);
            d.link.data_track.crowd = drawing_binding::crowd_triangles(&world.track, &ids);
            println!(
                "crowd (CROWDNAME {crowd:?} -> textures {ids:?}): {} triangles of the flashes",
                d.link.data_track.crowd.iter().map(Vec::len).sum::<usize>()
            );
        }
        // The lights of each car (`GLARE` of `lmcars.ls` for its model, `car+0x1fe8` in
        // `FUN_004044c0`) with the position interpolated in the body mesh `bounds`.
        if let Some(c) = &car {
            let ls = lm24_core::game_dir::data_dir(&game.runtime.root)
                .join("lmcars")
                .join("lmcars.ls");
            if let Ok(ls) = lm24_data::ls::LevelScript::open(&ls) {
                let map = lm24_data::car_lights::lights_per_model(&ls);
                let root = &game.runtime.root;
                d.lights = drawn_model_lights(root, &map, &car_name, c);
                // An opponent without pieces is drawn with the player's mesh: it keeps its lights.
                d.ai_lights = ai_models
                    .iter()
                    .map(|m| m.as_ref().map(|(name, mesh)| drawn_model_lights(root, &map, name, mesh)))
                    .collect();
            }
            println!(
                "car lights (GLARE): {} for {car_name}; opponents {:?}",
                d.lights.len(),
                d.ai_lights.iter().map(|l| l.as_ref().map(Vec::len)).collect::<Vec<_>>()
            );
        }
        commands.insert_resource(d);
    }
}

/// The lights (`GLARE`) of model `name` in the mesh box recentred like the drawn body
/// (`FUN_004551e0`). Without `GLARE` for the model, none.
fn drawn_model_lights(
    root: &std::path::Path,
    map: &std::collections::BTreeMap<String, Vec<lm24_data::car_lights::GlareLight>>,
    name: &str,
    c: &lm24_engine::car::Car,
) -> Vec<car_lights::CarLight> {
    let Some(g) = map.get(&name.to_ascii_uppercase()) else {
        return Vec::new();
    };
    let mut b = c.mesh.bounds;
    if let Some((sy, sz)) = simulation::recenter_from_drawing(root, name, c) {
        for (k, s) in [(2, sy), (3, sy), (4, sz), (5, sz)] {
            b[k] = (i32::from(b[k]) - s) as i16;
        }
    }
    car_lights::model_lights(g, b)
}

/// The controls of the debug camera (keyboard): only in free mode (`LM24_CAM_FREE=1`,
/// [`View::free`]).
fn camera_keys(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut view: ResMut<View>) {
    if !view.free {
        return;
    }
    let fast = if keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight) {
        4.0
    } else {
        1.0
    };
    let dt = time.delta_secs();
    let g = 1.6 * fast * dt;

    if keys.pressed(KeyCode::ArrowLeft) {
        view.az -= g;
    }
    if keys.pressed(KeyCode::ArrowRight) {
        view.az += g;
    }
    if keys.pressed(KeyCode::ArrowUp) {
        view.el = (view.el + g).min(1.5);
    }
    if keys.pressed(KeyCode::ArrowDown) {
        view.el = (view.el - g).max(-1.5);
    }

    // `+` comes closer, `-` moves away (so does the mouse wheel, in `camera_mouse`).
    let mut zoom = 0.0;
    if keys.pressed(KeyCode::Equal) || keys.pressed(KeyCode::NumpadAdd) {
        zoom -= 2.0;
    }
    if keys.pressed(KeyCode::Minus) || keys.pressed(KeyCode::NumpadSubtract) {
        zoom += 2.0;
    }
    if zoom != 0.0 {
        view.dist *= 1.0 + zoom * dt;
        view.limit_zoom();
    }

    // `W A S D` move the target on the ground plane, in the reference of the camera.
    let front = view.focus - view.position();
    let front = Vec3::new(front.x, 0.0, front.z).normalize_or_zero();
    let side = Vec3::new(-front.z, 0.0, front.x);
    let mut mov = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        mov += front;
    }
    if keys.pressed(KeyCode::KeyS) {
        mov -= front;
    }
    if keys.pressed(KeyCode::KeyD) {
        mov += side;
    }
    if keys.pressed(KeyCode::KeyA) {
        mov -= side;
    }
    if mov != Vec3::ZERO {
        let radius = view.radius;
        view.focus += mov.normalize() * (radius * 0.35 * fast * dt);
    }
}

/// The mouse wheel moves closer/away.
fn camera_mouse(mut wheel: MessageReader<MouseWheel>, mut view: ResMut<View>) {
    for e in wheel.read() {
        view.dist *= 1.0 - e.y * 0.12;
        view.limit_zoom();
    }
}

/// Puts the camera at the position that the [`View`] says (only when the view changed). With
/// *Interpolation* (improvement) it runs in every frame and the camera sits between those of the
/// last two steps ([`interpolation::Interpolation::camera`]).
fn apply_camera(
    view: Res<View>,
    screen: Option<Res<engine_screens::ScreenState>>,
    mut interpolation: Option<ResMut<interpolation::Interpolation>>,
    mut cameras: Query<(&mut Camera, &mut Transform, &mut Projection), lm24_render_bevy::MainCamera>,
) {
    let screen_changed = screen.as_ref().is_some_and(|e| e.is_changed());
    let interpolated = interpolation.as_deref().is_some_and(|i| i.on);
    if !view.is_changed() && !screen_changed && !interpolated {
        return;
    }
    let base = Transform::from_translation(view.position()).looking_at(view.focus, view.top);
    let camera = match interpolation.as_deref_mut() {
        Some(i) => i.camera(base, !view.free && !view.pack),
        None => base,
    };
    // The window of the pit (`FUN_0040b7f0`): while `0x4bc80c` is on, the view of the game is drawn
    // in its rectangle.
    let window = screen
        .as_deref()
        .filter(|e| e.transition_4bc80c)
        .map(|e| (e.viewport_transition, f32::from_bits(e.transition_color)));
    // Vertical FOV of the original (focal length 512, centre Y 240); the end camera has its own.
    let target = cameras.iter().find_map(|(c, ..)| c.physical_target_size());
    let canvas = target.map_or(REFERENCE_SCREEN, hud_canvas);
    let fov = match (window, view.focal) {
        (Some((r, p5)), _) => window_fov(r, p5, canvas[0]),
        (None, Some(f)) => end_camera::focal_vertical_fov(f),
        (None, None) => GAME_VERTICAL_FOV,
    };
    for (mut c, mut t, mut p) in &mut cameras {
        if (view.is_changed() || interpolated) && *t != camera {
            *t = camera;
        }
        let vp = window.and_then(|(r, _)| {
            window_viewport(r, canvas, c.physical_target_size()?)
        });
        let key = |v: &Option<bevy::camera::Viewport>| {
            v.as_ref().map(|v| (v.physical_position, v.physical_size))
        };
        if key(&c.viewport) != key(&vp) {
            c.viewport = vp;
        }
        if let Projection::Perspective(pp) = &mut *p {
            if (pp.fov - fov).abs() > 1e-6 {
                pp.fov = fov;
            }
        }
    }
}

/// The reference screen of the rectangles of `engine_screens` (`FxScreen::canvas`) in 4:3.
const REFERENCE_SCREEN: [f32; 2] = [640.0, 480.0];

/// The same for any target: the screen of the HUD ([`race_hud_bevy::HudScreen`]).
fn hud_canvas(target: UVec2) -> [f32; 2] {
    race_hud_bevy::HudScreen::from_window(target.x as f32, target.y as f32).canvas()
}

/// The focal length of the view in a rectangle of width `w` of the reference screen of width
/// `canvas`.
fn window_focal(w: f32, p5: f32, canvas: f32) -> f32 {
    const SMALL: f32 = 228.0;
    let w43 = if canvas > 640.0 && w > SMALL {
        SMALL + (w - SMALL) * (640.0 - SMALL) / (canvas - SMALL)
    } else {
        w
    };
    w43 / (640.0 / p5)
}

/// The vertical FOV of the view inside a rectangle `(x, y, w, h)` of `SetViewport`.
fn window_fov(r: [i32; 4], p5: f32, canvas: f32) -> f32 {
    let focal = window_focal(r[2] as f32, p5, canvas);
    2.0 * ((r[3] as f32 * 0.5) / focal).atan()
}

/// The rectangle `(x, y, w, h)` of the reference screen `canvas` in pixels of the target.
fn window_viewport(
    r: [i32; 4],
    canvas: [f32; 2],
    target: UVec2,
) -> Option<bevy::camera::Viewport> {
    let px = |v: i32, ref_: f32, tam: u32| -> u32 {
        ((v.max(0) as f32 * tam as f32 / ref_) as u32).min(tam)
    };
    let x0 = px(r[0], canvas[0], target.x);
    let y0 = px(r[1], canvas[1], target.y);
    let x1 = px(r[0] + r[2], canvas[0], target.x);
    let y1 = px(r[1] + r[3], canvas[1], target.y);
    (x1 > x0 && y1 > y0).then(|| bevy::camera::Viewport {
        physical_position: UVec2::new(x0, y0),
        physical_size: UVec2::new(x1 - x0, y1 - y0),
        ..default()
    })
}

/// Vertical FOV of the game: `2*atan(center_y / focal) = 2*atan(240/512)` = 0.876673 rad (50.23
/// degrees).
const GAME_VERTICAL_FOV: f32 = 0.876_673_1;

/// The focal length of the original in pixels for a width (`SetViewport`: `width / (640 / 512)`).
#[cfg(test)]
fn original_focal(width: f32) -> f32 {
    width / (640.0 / 512.0)
}

/// The vertical half-angle of the camera of `lm24-render-bevy` (its `fov` is 45 degrees).
const CAMERA_FOV_HALF: f32 = GAME_VERTICAL_FOV / 2.0;

/// The margin of the framing: the camera stays `25 %` further than the minimum.
const FRAMING_GAP: f32 = 1.25;

/// The minimum distance of the camera for the pack to fit in the field of view.
fn distance_to_frame(radius: f32, fov_half: f32, gap: f32) -> f32 {
    if radius <= 0.0 || fov_half <= 0.0 {
        return 0.0;
    }
    radius / fov_half.tan() * gap.max(1.0)
}

/// The drawing of the car follows the simulation: applies to each mesh the movement of its car
/// since the start.
fn car_follows_simulation(
    race: Option<Res<Race>>,
    mut cars: Query<(&DrawnCarOf, &mut Transform)>,
    mut already_logged: Local<bool>,
) {
    let Some(race) = race else {
        return;
    };
    // Not skipped with `steps == 0`: after a restart the steps go back to 0 and the mesh must go
    // back too.
    let yaw0 = {
        let d = race.0.initial_direction;
        d[0].atan2(d[1])
    };
    let starts = race.0.mesh_starts();
    for (from, mut t) in &mut cars {
        let i = from.0;
        let (p, orient) = if i == 0 {
            (
                race.0.player.world_position(),
                race.0.player.car.orient,
            )
        } else {
            let c = &race.0.ai[i - 1];
            (c.world_position(), c.car.orient)
        };
        // The WHOLE matrix (yaw + pitch + roll): the body leans in the corners and under braking.
        let d = Vec3::from(race.0.drawing_deviation_of(i));
        let p = (Vec3::from(p) + orient_rotation(&orient) * d).to_array();
        let s = (Vec3::from(starts[i]) + Quat::from_rotation_y(yaw0) * d).to_array();
        let (q, t_) = transform_from_mesh_with_matrix(p, &orient, s, yaw0);
        t.rotation = q;
        t.translation = t_;
    }
    // Logs the 1st frame in which the meshes move.
    if !*already_logged && race.0.steps > 0 {
        *already_logged = true;
        let starts = race.0.mesh_starts();
        for (i, d) in race.0.cars_to_draw().iter().enumerate() {
            let p = if d.is_player {
                race.0.player.world_position()
            } else {
                race.0.ai[d.index - 1].world_position()
            };
            println!(
                "drawing: car {i} ({}): state {:?}; the mesh (baked at the start {:?}) is rotated and moved to the same position",
                if d.is_player { "player" } else { "IA" },
                p,
                starts[d.index],
            );
        }
        println!(
            "ground under the player's car {:?}; offset {:?}",
            race
                .0
                .player
                .ground_height()
                .map(|s| format!("{s:.4}")),
            race
                .0
                .player
                .ground_deviation()
                .map(|d| format!("{d:.4}")),
        );
    }
}

// ---- Which car a mesh belongs to ----

/// The centre (the mean of the vertices) of a mesh, in world units (`E`).
pub(crate) fn mesh_center(mesh: &Mesh) -> Option<[f32; 3]> {
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(v)) =
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
    else {
        return None;
    };
    if v.is_empty() {
        return None;
    }
    let mut s = [0.0f64; 3];
    for p in v {
        s[0] += p[0] as f64;
        s[1] += p[1] as f64;
        s[2] += p[2] as f64;
    }
    let n = v.len() as f64;
    Some([(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32])
}

/// The transform of the mesh of a car from the starting pose to the current one. The mesh is baked
/// in the world.
fn orient_rotation(o: &[i16; 9]) -> Quat {
    let f = |i: usize| o[i] as f32 / 4096.0;
    let m = Mat3::from_cols(
        Vec3::new(f(0), f(3), f(6)),
        Vec3::new(f(1), f(4), f(7)),
        Vec3::new(f(2), f(5), f(8)),
    );
    Quat::from_mat3(&m).normalize()
}

/// The raw matrix of the physics `orient` (Q12, by rows), without straightening it: the one the
/// original gives to the object.
fn orient_matrix(o: &[i16; 9]) -> Mat3 {
    let f = |i: usize| o[i] as f32 / 4096.0;
    Mat3::from_cols(
        Vec3::new(f(0), f(3), f(6)),
        Vec3::new(f(1), f(4), f(7)),
        Vec3::new(f(2), f(5), f(8)),
    )
}

/// The affine transform of the mesh of car `i` with the raw matrix (the drawing of the original).
fn car_mesh_affine(c: &race::Race, i: usize) -> Option<bevy::math::Affine3A> {
    let (pos, orient) = if i == 0 {
        (c.player.world_position(), c.player.car.orient)
    } else {
        let a = c.ai.get(i - 1)?;
        (a.world_position(), a.car.orient)
    };
    let yaw0 = c.initial_direction[0].atan2(c.initial_direction[1]);
    let start = *c.mesh_starts().get(i)?;
    let d = Vec3::from(c.drawing_deviation_of(i));
    let mc = orient_matrix(&orient);
    let p = Vec3::from(pos) + mc * d;
    let s = Vec3::from(start) + Quat::from_rotation_y(yaw0) * d;
    let m = mc * Mat3::from_rotation_y(-yaw0);
    Some(bevy::math::Affine3A::from_mat3_translation(m, p - m * s))
}

/// The car drawn with the raw matrix, as in the original: Bevy's `Transform` cannot hold it, so the
/// `GlobalTransform` is written directly.
///
/// With *Interpolation* (improvement) the pose is this frame's, between the last two steps
/// ([`interpolation::Interpolation::delta`]).
pub(crate) fn car_with_raw_matrix(
    race: Option<Res<Race>>,
    interpolation: Option<Res<interpolation::Interpolation>>,
    mut cars: Query<(&DrawnCarOf, &mut GlobalTransform)>,
) {
    let Some(race) = race else {
        return;
    };
    for (from, mut g) in &mut cars {
        if let Some(a) = car_mesh_affine(&race.0, from.0) {
            let a = interpolation.as_deref().map_or(a, |i| i.delta(from.0) * a);
            *g = GlobalTransform::from(a);
        }
    }
}

/// Takes the mesh baked at the start (`R_s*v + s`) to the current pose, with the rotation of the
/// whole matrix.
fn transform_from_mesh_with_matrix(
    p: [f32; 3],
    orient_c: &[i16; 9],
    s: [f32; 3],
    yaw_s: f32,
) -> (Quat, Vec3) {
    let q = orient_rotation(orient_c) * Quat::from_rotation_y(-yaw_s);
    (q, Vec3::from(p) - q * Vec3::from(s))
}

/// The pose in which the mesh of car `i` is baked: `initial_position` with the yaw-only matrix.
fn drawing_reference_pose(c: &race::Race, i: usize) -> lm24_engine::car::InWorld {
    let origin = c.mesh_starts()[i];
    let rest = simulation::car_in_rest(origin, c.initial_direction);
    lm24_engine::car::InWorld {
        origin,
        ..lm24_engine::car::InWorld::from_state(&rest)
    }
}

/// The deviation of the drawn model (`Race::drawing_e_deviation`, local) in the world, in the
/// starting pose.
fn drawing_deviation_in_world_in_start(c: &race::Race, i: usize) -> [f32; 3] {
    let d = c.initial_direction;
    (Quat::from_rotation_y(d[0].atan2(d[1])) * Vec3::from(c.drawing_deviation_of(i))).to_array()
}

/// Which car a point belongs to: the index of the nearest target (starting position), on the
/// `x`/`z` plane.
pub(crate) fn nearest_car_index(targets: &[[f32; 3]], center: [f32; 3]) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, a) in targets.iter().enumerate() {
        let q = (center[0] - a[0]).powi(2) + (center[2] - a[2]).powi(2);
        if best.map(|(_, d)| q < d).unwrap_or(true) {
            best = Some((i, q));
        }
    }
    best.map(|(i, _)| i)
}

/// Marks each entity of the drawn car with the index of its car.
fn identify_drawn_cars(
    mut commands: Commands,
    race: Option<Res<Race>>,
    meshes: Res<Assets<Mesh>>,
    entities: Query<
        (Entity, &Mesh3d, Option<&lm24_render_bevy::BodyCar>),
        (
            With<lm24_render_bevy::DrawnCar>,
            Without<DrawnCarOf>,
        ),
    >,
) {
    let Some(race) = race else {
        return;
    };
    if entities.is_empty() {
        return;
    }
    let mut targets = race.0.mesh_starts();
    // Without a player car (the demonstration) `0` is not a drawn car.
    if race.0.without_player() {
        targets[0] = [f32::INFINITY; 3];
    }
    let mut count = vec![0usize; targets.len()];
    let mut without_mesh = 0usize;
    let mut total = 0usize;
    // How many pieces the geometry would put in another car (only for the log).
    let mut disagree = 0usize;
    for (e, mesh, mark) in &entities {
        total += 1;
        let center = meshes.get(&mesh.0).and_then(mesh_center);
        let by_geometry = center.and_then(|c| nearest_car_index(&targets, c));
        // `render-bevy` says which car the piece belongs to (`CarInScene::index`); the geometry is
        // only a check.
        let i = match (mark, by_geometry) {
            (Some(m), g) => {
                disagree += usize::from(g.is_some_and(|g| g != m.0));
                m.0
            }
            (None, Some(g)) => g,
            (None, None) => {
                without_mesh += 1;
                continue;
            }
        };
        if let Some(n) = count.get_mut(i) {
            *n += 1;
        }
        commands.entity(e).insert(DrawnCarOf(i));
    }
    println!(
        "drawing: {total} car entities marked with their car (1 player + {} of the AI): {count:?}; {disagree} piece(s) that the centre of the mesh would put in another car; {without_mesh} without a mesh",
        targets.len().saturating_sub(1)
    );
}

/// **The *V-Sync* and *Frame Limit* of screen 8** (improvement), in the menus and in the race.
///
/// - *V-Sync* changes the window's present mode (`AutoVsync`/`AutoNoVsync`) only when the option
///   changes.
/// - The limiter waits until the scheduled time of the next frame (`1/limit` after the previous
///   one). If the frame is already late, the count restarts from now, without trying to catch up.
/// - With no limit on screen 8, the one of the video configuration applies (today always none).
pub(crate) fn apply_limiter(
    menus: Option<Res<menus::AppMenus>>,
    game: Option<Res<Game>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut next: Local<Option<std::time::Instant>>,
) {
    let detail = menus.as_deref().map(|m| m.0.menus.options.detail);
    if let Some(d) = detail {
        let mode = if d.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
        for mut w in &mut windows {
            if w.present_mode != mode {
                println!("video: V-Sync {}", if d.vsync { "on" } else { "off" });
                w.present_mode = mode;
            }
        }
    }
    let limit = detail.and_then(|d| d.fps_limit()).or(game.and_then(|g| g.video.fps_limit));
    let Some(fps) = limit.filter(|f| *f > 0) else {
        *next = None;
        return;
    };
    let interval = std::time::Duration::from_secs_f64(1.0 / f64::from(fps));
    let now = std::time::Instant::now();
    if let Some(target) = *next {
        if target > now {
            std::thread::sleep(target - now);
            *next = Some(target + interval);
            return;
        }
    }
    *next = Some(now + interval);
}

// ---- Tests ----

#[cfg(test)]
mod tests {
    use super::*;

    use bevy::asset::RenderAssetUsages;
    use bevy::render::mesh::PrimitiveTopology as Topology;

    #[test]
    fn mesh_carries_fisica_raw_matrix() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let mut c = race::Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let o = simulation::direction_orientation(c.initial_direction);
        c.player.car.orient = o;
        let a = car_mesh_affine(&c, 0).expect("the player");
        let d = Vec3::from(c.drawing_deviation_of(0));
        let yaw0 = c.initial_direction[0].atan2(c.initial_direction[1]);
        let p = (Vec3::from(c.player.world_position()) + orient_rotation(&o) * d).to_array();
        let s = (Vec3::from(c.start_positions()[0]) + Quat::from_rotation_y(yaw0) * d)
            .to_array();
        let (q, t) = transform_from_mesh_with_matrix(p, &o, s, yaw0);
        for v in [Vec3::new(1.0, 0.3, 2.0), Vec3::new(-1.0, -0.2, -2.0)] {
            let raw = a.transform_point3(v);
            let quat = q * v + t;
            assert!((raw - quat).length() < 0.01, "{raw} against {quat}");
        }
        let mut o2 = o;
        for k in 0..3 {
            o2[k] = (o2[k] as i32 * 11 / 10) as i16;
        }
        c.player.car.orient = o2;
        let a2 = car_mesh_affine(&c, 0).expect("the player");
        let m = orient_matrix(&o2) * Mat3::from_rotation_y(-yaw0);
        assert!((Mat3::from(a2.matrix3) - m).abs_diff_eq(Mat3::ZERO, 1e-5));
    }

    #[test]
    fn settled_mesh_stays_where_fisica_puts_car() {
        let root = lm24_core::game_dir::root();
        let Ok(world) = World::from_install(&root, 2) else {
            println!("[skip] no game installation");
            return;
        };
        let c = race::Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        let d = Vec3::from(c.drawing_e_deviation);
        let yaw0 = c.initial_direction[0].atan2(c.initial_direction[1]);
        let rs = Quat::from_rotation_y(yaw0);
        let now = c.player.in_world();
        let orient = c.player.car.orient;
        let rc = orient_rotation(&orient);
        let p = Vec3::from(c.player.world_position()) + rc * d;
        let s = Vec3::from(c.start_positions()[0]) + rs * d;
        let (q, t) = transform_from_mesh_with_matrix(p.to_array(), &orient, s.to_array(), yaw0);
        let worst = |baked: &lm24_engine::car::InWorld| {
            let mut base = *baked;
            for k in 0..3 {
                base.origin[k] += (rs * d)[k];
            }
            [[1.0f32, 0.3, 2.0], [-1.0, 0.3, -2.0], [0.0, -0.2, 0.0]]
                .into_iter()
                .map(|v| {
                    let drawn = q * Vec3::from(base.point_in_world(v)) + t;
                    let physics = Vec3::from(c.player.world_position()) + rc * (Vec3::from(v) + d);
                    (drawn - physics).length() * 4096.0
                })
                .fold(0.0f32, f32::max)
        };
        let descent = (c.player.world_position()[1] - c.start_positions()[0][1]) * 4096.0;
        let reference = worst(&drawing_reference_pose(&c, 0));
        let old = worst(&now);
        println!(
            "settling: the car went down {descent:.1} u; mesh error {reference:.2} u (baked in the current pose: {old:.2} u)"
        );
        assert!(descent < -1.0, "settling lowers the car");
        assert!(reference < 2.0, "the mesh moves {reference} u away from the physics");
        assert!(old > 10.0, "the current pose counted the settling twice");
    }

    #[test]
    fn capture_count_grid_while_start_this_braked() {
        assert_eq!(steps_to_capture(false, 0, 90), 90);
        assert!(must_take_capture(
            5,
            steps_to_capture(false, 0, 90),
            Some(2.0)
        ));
        assert_eq!(steps_to_capture(true, 7, 90), 7);
    }

    #[test]
    fn capture_trigger_exits_in_simulation_seconds() {
        assert!(!must_take_capture(299, 10_000, None));
        assert!(must_take_capture(300, 10_000, None));
        assert!(!must_take_capture(301, 10_000, None));
        assert!(!must_take_capture(1, 59, Some(2.0)));
        assert!(must_take_capture(2, 60, Some(2.0)));
        assert!(must_take_capture(15, 3_000, Some(2.0)));
        assert!(must_take_capture(180, 1_320, Some(2.0)));
        assert!(!must_take_capture(180, 1_320, None));
        assert!(must_take_capture(0, 0, Some(0.0)));
        assert!(must_take_capture(0, 0, Some(-1.0)));
    }

    #[test]
    fn vertical_fov_and_from_original_in_4_3() {
        assert_eq!(original_focal(800.0), 640.0);
        for (w, h) in [(640.0f32, 480.0f32), (800.0, 600.0), (1024.0, 768.0)] {
            let v = 2.0 * ((h / 2.0) / original_focal(w)).atan();
            assert!((v - GAME_VERTICAL_FOV).abs() < 1e-6, "{w}x{h}: {v}");
        }
    }

    #[test]
    fn pit_window_keeps_horizontal_opening() {
        let full = window_fov([0, 0, 640, 480], 512.0, 640.0);
        assert!((full - 2.0 * (240.0f32 / 512.0).atan()).abs() < 1e-6);
        let window = window_fov([0, 57, 228, 366], 512.0, 640.0);
        assert!((window - 2.0 * (183.0f32 / 182.4).atan()).abs() < 1e-6, "{window}");
        let horiz = |w: f32| (w * 0.5 / (w * 512.0 / 640.0)).atan();
        assert!((horiz(228.0) - horiz(640.0)).abs() < 1e-6);
        assert!(window_fov([0, 57, 228, 366], 614.0, 640.0) < window);
        assert!((window_fov([253, 57, 228, 366], 512.0, 1147.0) - window).abs() < 1e-6);
        assert!((window_fov([0, 0, 1147, 480], 512.0, 1147.0) - full).abs() < 1e-6);
    }

    #[test]
    fn pit_rectangle_passes_to_window_pixels() {
        let vp = |r, a| window_viewport(r, hud_canvas(a), a).map(|v| (v.physical_position, v.physical_size));
        let r = [0, 57, 228, 366];
        assert_eq!(vp(r, UVec2::new(640, 480)), Some((UVec2::new(0, 57), UVec2::new(228, 366))));
        assert_eq!(vp(r, UVec2::new(1280, 960)), Some((UVec2::new(0, 114), UVec2::new(456, 732))));
        // 1920/853 = 2,251, 1080/480 = 2,25: x1 = 513,2 → 513, y0 = 128,25 → 128, y1 = 951,75 → 951.
        assert_eq!(vp(r, UVec2::new(1920, 1080)), Some((UVec2::new(0, 128), UVec2::new(513, 823))));
        assert_eq!(vp([0, 0, 640, 479], UVec2::new(640, 480)), Some((UVec2::ZERO, UVec2::new(640, 479))));
        assert_eq!(vp([10, 10, 0, 5], UVec2::new(640, 480)), None);
    }

    #[test]
    fn framing_puts_car_more_moved_away_inside_fov() {
        let fov_half = CAMERA_FOV_HALF;
        for radius in [0.5f32, 1.0, 2.04, 4.0, 12.0] {
            let d = distance_to_frame(radius, fov_half, FRAMING_GAP);
            let angle = (radius / d).atan();
            assert!(
                angle <= fov_half + 1e-6,
                "radius {radius}: angle {:.1} deg > half FOV {:.1} deg (d={d:.3})",
                angle.to_degrees(),
                fov_half.to_degrees()
            );
        }
        let outside = (4.0f32 / 0.6).atan().to_degrees();
        assert!(
            outside > fov_half.to_degrees(),
            "the car at 4 E and 0.6 E of distance is outside: {outside:.1} deg"
        );
        let d = distance_to_frame(4.0, fov_half, FRAMING_GAP);
        assert!(
            (4.0 / d).atan() <= fov_half,
            "with the framing (d={d:.2}) it must fit"
        );
        assert_eq!(distance_to_frame(0.0, fov_half, 1.0), 0.0);
        assert_eq!(distance_to_frame(2.0, 0.0, 1.0), 0.0);
    }

    #[test]
    fn mesh_center_and_vertex_mean() {
        let mut mesh = Mesh::new(Topology::TriangleList, RenderAssetUsages::default());
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_POSITION,
            vec![[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, -3.0]],
        );
        let c = mesh_center(&mesh).expect("the mesh has positions");
        assert!(
            (c[0] - 1.0 / 3.0).abs() < 1e-6
                && (c[1] - 2.0 / 3.0).abs() < 1e-6
                && (c[2] + 1.0).abs() < 1e-6,
            "wrong centre: {c:?}"
        );
        let empty = Mesh::new(Topology::TriangleList, RenderAssetUsages::default());
        assert!(mesh_center(&empty).is_none(), "no positions -> None");
    }

    #[test]
    fn car_index_exits_from_mesh_center() {
        let start = [40.21f32, -3.448, 24.45];
        let direction = [0.374f32, -0.928];
        let mut targets = vec![start];
        for k in 1..=7 {
            targets.push(race::grid_position(start, direction, 0.0, k));
        }
        let mut less = f32::MAX;
        for i in 0..targets.len() {
            for j in (i + 1)..targets.len() {
                let d = ((targets[i][0] - targets[j][0]).powi(2) + (targets[i][2] - targets[j][2]).powi(2))
                    .sqrt();
                less = less.min(d);
            }
        }
        assert!(
            less > 0.3,
            "the cars of the grid are {less:.3} E apart: the nearest neighbour must be more than 0.3 E away (otherwise the centre of the mesh does not say which car it is)"
        );
        for (i, a) in targets.iter().enumerate() {
            for dx in [-0.09f32, 0.0, 0.09] {
                for dz in [-0.09f32, 0.0, 0.09] {
                    let center = [a[0] + dx, a[1], a[2] + dz];
                    assert_eq!(
                        nearest_car_index(&targets, center),
                        Some(i),
                        "the centre {center:?} should be car {i}"
                    );
                }
            }
        }
        assert_eq!(nearest_car_index(&targets, targets[2]), Some(2));
        assert_eq!(nearest_car_index(&[], [0.0; 3]), None);
    }

    #[test]
    fn camera_keys_only_answer_in_free_mode() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(View {
                focus: Vec3::ZERO,
                az: 0.0,
                el: 0.0,
                dist: 1.0,
                radius: 1.0,
                free: false,
                pack: false,
                focal: None,
                top: Vec3::Y,
            })
            .add_systems(Update, camera_keys);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowLeft);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<View>().az,
            0.0,
            "without LM24_CAM_FREE the left arrow belongs to the CAR (it does not turn the camera)"
        );
        app.world_mut().resource_mut::<View>().free = true;
        for _ in 0..3 {
            app.update();
        }
        assert!(
            app.world().resource::<View>().az < 0.0,
            "in free mode the left arrow must turn the camera (az = {})",
            app.world().resource::<View>().az
        );
    }

    #[test]
    fn model_wheel_deviation_with_car() {
        let (p, s0) = (Vec3::new(12.0, 0.5, 7.0), Vec3::new(10.0, 0.0, -4.0));
        let dir0 = [0.6f32, 0.8];
        let yaw0 = dir0[0].atan2(dir0[1]);
        let d = Vec3::new(0.0, 18.0 / 4096.0, 61.0 / 4096.0);
        let v = Vec3::new(0.01, -0.02, 0.09);
        let rs = orient_rotation(&crate::simulation::direction_orientation(dir0));
        assert!(rs.angle_between(Quat::from_rotation_y(yaw0)) < 1e-3, "R_s = rot_y(yaw0)");
        let baked = s0 + rs * (v + d);
        for dir in [[0.3f32, 0.95], [-0.8, 0.2], [0.0, -1.0]] {
            let o = crate::simulation::direction_orientation(dir);
            let rc = orient_rotation(&o);
            let p_ = (p + rc * d).to_array();
            let s_ = (s0 + Quat::from_rotation_y(yaw0) * d).to_array();
            let (q, t) = transform_from_mesh_with_matrix(p_, &o, s_, yaw0);
            let now = q * baked + t;
            let expected = p + rc * (v + d);
            assert!((now - expected).length() < 1e-4, "{dir:?}: {now:?} vs {expected:?}");
        }
    }

    #[test]
    fn mesh_tilts_with_fisica_matrix() {
        let r = Mat3::from_rotation_y(0.4) * Mat3::from_rotation_z(0.1) * Mat3::from_rotation_x(0.05);
        let mut o = [0i16; 9];
        for lin in 0..3 {
            for col in 0..3 {
                o[lin * 3 + col] = (r.col(col)[lin] * 4096.0).round() as i16;
            }
        }
        let (p, s, yaw_s) = ([3.0f32, -1.0, 2.0], [1.0f32, 0.0, 1.0], -0.2f32);
        let (q, t) = transform_from_mesh_with_matrix(p, &o, s, yaw_s);
        for v in [[0.1f32, 0.05, 0.2], [-0.1, 0.0, -0.2]] {
            let baked = Quat::from_rotation_y(yaw_s) * Vec3::from(v) + Vec3::from(s);
            let after = q * baked + t;
            let l = [(v[0] * 4096.0) as i32, (v[1] * 4096.0) as i32, (v[2] * 4096.0) as i32];
            let w = lm24_data::car_sim::local_to_world(&o, l);
            let expected = Vec3::new(w[0] as f32, w[1] as f32, w[2] as f32) / 4096.0 + Vec3::from(p);
            assert!((after - expected).length() < 2e-3, "{v:?}: {after:?} vs {expected:?}");
        }
    }

    #[test]
    fn baked_mesh_in_start_goes_to_now_pose() {
        let (p, s) = ([12.0f32, 0.5, 7.0], [10.0f32, 0.0, -4.0]);
        let (yaw_c, yaw_s) = (-0.3f32, 0.7f32);
        let o = crate::simulation::direction_orientation([yaw_c.sin(), yaw_c.cos()]);
        let (q, t) = transform_from_mesh_with_matrix(p, &o, s, yaw_s);
        for v in [[0.0f32, 0.0, 0.0], [1.0, 0.2, -2.0], [-0.5, 0.1, 0.3]] {
            let baked = Quat::from_rotation_y(yaw_s) * Vec3::from(v) + Vec3::from(s);
            let after = q * baked + t;
            let expected = Quat::from_rotation_y(yaw_c) * Vec3::from(v) + Vec3::from(p);
            assert!(
                (after - expected).length() < 1e-2,
                "v {v:?}: {after:?} vs {expected:?}"
            );
        }
    }
}
