//! **The rain trail on the ground** (the ring `0xa13740`): on a wet track each wheel leaves on the
//! ground a grey quad, added to the image, that lasts 5 draws.
//!
//! Read from the original:
//! - `FUN_00482150` (in `FUN_0047a3f0`, right after the tyre marks `FUN_00482ed0`) picks the wheels
//!   and calls `Physics_AddSpray` (`0x481e40`), which adds a segment to the ring;
//! - `FUN_00414380` (`[0x6fd7d0]`, in `RaceRender` after the tyre marks and only with
//!   `0x706268 ≠ 0`) draws it and spends the life;
//! - `FUN_00420b70` (the restart) sets the life of the 256 entries to 0 (`0x420e7f..0x420ebb`); it
//!   does not reset the index `0xa1ab28` nor the wheel state.
//!
//! Positions are in **u** (the car's `pos >> 6`), as in the tyre marks.

use lm24_data::car_contacts::normalize_q12;

use crate::tire_marks::MarkInput;

/// How many entries fit in the ring (`0x100`).
pub const DROPS: usize = 0x100;
/// The life of a new entry (`0x481ebd`: `+0x1c = 5`).
pub const LIFE: i32 = 5;
/// How many cars fit in the per-car tables (`0xa18c68`, 4 B per car, up to `0xa18d28`).
pub const CARS: usize = 48;
/// `|car+0x262c| < 0xb`: the wheel leaves no trail.
pub const MIN_SPEED: i32 = 0xb;
/// `|car+0x38| > 0x32`: the car enters `FUN_00482150`.
pub const MIN_VEL_38: i32 = 0x32;
/// The maximum distance to the camera, per axis, of the 1st corner (`< 0x8000` u).
pub const RANGE: i32 = 0x8000;

/// Per wheel `w` (the order of `FUN_00482150`): the ground slot (`car+0x2790/2788/2778/2780`) and
/// the wheel block (`car+0x2770/2774/276c/2768`), in the indices of [`MarkInput`].
const WHEELS: [(usize, usize); 4] = [(3, 2), (2, 3), (0, 1), (1, 0)];

/// One entry of the ring (`0x54` bytes in the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Drop {
    /// `+0x00`: textured (`DAT_00a1ab30`, `car+0x2704 ∉ {0, 1}`).
    pub texture: bool,
    /// `+0x04..0x0c`: the wheel's previous point.
    pub start: [i32; 3],
    /// `+0x10..0x18`: the wheel's current point.
    pub end: [i32; 3],
    /// `+0x1c`: draws left (0 = free).
    pub life: i32,
    /// `+0x20/+0x2c/+0x38/+0x44`: the edges `e0` (start −), `e1` (start +), `e2` (end −),
    /// `e3` (end +). Drawn in the order `e0, e1, e3, e2`.
    pub edges: [[i32; 3]; 4],
    /// `+0x53`: `trunc(clamp(|+0x262c| − 1000, 0, 8000) / 8000 · 255)`. The drawing does not read it.
    pub strength: u8,
}

impl Drop {
    /// The 4 vertices in drawing order (`e0, e1, e3, e2`).
    pub fn vertices(&self) -> [[i32; 3]; 4] {
        let b = &self.edges;
        [b[0], b[1], b[3], b[2]]
    }
}

/// The state of one wheel of a car of the table (`i` = the index in `DAT_004bd410`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WheelState {
    /// `0xa18c68[i·4 + w]`: there is a previous point.
    pub active: bool,
    /// `0xa19628[i·4 + w]`: segments in a row (with `≥ 1` the next one continues the end edges).
    pub in_a_row: i32,
    /// `0xa18d28 + i·0x30 + w·0xc`: the previous point.
    pub last: [i32; 3],
    /// `0xa19928 + …`: the end − edge of the last segment (`e2`).
    pub edge_minus: [i32; 3],
    /// `0xa1a228 + …`: the end + edge of the last segment (`e3`).
    pub edge_plus: [i32; 3],
}

/// The wheel state of every car. In the original these are program globals: nothing resets them,
/// neither the restart nor a new race.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrailWheels(pub Vec<[WheelState; 4]>);

impl Default for TrailWheels {
    fn default() -> Self {
        Self(vec![[WheelState::default(); 4]; CARS])
    }
}

/// The wheel state that carries over from one race to the next (globals `0xa18c68..0xa1a52b`).
pub static WHEELS_BETWEEN_RACES: std::sync::Mutex<Option<TrailWheels>> =
    std::sync::Mutex::new(None);

/// Runs `f` with the program's wheel state.
pub fn with_program_wheels<R>(f: impl FnOnce(&mut TrailWheels) -> R) -> R {
    let mut g = WHEELS_BETWEEN_RACES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(g.get_or_insert_with(TrailWheels::default))
}

/// What `FUN_00482150` reads from a car of the table.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrailInput {
    /// The car's index in the table `DAT_004bd410`.
    pub index: usize,
    /// It is the camera's car (`DAT_004bc634`): it also enters on even frames.
    pub from_camera: bool,
    /// `car+0x38`.
    pub vel_38: i32,
    /// `car+0x262c`.
    pub vel_262c: i32,
    /// The rest, as in the tyre marks (matrix, position, blocks, radius, half width, ground,
    /// texture).
    pub car: MarkInput,
}

/// An entry to draw in this frame: the 4 vertices (u), the alpha and whether it is textured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DropToDraw {
    pub vertices: [[i32; 3]; 4],
    pub alpha: u8,
    pub texture: bool,
}

/// The ring, its index and what is drawn in this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct RainTrail {
    pub drops: Vec<Drop>,
    /// `DAT_00a1ab28`.
    pub index: usize,
    /// What the last `FUN_00414380` drew (empty without rain).
    pub to_draw: Vec<DropToDraw>,
}

impl Default for RainTrail {
    fn default() -> Self {
        Self {
            drops: vec![Drop::default(); DROPS],
            index: 0,
            to_draw: Vec::new(),
        }
    }
}

/// `X2C_TRUNCC(x, 0, 0xff)`: truncates and saturates to `0..=255`.
fn sat8(x: f32) -> u8 {
    (x as i64).clamp(0, 255) as u8
}

/// The level factor (`0x41439d`): `min(1, (1 − level / 2^24) / 0.15)`.
pub fn level_factor(level_6c1ab0: i32) -> f32 {
    ((1.0 - level_6c1ab0 as f32 / 16_777_216.0) / 0.15).min(1.0)
}

/// The alpha of an entry (`0x4143f5`): `trunc(life / 5 · 64 · factor)`.
pub fn alpha(life: i32, factor: f32) -> u8 {
    sat8(life as f32 / 5.0 * 64.0 * factor)
}

impl RainTrail {
    /// `FUN_00420b70`: the life of the 256 entries to 0.
    pub fn erase(&mut self) {
        for g in &mut self.drops {
            g.life = 0;
        }
        self.to_draw.clear();
    }

    /// One `FUN_00482150` with `DAT_004bc828` = `c828`, in table order. `regions` returns the
    /// region bits at `(x, z)` (bits 0 without the table `DAT_006fb784`). Returns, per car that
    /// entered, the `car+0x21c4` it writes (`(bits & 0xc000) != 0`).
    pub fn generate(
        &mut self,
        cars: &[TrailInput],
        c828: i32,
        wheels: &mut TrailWheels,
        regions: impl Fn([i32; 3]) -> u32,
    ) -> Vec<(usize, bool)> {
        let mut written = Vec::new();
        for e in cars {
            if !(c828 & 1 != 0 || e.from_camera) || e.vel_38.wrapping_abs() <= MIN_VEL_38 {
                continue;
            }
            let Some(states) = wheels.0.get_mut(e.index) else {
                continue;
            };
            let bits = regions(e.car.pos.map(|v| v >> 6));
            let outside = crate::simulation_step::outside_track(bits);
            written.push((e.index, outside));
            if outside {
                for st in states.iter_mut() {
                    st.in_a_row = 0;
                    st.active = false;
                }
                continue;
            }
            let vel = e.vel_262c.wrapping_abs();
            let texture = e.car.texture;
            for (w, st) in states.iter_mut().enumerate() {
                let (si, bi) = WHEELS[w];
                if vel < MIN_SPEED || !e.car.ground[si] {
                    st.in_a_row = 0;
                    st.active = false;
                    continue;
                }
                let b = e.car.blocks[bi];
                let wv = [b[0], b[1] - e.car.radius[bi], b[2]];
                let m = e.car.orient.map(i32::from);
                let p = [0, 1, 2].map(|r| {
                    ((m[r * 3] * wv[0] + m[r * 3 + 1] * wv[1] + m[r * 3 + 2] * wv[2]) >> 12)
                        + (e.car.pos[r] >> 6)
                });
                if st.active {
                    self.add(st, p, vel, e.car.width_half[bi], texture);
                    st.in_a_row += 1;
                } else {
                    st.in_a_row = 0;
                }
                st.active = true;
                st.last = p;
            }
        }
        written
    }

    /// `Physics_AddSpray` (`0x481e40`): the segment `st.last → p` in the ring.
    fn add(&mut self, st: &mut WheelState, p: [i32; 3], vel: i32, half: i32, texture: bool) {
        let a = st.last;
        let d = normalize_q12([p[0] - a[0], p[1] - a[1], p[2] - a[2]]);
        // `0x481f4c`: `(−dz·0x1000) >> 12` and `(dx << 12) >> 12`.
        let nx = d[2].wrapping_mul(-0x1000) >> 12;
        let nz = (d[0] << 12) >> 12;
        let ox = half.wrapping_mul(nx) >> 12;
        let oz = half.wrapping_mul(nz) >> 12;
        let (e0, e1) = if st.in_a_row < 1 {
            ([a[0] - ox, a[1], a[2] - oz], [a[0] + ox, a[1], a[2] + oz])
        } else {
            (st.edge_minus, st.edge_plus)
        };
        let e2 = [p[0] - ox, p[1], p[2] - oz];
        let e3 = [p[0] + ox, p[1], p[2] + oz];
        st.edge_minus = e2;
        st.edge_plus = e3;
        let f = (vel - 1000).clamp(0, 8000);
        self.drops[self.index] = Drop {
            texture,
            start: a,
            end: p,
            life: LIFE,
            edges: [e0, e1, e2, e3],
            strength: sat8(f as f32 / 8000.0 * 255.0),
        };
        self.index = (self.index + 1) % DROPS;
    }

    /// `FUN_00414380`, only with rain (`0x706268 ≠ 0`): builds [`Self::to_draw`] with the live
    /// entries near the camera (`|e0 − camera| < 0x8000` u on each axis), kills those with alpha 0
    /// and, outside the pause (`DAT_00706255`), takes 1 from the life of the others, near or far.
    /// Without rain it does not run: nothing is drawn and the life stays.
    pub fn draw(&mut self, rain: bool, level_6c1ab0: i32, camera_u: [i32; 3], pause: bool) {
        self.to_draw.clear();
        if !rain {
            return;
        }
        let factor = level_factor(level_6c1ab0);
        for g in &mut self.drops {
            if g.life <= 0 {
                continue;
            }
            let a = alpha(g.life, factor);
            if a == 0 {
                g.life = 0;
                continue;
            }
            if (0..3).all(|i| g.edges[0][i].wrapping_sub(camera_u[i]).wrapping_abs() < RANGE) {
                self.to_draw.push(DropToDraw {
                    vertices: g.vertices(),
                    alpha: a,
                    texture: g.texture,
                });
            }
            if !pause {
                g.life -= 1;
            }
        }
    }
}

/// The inputs of every car of the table `DAT_004bd410`, in its order, without those with `+0x512`
/// (`FUN_00482150` does not look at `+0x511`).
pub fn race_inputs(c: &crate::race::Race, camera_car: usize) -> Vec<TrailInput> {
    use crate::tire_marks::{opponent_input, player_input};
    let mut v = Vec::new();
    for i in 0..c.n_in_table().min(CARS) {
        let Some(n) = c.table_car(i) else {
            continue;
        };
        let (car, vel_262c, input) = if n == 0 {
            let j = &c.player;
            (&j.car, j.previous_step_car_262c(), player_input(j, c.marks.width_half))
        } else {
            let Some(a) = c.ai.get(n - 1) else {
                continue;
            };
            let Some(e) = opponent_input(a, &c.player, c.marks.width_half) else {
                continue;
            };
            let v262c = a.body.as_ref().map_or(0, |k| k.c_262c);
            (&a.car, v262c, e)
        };
        if car.far {
            continue;
        }
        v.push(TrailInput {
            index: i,
            from_camera: n == camera_car,
            vel_38: car.vel[2],
            vel_262c,
            car: input,
        });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENT: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    fn input(index: usize) -> TrailInput {
        TrailInput {
            index,
            from_camera: false,
            vel_38: 100,
            vel_262c: 5000,
            car: MarkInput {
                wheels_ran: true,
                forces: [0; 4],
                torque: 0,
                ground: [true; 4],
                materials: [2; 4],
                orient: IDENT,
                pos: [0; 3],
                blocks: [[136, 0, 300], [-137, 0, 300], [120, 0, -300], [-122, 0, -300]],
                radius: [55; 4],
                width_half: [20; 4],
                texture: false,
            },
        }
    }

    fn live(r: &RainTrail) -> usize {
        r.drops.iter().filter(|g| g.life > 0).count()
    }

    /// Odd frames (or the camera's car); the 1st point is only kept, the 2nd adds 4.
    #[test]
    fn the_first_point_is_kept_and_the_second_adds() {
        let mut r = RainTrail::default();
        let mut wheels = TrailWheels::default();
        let mut e = input(0);
        r.generate(&[e], 1, &mut wheels, |_| 0);
        assert_eq!(live(&r), 0);
        assert!(wheels.0[0].iter().all(|s| s.active && s.in_a_row == 0));
        e.car.pos[2] += 64 * 100;
        r.generate(&[e], 2, &mut wheels, |_| 0); // even, not the camera's
        assert_eq!(live(&r), 0);
        r.generate(&[e], 3, &mut wheels, |_| 0);
        assert_eq!(live(&r), 4);
        assert!(wheels.0[0].iter().all(|s| s.in_a_row == 1));
        // Wheel 0 is block 2 (`car+0x2770`): the bottom of the wheel, y − radius.
        assert_eq!(wheels.0[0][0].last, [120, -55, -300 + 100]);
        // The camera's car enters on even frames.
        e.from_camera = true;
        e.car.pos[2] += 64 * 100;
        r.generate(&[e], 4, &mut wheels, |_| 0);
        assert_eq!(live(&r), 8);
    }

    /// The edges at ± half width and the continuation from the previous end edges.
    #[test]
    fn the_edges_and_the_continuation() {
        let mut r = RainTrail::default();
        let mut wheels = TrailWheels::default();
        let mut e = input(0);
        r.generate(&[e], 1, &mut wheels, |_| 0);
        e.car.pos[2] += 64 * 100;
        r.generate(&[e], 3, &mut wheels, |_| 0);
        let g = r.drops[1]; // wheel 1 (block 3: [-122, 0, -300])
        assert_eq!(g.life, LIFE);
        // d = +z ⇒ (nx, nz) = (−0x1000, 0) ⇒ o = (−20, 0).
        assert_eq!(g.edges[0], [-122 + 20, -55, -300]);
        assert_eq!(g.edges[1], [-122 - 20, -55, -300]);
        assert_eq!(g.edges[2], [-122 + 20, -55, -200]);
        assert_eq!(g.edges[3], [-122 - 20, -55, -200]);
        assert_eq!(g.strength, sat8(4000.0 / 8000.0 * 255.0));
        e.car.pos[2] += 64 * 100;
        r.generate(&[e], 5, &mut wheels, |_| 0);
        assert_eq!(r.drops[5].edges[0], g.edges[2]);
        assert_eq!(r.drops[5].edges[1], g.edges[3]);
    }

    /// Slow, off the ground, in regions 14/15 or with `|+0x38| ≤ 0x32`: no trail.
    #[test]
    fn no_speed_no_ground_or_outside_no_trail() {
        let mut slow = input(0);
        slow.vel_262c = -10;
        let mut no_ground = input(0);
        no_ground.car.ground = [false; 4];
        for e in [slow, no_ground] {
            let mut r = RainTrail::default();
            let mut wheels = TrailWheels::default();
            for f in [1, 3, 5] {
                assert_eq!(r.generate(&[e], f, &mut wheels, |_| 0), vec![(0, false)]);
            }
            assert_eq!(live(&r), 0);
            assert!(wheels.0[0].iter().all(|s| !s.active));
        }
        let mut r = RainTrail::default();
        let mut wheels = TrailWheels::default();
        let e = input(2);
        for f in [1, 3] {
            assert_eq!(r.generate(&[e], f, &mut wheels, |_| 0x4000), vec![(2, true)]);
        }
        assert_eq!(live(&r), 0);
        let mut stopped = input(0);
        stopped.vel_38 = -0x32;
        assert!(r.generate(&[stopped], 1, &mut wheels, |_| 0).is_empty());
    }

    /// The alpha by life and level; without rain it neither draws nor ages; paused it does not age.
    #[test]
    fn the_alpha_and_the_life() {
        assert_eq!(level_factor(0), 1.0);
        assert_eq!(alpha(5, 1.0), 64);
        assert_eq!(alpha(4, 1.0), 51);
        assert_eq!(alpha(5, level_factor(0x100_0000)), 0);
        let mut r = RainTrail::default();
        r.drops[0].life = LIFE;
        r.draw(false, 0, [0; 3], false);
        assert!(r.to_draw.is_empty());
        assert_eq!(r.drops[0].life, LIFE);
        r.draw(true, 0, [0; 3], true);
        assert_eq!(r.to_draw.len(), 1);
        assert_eq!(r.to_draw[0].alpha, 64);
        assert_eq!(r.drops[0].life, LIFE);
        r.draw(true, 0, [0; 3], false);
        assert_eq!(r.drops[0].life, LIFE - 1);
        // Far from the camera it is not drawn, but the life goes down.
        r.draw(true, 0, [RANGE, 0, 0], false);
        assert!(r.to_draw.is_empty());
        assert_eq!(r.drops[0].life, LIFE - 2);
        // Level at the top: alpha 0 kills.
        r.draw(true, 0x100_0000, [0; 3], false);
        assert_eq!(r.drops[0].life, 0);
    }
}
