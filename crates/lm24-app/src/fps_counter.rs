//! **The FPS counter** (a diagnostic tool; the original does not have one).
//!
//! Shows two measures in the top-right corner, refreshed every half second:
//!
//! - **FPS**: the frames Bevy drew per second (what the monitor receives);
//! - **Hz**: the race steps per second (the [`lm24_core::fixed_timestep::FixedStepper`] of the
//!   [`crate::Race`], which runs the whole `RaceFrame`: physics, AI and drawing). A race at the
//!   right speed gives **30**; below that the computer cannot keep up and the game runs slower
//!   than real time (the clock runs at most 8 steps per frame, `FixedStepper::new`). Outside a
//!   race it is not shown.
//!
//! **F12** shows and hides it; `LM24_FPS=1` starts with it shown. Shown or not, every 5 s it writes
//! a `fps:` line to the log with both measures and the slowest frame of that interval.
//!
//! **Slow frames:** each frame above [`SLOW_FRAME_LIMIT`] writes a `fps: slow frame` line with the
//! time of the race (the frame system, all the steps of that frame), of the HUD (the race HUD
//! system) and the rest (Bevy's drawing, the sound, the wait for the graphics card). It also gives
//! the time of the track colouring (`repaint_track` and `light_track`), of the visibility
//! (`apply_summary`) and how many grid cells were in view (for *Max Draw Distance*). These systems
//! run on several threads: the parts can add up to more than the time that passed. At most
//! [`SLOW_PER_LOG`] lines per log interval; the 5 s `fps:` line says how many there were.
//!
//! The text has a 2D camera of its own (ordered above the loading screen's), which only exists
//! while it is shown, and an empty render layer, so the game's sprites are not drawn again.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

/// The key that shows and hides the counter.
pub const KEY: KeyCode = KeyCode::F12;
/// How often the numbers on screen are refreshed (s).
pub const SCREEN_WINDOW: f32 = 0.5;
/// How often a line goes to the log (s).
pub const LOG_WINDOW: f32 = 5.0;
/// A frame that takes longer than one race step (1/30 s) is slow.
pub const SLOW_FRAME_LIMIT: f32 = 1.0 / 30.0;
/// How many `fps: slow frame` lines fit in one log interval (loading has many).
pub const SLOW_PER_LOG: u32 = 20;
/// The order of the counter's camera: above all others (the loading screen's is 1000).
const CAMERA_ORDER: isize = 2000;
/// A layer nothing else draws on.
const LAYER: usize = 31;

/// A finished measure.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Measure {
    /// Frames drawn per second.
    pub fps: f32,
    /// Race steps per second (`None` = no race, or the race restarted mid-window).
    pub steps_per_second: Option<f32>,
    /// The slowest frame of the window (ms).
    pub worst_ms: f32,
}

/// Gathers frames until a window of `duration` seconds closes.
#[derive(Debug, Clone, Default)]
pub struct Window {
    time: f32,
    frames: u32,
    worst: f32,
    /// The race step total at the start of the window.
    steps_at_start: Option<u64>,
    /// The starting total has been taken (on the very first frame).
    started: bool,
}

impl Window {
    /// Counts one frame of `dt` seconds, with the race step total at that moment (`None` = no
    /// race). Returns the measure when the window closes.
    pub fn count(&mut self, dt: f32, steps: Option<u64>, duration: f32) -> Option<Measure> {
        let dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if !self.started {
            self.steps_at_start = steps;
            self.started = true;
        }
        self.time += dt;
        self.frames += 1;
        self.worst = self.worst.max(dt);
        if self.time < duration {
            return None;
        }
        let steps_per_second = match (self.steps_at_start, steps) {
            // A total that goes down is a new race (the clock starts again at 0).
            (Some(a), Some(b)) if b >= a => Some((b - a) as f32 / self.time),
            _ => None,
        };
        let m = Measure {
            fps: self.frames as f32 / self.time,
            steps_per_second,
            worst_ms: self.worst * 1000.0,
        };
        *self = Self {
            steps_at_start: steps,
            started: true,
            ..Default::default()
        };
        Some(m)
    }
}

/// The on-screen text: `"144 FPS"` and, during a race, `"144 FPS  30 Hz"`.
pub fn text(m: &Measure) -> String {
    match m.steps_per_second {
        Some(p) => format!("{:.0} FPS  {:.0} Hz", m.fps, p),
        None => format!("{:.0} FPS", m.fps),
    }
}

/// The timed parts of a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// The frame system (the race steps of that frame).
    Race = 0,
    /// The race HUD system.
    Hud = 1,
    /// The track colouring: `track_light::repaint_track` and `headlight_light::light_track`.
    Colouring = 2,
    /// `drawing_bevy::apply_summary` (the visibility of the cells, panels and cars).
    Visibility = 3,
}

/// The time of each [`Part`] in the current frame (µs). The systems run on several threads.
static TIMES: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
/// The grid cells in view in the last applied summary.
static CELLS_IN_VIEW: AtomicU64 = AtomicU64::new(0);

/// Stores how many grid cells are in view (for the slow frame line).
pub fn cells_in_view(n: usize) {
    CELLS_IN_VIEW.store(n as u64, Ordering::Relaxed);
}

/// Adds the time it lived to the time of its [`Part`].
pub struct Stopwatch(Part, Instant);

impl Drop for Stopwatch {
    fn drop(&mut self) {
        TIMES[self.0 as usize].fetch_add(self.1.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

/// Times the rest of the function it is put in: `let _s = fps_counter::stopwatch(Part::Hud);`.
pub fn stopwatch(p: Part) -> Stopwatch {
    Stopwatch(p, Instant::now())
}

/// The line of a slow frame. `frame_ms` is the whole time; the parts (in the order of [`Part`]) are
/// in ms. The rest is what the race and the HUD do not explain; the colouring and the visibility are
/// inside it. `meshes` are the track meshes repainted in the frame.
pub fn slow_frame_line(frame_ms: f32, steps: u64, parts: [f32; 4], cells: u64, meshes: u64) -> String {
    let [race_ms, hud_ms, colouring_ms, vis_ms] = parts;
    let rest = (frame_ms - race_ms - hud_ms).max(0.0);
    format!(
        "fps: slow frame {frame_ms:.1} ms | steps {steps} | race {race_ms:.1} ms | hud {hud_ms:.1} ms | rest {rest:.1} ms (colouring {colouring_ms:.1}, visibility {vis_ms:.1}) | cells {cells} | repainted meshes {meshes}"
    )
}

/// The state of the counter.
#[derive(Resource, Debug, Default)]
pub struct FpsCounter {
    /// Shown (F12).
    pub visible: bool,
    screen: Window,
    log: Window,
    /// The camera and the text, while shown.
    entities: Option<(Entity, Entity)>,
    font: Option<Handle<Font>>,
    /// The total race steps at the start of the previous frame.
    steps_before: Option<u64>,
    /// The slow frames since the last log line.
    slow: u32,
    /// The total of repainted track meshes at the start of the previous frame.
    repainted_before: u64,
}

/// Adds the counter to the game's `App`.
pub fn register(app: &mut App) {
    let visible = std::env::var("LM24_FPS").ok().as_deref() == Some("1");
    app.insert_resource(FpsCounter {
        visible,
        ..Default::default()
    })
    .add_systems(First, slow_frames.after(bevy::time::TimeSystems))
    .add_systems(Update, (toggle, measure, show).chain());
}

/// At the start of each frame: `Time` already measures the previous frame, and the parts are its.
fn slow_frames(time: Res<Time>, race: Option<Res<crate::Race>>, mut c: ResMut<FpsCounter>) {
    let dt = time.delta_secs();
    let parts = TIMES.each_ref().map(|t| t.swap(0, Ordering::Relaxed) as f32 / 1000.0);
    let total = race.as_deref().map(|r| r.0.clock.total_steps());
    let steps = match (c.steps_before, total) {
        (Some(a), Some(b)) if b >= a => b - a,
        _ => 0,
    };
    c.steps_before = total;
    let repainted = crate::track_light::REPAINTED_MESHES.load(Ordering::Relaxed);
    let meshes = repainted.saturating_sub(c.repainted_before);
    c.repainted_before = repainted;
    if dt > SLOW_FRAME_LIMIT {
        c.slow += 1;
        if c.slow <= SLOW_PER_LOG {
            println!(
                "{}",
                slow_frame_line(dt * 1000.0, steps, parts, CELLS_IN_VIEW.load(Ordering::Relaxed), meshes)
            );
        }
    }
}

fn toggle(keys: Res<ButtonInput<KeyCode>>, mut c: ResMut<FpsCounter>) {
    if keys.just_pressed(KEY) {
        c.visible = !c.visible;
        println!("fps: counter {}", if c.visible { "shown" } else { "hidden" });
    }
}

fn measure(
    time: Res<Time>,
    race: Option<Res<crate::Race>>,
    mut c: ResMut<FpsCounter>,
    mut texts: Query<&mut Text, With<FpsText>>,
) {
    let dt = time.delta_secs();
    let steps = race.as_deref().map(|r| r.0.clock.total_steps());
    if let Some(m) = c.log.count(dt, steps, LOG_WINDOW) {
        println!(
            "fps: {:.1} FPS | race {} | worst frame {:.1} ms | slow frames {}",
            m.fps,
            m.steps_per_second
                .map_or("none".to_string(), |p| format!("{p:.1} steps/s (30 = real time)")),
            m.worst_ms,
            c.slow
        );
        c.slow = 0;
    }
    if let Some(m) = c.screen.count(dt, steps, SCREEN_WINDOW) {
        for mut t in &mut texts {
            t.0 = text(&m);
        }
    }
}

/// Marks the counter's text.
#[derive(Component)]
pub struct FpsText;

fn show(mut commands: Commands, mut c: ResMut<FpsCounter>, mut fonts: ResMut<Assets<Font>>) {
    match (c.visible, c.entities) {
        (true, None) => {
            if c.font.is_none() {
                c.font = crate::menus::system_font(&mut fonts);
            }
            let camera = commands
                .spawn((
                    Camera2d,
                    bevy::camera::CompositingSpace::Srgb,
                    Camera {
                        order: CAMERA_ORDER,
                        clear_color: ClearColorConfig::None,
                        ..default()
                    },
                    RenderLayers::layer(LAYER),
                ))
                .id();
            let text = commands
                .spawn((
                    Text::new("… FPS"),
                    TextFont {
                        font: FontSource::Handle(c.font.clone().unwrap_or_default()),
                        font_size: FontSize::Px(18.0),
                        ..default()
                    },
                    TextColor(Color::srgb(1.0, 1.0, 0.3)),
                    Node {
                        position_type: PositionType::Absolute,
                        top: Val::Px(4.0),
                        right: Val::Px(8.0),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6)),
                    GlobalZIndex(i32::MAX),
                    UiTargetCamera(camera),
                    FpsText,
                ))
                .id();
            c.entities = Some((camera, text));
        }
        (false, Some((camera, text))) => {
            commands.entity(text).despawn();
            commands.entity(camera).despawn();
            c.entities = None;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window closes when its time is up and gives the frames and steps per second; the next
    /// one starts where this one ended.
    #[test]
    fn the_window_counts_frames_and_steps() {
        let mut w = Window::default();
        let mut total = 0u64;
        let mut end = None;
        // 32 frames of 1/64 s with one step every 2: 64 FPS, 30 Hz (15 steps after the 1st, which
        // was already in the starting total).
        for k in 0..32 {
            if k % 2 == 0 {
                total += 1;
            }
            end = w.count(1.0 / 64.0, Some(total), 0.5).or(end);
        }
        let m = end.expect("the 0.5 s window closed");
        assert_eq!(m.fps, 64.0);
        assert_eq!(m.steps_per_second, Some(30.0));
        assert_eq!(m.worst_ms, 1000.0 / 64.0);
        assert_eq!(text(&m), format!("{:.0} FPS  {:.0} Hz", m.fps, m.steps_per_second.unwrap()));
    }

    /// With no race, or when the race restarts (the total goes down), there are no steps per
    /// second.
    #[test]
    fn no_race_or_new_race_gives_no_hz() {
        let mut w = Window::default();
        assert_eq!(w.count(0.6, None, 0.5).unwrap().steps_per_second, None);
        assert!(w.count(0.2, Some(100), 0.5).is_none());
        assert_eq!(w.count(0.4, Some(3), 0.5).unwrap().steps_per_second, None);
        assert_eq!(text(&Measure { fps: 59.6, steps_per_second: None, worst_ms: 0.0 }), "60 FPS");
    }

    /// The slow frame line gives the rest as the time the parts do not explain (never negative).
    #[test]
    fn the_slow_frame_line_has_the_parts_and_the_rest() {
        assert_eq!(
            slow_frame_line(56.4, 2, [6.0, 0.4, 30.0, 1.5], 812, 640),
            "fps: slow frame 56.4 ms | steps 2 | race 6.0 ms | hud 0.4 ms | rest 50.0 ms (colouring 30.0, visibility 1.5) | cells 812 | repainted meshes 640"
        );
        assert!(slow_frame_line(10.0, 0, [8.0, 3.0, 0.0, 0.0], 0, 0).contains("rest 0.0 ms"));
    }

    /// The stopwatch adds the time it lived to its part.
    #[test]
    fn the_stopwatch_adds_to_its_part() {
        TIMES[Part::Hud as usize].swap(0, Ordering::Relaxed);
        {
            let _s = stopwatch(Part::Hud);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(TIMES[Part::Hud as usize].swap(0, Ordering::Relaxed) >= 2000);
    }

    /// A slow frame is kept as the window's worst; an invalid `dt` counts as 0.
    #[test]
    fn the_worst_frame_is_the_slowest() {
        let mut w = Window::default();
        assert!(w.count(f32::NAN, Some(0), 1.0).is_none());
        assert!(w.count(0.1, Some(1), 1.0).is_none());
        let m = w.count(0.9, Some(30), 1.0).unwrap();
        assert!((m.worst_ms - 900.0).abs() < 0.01);
        assert!((m.fps - 3.0).abs() < 1e-3);
        assert_eq!(m.steps_per_second, Some(30.0));
    }
}
