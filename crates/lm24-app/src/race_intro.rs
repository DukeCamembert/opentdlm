//! The start sequence: the race intro (chequered flag) and the 3-2-1.
//!
//! - `FUN_00423450` (race start) turns the intro on (`0x4a92c5 = 1`), sets the countdown
//!   `0x6c1a74 = 0x5f` and the drawing hook `0x6fd7c0 = FUN_00406f00`. With the intro on,
//!   `RaceFrame` does not simulate.
//! - The flag is a grid of waving squares that fades in over the loading image and fades out over
//!   the scene.
//! - The 3-2-1 comes from the countdown `0x6c1a74`.

use bevy::asset::RenderAssetUsages;
use bevy::render::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

/// The frame in which the flag is no longer drawn (`t > 100`).
pub const FLAG_END: u32 = 100;
/// The end of `RaceLoadTrackAndCars` (`0x423405..0x423441`, `i = 0..=0x31`): 50 images with only
/// the flag moving.
pub const LOADING_FLAG: u32 = 50;
/// That loop does not wait for the game clock: it presents image after image, at 60 per second.
const LOADING_STEP: f32 = 1.0 / 60.0;
/// The rate of the original (one `RaceFrame` frame per 1/30 s).
const STEP: f32 = 1.0 / 30.0;
/// The screen on which the constants were measured (`0x6c9f98 × 0x6c9f94`).
const REF: (f32, f32) = (800.0, 600.0);

/// `0x4b619a[i]` = `4096·sin(2π·i/4096)`; the index comes as `% 4095`.
fn sine(i: i32) -> f32 {
    let mut k = i % 4095;
    if k < 0 {
        k += 4095;
    }
    (std::f32::consts::TAU * k as f32 / 4096.0).sin()
}

/// The global alpha of the flag in frame `t` (`None` = not drawn).
pub fn flag_alpha(t: u32) -> Option<u8> {
    if t < 0x33 {
        Some((t as f32 / 50.0 * 255.0).round().clamp(0.0, 255.0) as u8)
    } else if t > FLAG_END {
        None
    } else {
        Some(((100 - t) as f32 / 50.0 * 255.0).round().clamp(0.0, 255.0) as u8)
    }
}

/// A flag square: the 4 corners (px on a `width × height` screen, y down) and the colour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlagSquare {
    pub corners: [[f32; 2]; 4],
    pub white: bool,
}

/// The 18×18 squares (rows and columns −1..=16) of the flag in frame `t`.
pub fn flag_square(t: u32, width: f32, height: f32) -> Vec<FlagSquare> {
    let (kx, ky) = (width / REF.0, height / REF.1);
    let cw = (REF.0 / 15.0).round();
    let ch = (REF.1 / 15.0).round();
    let t30 = t as i32 * 0x1e;
    let corner = |c: i32, r: i32| -> [f32; 2] {
        let x = c as f32 * cw + sine((r + c) * 0x10 + t30) * 50.0;
        let y = r as f32 * ch + sine((r + c) * 0x40 + t30) * 40.0;
        [x * kx, y * ky]
    };
    let mut v = Vec::with_capacity(18 * 18);
    for r in -1..0x11 {
        for c in -1..0x11 {
            v.push(FlagSquare {
                corners: [corner(c, r), corner(c + 1, r), corner(c + 1, r + 1), corner(c, r + 1)],
                white: (((c >> 1) & 1) + (r >> 1)) & 1 == 0,
            });
        }
    }
    v
}

/// The digit of the 3-2-1 and its alpha for the countdown `c` (`0x6c1a74`), or `None`.
pub fn count_digit(c: i32) -> Option<(u8, u8)> {
    if c <= -0x1f {
        return None;
    }
    let n = c.div_euclid(30) + 1;
    if !(1..4).contains(&n) {
        return None;
    }
    let rest = 30 - c.rem_euclid(30);
    // `FUN_00494d20`: the value truncated and saturated to 0..255.
    let a = 255 - (rest as f32 / 30.0 * 255.0).clamp(0.0, 255.0) as i32;
    Some((n as u8, a.clamp(0, 255) as u8))
}

/// `0x70b510` (literal `0x4a1ff4`).
pub const TEXT_GO: &str = "#GO|PARTEZ|LOS|YA|VIA|LARGADA";

/// The alpha of the «GO» of the 24 Hours (`FUN_00406d20`) with `DAT_004bcc30` at `n`, or `None`.
pub fn go_alpha(n: i32) -> Option<u8> {
    (n > 0).then(|| 255 - ((30 - n) as f32 / 30.0 * 255.0).clamp(0.0, 255.0) as u8)
}

/// The state of the intro of this race (`0x4a92c5` + the flag counter `0x4a9690`).
#[derive(Resource, Debug, Default)]
pub struct RaceIntro {
    pub active: bool,
    pub t: u32,
    accumulated: f32,
    /// The hook draws the flag in this frame (`0 < 0x4b0380 < 100`).
    pub visible_flag: bool,
    /// The restarts already handled (`BranchesInRace::restarts`).
    pub seen_restarts: u32,
}

impl RaceIntro {
    /// The restart armed the opening again: the intro turns on again (`0x4a92c5 = 1`).
    pub fn reconnect_in_restart(&mut self, restarts: u32) -> bool {
        if restarts == self.seen_restarts {
            return false;
        }
        self.seen_restarts = restarts;
        self.active = true;
        self.accumulated = 0.0;
        true
    }

    /// The intro of a new race (off with `LM24_AUTO_START`, for the tools).
    pub fn new() -> Self {
        Self {
            active: std::env::var_os("LM24_AUTO_START").is_none(),
            t: 0,
            accumulated: 0.0,
            visible_flag: true,
            seen_restarts: 0,
        }
    }

    /// The loading flag has reached its end (`t ≥ 50`).
    pub fn finished_loading(&self) -> bool {
        self.t >= LOADING_FLAG
    }
}

/// The hook `0x406f00` only calls the flag with `0 < 0x4b0380 < 100` (`0x40700a..0x40701f`).
pub fn flag_in_counter(counter: i32) -> bool {
    counter > 0 && counter < 100
}

/// The 2D camera of the flag and the mesh.
#[derive(Component)]
struct FlagPiece;

/// Advances the intro: the flag at 30 frames/s; it ends with a key or at the end of the flag, and
/// then releases the grid.
fn advance(
    time: Res<Time>,
    phase: Res<crate::menus::Phase>,
    keys: Res<ButtonInput<KeyCode>>,
    intro: Option<ResMut<RaceIntro>>,
    race: Option<ResMut<crate::Race>>,
    pause: Option<Res<crate::start::FrameState>>,
    branches: Option<Res<crate::branch_binding::BranchesInRace>>,
    loading: Option<Res<crate::loading::LoadingScreen>>,
) {
    let (Some(mut intro), Some(mut race)) = (intro, race) else {
        return;
    };
    if let Some(r) = branches.as_deref() {
        if intro.reconnect_in_restart(r.restarts) {
            println!(
                "intro: restart — the opening {} runs again; flag at t={} ({})",
                r.opening,
                intro.t,
                if flag_alpha(intro.t).is_some() { "visible" } else { "no flag" }
            );
        }
    }
    if *phase != crate::menus::Phase::Race || !intro.active {
        return;
    }
    // The end of the loading: the flag appears over the image (t 0 → 50); the race waits.
    if let Some(c) = loading.as_deref().filter(|c| c.loading()) {
        intro.visible_flag = c.showing_flag();
        if intro.visible_flag {
            intro.accumulated += time.delta_secs();
            while intro.accumulated >= LOADING_STEP {
                intro.accumulated -= LOADING_STEP;
                intro.t = (intro.t + 1).min(LOADING_FLAG);
            }
            if intro.finished_loading() {
                intro.accumulated = 0.0;
            }
        }
        return;
    }
    if pause.as_deref().is_some_and(|e| e.pause) {
        return;
    }
    // With the opening of the original running (menu session), the opening says when the intro ends
    // (`0x4a92c5`).
    if let Some(r) = branches.as_deref().filter(|r| r.opening != 0) {
        intro.visible_flag = r.opening_counter().is_some_and(flag_in_counter);
        intro.accumulated += time.delta_secs();
        while intro.accumulated >= STEP {
            intro.accumulated -= STEP;
            // `0x4a9690` only goes up when the hook calls the flag.
            if intro.visible_flag {
                intro.t += 1;
            }
        }
        if !r.running_intro() {
            intro.active = false;
            // In the 24 Hours the frame already released it, with the blind steps.
            if !race.0.player.released_start {
                race.0.release_start();
            }
            println!(
                "intro: end (opening {}) — flag at t={}; the grid is released, the countdown runs",
                r.opening, intro.t
            );
        }
        return;
    }
    intro.accumulated += time.delta_secs();
    while intro.accumulated >= STEP {
        intro.accumulated -= STEP;
        intro.t += 1;
    }
    let skip = keys.get_just_pressed().next().is_some();
    if skip || intro.t > FLAG_END {
        intro.active = false;
        race.0.release_start();
        println!(
            "intro: end ({}) in frame {} — the grid is released, the countdown runs",
            if skip { "key" } else { "flag" },
            intro.t
        );
    }
}

/// Draws the flag (a 2D camera over the scene, without clearing, only while it is visible).
fn draw_flag(
    mut commands: Commands,
    intro: Option<Res<RaceIntro>>,
    pieces: Query<Entity, With<FlagPiece>>,
    window: Query<&Window>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    for e in &pieces {
        commands.entity(e).despawn();
    }
    let Some(intro) = intro else { return };
    if !intro.active || !intro.visible_flag {
        return;
    }
    let (Some(alpha), Some(w)) = (flag_alpha(intro.t), window.iter().next()) else {
        return;
    };
    let (lw, lh) = (w.width(), w.height());
    let quads = flag_square(intro.t, lw, lh);
    let mut pos = Vec::with_capacity(quads.len() * 4);
    let mut color = Vec::with_capacity(quads.len() * 4);
    let mut idx = Vec::with_capacity(quads.len() * 6);
    for q in &quads {
        let base = pos.len() as u32;
        let c = if q.white { 1.0 } else { 0.0 };
        for [x, y] in q.corners {
            pos.push([x - lw / 2.0, lh / 2.0 - y, 0.0]);
            color.push([c, c, c, 1.0]);
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
    m.insert_indices(Indices::U32(idx));
    commands.spawn((
        FlagPiece,
        Camera2d,
        // The same stack as the race's 3D camera, in gamma (`lm24_render_bevy::raw_color`).
        bevy::camera::CompositingSpace::Srgb,
        Camera {
            // Over the loading image (order 1000): the flag starts on top of it.
            order: 1100,
            clear_color: ClearColorConfig::None,
            ..default()
        },
    ));
    commands.spawn((
        FlagPiece,
        Mesh2d(meshes.add(m)),
        MeshMaterial2d(materials.add(ColorMaterial {
            color: Color::srgba(1.0, 1.0, 1.0, alpha as f32 / 255.0),
            alpha_mode: bevy::sprite_render::AlphaMode2d::Blend,
            ..default()
        })),
        Transform::default(),
    ));
}

/// Registers the intro (called in `main`).
pub fn log(app: &mut App) {
    app.add_systems(Update, (advance, draw_flag).chain());
}

#[cfg(test)]
mod tests_restart {
    use super::*;

    #[test]
    fn restart_reconnects_intro_without_flag() {
        let mut i = RaceIntro::new();
        i.active = false;
        i.t = 109;
        assert!(!i.reconnect_in_restart(0), "no new restart, nothing");
        assert!(i.reconnect_in_restart(1));
        assert!(i.active);
        assert_eq!(i.t, 109);
        assert_eq!(flag_alpha(i.t), None);
        assert!(!i.reconnect_in_restart(1), "the same restart only counts once");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_alpha_goes_up_until_50_and_goes_down_until_100() {
        assert_eq!(flag_alpha(0), Some(0));
        assert_eq!(flag_alpha(25), Some(128));
        assert_eq!(flag_alpha(50), Some(255));
        assert_eq!(flag_alpha(75), Some(128));
        assert_eq!(flag_alpha(100), Some(0));
        assert_eq!(flag_alpha(101), None);
    }

    #[test]
    fn flag_has_18x18_square_in_checker_2() {
        let q = flag_square(0, 800.0, 600.0);
        assert_eq!(q.len(), 18 * 18);
        assert_eq!(q[0].white, (1 + (-1)) & 1 == 0);
        assert_ne!(q[1].white, q[3].white);
        assert_eq!(q[1].white, q[2].white, "the chequers alternate 2 by 2");
        let c00 = q[18 + 1].corners[0];
        assert!(c00[0].abs() < 1e-3);
    }

    #[test]
    fn the_3_2_1_follows_count() {
        assert_eq!(count_digit(0x5f), None, "held grid: n = 4");
        assert_eq!(count_digit(0x59).map(|a| a.0), Some(3));
        assert_eq!(count_digit(60).map(|a| a.0), Some(3));
        assert_eq!(count_digit(59).map(|a| a.0), Some(2));
        assert_eq!(count_digit(0).map(|a| a.0), Some(1));
        assert_eq!(count_digit(-1), None, "the zero: only the sound");
        assert_eq!(count_digit(-31), None);
        assert_eq!(count_digit(89).map(|a| a.1), Some(247));
        assert_eq!(count_digit(60).map(|a| a.1), Some(0));
    }

    #[test]
    fn flag_appears_in_loading_and_only_fades_in_intro() {
        let mut previous = 0;
        for t in 0..=LOADING_FLAG {
            let a = flag_alpha(t).unwrap();
            assert!(a >= previous, "while loading it goes up");
            previous = a;
        }
        assert_eq!(flag_alpha(LOADING_FLAG), Some(255));
        let mut t = LOADING_FLAG;
        let mut some_in_counter = None;
        for counter in (1..=59).rev() {
            if flag_in_counter(counter) {
                if flag_alpha(t).is_none() && some_in_counter.is_none() {
                    some_in_counter = Some(counter);
                }
                let a = flag_alpha(t).unwrap_or(0);
                assert!(a <= previous, "in the intro it only goes down");
                previous = a;
                t += 1;
            }
        }
        assert!(matches!(some_in_counter, Some(8 | 9)), "{some_in_counter:?}");
    }
}
