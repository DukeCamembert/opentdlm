//! Binds the simulation loop (`simulation_step::one_step`) to the real engine.
//!
//! The engine (`Race::one_step`) is monolithic: one step does the held grid, the autopilot, the
//! player (input, physics, pose, laps) and the AI (sensing, decision, physics, node, pose, laps),
//! in that order. So the adapter runs the whole engine in one of the 19 sub-steps of the original
//! and only counts the calls of the others.


use crate::race::Race;
use crate::simulation_step::{one_step, Loop, RaceStep, Report, COUNTER_LIMIT};

/// `RaceSimulateCars` type 5 (the real race; the 24 h use it).
pub const RACE_KIND: i32 = 5;

/// The 19 sub-steps of the trait, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sub {
    ScheduleEvent,
    Regions,
    Pit,
    Trail,
    Integrate,
    Collide,
    Dynamics,
    Input,
    Severity,
    ControllerWorldWheels,
    Surface,
    Body,
    Contact,
    Laps,
    Classify,
    Radio,
    Floating,
    Ffb,
    Variant,
}
pub const N_SUBS: usize = 19;

/// The adapter: a `RaceStep` on top of a real `Race`.
pub struct SimulationBinding<'a> {
    pub race: &'a mut Race,
    /// How many times each sub-step was called (index = `Sub as usize`).
    pub calls: [u32; N_SUBS],
    /// How many engine steps ran through this adapter.
    pub engine_steps: u32,
}

impl<'a> SimulationBinding<'a> {
    pub fn new(race: &'a mut Race) -> Self {
        Self {
            race,
            calls: [0; N_SUBS],
            engine_steps: 0,
        }
    }

    #[cfg(test)]
    pub fn calls_of(&self, s: Sub) -> u32 {
        self.calls[s as usize]
    }

    fn count(&mut self, s: Sub) {
        self.calls[s as usize] += 1;
    }
}

/// Fills the `Loop` from the `Race` for `n` fixed steps (`n >= 1`).
pub fn race_loop(c: &Race, n: u32) -> Loop {
    Loop {
        // `do..while (0x59 < counter)`: n iterations <=> counter = 0x59 + n.
        counter: COUNTER_LIMIT + n.max(1) as i32,
        frames: (c.steps & 0x7fff_ffff) as i32,
        kind: RACE_KIND,
        cars: 1 + c.ai.len(),
        // 0x4bcc2c == 0: collisions are never turned off.
        collisions_on: true,
        // 0x6eac2c = +0x20c78 of the frontend (the Test Car of screens 14/17).
        trail_on: c.session_grid.test_car_20c78,
        // Pause: the real gate is the caller (0x451436), which does not call `one_step`.
        pause: c.pause,
        // 0x6c1ab4: the node list exists <=> the path has nodes.
        has_nodes: !c.path.nodes.is_empty(),
        // 0x6eae44 is always 2.
        value_6eae44: 2,
        // 0x9fe41c = cooldown (150) of the radio line about car contacts; it lives in `Race`.
        notice_9fe41c: c.notice_9fe41c,
    }
}

impl RaceStep for SimulationBinding<'_> {
    fn schedule_event(&mut self) {
        self.count(Sub::ScheduleEvent);
    }
    fn regions(&mut self) {
        self.count(Sub::Regions);
    }
    fn pit(&mut self) {
        self.count(Sub::Pit);
    }
    fn trail(&mut self) {
        self.count(Sub::Trail);
    }
    fn integrate(&mut self) {
        self.count(Sub::Integrate);
        // The whole engine: grid, autopilot, player, AI, pose, laps.
        self.race.one_step();
        self.engine_steps += 1;
    }
    fn collide(&mut self) {
        self.count(Sub::Collide);
    }
    fn dynamics(&mut self) {
        self.count(Sub::Dynamics);
    }
    fn input(&mut self) {
        self.count(Sub::Input);
    }
    fn severity(&mut self) {
        self.count(Sub::Severity);
    }
    fn controller_world_wheels(&mut self) {
        self.count(Sub::ControllerWorldWheels);
    }
    fn surface(&mut self) {
        self.count(Sub::Surface);
    }
    fn body(&mut self) {
        self.count(Sub::Body);
    }
    fn contact(&mut self) {
        self.count(Sub::Contact);
    }
    fn laps(&mut self) {
        self.count(Sub::Laps);
    }
    fn classify(&mut self) {
        self.count(Sub::Classify);
    }
    fn radio(&mut self) {
        self.count(Sub::Radio);
    }
    fn floating(&mut self) {
        self.count(Sub::Floating);
    }
    fn ffb(&mut self) {
        self.count(Sub::Ffb);
    }
    fn variant(&mut self) {
        self.count(Sub::Variant);
    }
}

/// One call of `RaceSimulateCars` with `n` iterations over the `Race`.
pub fn call_with(race: &mut Race, n: u32) -> (Report, [u32; N_SUBS]) {
    let mut loop_ = race_loop(race, n);
    let mut link = SimulationBinding::new(race);
    let r = one_step(&mut loop_, &mut link);
    let calls = link.calls;
    // `DAT_009fe41c`: `one_step` counts it down after the loop; the collisions of the loop armed
    // the `Race` one.
    crate::simulation_step::discount_notice_9fe41c(&mut race.notice_9fe41c);
    (r, calls)
}

/// The same contract as `race::simulation_step`: the real time says how many fixed steps run;
/// returns how many.
#[cfg(test)]
pub fn new_step(race: &mut Race, dt: f32) -> u32 {
    let n = race.clock.advance(dt);
    if n == 0 {
        return 0;
    }
    call_with(race, n);
    n
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::race::TrackPath;
    use lm24_data::car_sim::CarConfig;
    use lm24_data::cos::{cos_of_sin_exact, sin_exact_q12, CosFile, ENTRIES};
    use lm24_engine::car::PoseParameters;
    use lm24_engine::ai::{No, NODE_WITHOUT_LIMIT};
    use lm24_engine::ground::{Plane, GroundTriangle};

    fn ground() -> Vec<GroundTriangle> {
        let q12 = [0i16, 4096, 0, 0];
        let plane = Plane::da_q12(q12);
        let tri = |vertices: [[f32; 3]; 3]| GroundTriangle {
            vertices,
            indices: [0, 1, 2],
            plane,
            plane_q12: q12,
            material: 0,
            material_code: 0,
            local: None,
            flags: 0,
            face: 0,
            face_node: 0,
        };
        vec![
            tri([
                [-20000.0, 0.0, -20000.0],
                [-20000.0, 0.0, 20000.0],
                [20000.0, 0.0, 20000.0],
            ]),
            tri([
                [-20000.0, 0.0, -20000.0],
                [20000.0, 0.0, 20000.0],
                [20000.0, 0.0, -20000.0],
            ]),
        ]
    }

    /// A synthetic race (ring of 24 nodes, radius 12 E), without the game installed.
    fn test_real_race() -> Option<Race> {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return None;
        }
        let world = lm24_engine::world::World::from_install(&root, 2).ok()?;
        let mut c = Race::from_world(
            &world,
            &root,
            "LMCAR02",
            1,
            lm24_engine::frontend::RaceDuration::WithoutLimit,
        );
        c.release_start();
        c.player.count = -0x1f;
        Some(c)
    }

    pub(crate) fn race(how_many: usize) -> Race {
        let u = crate::simulation::WORLD_UNITS_PER_POS;
        let radius = 12.0f32;
        let point = |i: usize| {
            let a = 2.0 * std::f32::consts::PI * i as f32 / 24.0;
            [radius * a.cos(), 0.0, radius * a.sin()]
        };
        let nodes: Vec<No> = (0..24)
            .map(|i| {
                let (p, q) = (point(i), point((i + 1) % 24));
                let ang =
                    lm24_engine::ai::heading(((q[0] - p[0]) * u) as i32, ((q[2] - p[2]) * u) as i32);
                No::simple(
                    [(p[0] * u) as i32, 0, (p[2] * u) as i32],
                    ang,
                    NODE_WITHOUT_LIMIT,
                )
            })
            .collect();
        let mut cfg = CarConfig::default();
        cfg.wheel_air_factor = 0x4000;
        cfg.recovery_base = -0x400_000;
        let trig = CosFile {
            sin: (0..ENTRIES).map(sin_exact_q12).collect(),
            cos_of_sin: (0..ENTRIES).map(cos_of_sin_exact).collect(),
        };
        let mut c = Race::from_pieces(
            ground(),
            vec![
                [-26, 55, 150],
                [26, 55, 150],
                [-26, 55, -150],
                [26, 55, -150],
            ],
            PoseParameters::default(),
            cfg,
            trig,
            TrackPath::from_nodes(nodes),
            [0.0, 0.0, radius],
            [0.0, 0.0, radius],
            0.0,
            [-1.0, 0.0],
            how_many,
        );
        c.player.input.device = lm24_engine::input::Device::new();
        c.player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        c.release_start();
        c
    }

    #[test]
    fn real_race_int01_filled_loop() {
        let c = race(3);
        let l = race_loop(&c, 4);
        assert_eq!(l.kind, 5);
        assert_eq!(l.cars, 3);
        assert!(l.collisions_on && l.has_nodes && !l.pause);
        assert_eq!(l.counter, 0x59 + 4);
    }

    #[test]
    fn engine_int01_n_iterations_n_steps_is_trait_order() {
        let mut c = race(2);
        let (r, ch) = call_with(&mut c, 3);
        assert_eq!(r.iterations, 3);
        assert_eq!(c.steps, 3);
        // preamble once (type 5, with nodes, cars>0, tracing off)
        assert_eq!(ch[Sub::ScheduleEvent as usize], 1);
        assert_eq!(ch[Sub::Regions as usize], 1);
        assert_eq!(ch[Sub::Pit as usize], 1);
        assert_eq!(ch[Sub::Trail as usize], 0);
        // loop 3 times (the input runs: type != 7/8)
        for s in [
            Sub::Integrate,
            Sub::Collide,
            Sub::Input,
            Sub::Laps,
            Sub::Variant,
            Sub::Ffb,
        ] {
            assert_eq!(ch[s as usize], 3, "{s:?}");
        }
    }

    #[test]
    fn loop_int01_ghidra_constants() {
        let c = race(2);
        let l = race_loop(&c, 1);
        assert_eq!(l.value_6eae44, 2);
        assert!(!l.trail_on && !l.pause && l.collisions_on);
        assert_eq!(l.notice_9fe41c, 0);
    }

    #[test]
    fn int01_only_event_depends_from_nodes() {
        let mut c = race(2);
        c.path = TrackPath::from_nodes(Vec::new());
        let (_, ch) = call_with(&mut c, 1);
        assert_eq!(ch[Sub::ScheduleEvent as usize], 0);
        assert_eq!(ch[Sub::Regions as usize], 1);
        assert_eq!(ch[Sub::Pit as usize], 1);
    }

    #[test]
    fn int01_collide_and_unconditional() {
        use crate::simulation_step::{one_step, Loop};
        let mut c = race(1);
        let mut loop_ = Loop {
            collisions_on: false,
            ..race_loop(&c, 2)
        };
        let mut link = SimulationBinding::new(&mut c);
        one_step(&mut loop_, &mut link);
        assert_eq!(link.calls_of(Sub::Collide), 2);
        assert_eq!(link.calls_of(Sub::Integrate), 0);
        assert_eq!(link.calls_of(Sub::Laps), 0);
    }

    #[test]
    fn int01_new_step_respects_fixed_clock() {
        let mut c = race(1);
        assert_eq!(new_step(&mut c, 0.0), 0);
        assert_eq!(c.steps, 0);
        let n = new_step(&mut c, 0.5);
        assert!(n >= 1);
        assert_eq!(c.steps, n as u64);
    }

    /// Returns the player's nose, `+` if it turned LEFT of the heading `before`.
    fn turn_side(before: [i32; 3], after: [i32; 3]) -> i64 {
        let (fx, fz) = (before[0] as i64, before[2] as i64);
        // dot product of the new nose with the left of the old one
        after[0] as i64 * fz + after[2] as i64 * (-fx)
    }

    /// Steering left must yaw LEFT (and right, right).
    #[test]
    fn left_steering_wheel_yaws_to_left() {
        use lm24_data::keydll::KEYBOARD_DEFAULTS;
        let dt = 1.0 / 60.0;
        let mut measures = Vec::new();
        for new in [true] {
            for (name, key, expected) in [
                ("left", KEYBOARD_DEFAULTS[2], 1i64),
                ("right", KEYBOARD_DEFAULTS[3], -1i64),
            ] {
                // The body physics needs the real car and track (the synthetic ring does not
                // drive).
                let Some(mut c) = test_real_race() else {
                    return;
                };
                let run_step = |c: &mut Race| new_step(c, dt);
                c.player.input.device = lm24_engine::input::Device::new();
                c.player
                    .input
                    .device
                    .load_key(KEYBOARD_DEFAULTS[0]);
                // Gains speed before turning (standing still the yaw is ~0).
                for _ in 0..240 {
                    run_step(&mut c);
                }
                let before = lm24_engine::ai::nose(&c.player.car.orient);
                c.player.input.device.load_key(key);
                for _ in 0..60 {
                    run_step(&mut c);
                }
                let after = lm24_engine::ai::nose(&c.player.car.orient);
                let side = turn_side(before, after);
                println!("new_path={new} {name}: nose {before:?} -> {after:?} side {side}");
                measures.push((new, name, side));
                assert_eq!(
                    side.signum(),
                    expected,
                    "new_path={new}, steering {name}: yawed to the wrong side ({before:?} -> {after:?})"
                );
            }
        }
    }

    #[test]
    fn int01_braked_grid_does_not_move_by_new_path() {
        let mut c = race(1);
        c.player.released_start = false;
        let p0 = c.player.car.pos;
        let n = new_step(&mut c, 0.2);
        assert!(n >= 1);
        assert_eq!(c.player.car.pos, p0);
        assert_eq!(c.grid_steps, n as u64);
    }
}
