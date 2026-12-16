//! The original chase camera with its lag (`FUN_0040f360`, `ViewCarCamera`). Everything in `u` (the
//! car's `pos >> 6`) and angles of 4096 per turn, as in the original.
//!
//! Per tick (30 Hz):
//! 1. the eye heading (`0x4a8088`) follows the rear of the car (`0x800 + nose angle`), moving
//!    `error >> 2` per tick;
//! 2. the eye pitch follows the base pitch plus the slope of the track, moving `error >> 3`;
//! 3. the eye is placed at that heading and pitch, at the camera radius from the car;
//! 4. the view turns towards the point 240 u above the car, at most [`0x78`] per tick.

use lm24_data::colour_map::sine_q12;

/// `0x4bc644`: the base pitch of the eye (142/4096 of a turn = 12.5°).
#[cfg(test)]
pub const BASE_PITCH: i32 = 142;
/// `0x4bc63c`: the view looks 240 u above the car.
pub const TARGET_HEIGHT: i32 = 240;
/// `0x4b02e8`: the damping of the eye pitch (`error >> 3`).
pub const PITCH_DAMPING: u32 = 3;
/// `0x4b02f0`: the damping of the eye heading (`error >> (0 + 2)`).
pub const HEADING_DAMPING: u32 = 2;
/// The most the view turns per tick (`0x40f8xx`: `±0x78`).
pub const VIEW_LIMIT: i32 = 0x78;

const LAP: i32 = 0x1000;

fn cos_q12(a: i32) -> i32 {
    sine_q12(a + 0x400)
}

/// An angle in `−0x800..=0x800` (the original's `& 0xfff` and `− 0x1000` above `0x800`).
fn wrap(d: i32) -> i32 {
    let d = d & (LAP - 1);
    if d > 0x800 {
        d - LAP
    } else {
        d
    }
}

/// `atan2(a, b)` in 4096 per turn.
fn atan2_u(a: f64, b: f64) -> i32 {
    (a.atan2(b) * f64::from(LAP) / std::f64::consts::TAU).round() as i32
}

/// `FUN_004532b0(a, b)` on a normalised vector: `(0xc00 − atan2(a, b)) & 0xfff`.
pub fn angle_4532b0(a: i32, b: i32) -> i32 {
    (0xc00 - atan2_u(f64::from(a), f64::from(b))) & (LAP - 1)
}

/// `FUN_00453240(t)`: the angle whose tangent is `t/4096`, with the sign of `t`.
pub fn atan_453240(t: i32) -> i32 {
    atan2_u(f64::from(t), 4096.0)
}

/// The original's division `x / y + (x % y >> 31)` (rounds down when the remainder is negative).
fn original_div(x: i64, y: i64) -> i64 {
    if y == 0 {
        return 0;
    }
    let q = x / y;
    if x % y < 0 {
        q - 1
    } else {
        q
    }
}

/// The track around the car's node (`0x6c1ab4`, `+0x540`), in `u`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrackSlope {
    /// The car's node: only `x` and `z`, for the heading.
    pub current: [i32; 3],
    pub next: [i32; 3],
    /// The `y` of the previous node.
    pub y_previous: i32,
    /// `L[next] + L[current]` (o `+0x44`).
    pub length: i32,
}

impl TrackSlope {
    /// From the node `node_540` with the car at `car` (`u`). If the previous node belongs to the
    /// pit lane (`+0x4d`) and the car does not, the next one is used.
    pub fn from_node(p: &lm24_engine::track::NodeTrack, node_540: i32, car: [i32; 3]) -> Option<Self> {
        let n = p.nodes.len();
        let i = usize::try_from(node_540).ok().filter(|&i| i < n)?;
        let ant = if i < 1 { n } else { i } - 1;
        let seg = if i + 1 >= n { 0 } else { i + 1 };
        let center = |node: usize| p.nodes[node].center.map(|v| v >> 6);
        // `(+0x12 >> 1) + (+0x1e >> 1)`: the `i16` offsets from the centre.
        let deviation = |node: usize| -> [i32; 3] {
            let c = center(node);
            std::array::from_fn(|k| {
                let d = |q: usize| i32::from(((p.nodes[node].odd_edges[q][k] >> 6) - c[k]) as i16) >> 1;
                d(0) + d(1)
            })
        };
        let in_lane = p.nodes[ant].pit_lane != 0 && {
            let (a, b, from, db) = (center(ant), center(i), deviation(ant), deviation(i));
            let sum = |f: &dyn Fn(usize) -> i32| (0..3).map(|k| ((f(k) >> 1) - car[k]).abs()).sum::<i32>();
            sum(&|k| a[k] + b[k] + from[k] + db[k]) < sum(&|k| a[k] + b[k])
        };
        let point = |node: usize| {
            let (c, d) = (center(node), if in_lane { deviation(node) } else { [0; 3] });
            [c[0] + d[0], c[1] + d[1], c[2] + d[2]]
        };
        Some(Self {
            current: point(i),
            next: point(seg),
            y_previous: point(ant)[1],
            length: p.lengths_44[seg] + p.lengths_44[i],
        })
    }

    /// `iVar30 = (y_next − y_previous)·0x1000 / length` (Q12).
    pub fn q12(&self) -> i32 {
        let dy = i64::from(self.next[1]) - i64::from(self.y_previous);
        original_div(dy * 0x1000, i64::from(self.length.max(1))) as i32
    }

    /// The track heading: `0x1400 − F(car node − next node)`, on the plane, with `FUN_0042a660`.
    fn heading_to_front(&self) -> i32 {
        let d = lm24_data::car_contacts::normalize_q12([
            self.current[0] - self.next[0],
            0,
            self.current[2] - self.next[2],
        ]);
        (0x1400 - angle_4532b0(d[0], d[2])) & (LAP - 1)
    }
}

/// What the camera reads from the car and the track in one tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChaseInput {
    /// The car position in `u` (`car+0x18/1c/20 >> 6`).
    pub car: [i32; 3],
    /// The nose on the plane (`car+0xd0`, `car+0xdc`), Q12.
    pub nose: [i32; 2],
    /// The camera radius: `0x4bc638 − body+0xd4`; looking back, `0x4bc638 + body+0xd6`.
    pub base_radius: i32,
    /// The base pitch (`0x4bc644`).
    pub base_pitch: i32,
    /// `car+0x262c` (the signed longitudinal speed).
    pub speed: i32,
    /// `None` without nodes (the original uses slope 0).
    pub slope: Option<TrackSlope>,
    /// Look back (`car+0x2650`).
    pub behind: bool,
    /// `DAT_004bc818`: the zoom after the finish line (0 before it).
    pub zoom: i32,
}

/// What the zoom `DAT_004bc818` adds to the radius and to the target height (`0x40f37f..0x40f3d0`):
/// `n·0x16` and `n·8`.
fn zoom_extra(n: i32) -> (i32, i32) {
    if n < 1 {
        (0, 0)
    } else if n < 0x32 {
        (n * 0x16, n * 8)
    } else {
        (0x44c, 400)
    }
}

/// The four angles that the original keeps between ticks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ChaseState {
    /// `0x4a8088`
    pub eye_heading: i32,
    /// `0x4a8084`
    pub eye_pitch: i32,
    /// `0x4a8090`
    pub view_pitch: i32,
    /// `0x4a8094`
    pub view_heading: i32,
}

/// The result of a tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChaseOutput {
    /// The eye in `u`.
    pub eye: [i32; 3],
    /// The view direction (unit, game axes).
    pub direction: [f32; 3],
    /// The camera block (`0x6fd428`): row 0 = right, 1 = up, 2 = −front (Q12).
    pub axes: [i16; 9],
}

/// The target of the eye heading: behind the nose (`0x1400 − F(nose)`, `0x4bc648 = 0`).
fn eye_target_heading(nose: [i32; 2]) -> i32 {
    let (x, z) = (f64::from(nose[0]), f64::from(nose[1]));
    let n = (x * x + z * z).sqrt();
    if n < 1e-9 {
        return 0;
    }
    let a = (x / n * 4096.0).round() as i32;
    let b = (z / n * 4096.0).round() as i32;
    (0x1400 - angle_4532b0(a, b)) & (LAP - 1)
}

fn eye_target_pitch(e: &ChaseInput, eye_heading: i32) -> i32 {
    // `iVar30 = 0` without nodes or with the zoom.
    let Some(d) = e.slope.filter(|_| e.zoom < 1) else {
        return e.base_pitch;
    };
    let rel = eye_heading - d.heading_to_front() + if e.behind { 0x800 } else { 0 };
    let c = cos_q12(rel);
    e.base_pitch + ((atan_453240(d.q12()) * c) >> 12)
}

/// One approach step of the original: `error = current − target`; with `|error| ≤ 1` it settles on
/// the target.
fn approach(current: i32, target: i32, threshold: i32, k: u32) -> i32 {
    let error = wrap(current - target);
    if error.abs() <= 1 {
        return target;
    }
    if -threshold < error && error <= 0 {
        current + 2
    } else if (0..threshold).contains(&error) {
        current - 2
    } else {
        current - (error >> k)
    }
}

/// The mirrored pitch when looking back: `2·0x4bc644 − p` (`0x40f4e0` and `0x40fa9x`).
fn mirror(e: &ChaseInput, p: i32) -> i32 {
    if e.behind {
        (2 * e.base_pitch - p) & (LAP - 1)
    } else {
        p
    }
}

impl ChaseState {
    /// The settled state for this input (no lag): what a cut (`0x4ad83d`) gives.
    pub fn settled(e: &ChaseInput) -> Self {
        let heading = eye_target_heading(e.nose);
        let pitch = eye_target_pitch(e, heading) & (LAP - 1);
        let mut s = ChaseState {
            eye_heading: heading,
            eye_pitch: mirror(e, pitch),
            view_pitch: 0,
            view_heading: 0,
        };
        let eye = s.eye(e);
        let (rv, pv) = view_targets(e, eye);
        s.view_heading = rv;
        s.view_pitch = pv;
        s
    }

    fn eye(&self, e: &ChaseInput) -> [i32; 3] {
        let v = e.speed.wrapping_mul(3);
        let radius = e.base_radius + zoom_extra(e.zoom).0 + (v >> 9).abs();
        // `0x40faf3`: with the zoom the eye is placed at the heading `0x4a8088 + n·0x20`.
        let heading = if e.zoom > 0 {
            e.zoom.wrapping_mul(0x20).wrapping_add(self.eye_heading) & (LAP - 1)
        } else {
            self.eye_heading
        };
        let (sr, cr) = (sine_q12(heading), cos_q12(heading));
        let p = mirror(e, self.eye_pitch);
        let (sp, mut cp) = (sine_q12(p), cos_q12(p));
        if e.behind {
            cp = -cp;
        }
        // `0x447bc0`: V = V·S >> 12, first with S = cos(pitch), then with S = radius.
        let h = |t: i32| (((t * cp) >> 12) * radius) >> 12;
        [
            e.car[0] + h(sr),
            e.car[1] + ((sp * radius) >> 12),
            e.car[2] + h(cr),
        ]
    }

    /// One tick of `FUN_0040f360`. `restored` = `0x4ad83d` (a cut: no lag in the eye heading nor in
    /// the view).
    pub fn run_step(&mut self, e: &ChaseInput, restored: bool) -> ChaseOutput {
        // 1. Eye heading.
        let target = eye_target_heading(e.nose);
        self.eye_heading = if restored {
            target
        } else {
            approach(self.eye_heading, target, 2, HEADING_DAMPING)
        } & (LAP - 1);
        // 2. Eye pitch (the original ignores `restored` here).
        let target = eye_target_pitch(e, self.eye_heading);
        let p = approach(
            mirror(e, self.eye_pitch),
            target,
            1 << (PITCH_DAMPING + 1),
            PITCH_DAMPING,
        ) & (LAP - 1);
        self.eye_pitch = mirror(e, p);
        // 3. Eye.
        let eye = self.eye(e);
        // 4. View.
        let (rv, pv) = view_targets(e, eye);
        if restored {
            self.view_pitch = pv;
            self.view_heading = rv;
        } else {
            self.view_pitch = pv.clamp(
                self.view_pitch - VIEW_LIMIT,
                self.view_pitch + VIEW_LIMIT,
            );
            let d = wrap(rv - self.view_heading).clamp(-VIEW_LIMIT, VIEW_LIMIT);
            self.view_heading = (self.view_heading + d) & (LAP - 1);
        }
        self.output(eye)
    }

    /// The output for the current state, without advancing.
    pub fn output_without_advance(&self, e: &ChaseInput) -> ChaseOutput {
        self.output(self.eye(e))
    }

    fn output(&self, eye: [i32; 3]) -> ChaseOutput {
        let tau = std::f64::consts::TAU;
        // `F(dz, dx) = heading` ⇒ `atan2(dz, dx) = 0xc00 − heading`.
        let b = f64::from(0xc00 - self.view_heading) * tau / 4096.0;
        // Positive view pitch = looking down.
        let el = -f64::from(self.view_pitch) * tau / 4096.0;
        let f = [b.cos() * el.cos(), el.sin(), b.sin() * el.cos()];
        ChaseOutput {
            eye,
            direction: f.map(|v| v as f32),
            axes: direction_axes(f),
        }
    }
}

/// The heading and pitch the view wants (`0x40f9xx`): the car, `0x4bc63c` (240) above.
fn view_targets(e: &ChaseInput, eye: [i32; 3]) -> (i32, i32) {
    let car = e.car;
    let height = TARGET_HEIGHT + zoom_extra(e.zoom).1;
    let dx = f64::from(car[0] - eye[0]);
    let dz = f64::from(car[2] - eye[2]);
    let h = (dx * dx + dz * dz).sqrt().max(1.0);
    let a = (dx / h * 4096.0).round() as i32;
    let b = (dz / h * 4096.0).round() as i32;
    let heading = angle_4532b0(b, a);
    let t = original_div(
        (i64::from(car[1] - eye[1]) + i64::from(height)) * 0x1000,
        (h as i64).max(1),
    );
    (heading, -atan_453240(t as i32))
}

/// The camera block from the direction: row 2 = −front, row 0 = up × row 2, row 1 = row 2 × row 0.
fn direction_axes(f: [f64; 3]) -> [i16; 9] {
    let r2 = [-f[0], -f[1], -f[2]];
    let mut r0 = [r2[2], 0.0, -r2[0]];
    let n = (r0[0] * r0[0] + r0[2] * r0[2]).sqrt().max(1e-9);
    r0 = [r0[0] / n, 0.0, r0[2] / n];
    let r1 = [
        r2[1] * r0[2] - r2[2] * r0[1],
        r2[2] * r0[0] - r2[0] * r0[2],
        r2[0] * r0[1] - r2[1] * r0[0],
    ];
    let q = |v: f64| (v * 4096.0).round() as i16;
    [
        q(r0[0]),
        q(r0[1]),
        q(r0[2]),
        q(r1[0]),
        q(r1[1]),
        q(r1[2]),
        q(r2[0]),
        q(r2[1]),
        q(r2[2]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ce_input() -> ChaseInput {
        ChaseInput {
            car: [-163447, 992, -102324],
            nose: [2982, -2804],
            base_radius: 948,
            base_pitch: BASE_PITCH,
            speed: 26621,
            slope: None,
            behind: false,
            zoom: 0,
        }
    }

    #[test]
    fn meta_zoom_moves_away_and_goes_up_until_to_cap() {
        assert_eq!(zoom_extra(0), (0, 0));
        assert_eq!(zoom_extra(1), (0x16, 8));
        assert_eq!(zoom_extra(49), (49 * 0x16, 392));
        assert_eq!(zoom_extra(50), (0x44c, 400));
        assert_eq!(zoom_extra(500), (0x44c, 400));
    }

    #[test]
    fn with_car_zoom_eye_wheel_lap() {
        let mut e = ce_input();
        e.speed = 0;
        let s = ChaseState::settled(&e);
        let d = |o: [i32; 3]| {
            let r: [f64; 3] = std::array::from_fn(|i| f64::from(o[i] - e.car[i]));
            (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt()
        };
        let near = d(s.eye(&e));
        e.zoom = 0x40;
        let far = s.eye(&e);
        assert!((d(far) - near - f64::from(0x44c)).abs() < 3.0, "{} {}", d(far), near);
        let n = [f64::from(e.nose[0]), f64::from(e.nose[1])];
        let front = (f64::from(far[0] - e.car[0]) * n[0] + f64::from(far[2] - e.car[2]) * n[1])
            / (n[0].hypot(n[1]) * d(far));
        assert!(front > 0.9, "{front}");
        let mut s2 = s;
        s2.run_step(&e, false);
        assert_eq!(s2.eye_heading, s.eye_heading, "the stored 0x4a8088 does not rotate");
        e.slope = Some(TrackSlope { current: [0; 3], y_previous: 0, next: [0, 500, 1000], length: 1000 });
        assert_eq!(eye_target_pitch(&e, s.eye_heading), e.base_pitch);
    }

    #[test]
    fn eye_and_view_match_with_measured_moment_in_original() {
        let e = ce_input();
        let s = ChaseState {
            eye_heading: 3567,
            eye_pitch: 173,
            view_pitch: 30,
            view_heading: 3566,
        };
        let o = s.output_without_advance(&e);
        let expected = [-164220, 1281, -101592];
        for i in 0..3 {
            assert!((o.eye[i] - expected[i]).abs() <= 3, "{:?} vs {expected:?}", o.eye);
        }
        let ce: [i16; 9] = [2815, 0, 2976, 136, 4091, -130, -2973, 188, 2811];
        for i in 0..9 {
            assert!((o.axes[i] - ce[i]).abs() <= 12, "{:?} vs {ce:?}", o.axes);
        }
        let (rv, pv) = view_targets(&e, expected);
        assert!((rv - 3566).abs() <= 1, "heading {rv}");
        assert!((pv - 30).abs() <= 1, "pitch {pv}");
        assert!((eye_target_heading(e.nose) - 3567).abs() <= 3);
    }

    #[test]
    fn car_center_stays_74_per_screen_hundred_in_measured_moment() {
        let e = ce_input();
        let s = ChaseState {
            eye_heading: 3567,
            eye_pitch: 173,
            view_pitch: 30,
            view_heading: 3566,
        };
        let o = s.output_without_advance(&e);
        let r: [f64; 3] = std::array::from_fn(|i| f64::from(e.car[i] - o.eye[i]));
        let row = |k: usize| -> f64 {
            (0..3).map(|i| f64::from(o.axes[k * 3 + i]) * r[i]).sum::<f64>() / 4096.0
        };
        let y = 300.0 - 640.0 * row(1) / -row(2);
        assert!((y / 600.0 - 0.738).abs() < 0.01, "{}", y / 600.0);
    }

    #[test]
    fn in_a_curve_eye_comes_behind_with_one_error_quarter_per_tick() {
        let mut e = ce_input();
        let mut s = ChaseState::settled(&e);
        let before = s.eye_heading;
        e.nose = [-e.nose[1], e.nose[0]];
        let target = eye_target_heading(e.nose);
        let error0 = wrap(before - target);
        s.run_step(&e, false);
        let error1 = wrap(s.eye_heading - target);
        assert_eq!(error1, error0 - (error0 >> 2));
        let mut n = 1;
        while wrap(s.eye_heading - target).abs() > 3 {
            s.run_step(&e, false);
            n += 1;
            assert!(n < 60, "did not settle");
        }
        assert!(n > 10, "settled too fast: {n}");
        let mut s = ChaseState::settled(&ce_input());
        let v0 = s.view_heading;
        e.car[0] += 3000;
        s.run_step(&e, false);
        assert!(wrap(s.view_heading - v0).abs() <= VIEW_LIMIT);
        let mut s = ChaseState::settled(&ce_input());
        s.run_step(&e, true);
        assert_eq!(s.eye_heading, target);
    }

    #[test]
    fn speed_moves_away_eye_and_slope_lowers_pitch_go_up() {
        let mut e = ce_input();
        e.speed = 0;
        let s = ChaseState::settled(&e);
        let o0 = s.output_without_advance(&e).eye;
        e.speed = 30_000;
        let o1 = s.output_without_advance(&e).eye;
        let d = |o: [i32; 3]| {
            let r: [f64; 3] = std::array::from_fn(|i| f64::from(o[i] - e.car[i]));
            (r[0] * r[0] + r[1] * r[1] + r[2] * r[2]).sqrt()
        };
        assert!((d(o0) - 948.0).abs() < 4.0, "{}", d(o0));
        assert!((d(o1) - (948.0 + 175.0)).abs() < 4.0, "{}", d(o1));
        e.speed = 0;
        let n = [f64::from(e.nose[0]), f64::from(e.nose[1])];
        let p = |k: f64, y: i32| {
            [
                e.car[0] + (n[0] / 4096.0 * k) as i32,
                y,
                e.car[2] + (n[1] / 4096.0 * k) as i32,
            ]
        };
        e.slope = Some(TrackSlope {
            current: p(0.0, e.car[1]),
            y_previous: e.car[1] - 100,
            next: p(1000.0, e.car[1] + 100),
            length: 2000,
        });
        let s = ChaseState::settled(&e);
        let expected = BASE_PITCH - atan_453240(200 * 4096 / 2000);
        assert!((s.eye_pitch - expected).abs() <= 1, "{}", s.eye_pitch);
        assert!(s.eye_pitch < BASE_PITCH);
    }

    #[test]
    fn look_to_behind_eye_stays_front_nose() {
        let mut e = ce_input();
        e.speed = 0;
        e.behind = true;
        e.base_radius = 630 + 439;
        let s = ChaseState::settled(&e);
        let o = s.output_without_advance(&e);
        let d: [f64; 3] = std::array::from_fn(|i| f64::from(o.eye[i] - e.car[i]));
        let n = [f64::from(e.nose[0]), f64::from(e.nose[1])];
        let nn = (n[0] * n[0] + n[1] * n[1]).sqrt();
        let horizontal = (d[0] * d[0] + d[2] * d[2]).sqrt();
        let ahead = (d[0] * n[0] + d[2] * n[1]) / nn;
        let radius = 1069.0;
        let base = f64::from(BASE_PITCH) * std::f64::consts::TAU / 4096.0;
        assert!(ahead > 0.99 * horizontal, "the eye is not in front: {d:?}");
        assert!((horizontal - radius * base.cos()).abs() < 4.0, "{horizontal}");
        assert!((d[1] - radius * base.sin()).abs() < 4.0, "{}", d[1]);
        assert_eq!(s.eye_pitch, BASE_PITCH);
        let front = (f64::from(o.direction[0]) * n[0] + f64::from(o.direction[2]) * n[1]) / nn;
        assert!(front < -0.95, "the view does not look back: {:?}", o.direction);
        e.behind = false;
        let o = s.output_without_advance(&e);
        let d: [f64; 3] = std::array::from_fn(|i| f64::from(o.eye[i] - e.car[i]));
        assert!((d[0] * n[0] + d[2] * n[1]) / nn < 0.0);
    }

    #[test]
    fn look_to_behind_slope_and_of_front_mirrored() {
        let mut e = ce_input();
        let n = [f64::from(e.nose[0]), f64::from(e.nose[1])];
        let p = |k: f64, y: i32| {
            [
                e.car[0] + (n[0] / 4096.0 * k) as i32,
                y,
                e.car[2] + (n[1] / 4096.0 * k) as i32,
            ]
        };
        e.slope = Some(TrackSlope {
            current: p(0.0, e.car[1]),
            y_previous: e.car[1] - 100,
            next: p(1000.0, e.car[1] + 100),
            length: 2000,
        });
        let front = ChaseState::settled(&e);
        e.behind = true;
        let behind = ChaseState::settled(&e);
        assert_eq!(front.eye_pitch, behind.eye_pitch);
        let mut s = front;
        s.run_step(&e, true);
        assert_eq!(s.eye_pitch, front.eye_pitch);
        assert!(mirror(&e, s.eye_pitch) > BASE_PITCH);
    }

    #[test]
    fn original_angles() {
        assert_eq!(angle_4532b0(0, 4096), 0xc00);
        assert_eq!(angle_4532b0(4096, 0), 0x800);
        assert_eq!(angle_4532b0(0, -4096), 0x400);
        assert_eq!(angle_4532b0(-4096, 0), 0);
        assert_eq!(atan_453240(4096), 0x200);
        assert_eq!(atan_453240(-4096), -0x200);
        assert_eq!(original_div(-7, 2), -4);
    }

    #[test]
    fn in_pits_slope_lane_and_from_lane() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let trk = lm24_core::game_dir::data_dir(&root).join("track02").join("track02.trk");
        let trk = lm24_data::trk::TrkFile::open(trk).expect("o .trk");
        let t = lm24_data::trk_nodes::Table::from_trk(&trk).expect("the table");
        let p = lm24_engine::track::NodeTrack::from_table(
            &t,
            lm24_engine::track::Alignment { translation: [0.0; 2], height: 0.0, rms: 0.0, maximum: 0.0 },
        );
        let n = p.nodes.len();
        let mut in_lane = 0;
        for i in 0..n {
            let u = |q: [i32; 3]| q.map(|v| v >> 6);
            let (node, seg) = (&p.nodes[i], &p.nodes[(i + 1) % n]);
            let d = TrackSlope::from_node(&p, i as i32, u(node.center)).unwrap();
            if p.nodes[(i + n - 1) % n].pit_lane == 0 {
                assert_eq!((d.current, d.next), (u(node.center), u(seg.center)), "no {i}");
            }
            assert!(d.length > 0 && d.q12().abs() < 0x1000, "no {i}: {d:?}");
            let [a, b] = node.odd_edges.map(u);
            let middle: [i32; 3] = std::array::from_fn(|k| (a[k] + b[k]) >> 1);
            let v = TrackSlope::from_node(&p, i as i32, middle).unwrap();
            if v.current != u(node.center) {
                assert!(p.nodes[(i + n - 1) % n].pit_lane != 0, "no {i}");
                assert!((0..3).all(|k| (v.current[k] - middle[k]).abs() <= 1), "no {i}: {v:?} {middle:?}");
                in_lane += 1;
            }
        }
        println!("{in_lane} nodes with the camera in the pit lane, out of {n}");
        assert!(in_lane > 20);
        assert_eq!(TrackSlope::from_node(&p, n as i32, [0; 3]), None);
    }
}
