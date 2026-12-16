//! The tyre marks on the ground (`FUN_00482ed0` generates, `FUN_004829b0` adds a segment,
//! `FUN_00413c10` draws).
//!
//! - A ring of [`MARKS`] segments (`0x9fe740`, index `0xa1ab34`), each one a quad on the ground
//!   with
//!   the *Skid* colour of the material, an alpha from the wheel force and a life of [`LIFE`] frames
//!   (the alpha falls with it).
//! - 4 marks per car.

use lm24_data::car_contacts::normalize_q12;

/// How many segments fit in the ring (`0x400`).
pub const MARKS: usize = 0x400;
/// The life of a new segment (`0x708` drawn frames).
pub const LIFE: i32 = 0x708;
/// The divisor of the life in the alpha (`0x49a730` = 1800.0).
pub const ALPHA_LIFE: f32 = 1800.0;
/// The threshold of the force (and of the torque `+0x2190`): `< 0x11` leaves no mark.
pub const THRESHOLD: i32 = 0x11;
/// The maximum distance to the camera, per axis, for drawing (`0x4000` u).
pub const RANGE: i32 = 0x4000;
/// The record of table `0x6f43d0` with the mark texture (`0x6f5438 = 0x6f43d0 + 0x69·0x28`).
pub const TEXTURE_RECORD: usize = 0x69;

/// A segment of the ring (`0x54` bytes in the original).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mark {
    /// `+0x1c`: frames left (0 = free).
    pub life: i32,
    /// `+0x20/+0x2c/+0x38/+0x44`: the edges `e0` (start −), `e1` (start +), `e2` (end −), `e3` (end
    /// +), in u.
    pub edges: [[i32; 3]; 4],
    /// `+0x50..52`: o RGB *Skid* do material.
    pub color: [u8; 3],
    /// `+0x53`: the alpha at birth.
    pub alpha: u8,
    /// `+0x00`: textured (record [`TEXTURE_RECORD`]).
    pub texture: bool,
}

impl Mark {
    /// The alpha of this frame: `sat8(trunc(alpha · life / 1800))` (`FUN_00413c10`).
    pub fn current_alpha(&self) -> u8 {
        sat8(f32::from(self.alpha) * (self.life as f32 / ALPHA_LIFE))
    }

    /// The 4 vertices in drawing order (`e0, e1, e3, e2`).
    pub fn vertices(&self) -> [[i32; 3]; 4] {
        let b = &self.edges;
        [b[0], b[1], b[3], b[2]]
    }

    /// Near the camera (`|e0 − camera| ≤ 0x4000` on each axis)?
    pub fn near_of(&self, camera: [i32; 3]) -> bool {
        (0..3).all(|i| (self.edges[0][i] - camera[i]).abs() <= RANGE)
    }
}

/// `FUN_00494d20`: truncates and saturates to `0..=255`.
fn sat8(x: f32) -> u8 {
    let t = x as i64;
    t.clamp(0, 255) as u8
}

/// The state of a mark of a car (`car+0x1eec+k`, `+0x1f80+k`, `+0x1ef0/1f20/1f50 + k·0xc`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MarkState {
    /// `+0x1eec+k`: there was a point in the previous generation frame.
    pub active: bool,
    /// `+0x1f80+k`: the last segment was added (the next one continues its edges).
    pub continue_: bool,
    /// `+0x1ef0+k·0xc`: the last point.
    pub last: [i32; 3],
    /// `+0x1f50+k·0xc`: the end − edge of the last segment (`e2`).
    pub edge_minus: [i32; 3],
    /// `+0x1f20+k·0xc`: the end + edge of the last segment (`e3`).
    pub edge_more: [i32; 3],
}

/// What `FUN_00482ed0` reads from a car.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MarkInput {
    /// `car+0x511`: the wheel model ran.
    pub wheels_ran: bool,
    /// `car+0x2574..80`: the force of each wheel.
    pub forces: [i32; 4],
    /// `car+0x2190`: the gear torque (marks 0/1 also turn on with it).
    pub torque: i32,
    /// `car+0x2778/2780/2788/2790` not null: each wheel has a ground object.
    pub ground: [bool; 4],
    /// `car+0x2624..27`: the material under each wheel (`i8`; `-1` without one).
    pub materials: [i32; 4],
    /// `car+0xa4..b4`: the matrix (rows, Q12).
    pub orient: [i16; 9],
    /// `car+0x18..20`: the position (Q6).
    pub pos: [i32; 3],
    /// `+0x20/+0x24/+0x28` of the 4 wheel blocks (`car+0x2768..2774`), in u.
    pub blocks: [[i32; 3]; 4],
    /// `block+0x134` (the radius subtracted from `y`).
    pub radius: [i32; 4],
    /// `(block+0x138 − block+0x136) >> 1` (half the tyre width).
    pub width_half: [i32; 4],
    /// `car+0x2704` is neither 0 nor 1 (textured mark).
    pub texture: bool,
}

/// The *Skid* of a material: on and the colour (`+0x30` and `+0x2c..2e` of record `0x4bcf6c`).
pub type SkidTable = [Option<[u8; 3]>; 12];

/// The ring and the frame counter.
#[derive(Debug, Clone, PartialEq)]
pub struct TireMarks {
    pub marks: Vec<Mark>,
    /// `DAT_00a1ab34`.
    pub index: usize,
    /// The `DAT_004bc828` of the last generation (that of the race,
    /// [`crate::race::Race::collision_step`]).
    pub frame: u32,
    /// The *Skid* per material of the track.
    pub skid: SkidTable,
    /// The state of the player's 4 marks.
    pub player: [MarkState; 4],
    /// The state of the 4 marks of each opponent (`ai[k]`).
    pub opponents: Vec<[MarkState; 4]>,
    /// `(block+0x138 − block+0x136) >> 1` per slot (FL, FR, RL, RR) of the player's car.
    pub width_half: [i32; 4],
}

impl Default for TireMarks {
    fn default() -> Self {
        Self {
            marks: vec![Mark::default(); MARKS],
            index: 0,
            frame: 0,
            skid: [None; 12],
            player: [MarkState::default(); 4],
            opponents: Vec::new(),
            width_half: [0; 4],
        }
    }
}

/// Half the tyre width per slot (FL, FR, RL, RR): `(i16)(0x138 − 0x136) >> 1`.
pub fn car_width_half(car: &lm24_engine::car::Car) -> [i32; 4] {
    use lm24_engine::car::{Axis, Side};
    let order = [
        (Side::Left, Axis::Front),
        (Side::Right, Axis::Front),
        (Side::Left, Axis::Behind),
        (Side::Right, Axis::Behind),
    ];
    order.map(|(l, e)| {
        car.wheel(l, e).map_or(0, |r| {
            i32::from(r.wheel_138.wrapping_sub(r.wheel_136)) >> 1
        })
    })
}

/// The input of the player's car (`RaceState`).
pub fn player_input(
    e: &crate::simulation::RaceState,
    width_half: [i32; 4],
) -> MarkInput {
    let mut materials = [-1i32; 4];
    if let Some(p) = e.pose.as_ref() {
        for (i, r) in p.wheels.iter().enumerate() {
            if r.found {
                materials[i] = i32::from(r.material_code as i8);
            }
        }
    }
    let ca = &e.cache_probes;
    let ground = [ca[1].node != 0, ca[0].node != 0, ca[3].node != 0, ca[2].node != 0];
    let (blocks, radius) = blocks_and_radius(e.wheel_blocks(), e.wheel_geometry.as_ref(), &e.wheels);
    MarkInput {
        wheels_ran: e.flag_511(),
        forces: e.wheel_forces,
        torque: e.engine.wheelspin,
        ground,
        materials,
        orient: e.car.orient,
        pos: e.car.pos,
        blocks,
        radius,
        width_half,
        // `car+0x2704` = the type of the tyres fitted (`FUN_00482ed0` `0x482f2b`): 2/3 → textured.
        texture: !matches!(e.tire_kind(), 0 | 1),
    }
}

/// The `+0x20/24/28` and `+0x134` of the 4 wheel blocks: the live ones of the body.
fn blocks_and_radius(
    live: Option<[[i32; 3]; 4]>,
    geometry: Option<&crate::simulation_step::WheelGeometry>,
    wheels: &[[i32; 3]],
) -> ([[i32; 3]; 4], [i32; 4]) {
    match (live, geometry) {
        (Some(v), Some(g)) => (v, g.wheel_134.map(i32::from)),
        _ => (
            std::array::from_fn(|i| wheels.get(i).copied().unwrap_or_default()),
            [0; 4],
        ),
    }
}

/// Whose car is an entry of [`TireMarks::generate_cars`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    Player,
    /// The opponent `ai[k]`.
    Opponent(usize),
}

/// The input of an opponent, from its body (`CarUpdateBodyAi`); `None` without a body.
pub fn opponent_input(
    c: &crate::race::CarAi,
    j: &crate::simulation::RaceState,
    player_width_half: [i32; 4],
) -> Option<MarkInput> {
    let k = c.body.as_ref()?;
    let ca = &c.cache_probes;
    let ground = [ca[1].node != 0, ca[0].node != 0, ca[3].node != 0, ca[2].node != 0];
    let pieces = c.pieces.as_deref();
    let geometry = match pieces {
        Some(p) => p.geometry.as_ref(),
        None => j.wheel_geometry.as_ref(),
    };
    let (blocks, radius) = blocks_and_radius(Some(c.wheel_blocks), geometry, &c.wheels);
    let width_half = pieces.map_or(player_width_half, |p| car_width_half(&p.car));
    Some(MarkInput {
        wheels_ran: k.c_511 != 0,
        forces: k.c_2574_a_2580,
        torque: k.c_2190,
        ground,
        materials: k.c_2624_a_2627.map(|m| i32::from(m as i8)),
        orient: c.car.orient,
        pos: c.car.pos,
        blocks,
        radius,
        width_half,
        texture: !matches!(k.tires[0][7], 0 | 1),
    })
}

/// The inputs of all cars of table `DAT_004bd410`, in its order, without those with `+0x512`.
pub fn race_inputs(c: &crate::race::Race) -> Vec<(Owner, MarkInput)> {
    let mut v = Vec::new();
    for i in 0..c.n_in_table() {
        match c.table_car(i) {
            Some(0) => {
                if !c.player.car.far {
                    v.push((Owner::Player, player_input(&c.player, c.marks.width_half)));
                }
            }
            Some(n) => {
                let Some(a) = c.ai.get(n - 1) else {
                    continue;
                };
                if a.car.far {
                    continue;
                }
                if let Some(e) = opponent_input(a, &c.player, c.marks.width_half) {
                    v.push((Owner::Opponent(n - 1), e));
                }
            }
            None => {}
        }
    }
    v
}

/// `(force, material, ground, block, also with the torque)` of each mark `k`.
const MAP: [(usize, usize, usize, usize, bool); 4] = [
    (2, 2, 3, 2, true),
    (3, 3, 2, 3, true),
    (2, 0, 3, 0, false),
    (1, 1, 0, 1, false),
];

/// The materials whose alpha starts at 100 (`1, 8, 11, 6`).
fn light_material(m: i32) -> bool {
    matches!(m, 1 | 8 | 11 | 6)
}

impl TireMarks {
    /// The *Skid* of each material from the `.ls` (`SETMATERIAL`): `on != 0` → the colour.
    pub fn with_ls_skid(ls: &lm24_data::ls::LevelScript) -> SkidTable {
        let mut t: SkidTable = [None; 12];
        if let Ok(ms) = ls.materials() {
            for m in ms {
                let Some(kind) = lm24_data::ls_actions::material_kind(&m.name) else {
                    continue;
                };
                if m.skid.on != 0 {
                    if let Some(c) = t.get_mut(usize::from(kind)) {
                        let b = |v: i32| v.clamp(0, 255) as u8;
                        *c = Some([b(m.skid.r), b(m.skid.g), b(m.skid.b)]);
                    }
                }
            }
        }
        t
    }

    /// `FUN_00420b70`: clears all marks (start of the race).
    pub fn erase(&mut self) {
        for m in &mut self.marks {
            m.life = 0;
        }
        self.player = [MarkState::default(); 4];
        self.opponents.clear();
    }

    /// One frame of `FUN_0047a3f0` with the player's car only, with the counter going up by 1.
    #[cfg(test)]
    pub fn generate(&mut self, e: &MarkInput) {
        let c828 = self.frame.wrapping_add(1) as i32;
        self.generate_cars(&[(Owner::Player, *e)], c828);
    }

    /// One frame of `FUN_0047a3f0` → `FUN_00482ed0` with `DAT_004bc828` = `c828`: it only generates
    /// when it is odd.
    pub fn generate_cars(&mut self, cars: &[(Owner, MarkInput)], c828: i32) {
        self.frame = c828 as u32;
        if c828 & 1 == 0 {
            return;
        }
        for (owner, e) in cars {
            if !e.wheels_ran {
                continue;
            }
            let mut states = match *owner {
                Owner::Player => self.player,
                Owner::Opponent(k) => {
                    if self.opponents.len() <= k {
                        self.opponents.resize(k + 1, [MarkState::default(); 4]);
                    }
                    self.opponents[k]
                }
            };
            for (k, est) in states.iter_mut().enumerate() {
                self.one_mark(k, est, e);
            }
            match *owner {
                Owner::Player => self.player = states,
                Owner::Opponent(k) => self.opponents[k] = states,
            }
        }
    }

    fn one_mark(&mut self, k: usize, est: &mut MarkState, e: &MarkInput) {
        let (fi, mi, si, bi, with_torque) = MAP[k];
        let f = e.forces[fi].wrapping_abs();
        let material = e.materials[mi];
        let skid = usize::try_from(material)
            .ok()
            .and_then(|m| self.skid.get(m).copied().flatten());
        let weak = if with_torque {
            f < THRESHOLD && e.torque < THRESHOLD
        } else {
            f < THRESHOLD
        };
        let Some(color) = skid.filter(|_| !weak && e.ground[si]) else {
            est.active = false;
            est.continue_ = false;
            return;
        };
        let b = e.blocks[bi];
        let w = [b[0], b[1] - e.radius[bi], b[2]];
        let m = e.orient.map(i32::from);
        let p = [0, 1, 2].map(|r| {
            ((m[r * 3] * w[0] + m[r * 3 + 1] * w[1] + m[r * 3 + 2] * w[2]) >> 12) + (e.pos[r] >> 6)
        });
        if est.active {
            self.segment(est, p, f, e.width_half[bi], material, color, e.texture);
            est.continue_ = true;
        } else {
            est.continue_ = false;
        }
        est.last = p;
        est.active = true;
    }

    /// `FUN_004829b0`: adds the segment `last point → b` to the ring.
    #[allow(clippy::too_many_arguments)]
    fn segment(
        &mut self,
        est: &mut MarkState,
        b: [i32; 3],
        force: i32,
        half: i32,
        material: i32,
        color: [u8; 3],
        texture: bool,
    ) {
        let a = est.last;
        let d = normalize_q12([b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
        let ox = (-d[2]).wrapping_mul(half) >> 12;
        let oz = d[0].wrapping_mul(half) >> 12;
        let (mut e0, mut e1) = if est.continue_ {
            (est.edge_minus, est.edge_more)
        } else {
            ([a[0] - ox, a[1], a[2] - oz], [a[0] + ox, a[1], a[2] + oz])
        };
        let e2 = [b[0] - ox, b[1], b[2] - oz];
        let e3 = [b[0] + ox, b[1], b[2] + oz];
        if cross(e0, e1, e2, e3) {
            std::mem::swap(&mut e0, &mut e1);
        }
        est.edge_minus = e2;
        est.edge_more = e3;
        let p = (force - 0x10).clamp(0, 4000) as f32;
        let alpha = if light_material(material) {
            sat8(p / 4000.0 * 100.0 + 100.0)
        } else {
            sat8(p / 4000.0 * 200.0)
        };
        self.marks[self.index] = Mark {
            life: LIFE,
            edges: [e0, e1, e2, e3],
            color,
            alpha,
            texture,
        };
        self.index = (self.index + 1) % MARKS;
    }

    /// `FUN_00413c10`, the life part: kills the marks with alpha 0 and, when not paused, takes 1
    /// from the life.
    pub fn age(&mut self, pause: bool) {
        for m in &mut self.marks {
            if m.life <= 0 {
                continue;
            }
            if m.current_alpha() == 0 {
                m.life = 0;
            } else if !pause {
                m.life -= 1;
            }
        }
    }

    /// The live marks with alpha > 0.
    pub fn live(&self) -> impl Iterator<Item = &Mark> {
        self.marks
            .iter()
            .filter(|m| m.life > 0 && m.current_alpha() > 0)
    }
}

/// The test of whether the side edges cross in XZ (`FUN_004829b0`, in `float`).
fn cross(e0: [i32; 3], e1: [i32; 3], e2: [i32; 3], e3: [i32; 3]) -> bool {
    let f = |v: i32| v as f32;
    let f3 = f(e2[0]) - f(e0[0]);
    let f4 = f(e3[2]) - f(e1[2]);
    let f7 = f(e2[2]) - f(e0[2]);
    let f6 = f(e3[0]) - f(e1[0]);
    let den = f4 * f3 - f6 * f7;
    if den.abs() == 0.0 {
        return false;
    }
    let f8 = f(e0[2]) - f(e1[2]);
    let f9 = f(e0[0]) - f(e1[0]);
    let t = (f8 * f6 - f9 * f4) / den;
    let s = (f3 * f8 - f7 * f9) / den;
    (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENT: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    fn input(force: i32) -> MarkInput {
        MarkInput {
            wheels_ran: true,
            forces: [force; 4],
            torque: 0,
            ground: [true; 4],
            materials: [2; 4],
            orient: IDENT,
            pos: [0; 3],
            blocks: [[136, 0, 300], [-137, 0, 300], [120, 0, -300], [-122, 0, -300]],
            radius: [55; 4],
            width_half: [20; 4],
            texture: false,
        }
    }

    fn marks() -> TireMarks {
        let mut m = TireMarks::default();
        m.skid[2] = Some([10, 10, 10]);
        m
    }

    fn live(m: &TireMarks) -> usize {
        m.marks.iter().filter(|x| x.life > 0).count()
    }

    #[test]
    fn only_in_odd_frames_and_first_point_does_not_draw() {
        let mut m = marks();
        let mut e = input(500);
        m.generate(&e);
        assert_eq!(live(&m), 0);
        assert!(m.player.iter().all(|s| s.active && !s.continue_));
        e.pos[2] += 64 * 100;
        m.generate(&e);
        assert_eq!(live(&m), 0);
        m.generate(&e);
        assert_eq!(live(&m), 4);
        assert!(m.player.iter().all(|s| s.continue_));
        assert_eq!(m.player[3].last, [-137, -55, 300 + 100]);
    }

    #[test]
    fn without_skid_weak_force_or_without_ground_not_mark() {
        let without_skid = MarkInput {
            materials: [5; 4],
            ..input(500)
        };
        let weak = input(0x10);
        let without_ground = MarkInput {
            ground: [false; 4],
            ..input(500)
        };
        for e in [without_skid, weak, without_ground] {
            let mut m = marks();
            m.generate(&e);
            m.generate(&e);
            m.generate(&e);
            assert_eq!(live(&m), 0);
            assert!(m.player.iter().all(|s| !s.active));
        }
    }

    #[test]
    fn torque_turns_on_only_marks_0_and_1() {
        let mut m = marks();
        let e = MarkInput {
            torque: 0x11,
            ..input(0)
        };
        m.generate(&e);
        let active: Vec<bool> = m.player.iter().map(|s| s.active).collect();
        assert_eq!(active, [true, true, false, false]);
    }

    #[test]
    fn force_alpha_is_from_material() {
        for (mat, f, alpha) in [
            (2usize, 0x11, 0u8),
            (2, 2016, 100),
            (2, 9999, 200),
            (1, 0x11, 100),
            (1, 4016, 200),
        ] {
            let mut m = TireMarks::default();
            m.skid[mat] = Some([1, 2, 3]);
            let mut e = MarkInput {
                materials: [mat as i32; 4],
                ..input(f)
            };
            m.generate(&e);
            e.pos[0] += 64 * 50;
            m.generate(&e);
            m.generate(&e);
            assert_eq!(m.marks[0].alpha, alpha, "mat {mat} f {f}");
            assert_eq!(m.marks[0].color, [1, 2, 3]);
        }
    }

    #[test]
    fn life_and_alpha_fade() {
        let mut m = TireMarks::default();
        m.marks[0] = Mark {
            life: LIFE,
            alpha: 200,
            ..Mark::default()
        };
        assert_eq!(m.marks[0].current_alpha(), 200);
        m.age(true);
        assert_eq!(m.marks[0].life, LIFE, "while paused it does not age");
        m.age(false);
        assert_eq!(m.marks[0].life, LIFE - 1);
        m.marks[0].life = 900;
        assert_eq!(m.marks[0].current_alpha(), 100);
        m.marks[0].life = 8;
        m.age(false);
        assert_eq!(m.marks[0].life, 0);
        assert_eq!(m.live().count(), 0);
    }

    #[test]
    fn edges_continue_and_lap_ring() {
        let mut m = marks();
        let mut e = input(500);
        m.generate(&e);
        e.pos[2] += 64 * 100;
        m.generate(&e);
        m.generate(&e);
        let s = m.marks[3];
        // d = +z ⇒ o = (−1·20, 0, 0)
        assert_eq!(s.edges[0], [-137 + 20, -55, 300]);
        assert_eq!(s.edges[1], [-137 - 20, -55, 300]);
        assert_eq!(s.edges[2], [-137 + 20, -55, 400]);
        assert_eq!(s.edges[3], [-137 - 20, -55, 400]);
        e.pos[2] += 64 * 100;
        m.generate(&e);
        m.generate(&e);
        assert_eq!(m.marks[7].edges[0], s.edges[2], "continues the end edge");
        assert_eq!(m.marks[7].edges[1], s.edges[3]);
        m.index = MARKS - 1;
        e.pos[2] += 64 * 100;
        m.generate(&e);
        m.generate(&e);
        assert_eq!(m.index, 3);
    }

    #[test]
    fn crossed_edges_swap_start() {
        assert!(cross([0, 0, 0], [10, 0, 0], [10, 0, 10], [0, 0, 10]));
        assert!(!cross([0, 0, 0], [10, 0, 0], [0, 0, 10], [10, 0, 10]));
    }
}
