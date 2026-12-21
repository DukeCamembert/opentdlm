//! How much a frame of the 24 Hours costs with a full grid (manual instrument). The whole app on
//! the graphics card, without a window: the cameras draw to an image.
//!
//! `cargo test -p lm24-app measure_the_frame -- --ignored --nocapture`; with `--features
//! bevy/trace,bevy/debug` it also prints the time of each system. `LM24_MEASURE_TIME=<seconds>`
//! changes the time of day (the headlights are on at night).

use crate::race::FrontendGrid;
use crate::menus::{Choice, Phase};
use bevy::camera::RenderTarget;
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
    app.add_plugins(
        DefaultPlugins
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
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<bevy::render::pipelined_rendering::PipelinedRenderingPlugin>(),
    );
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
    app.add_systems(PreUpdate, cameras_to_image).add_systems(Last, cameras_to_image);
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
        let mut t: Vec<f64> = (0..n)
            .map(|_| {
                let t = Instant::now();
                app.update();
                t.elapsed().as_secs_f64() * 1e3
            })
            .collect();
        t.sort_by(f64::total_cmp);
        let mean_value = t.iter().sum::<f64>() / f64::from(n);
        println!(
            "MEASURE {name}: mean {mean_value:.2} ms, median {:.2}, worst 5 % {:.2}",
            t[t.len() / 2],
            t[t.len() * 95 / 100]
        );
        let mut v: Vec<_> = times().lock().unwrap().drain().collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
        for (name, (d, k)) in v.iter().take(45) {
            println!("   {:8.3} ms/fot  x{:<6.2} {name}", d.as_secs_f64() * 1e3 / f64::from(n), f64::from(*k) / f64::from(n));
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
}
