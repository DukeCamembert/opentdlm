//! The signal flag in the corner of the screen (the tricolour of the start), `FUN_00416b20` +
//! `FUN_00417460`.
//!
//! The drawing hook `FUN_004031c0`, with `0x6ea990 ∈ {0, 10}`, without replay (`0x4bc816`), without
//! intro (`0x4a92c5`) and without the bit `0x40` of the camera car's `+0x1ea0`, calls
//! `FUN_00416b20` (chooses `0x4b03cc` = type and `0x4b03d0` = waves) and draws the cloth: a 9 × 9
//! grid of waving vertices and the pole.

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::mesh::{Indices, PrimitiveTopology};

/// `0x4b03cc` of the tricolour type (`FUN_00417460(0xc4,0,0, 0xff,0xff,0xff, 0,0,0xc4, 2, …)`).
pub const TRICOLOR_KIND: i32 = 7;
/// `0x4b03cc` of the chequered flag at the finish.
pub const CHECKER_KIND: i32 = 6;
/// `0x4a932c` set when it waves (`0xd2` frames).
pub const START_RETENTION: i32 = 0xd2;
/// Until when (`0x6c1a74 ≥ −0x59`) the start still asks for the waving tricolour.
pub const START_END: i32 = -0x59;

/// The position of the cloth in the screen frame (`0x4b03bc/c0/c4`).
const POSITION: [i32; 3] = [2000, 0, 4000];
/// `0x4b03c8`.
const WAVE_SCALE: i32 = 0xdac;

/// The state of the choice (`0x4b03cc`, `0x4b03d0`, `0x4a932c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagChoice {
    /// `−1` = none.
    pub kind: i32,
    pub ripple: bool,
    pub retention: i32,
}

/// `0x1e < +0x5b4 < 0x3d`.
fn from_class_gt(number_5b4: i32) -> bool {
    (0x1f..0x3d).contains(&number_5b4)
}

/// The car in front or behind on the track (`0x4bc658`), without those in the pit lane (`+0x1ea0 &
/// 0x40`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Neighbor {
    /// `+0x512`.
    pub far_512: bool,
    /// `0x4bc718` between both cars.
    pub interval_4bc718: i32,
    /// `+0x4ac`.
    pub c4ac: i32,
    /// `+0x5c` of its node.
    pub node_limit: i32,
    pub number_5b4: i32,
    pub distance_264c: i32,
}

impl Neighbor {
    /// A far car counts as at 1000.
    fn interval(&self) -> i32 {
        if self.far_512 {
            1000
        } else {
            self.interval_4bc718
        }
    }
}

/// What `FUN_00416b20` reads; the car fields are those of the camera car (`0x4bc634`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FlagInput {
    pub pause: bool,
    pub count_6c1a74: i32,
    pub kind_6ea98c: i32,
    pub formation_6c15c4: bool,
    pub go_4bcc30: i32,
    /// The steps left until the event on the track and its node.
    pub event_9fe40c: i32,
    pub event_9fe408: i32,
    /// `0x6c1ab4[1]`.
    pub n_nodes: i32,
    pub laps_4bd96c: i32,
    pub limit_4bdb20: i32,
    pub clock_4bcf64: i32,
    pub lap_2534: i32,
    pub node_540: i32,
    pub c4ac: i32,
    pub number_5b4: i32,
    pub distance_264c: i32,
    /// `None` with a single car and in type 9.
    pub front: Option<Neighbor>,
    pub behind: Option<Neighbor>,
}

impl Default for FlagChoice {
    fn default() -> Self {
        // `FUN_0041e570`: `0x4b03cc = −1`, `0x4b03d0 = 0`.
        Self {
            kind: -1,
            ripple: false,
            retention: 0,
        }
    }
}

impl FlagChoice {
    /// One drawn frame of `FUN_00416b20`.
    pub fn run_step(&mut self, e: &FlagInput) {
        let count = e.count_6c1a74;
        if self.retention != 0 {
            if !e.pause {
                self.retention -= 1;
            }
            return;
        }
        let n = i64::from(e.n_nodes);
        let laps = i64::from(e.laps_4bd96c);
        let moved = i64::from(e.lap_2534) * n + i64::from(e.node_540);
        let (limit, clock) = (e.limit_4bdb20, e.clock_4bcf64);
        let (kind, ripple, retention) = if e.kind_6ea98c == 5 && e.formation_6c15c4 {
            (TRICOLOR_KIND, false, 0)
        } else if e.kind_6ea98c == 5 && e.go_4bcc30 == 0x1e {
            (TRICOLOR_KIND, true, START_RETENTION)
        } else if count >= 1 {
            (TRICOLOR_KIND, false, 0)
        } else if count >= START_END {
            (TRICOLOR_KIND, true, START_RETENTION)
        } else if limit == -1 && (laps + 1) * n <= moved {
            (CHECKER_KIND, true, 0x78)
        } else if limit == -1 && n * laps + ((n * 7) >> 3) < moved {
            (CHECKER_KIND, false, 0)
        } else if limit >= 0 && limit <= clock {
            (CHECKER_KIND, true, 0x78)
        } else if limit >= 0 && limit - 0x1c2 < clock {
            (CHECKER_KIND, false, 0)
        } else {
            (-1, false, 0)
        };
        (self.kind, self.ripple) = (kind, ripple);
        self.retention = retention;
        if kind != -1 || e.kind_6ea98c == 8 {
            return;
        }
        // The yellow one (`0x416e2b..0x416ea9`).
        if let Some(f) = e.front.filter(|f| f.c4ac < f.node_limit >> 3) {
            let d = f.interval();
            if d < 0x15e {
                let near = d < 0x96;
                self.put(1, near, if near { 0x5a } else { 0x1e });
                return;
            }
        }
        // The striped one (`0x416eb1..0x416f1b`).
        if e.event_9fe40c > 0 {
            let mut center = e.event_9fe408 - 8;
            if center < 0 {
                center += e.n_nodes;
            }
            let mut d = e.node_540 - center;
            if d < -(e.n_nodes >> 1) {
                d += e.n_nodes;
            }
            if d > -0x14 && d < 0xc {
                self.put(5, d.abs() < 0xc, 0x3c);
                return;
            }
        }
        // The blue one (`0x416f3a..0x417052`): needs both neighbours.
        if matches!(e.kind_6ea98c, 9..=11) {
            return;
        }
        if let (Some(_), Some(t)) = (e.front, e.behind) {
            let more_fast = e.c4ac < t.c4ac;
            let front = (from_class_gt(e.number_5b4) && !from_class_gt(t.number_5b4))
                || e.distance_264c < t.distance_264c;
            let d = t.interval();
            if front && more_fast && d < 0x32 {
                let near = d < 0x14;
                self.put(2, near, if near { 0x5a } else { 0x1e });
            }
        }
    }

    fn put(&mut self, kind: i32, ripple: bool, retention: i32) {
        *self = Self { kind, ripple, retention };
    }
}

/// The colours and pattern of a type (`FUN_004031c0`, `switch 0x4b03cc`).
pub fn kind_colors(kind: i32) -> Option<([[i32; 3]; 3], i32)> {
    let z = [0, 0, 0];
    Some(match kind {
        0 => ([[0xc4, 0, 0], z, z], 0),
        1 => ([[0xff, 0xff, 0], z, z], 0),
        2 => ([[0, 0x40, 0xc4], z, z], 0),
        3 => ([[0xff, 0xff, 0xff], z, z], 0),
        4 => ([[0x20, 0x20, 0x20], z, z], 0),
        5 => ([[0xc4, 0, 0], [0xff, 0xff, 0], z], 1),
        6 => ([[0xff, 0xff, 0xff], [0x20, 0x20, 0x20], z], 3),
        7 => ([[0xc4, 0, 0], [0xff, 0xff, 0xff], [0, 0, 0xc4]], 2),
        _ => return None,
    })
}

/// `0x4b619a[i & 0xfff]` (Q12).
fn sine(i: i32) -> i32 {
    lm24_data::cos::sin_exact_q12((i & 0xfff) as usize) as i32
}

/// The Q12 matrix row by row (`[m00, m01, m02, m10, …]`).
pub(crate) type M3 = [i32; 9];

pub(crate) fn mul(a: &M3, b: &M3) -> M3 {
    let mut o = [0; 9];
    for l in 0..3 {
        for c in 0..3 {
            o[3 * l + c] = (a[3 * l] * b[c] + a[3 * l + 1] * b[3 + c] + a[3 * l + 2] * b[6 + c]) >> 12;
        }
    }
    o
}

/// `FUN_00452fa0`.
fn rot_y(a: i32) -> M3 {
    let (c, s) = (sine(a + 0x400), sine(a));
    [c, 0, s, 0, 0x1000, 0, -s, 0, c]
}
/// `FUN_00452f40`.
pub(crate) fn rot_x(a: i32) -> M3 {
    let (c, s) = (sine(a + 0x400), sine(a));
    [0x1000, 0, 0, 0, c, s, 0, -s, c]
}
/// `FUN_00453010`.
pub(crate) fn rot_z(a: i32) -> M3 {
    let (c, s) = (sine(a + 0x400), sine(a));
    [c, s, 0, -s, c, 0, 0, 0, 0x1000]
}

/// The matrix of the cloth in frame `f` (`0x6fd860`).
pub fn matrix(ripple: bool, f: i32) -> M3 {
    let i: M3 = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
    if !ripple {
        return mul(&i, &rot_z(0x60));
    }
    let ay = ((sine(f) * 0) >> 12) - 350; // `0x4b03e4 = 0`, `0x4b03d8 = −350`, `<< 0`
    let ax = (sine(f << 6) * 300) >> 12; // `0x4b03e8 = 300`, `<< 6`
    let az = ((sine(f << 7) * 0x170) >> 12) + 200; // `0x4b03e0 = 0x170`, `0x4b03d4 = 200`, `<< 7`
    let m = mul(&i, &rot_y(ay & 0xfff));
    let m = mul(&m, &rot_x(ax & 0xfff));
    mul(&m, &rot_z(az & 0xfff))
}

/// The colour of a cloth vertex (`FUN_00417060`): the stripe of the pattern.
fn strip_color(colors: &[[i32; 3]; 3], pattern: i32, i: i32, j: i32) -> [i32; 3] {
    let k = match pattern {
        1 => (i & 1) as usize,
        2 => {
            if i <= 2 {
                0
            } else if i <= 5 {
                1
            } else {
                2
            }
        }
        3 => ((i + j) & 1) as usize,
        _ => 0,
    };
    colors[k]
}

/// A vertex already on screen (px) with its colour (0..255).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VertexInScreen {
    pub xy: [f32; 2],
    pub color: [u8; 3],
}

/// The 9 × 9 vertices of the cloth and the 2 × 2 of the pole (index `[i][j]`, `i` 0..=10),
/// projected with the focal length.
pub fn vertices(
    kind: i32,
    ripple: bool,
    f: i32,
    focal: f32,
    center: [f32; 2],
) -> Option<Vec<[VertexInScreen; 9]>> {
    let (colors, pattern) = kind_colors(kind)?;
    let m = matrix(ripple, f);
    let mut tri = f & 0xff;
    if tri > 0x7f {
        tri = 0xff - tri;
    }
    let k = (((tri >> 3) + 0x10) * WAVE_SCALE) >> 12;
    let project = |v: [i32; 3]| -> [f32; 2] {
        let x = (((m[0] * v[0] + m[1] * v[1] + m[2] * v[2]) >> 12) + POSITION[0]) as i16;
        let y = (((m[3] * v[0] + m[4] * v[1] + m[5] * v[2]) >> 12) + POSITION[1]) as i16;
        let z = (((m[6] * v[0] + m[7] * v[1] + m[8] * v[2]) >> 12) + POSITION[2]) as i16;
        let z = f32::from(z);
        [
            (f32::from(x) * focal / z + center[0]).clamp(-32768.0, 32767.0),
            (f32::from(y) * focal / z + center[1]).clamp(-32768.0, 32767.0),
        ]
    };
    let mut out = vec![[VertexInScreen { xy: [0.0; 2], color: [0; 3] }; 9]; 11];
    for j in 0..9 {
        for i in 0..9 {
            let amplitude = (8 - i) * k;
            let z = (sine(((i + j) << 8) + ((f & 0xf) << 8)) * amplitude) >> 12;
            let shadow = ((z + amplitude) * 3) >> 2;
            let c = strip_color(&colors, pattern, i, j).map(|v| (v - shadow).max(0) as u8);
            out[i as usize][j as usize] = VertexInScreen {
                xy: project([i * 40 - 0x21c, j * 40 - 0x1b8, z]),
                color: c,
            };
        }
    }
    // The pole (`i` = 9, 10; `j` = 0, 1).
    for (i, x, gray) in [(9usize, -220, 0x80u8), (10, -200, 0x30)] {
        for (j, y) in [(0usize, -440), (1, 160)] {
            out[i][j] = VertexInScreen {
                xy: project([x, y, 0]),
                color: [gray; 3],
            };
        }
    }
    Some(out)
}

/// The quads in the original order (8 × 8 of the cloth, `j` outside, and the pole last).
pub fn quads(v: &[[VertexInScreen; 9]], checker: bool) -> Vec<[VertexInScreen; 4]> {
    let mut q = Vec::with_capacity(65);
    let quad = |i: usize, j: usize| {
        let mut c = [v[i][j], v[i + 1][j], v[i + 1][j + 1], v[i][j + 1]];
        if checker && i < 9 {
            let skip = |k: usize| if k + 2 > 8 { k } else { k + 2 };
            let (i1, j1) = (skip(i), skip(j));
            for (k, (a, b)) in [(i, j), (i1, j), (i1, j1), (i, j1)].into_iter().enumerate() {
                c[k].color = v[a][b].color;
            }
        }
        c
    };
    for j in 0..8 {
        for i in 0..8 {
            q.push(quad(i, j));
        }
    }
    q.push(quad(9, 0));
    q
}

/// The state of the system.
#[derive(Default)]
pub struct SystemState {
    choice: FlagChoice,
    last_frame: Option<i64>,
    last_kind: Option<(i32, bool)>,
    /// The restarts already seen (`BranchesInRace::restarts`).
    seen_restarts: Option<u32>,
}

impl SystemState {
    /// The choice goes back to the start (`0x4b03cc = -1`, `0x4b03d0 = 0`, `0x4a932c = 0`) in a new
    /// race (`FUN_0041e570` `0x420373..`) and on every restart (`Main_Restart` -> `FUN_00420b70` ->
    /// `ArdDisplay_Init` `0x40cf63`), such as the switch from qualifying to the race: the frame count
    /// keeps going, and the chequered flag held from the end of qualifying stayed at the start.
    fn restart_if(&mut self, new_race: bool, restarts: u32) {
        if new_race || self.seen_restarts != Some(restarts) {
            self.choice = FlagChoice::default();
            self.seen_restarts = Some(restarts);
        }
    }
}

#[derive(Component)]
pub struct SignFlagPiece;

/// `RaceFrame` does not run the race drawing (nor the hook `FUN_004031c0`, which calls
/// `FUN_00416b20`) on this frame, so there is no flag:
/// - on the record name screen (`0x4bc81c`): that branch clears to black and only draws the player
///   car and `DrawNameEntry` (`0x40a780`);
/// - in the replay, with `0x6ea990` other than 0/10, or on the result screen (`DAT_006c15dc`):
///   there `RaceFrame` only clears and draws the list (`0x405840` in types 1-5, `0x40c200` in
///   9/10/11).
fn without_race_hook(
    phase: Option<&crate::menus::Phase>,
    frame: Option<&crate::start::FrameState>,
) -> bool {
    phase == Some(&crate::menus::Phase::RecordName)
        || frame.is_some_and(|f| f.sub_replay || !matches!(f.sub_kind, 0 | 10) || f.engine_screen)
}

/// Advances the choice once per drawn frame and draws the flag over the scene.
#[allow(clippy::too_many_arguments)]
pub fn draw_sign_flag(
    mut commands: Commands,
    pieces: Query<Entity, With<SignFlagPiece>>,
    race: Option<Res<crate::Race>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    intro: Option<Res<crate::race_intro::RaceIntro>>,
    branches: Option<Res<crate::branch_binding::BranchesInRace>>,
    frame: Option<Res<crate::start::FrameState>>,
    phase: Option<Res<crate::menus::Phase>>,
    window: Query<&Window>,
    meshes: Option<ResMut<Assets<Mesh>>>,
    materials: Option<ResMut<Assets<ColorMaterial>>>,
    mut state: Local<SystemState>,
) {
    for e in &pieces {
        commands.entity(e).try_despawn();
    }
    let (Some(race), Some(drawing)) = (race, drawing) else {
        return;
    };
    state.restart_if(race.is_added(), branches.as_deref().map_or(0, |r| r.restarts));
    // `FUN_004031c0` does not call `FUN_00416b20` while the intro runs.
    let in_intro = intro.as_deref().is_some_and(|i| i.active)
        || branches.as_deref().is_some_and(|r| r.running_intro());
    let closed = without_race_hook(phase.as_deref(), frame.as_deref());
    if in_intro || closed || race.0.player.laps.progress.meta_flag() {
        return;
    }
    let f = drawing.frame;
    if f < state.last_frame.unwrap_or(i64::MIN) {
        // Restart (`0x6fd860 = 0`): the choice starts again.
        state.choice = FlagChoice::default();
    }
    if state.last_frame != Some(f) {
        state.last_frame = Some(f);
        let pause = frame.as_deref().is_some_and(|e| e.pause);
        state.choice.run_step(&race.0.flag_input(pause));
    }
    let e = state.choice;
    if state.last_kind != Some((e.kind, e.ripple)) {
        state.last_kind = Some((e.kind, e.ripple));
        println!(
            "signal flag: type {} ({}) in frame {f}, countdown {}",
            e.kind,
            if e.ripple { "waving" } else { "still" },
            race.0.player.effective_count()
        );
    }
    let (Some(w), Some(mut meshes), Some(mut materials)) = (window.iter().next(), meshes, materials)
    else {
        return;
    };
    let (lw, lh) = (w.width(), w.height());
    // The original focal length is `0.8 · width` at 4:3; the rewrite keeps the height (Hor+).
    let focal = lh * 512.0 / 480.0;
    let Some(v) = vertices(e.kind, e.ripple, f as i32, focal, [lw / 2.0, lh / 2.0]) else {
        return;
    };
    let quads = quads(&v, e.kind == CHECKER_KIND);
    let mut pos = Vec::with_capacity(quads.len() * 4);
    let mut color = Vec::with_capacity(quads.len() * 4);
    let mut idx = Vec::with_capacity(quads.len() * 6);
    for q in &quads {
        let base = pos.len() as u32;
        for p in q {
            pos.push([p.xy[0] - lw / 2.0, lh / 2.0 - p.xy[1], 0.0]);
            let l = Color::srgb_u8(p.color[0], p.color[1], p.color[2]).to_linear();
            color.push([l.red, l.green, l.blue, 1.0]);
        }
        idx.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, color);
    m.insert_indices(Indices::U32(idx));
    commands.spawn((
        SignFlagPiece,
        Camera2d,
        // The same stack as the race's 3D camera, in gamma (`lm24_render_bevy::raw_color`).
        bevy::camera::CompositingSpace::Srgb,
        Camera {
            order: 50,
            clear_color: ClearColorConfig::None,
            ..default()
        },
    ));
    commands.spawn((
        SignFlagPiece,
        Mesh2d(meshes.add(m)),
        MeshMaterial2d(materials.add(ColorMaterial::default())),
        Transform::default(),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(count: i32, pause: bool) -> FlagInput {
        FlagInput {
            pause,
            count_6c1a74: count,
            n_nodes: 341,
            laps_4bd96c: i32::MAX,
            limit_4bdb20: -1,
            ..Default::default()
        }
    }

    fn choose(e: FlagInput) -> (i32, bool, i32) {
        let mut b = FlagChoice::default();
        b.run_step(&e);
        (b.kind, b.ripple, b.retention)
    }

    /// A restart (`ArdDisplay_Init`) clears the chequered flag held from the end of qualifying.
    #[test]
    fn restart_clears_chequered_flag_held_from_qualifying() {
        let mut state = SystemState::default();
        state.restart_if(true, 0);
        state.choice = FlagChoice { kind: CHECKER_KIND, ripple: true, retention: 0x78 };
        state.restart_if(false, 0);
        assert_eq!(state.choice.kind, CHECKER_KIND, "without a restart it stays");
        state.restart_if(false, 1);
        assert_eq!(state.choice, FlagChoice::default());
        state.choice.kind = CHECKER_KIND;
        state.restart_if(true, 1);
        assert_eq!(state.choice, FlagChoice::default());
    }

    /// The system runs on the name screen and clears the piece left from the last race frame (the
    /// race drawing group does not run in that phase, and the flag stayed on screen in every mode).
    #[test]
    fn on_name_screen_race_piece_is_cleared() {
        use crate::menus::{in_race_name_or_without_it, Phase};
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Phase::RecordName)
            .insert_resource(crate::Race(crate::simulation_binding::tests::race(1)))
            .add_systems(Update, draw_sign_flag.run_if(in_race_name_or_without_it));
        app.world_mut().spawn(SignFlagPiece);
        app.update();
        let n = app
            .world_mut()
            .query_filtered::<Entity, With<SignFlagPiece>>()
            .iter(app.world())
            .count();
        assert_eq!(n, 0);
    }

    /// The record name screen has no race drawing: the flag does not appear (owner report,
    /// 2026-12-19: the chequered flag stayed over the name screen).
    #[test]
    fn name_screen_and_result_screen_have_no_flag() {
        use crate::menus::Phase;
        use crate::start::FrameState;
        let race = FrameState::default();
        assert!(!without_race_hook(Some(&Phase::Race), Some(&race)));
        assert!(without_race_hook(Some(&Phase::RecordName), Some(&race)));
        assert!(without_race_hook(Some(&Phase::RecordName), None));
        let result = FrameState { engine_screen: true, ..race };
        assert!(without_race_hook(Some(&Phase::Race), Some(&result)));
    }

    #[test]
    fn in_24_tricolor_hours_wait_by_meta() {
        let e = FlagInput { kind_6ea98c: 5, limit_4bdb20: 300_000, ..only(-500, false) };
        assert_eq!(choose(FlagInput { formation_6c15c4: true, ..e }), (7, false, 0));
        assert_eq!(choose(FlagInput { go_4bcc30: 0x1e, ..e }), (7, true, 0xd2));
        assert_eq!(choose(e), (-1, false, 0));
        assert_eq!(choose(FlagInput { clock_4bcf64: 299_551, ..e }), (6, false, 0));
        assert_eq!(choose(FlagInput { clock_4bcf64: 300_000, ..e }), (6, true, 0x78));
    }

    #[test]
    fn checker_in_last_eighth_is_after_meta() {
        let e = FlagInput { kind_6ea98c: 2, laps_4bd96c: 3, lap_2534: 3, ..only(-500, false) };
        // `341·7 >> 3 = 298`.
        assert_eq!(choose(FlagInput { node_540: 298, ..e }), (-1, false, 0));
        assert_eq!(choose(FlagInput { node_540: 299, ..e }), (6, false, 0));
        assert_eq!(choose(FlagInput { lap_2534: 4, ..e }), (6, true, 0x78));
    }

    #[test]
    fn yellow_and_neighbor_blue() {
        let slow = Neighbor { interval_4bc718: 100, c4ac: 10, node_limit: 0x2000, ..Default::default() };
        let e = FlagInput { kind_6ea98c: 2, c4ac: 5000, ..only(-500, false) };
        assert_eq!(choose(FlagInput { front: Some(slow), ..e }), (1, true, 0x5a));
        let far = Neighbor { interval_4bc718: 300, ..slow };
        assert_eq!(choose(FlagInput { front: Some(far), ..e }), (1, false, 0x1e));
        assert_eq!(choose(FlagInput { front: Some(Neighbor { far_512: true, ..slow }), ..e }).0, -1);
        let fast = Neighbor { c4ac: 6000, ..slow };
        let behind = Neighbor { interval_4bc718: 10, c4ac: 6000, distance_264c: 9, ..Default::default() };
        let two = FlagInput { front: Some(fast), behind: Some(behind), ..e };
        assert_eq!(choose(two), (2, true, 0x5a));
        let t40 = Neighbor { interval_4bc718: 40, ..behind };
        assert_eq!(choose(FlagInput { behind: Some(t40), ..two }), (2, false, 0x1e));
        assert_eq!(choose(FlagInput { distance_264c: 9, ..two }).0, -1);
        assert_eq!(choose(FlagInput { distance_264c: 9, number_5b4: 40, ..two }).0, 2);
        assert_eq!(choose(FlagInput { kind_6ea98c: 10, ..two }).0, -1);
    }

    #[test]
    fn from_lists_near_event() {
        let e = FlagInput {
            kind_6ea98c: 5,
            limit_4bdb20: 300_000,
            event_9fe40c: 100,
            event_9fe408: 400,
            ..only(-500, false)
        };
        let node = |n| choose(FlagInput { node_540: n, ..e });
        assert_eq!(node(31), (-1, false, 0));
        assert_eq!(node(32), (5, false, 0x3c));
        assert_eq!(node(40), (5, true, 0x3c));
        assert_eq!(node(62), (5, true, 0x3c));
        assert_eq!(node(63), (-1, false, 0));
        assert_eq!(choose(FlagInput { node_540: 51, event_9fe40c: 0, ..e }).0, -1);
    }

    #[test]
    fn each_checker_square_has_one_color() {
        let mut v = vertices(CHECKER_KIND, false, 0, 512.0, [320.0, 240.0]).unwrap();
        for (i, column) in v.iter_mut().enumerate() {
            for (j, p) in column.iter_mut().enumerate() {
                p.color = [((i + j) & 1) as u8; 3];
            }
        }
        let q = quads(&v, true);
        assert!(q[..64].iter().all(|q| q.iter().all(|p| p.color == q[0].color)));
        assert_ne!(q[0][0].color, q[1][0].color);
    }

    #[test]
    fn start_stop_ripples_in_go_and_some_after() {
        let mut e = FlagChoice::default();
        e.run_step(&only(0x5f, false));
        assert_eq!((e.kind, e.ripple), (TRICOLOR_KIND, false));
        e.run_step(&only(1, false));
        assert!(!e.ripple);
        e.run_step(&only(0, false)); // GO
        assert_eq!((e.kind, e.ripple, e.retention), (TRICOLOR_KIND, true, 0xd2));
        for _ in 0..0xd2 {
            e.run_step(&only(-200, false));
            assert!(e.ripple);
        }
        assert_eq!(e.retention, 0);
        e.run_step(&only(-200, false));
        assert_eq!(e.kind, -1);
    }

    #[test]
    fn pause_does_not_spend_retention() {
        let mut e = FlagChoice::default();
        e.run_step(&only(0, false));
        e.run_step(&only(-1, true));
        assert_eq!(e.retention, 0xd2);
    }

    #[test]
    fn tricolor_is_red_white_blue_with_blue_in_pole() {
        let v = vertices(TRICOLOR_KIND, false, 0, 512.0, [320.0, 240.0]).unwrap();
        assert!(v[0][0].color[0] > 0 && v[0][0].color[1] == 0 && v[0][0].color[2] == 0);
        assert!(v[4][0].color.iter().all(|&c| c > 0x80));
        assert!(v[8][0].color[2] > 0 && v[8][0].color[0] == 0);
        assert_eq!(v[8][3].color, [0, 0, 0xc4]);
        assert_eq!(v[9][0].color, [0x80; 3]);
    }

    #[test]
    fn in_640x480_stays_right_half_height() {
        let v = vertices(TRICOLOR_KIND, false, 0, 512.0, [320.0, 240.0]).unwrap();
        let xs: Vec<f32> = quads(&v, false)
            .iter()
            .flat_map(|q| q.map(|p| p.xy[0]))
            .collect();
        let min = xs.iter().cloned().fold(f32::MAX, f32::min);
        let max = xs.iter().cloned().fold(f32::MIN, f32::max);
        assert!(min > 480.0 && max < 580.0, "x {min}..{max}");
        assert!(v[0][0].xy[1] < 240.0);
        assert!(v[9][1].xy[1] > 240.0);
    }

    #[test]
    fn rotations_are_from_original() {
        assert_eq!(rot_z(0), [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000]);
        assert_eq!(rot_y(0x400)[2], 0x1000);
        assert_eq!(rot_x(0x400)[5], 0x1000);
        assert_eq!(rot_z(0x400)[1], 0x1000);
        assert_eq!(matrix(false, 123), mul(&[0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000], &rot_z(0x60)));
        assert_ne!(matrix(true, 0), matrix(true, 8));
    }

    #[test]
    fn sixty_and_quad_five() {
        let v = vertices(TRICOLOR_KIND, true, 37, 512.0, [320.0, 240.0]).unwrap();
        assert_eq!(quads(&v, false).len(), 65);
    }
}
