//! How much a frame of the 24 Hours costs with a full grid (manual instrument). The whole app on
//! the graphics card, without a window: the cameras draw to an image.
//!
//! `cargo test -p lm24-app measure_24_hours_frame -- --ignored --nocapture`; with `--features
//! bevy/trace,bevy/debug` it also prints the time of each system; with `LM24_MEASURE_PARALLEL=1`
//! the drawing runs beside the game, as in the window. `LM24_MEASURE_TIME=<seconds>` changes the
//! time of day (the headlights are on at night).

use crate::race::FrontendGrid;
use crate::menus::{Choice, Phase};
use bevy::camera::RenderTarget;
use bevy::ecs::message::MessageReader;
use bevy::log::tracing_subscriber::{layer::Context, registry::LookupSpan, Layer};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::time::TimeUpdateStrategy;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

type Times = HashMap<String, (Duration, u32)>;
fn times() -> &'static Mutex<Times> {
    static T: OnceLock<Mutex<Times>> = OnceLock::new();
    T.get_or_init(Default::default)
}

/// Adds up the time of each span by name.
struct Stopwatch;
struct Name(String);
struct Entered(Instant);

impl bevy::log::tracing::field::Visit for Name {
    fn record_debug(&mut self, field: &bevy::log::tracing::field::Field, v: &dyn std::fmt::Debug) {
        if field.name() == "name" {
            self.0 = format!("{v:?}");
        }
    }
}

impl<S: bevy::log::tracing::Subscriber + for<'a> LookupSpan<'a>> Layer<S> for Stopwatch {
    fn on_new_span(
        &self,
        a: &bevy::log::tracing::span::Attributes<'_>,
        id: &bevy::log::tracing::span::Id,
        c: Context<'_, S>,
    ) {
        let mut n = Name(String::new());
        a.record(&mut n);
        let name = format!("{} {}", a.metadata().name(), n.0);
        if let Some(s) = c.span(id) {
            s.extensions_mut().insert(Name(name));
        }
    }
    fn on_enter(&self, id: &bevy::log::tracing::span::Id, c: Context<'_, S>) {
        if let Some(s) = c.span(id) {
            s.extensions_mut().replace(Entered(Instant::now()));
        }
    }
    fn on_exit(&self, id: &bevy::log::tracing::span::Id, c: Context<'_, S>) {
        let Some(s) = c.span(id) else { return };
        let e = s.extensions();
        if let (Some(Entered(t)), Some(Name(n))) = (e.get::<Entered>(), e.get::<Name>()) {
            let mut m = times().lock().unwrap();
            let x = m.entry(n.clone()).or_default();
            x.0 += t.elapsed();
            x.1 += 1;
        }
    }
}

#[derive(Resource)]
struct Target(Handle<Image>);

/// The meshes and materials that changed (added or modified) since the last reading.
#[derive(Resource, Default)]
struct Changes {
    meshes: Vec<AssetId<Mesh>>,
    new_meshes: u32,
    materials: u32,
    new_materials: u32,
}

fn count_changes(
    mut meshes: MessageReader<AssetEvent<Mesh>>,
    mut materials: MessageReader<AssetEvent<StandardMaterial>>,
    mut m: ResMut<Changes>,
) {
    for ev in meshes.read() {
        match ev {
            AssetEvent::Added { .. } => m.new_meshes += 1,
            AssetEvent::Modified { id } => m.meshes.push(*id),
            _ => {}
        }
    }
    for ev in materials.read() {
        match ev {
            AssetEvent::Added { .. } => m.new_materials += 1,
            AssetEvent::Modified { .. } => m.materials += 1,
            _ => {}
        }
    }
}

/// The kind of each object with a mesh, by the known markers (without `bevy/debug` the component
/// names are empty), with `InheritedVisibility` and `ViewVisibility`.
fn object_kinds(w: &mut World) -> Vec<(AssetId<Mesh>, String, bool, bool)> {
    use lm24_render_bevy as r;
    let mut q = w.query::<(
        &Mesh3d,
        &InheritedVisibility,
        &ViewVisibility,
        (
            Has<r::TrackCell>,
            Has<r::CellColor>,
            Has<r::EdgePanel>,
            Has<r::DrawnCar>,
            Has<r::BodyCar>,
            Has<r::RenderWheel>,
            Has<r::SkyBand>,
            Has<r::SkyBackground>,
        ),
        (
            Has<crate::car_glow::CarGlow>,
            Has<crate::car_lights::BevyCarLight>,
            Has<crate::car_lights::BevyLightGlow>,
            Has<crate::particles_bevy::BevyParticle>,
            Has<crate::car_wheels::CarWheels>,
            Has<ChildOf>,
        ),
    )>();
    const NAMES_R: [&str; 8] = [
        "TrackCell", "CellColor", "EdgePanel", "DrawnCar", "BodyCar", "RenderWheel", "SkyBand",
        "SkyBackground",
    ];
    const NAMES_A: [&str; 6] =
        ["CarGlow", "BevyCarLight", "BevyLightGlow", "BevyParticle", "CarWheels", "ChildOf"];
    q.iter(w)
        .map(|(m, i, v, (a0, a1, a2, a3, a4, a5, a6, a7), (b0, b1, b2, b3, b4, b5))| {
            let marks = [a0, a1, a2, a3, a4, a5, a6, a7];
            let others = [b0, b1, b2, b3, b4, b5];
            let mut names: Vec<&str> =
                NAMES_R.iter().zip(marks).filter(|x| x.1).map(|x| *x.0).collect();
            names.extend(NAMES_A.iter().zip(others).filter(|x| x.1).map(|x| *x.0));
            (m.0.id(), names.join("+"), i.get(), v.get())
        })
        .collect()
}

/// Who has the changed meshes: the kind of each entity that draws them.
fn who_changed(w: &mut World, n: u32) {
    let m = std::mem::take(&mut *w.resource_mut::<Changes>());
    let ids: std::collections::HashSet<_> = m.meshes.iter().copied().collect();
    let mut by_kind: HashMap<String, u32> = HashMap::new();
    for (mesh, kind, _, _) in object_kinds(w) {
        if ids.contains(&mesh) {
            *by_kind.entry(kind).or_default() += 1;
        }
    }
    let f = |v: u32| f64::from(v) / f64::from(n);
    println!(
        "   changed meshes {:.1}/frame (distinct {}), new {:.1}/frame; changed materials {:.1}/frame, new {:.1}/frame",
        f(m.meshes.len() as u32),
        ids.len(),
        f(m.new_meshes),
        f(m.materials),
        f(m.new_materials)
    );
    let mut v: Vec<_> = by_kind.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (kind, k) in v.iter().take(12) {
        println!("      {k:5} entities with a changed mesh: {kind}");
    }
}

/// The objects with a mesh by kind: how many there are, how many are on (`InheritedVisibility`)
/// and how many some camera saw in the last frame (`ViewVisibility`).
fn objects_by_kind(w: &mut World) {
    let mut by_kind: HashMap<String, [u32; 3]> = HashMap::new();
    for (_, kind, on, seen) in object_kinds(w) {
        let k = by_kind.entry(kind).or_default();
        k[0] += 1;
        k[1] += u32::from(on);
        k[2] += u32::from(seen);
    }
    let mut v: Vec<_> = by_kind.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1[0]));
    for (kind, [n, o, s]) in v {
        println!("   OBJECTS {n:5} (on {o:5}, seen {s:5}): {kind}");
    }
}

fn cameras_to_image(mut q: Query<&mut RenderTarget, Added<Camera>>, target: Res<Target>) {
    for mut t in &mut q {
        *t = RenderTarget::Image(target.0.clone().into());
    }
}

/// The menu choice for the 24 Hours.
fn n24_hours_choice() -> Option<Choice> {
    let root = lm24_core::game_dir::root();
    let t = lm24_data::car_table::CarTable::open(root.join("Bin").join("frontend.dll")).ok()?;
    let mut m = lm24_engine::frontend::Menus::default();
    m.teams_that_exist = t.cars.iter().map(|c| c.number as u8).collect();
    m.campaign.careers[usize::from(lm24_engine::frontend::REGION_LE_MANS)].player_team = 2;
    m.go_to(lm24_engine::frontend::LE_MANS_TRACK);
    m.mut_block().selected = 1;
    m.run_step(lm24_engine::frontend::Input::Confirm);
    let mut grid = FrontendGrid::from_game(&m.game);
    if let Some(h) = std::env::var("LM24_MEASURE_TIME").ok().and_then(|v| v.parse().ok()) {
        grid.hour_and_scale[0] = h;
        grid.hour_and_scale[1] = grid.hour_and_scale[1].max(1);
    }
    Some(Choice {
        track: Some(7),
        car: "LMCAR02".into(),
        from_menu: true,
        duration: m.game.duration,
        automatic: true,
        race_options: crate::simulation::RaceOptions::default(),
        sky_index: Some(0),
        hd_sky: false,
        car_detail: 2,
        grid: Some(grid),
    })
}

/// The app of the 24 Hours race, without a window, with the given time step.
fn n24_hours_app(time: TimeUpdateStrategy) -> Option<App> {
    let choice = n24_hours_choice()?;
    let mut app = App::new();
    let mut plugins = DefaultPlugins
            .set(WindowPlugin {
                // A data-only window: without `WinitPlugin` nothing opens on screen.
                primary_window: Some(Window {
                    resolution: bevy::window::WindowResolution::new(2560, 1080),
                    ..default()
                }),
                exit_condition: bevy::window::ExitCondition::DontExit,
                ..default()
            })
            .set(bevy::log::LogPlugin {
                custom_layer: |_| Some(Box::new(Stopwatch)),
                filter: "warn,bevy_ecs=info,bevy_render=info,bevy_render::mesh::allocator=error,bevy_app=info,bevy_core_pipeline=info".into(),
                ..default()
            })
            .disable::<bevy::winit::WinitPlugin>();
    // `LM24_MEASURE_PARALLEL=1`: the drawing runs beside the game, as in the window (the frame is
    // then the slower of the two, not the sum).
    if std::env::var("LM24_MEASURE_PARALLEL").ok().as_deref() != Some("1") {
        plugins = plugins.disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>();
    }
    app.add_plugins(plugins);
    app.insert_resource(crate::Game {
        runtime: crate::Runtime::boot(),
        video: crate::ConfigVideo::from_original(),
    })
    .insert_resource(Phase::RunningMounting)
    .insert_resource(choice)
    .insert_resource(crate::sound::RaceSoundOptions {
        sound_volume: 0.0,
        music_volume: 0.0,
        commentary_volume: 0.0,
        ..default()
    })
    .insert_resource(crate::branch_binding::RaceSession { session_kind: 5, track: 7, ..default() })
    .insert_resource(crate::View {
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
    .insert_resource(time);
    crate::menus::log_systems(&mut app);
    crate::loading::log(&mut app);
    crate::race_intro::log(&mut app);
    app.add_plugins(bevy::render::diagnostic::RenderDiagnosticsPlugin);
    app.add_systems(PreUpdate, cameras_to_image)
        .add_systems(Last, (cameras_to_image, count_changes))
        .init_resource::<Changes>();
    let img = Image::new_target_texture(2560, 1080, TextureFormat::Rgba8UnormSrgb, None);
    let h = app.world_mut().resource_mut::<Assets<Image>>().add(img);
    app.insert_resource(Target(h));
    app.finish();
    app.cleanup();
    Some(app)
}

/// The opening against the commentator's voice, in real time and with the sound card open (volume
/// 0).
#[test]
#[ignore]
fn measure_opening_line() {
    let Some(mut app) = n24_hours_app(TimeUpdateStrategy::Automatic) else { return };
    let stutter =
        std::env::var("LM24_MEASURE_STUTTER").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut stutters = 0;
    let start = Instant::now();
    let mut before = (false, false, usize::MAX);
    let mut lines: Vec<f64> = Vec::new();
    while start.elapsed().as_secs() < 420 {
        let f = Instant::now();
        app.update();
        // `LM24_MEASURE_STUTTER=<ms>`: a stutter every 10 s.
        if stutter > 0 && start.elapsed().as_secs() / 10 > stutters {
            stutters += 1;
            std::thread::sleep(Duration::from_millis(stutter));
        }
        let cost = f.elapsed().as_secs_f64() * 1e3;
        let w = app.world();
        let (Some(sound), Some(r), Some(c)) = (
            w.get_resource::<crate::AppSound>(),
            w.get_resource::<crate::branch_binding::BranchesInRace>(),
            w.get_resource::<crate::Race>(),
        ) else {
            continue;
        };
        let voice = sound.0.scene.voices.iter().rfind(|v| v.key == Some(crate::commentator::VOICE_KEY));
        let row = sound.0.output.as_ref().map_or(0.0, |s| s.latency_in_seconds());
        let now = (voice.is_some_and(|v| !v.finished), r.intro1.active, r.intro1.index);
        if now != before || cost > 100.0 {
            println!(
                "LINE t {:7.2} s: voice {} (cursor {:.0} of {}), lock {}, queue {:.2} s, opening {}, car {}, frame {cost:.0} ms, count {}",
                start.elapsed().as_secs_f64(),
                now.0,
                voice.map_or(0.0, |v| v.cursor),
                voice.map_or(0, |v| v.samples.len()),
                c.0.speaking_commentary_4b20ac,
                row,
                now.1,
                now.2,
                c.0.player.count,
            );
        }
        if before.1 && !now.1 {
            lines.push(start.elapsed().as_secs_f64());
        }
        before = now;
        if lines.first().is_some_and(|t| start.elapsed().as_secs_f64() > t + 6.0) {
            return;
        }
        std::thread::sleep(Duration::from_millis(16).saturating_sub(f.elapsed()));
    }
}

#[test]
#[ignore]
fn measure_24_hours_frame() {
    let this_step = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 60.0));
    let Some(mut app) = n24_hours_app(this_step) else { return };
    let measure = |app: &mut App, name: &str, n: u32| {
        times().lock().unwrap().clear();
        *app.world_mut().resource_mut::<Changes>() = Changes::default();
        for x in &crate::race_hud_bevy::HUD_SWAPS {
            x.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        let steps = |app: &App| app.world().get_resource::<crate::Race>().map_or(0, |r| r.0.clock.total_steps());
        // The time of each frame and whether it had a race step (the ones without a step only draw).
        let mut with_step: Vec<f64> = Vec::new();
        let mut without_step: Vec<f64> = Vec::new();
        let mut skipped = 0u32;
        let mut t: Vec<f64> = (0..n)
            .map(|_| {
                let before = steps(app);
                let t = Instant::now();
                app.update();
                let ms = t.elapsed().as_secs_f64() * 1e3;
                if steps(app) > before { &mut with_step } else { &mut without_step }.push(ms);
                skipped += u32::from(!app.world().resource::<crate::drawing_bevy::NewImage>().0);
                ms
            })
            .collect();
        let mean_of = |v: &[f64]| if v.is_empty() { 0.0 } else { v.iter().sum::<f64>() / v.len() as f64 };
        println!(
            "MEASURE {name}: with a step {:.2} ms (x{}), without a step {:.2} ms (x{})",
            mean_of(&with_step),
            with_step.len(),
            mean_of(&without_step),
            without_step.len()
        );
        t.sort_by(f64::total_cmp);
        let mean_value = t.iter().sum::<f64>() / f64::from(n);
        println!(
            "MEASURE {name}: mean {mean_value:.2} ms, median {:.2}, worst 5 % {:.2}",
            t[t.len() / 2],
            t[t.len() * 95 / 100]
        );
        let mut v: Vec<_> = times().lock().unwrap().drain().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        for (name, (d, k)) in v.iter().take(90) {
            println!("   {:8.3} ms/fot  x{:<6.2} {name}", d.as_secs_f64() * 1e3 / f64::from(n), f64::from(*k) / f64::from(n));
        }
        who_changed(app.world_mut(), n);
        let [kept, swapped] = crate::race_hud_bevy::HUD_SWAPS
            .each_ref()
            .map(|x| x.swap(0, std::sync::atomic::Ordering::Relaxed));
        println!("   HUD: the previous tree stayed in {kept} frames, it was swapped in {swapped}");
        println!("   the drawing systems that only change with the step skipped {skipped} frames of {n}");
        // The time of each pass on the graphics card (`elapsed_gpu`) and on the processor, mean of
        // the last frames.
        let store = app.world().resource::<bevy::diagnostic::DiagnosticsStore>();
        let mut passes: Vec<(String, f64)> = store
            .iter()
            .filter(|d| d.path().as_str().starts_with("render/"))
            .filter_map(|d| Some((d.path().as_str().to_string(), d.average()?)))
            .collect();
        passes.sort_by(|a, b| a.0.cmp(&b.0));
        for (p, v) in passes {
            println!("   PASS {v:8.3} {p}");
        }
    };
    for _ in 0..400 {
        app.update();
    }
    let n = app.world_mut().query::<&Mesh3d>().iter(app.world()).count();
    println!("MEASURE entities with a mesh: {n}");
    measure(&mut app, "opening", 120);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
    for _ in 0..4 {
        app.update();
    }
    for _ in 0..60 {
        app.update();
    }
    let c = &app.world().resource::<crate::Race>().0;
    println!("MEASURE steps {} cars {}", c.steps, 1 + c.ai.len());
    measure(&mut app, "start", 300);
    for _ in 0..900 {
        app.update();
    }
    measure(&mut app, "20 s later", 300);
    objects_by_kind(app.world_mut());
}

/// **Interpolation in the 24 Hours, without a window:** 120 frames per second of game time (4 per
/// step), with *Interpolation* on. Counts in how many frames the drawn player car and the camera
/// move (without interpolation it would only be the frames with a step) and the distance from the
/// drawn car to the physics car.
///
/// `cargo test -p lm24-app see_the_interpolation -- --ignored --nocapture`
#[test]
#[ignore]
fn see_the_interpolation_in_the_24_hours() {
    let this_step = TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 120.0));
    let Some(mut app) = n24_hours_app(this_step) else { return };
    let mut application = lm24_engine::frontend::Application::default();
    application.menus.options.detail.interpolation = true;
    app.insert_resource(crate::menus::AppMenus(application));
    for _ in 0..800 {
        app.update();
    }
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Enter);
    for _ in 0..1200 {
        app.update();
    }
    let car = |app: &mut App| {
        let mut q = app.world_mut().query::<(&crate::DrawnCarOf, &GlobalTransform)>();
        q.iter(app.world()).find(|(d, _)| d.0 == 0).map(|(_, g)| g.affine())
    };
    let camera = |app: &mut App| {
        let mut q = app.world_mut().query_filtered::<&Transform, lm24_render_bevy::MainCamera>();
        q.iter(app.world()).next().map(|t| t.translation)
    };
    let steps = |app: &App| app.world().resource::<crate::Race>().0.clock.total_steps();
    let physics = |app: &App| Vec3::from(app.world().resource::<crate::Race>().0.player.world_position());
    let (mut with_step, mut car_moved, mut camera_moved, mut behind) = (0u32, 0u32, 0u32, 0f32);
    let n = 240u32;
    let mut before = (car(&mut app), camera(&mut app), steps(&app));
    for _ in 0..n {
        app.update();
        let now = (car(&mut app), camera(&mut app), steps(&app));
        with_step += u32::from(now.2 > before.2);
        let moved = |a: Option<bevy::math::Affine3A>, b: Option<bevy::math::Affine3A>| {
            a.zip(b).is_some_and(|(a, b)| a.translation.distance(b.translation) > 1e-6)
        };
        car_moved += u32::from(moved(before.0, now.0));
        camera_moved += u32::from(before.1.zip(now.1).is_some_and(|(a, b)| a.distance(b) > 1e-6));
        // The centre of the drawn car against the physics one (the last step).
        let p = physics(&app);
        let i = app.world().resource::<crate::interpolation::Interpolation>();
        behind = behind.max(i.point(0, p).distance(p));
        before = now;
    }
    let i = app.world().resource::<crate::interpolation::Interpolation>();
    println!(
        "INTERPOLATION on {} | {n} frames, {with_step} with a step | the car moved in {car_moved}, the camera in {camera_moved} | the drawn car was up to {behind:.4} E behind the physics | physics {:?}",
        i.on,
        physics(&app)
    );
    assert!(i.on, "the screen 8 line switches it on");
    assert!(car_moved > with_step, "the car must also move in the frames without a step");
}
