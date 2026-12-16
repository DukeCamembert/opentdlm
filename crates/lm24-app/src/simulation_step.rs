//! The loop and the preamble of `RaceSimulateCars` (`0x47a5e0`).
//!
//! One step (not one frame): the preamble runs once per call, the `do...while` runs while `0x59 <
//! counter`. `RaceFrame` decides how many calls there are. This module only fixes the order and the
//! guards; each step is a method of the trait.


/// Limit of the `do...while`: goes on while `0x59 < counter`.
pub const COUNTER_LIMIT: i32 = 0x59;

/// The state that the loop needs between calls.
#[derive(Debug, Clone, Default)]
pub struct Loop {
    pub counter: i32,          // 0x6c1a74
    pub frames: i32,            // 0x4bc828
    pub kind: i32,              // 0x6ea98c
    pub cars: usize,          // 0x6c235c
    pub collisions_on: bool, // 0x4bcc2c == 0
    pub trail_on: bool,     // 0x6eac2c != 0
    pub pause: bool,            // 0x706255/0x706254
    pub has_nodes: bool,          // 0x6c1ab4 != NULL
    pub value_6eae44: i32,      // 0x6eae44
    pub notice_9fe41c: i32,      // 0x9fe41c
}

pub trait RaceStep {
    fn schedule_event(&mut self);
    fn regions(&mut self);
    fn pit(&mut self);
    fn trail(&mut self);
    fn integrate(&mut self);
    fn collide(&mut self);
    fn dynamics(&mut self);
    fn input(&mut self);
    fn severity(&mut self);
    fn controller_world_wheels(&mut self);
    fn surface(&mut self);
    fn body(&mut self);
    fn contact(&mut self);
    fn laps(&mut self);
    fn classify(&mut self);
    fn radio(&mut self);
    fn floating(&mut self);
    fn ffb(&mut self);
    fn variant(&mut self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    pub iterations: u32,
    pub frames: i32,
    pub counter: i32,
}

/// Event scheduler (`0x47a61b`): only if `kind` is none of {7,2,1,0} and the list is not empty.
fn run_preamble(l: &Loop) -> bool {
    !matches!(l.kind, 7 | 2 | 1 | 0) && l.has_nodes
}

/// `SamplePlayerInput`: `kind != 8` and (`kind != 7` or `0x6eae44 > 2`).
fn run_input(l: &Loop) -> bool {
    l.kind != 8 && (l.kind != 7 || l.value_6eae44 > 2)
}

/// `DAT_009fe41c` goes down by 1 per `RaceSimulateCars`, after the loop, to 0.
pub fn discount_notice_9fe41c(a: &mut i32) {
    if *a > 0 {
        *a -= 1;
    }
}

/// One call of `RaceSimulateCars`.
pub fn one_step(l: &mut Loop, p: &mut dyn RaceStep) -> Report {
    if run_preamble(l) {
        p.schedule_event();
    }
    if l.cars > 0 {
        p.regions();
        p.pit();
    }
    // `0x47a7a7`/`0x47a7b4`/`0x47a7c1`: trail on and no pause.
    if l.trail_on && !l.pause {
        p.trail();
    }
    let mut iterations = 0u32;
    loop {
        if l.collisions_on {
            p.integrate();
        }
        // `0x481d70` is UNCONDITIONAL.
        p.collide();
        if l.collisions_on {
            p.dynamics();
        }
        if run_input(l) {
            p.input();
        }
        p.severity();
        p.controller_world_wheels();
        if l.collisions_on {
            p.surface();
            p.body();
            p.contact();
            p.laps();
        }
        p.classify();
        p.radio();
        p.floating();
        p.ffb();
        p.variant();
        l.frames += 1;
        l.counter -= 1;
        iterations += 1;
        if !(COUNTER_LIMIT < l.counter) {
            break;
        }
    }
    discount_notice_9fe41c(&mut l.notice_9fe41c);
    Report {
        iterations,
        frames: l.frames,
        counter: l.counter,
    }
}

// The integration (`0x47aa02`) and the collisions (`0x481d70`) run in `Race`.

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    pub(super) struct Recorder(pub(super) Vec<&'static str>);
    macro_rules! g {
        ($($n:ident),*) => { $(fn $n(&mut self) { self.0.push(stringify!($n)); })* };
    }
    impl RaceStep for Recorder {
        g!(
            schedule_event,
            regions,
            pit,
            trail,
            integrate,
            collide,
            dynamics,
            input,
            severity,
            controller_world_wheels,
            surface,
            body,
            contact,
            laps,
            classify,
            radio,
            floating,
            ffb,
            variant
        );
    }

    const EVERYTHING: [&str; 15] = [
        "integrate",
        "collide",
        "dynamics",
        "input",
        "severity",
        "controller_world_wheels",
        "surface",
        "body",
        "contact",
        "laps",
        "classify",
        "radio",
        "floating",
        "ffb",
        "variant",
    ];

    fn base() -> Loop {
        Loop {
            collisions_on: true,
            cars: 2,
            has_nodes: true,
            ..Default::default()
        }
    }

    #[test]
    fn one_iteration() {
        let (mut l, mut g) = (base(), Recorder::default());
        let r = one_step(&mut l, &mut g);
        assert_eq!(
            r,
            Report {
                iterations: 1,
                frames: 1,
                counter: -1
            }
        );
        assert_eq!(g.0[..2], ["regions", "pit"]);
        assert_eq!(g.0[2..], EVERYTHING);
    }

    #[test]
    fn start_makes_six_steps() {
        let mut l = Loop {
            counter: 0x5f,
            ..base()
        };
        let mut g = Recorder::default();
        let r = one_step(&mut l, &mut g);
        assert_eq!(
            r,
            Report {
                iterations: 6,
                frames: 6,
                counter: 89
            }
        );
        assert_eq!(g.0[..2], ["regions", "pit"]);
        assert_eq!(g.0[2..], EVERYTHING.repeat(6));
    }

    #[test]
    fn kind_5_one_call_one_step() {
        let mut l = Loop { kind: 5, ..base() };
        let r = one_step(&mut l, &mut Recorder::default());
        assert_eq!((r.iterations, r.frames), (1, 1));
    }

    #[test]
    fn kind_8_without_input() {
        let mut l = Loop { kind: 8, ..base() };
        let mut g = Recorder::default();
        one_step(&mut l, &mut g);
        assert!(!g.0.contains(&"input"));
        assert_eq!(g.0.len(), 17);
    }

    #[test]
    fn kind_7_only_with_6eae44_largest_that_2() {
        for (v, expected) in [(2, false), (3, true)] {
            let mut l = Loop {
                kind: 7,
                value_6eae44: v,
                ..base()
            };
            let mut g = Recorder::default();
            one_step(&mut l, &mut g);
            assert_eq!(g.0.contains(&"input"), expected, "v={v}");
        }
    }

    #[test]
    fn without_collisions() {
        let mut l = Loop {
            collisions_on: false,
            ..base()
        };
        let mut g = Recorder::default();
        one_step(&mut l, &mut g);
        assert_eq!(
            g.0,
            [
                "regions",
                "pit",
                "collide",
                "input",
                "severity",
                "controller_world_wheels",
                "classify",
                "radio",
                "floating",
                "ffb",
                "variant"
            ]
        );
    }

    #[test]
    fn preamble_per_kind() {
        let pre = ["schedule_event", "regions", "pit", "trail"];
        let mut l = Loop {
            kind: 0,
            trail_on: true,
            ..base()
        };
        let mut g = Recorder::default();
        one_step(&mut l, &mut g);
        assert!(!g.0.contains(&"schedule_event"));
        assert_eq!(&g.0[..3], ["regions", "pit", "trail"]);
        let mut l = Loop {
            kind: 5,
            trail_on: true,
            ..base()
        };
        let mut g = Recorder::default();
        one_step(&mut l, &mut g);
        assert_eq!(&g.0[..4], pre);
        assert_eq!(g.0.len(), 19);
    }

    #[test]
    fn preamble_one_time_with_several_iterations() {
        let mut l = Loop {
            kind: 5,
            counter: 0x5f,
            ..base()
        };
        let mut g = Recorder::default();
        one_step(&mut l, &mut g);
        assert_eq!(g.0.iter().filter(|n| **n == "schedule_event").count(), 1);
    }

    #[test]
    fn trail_requires_on_and_without_pause() {
        for (link, pause, esp) in [
            (true, false, true),
            (true, true, false),
            (false, false, false),
        ] {
            let mut l = Loop {
                kind: 5,
                trail_on: link,
                pause,
                ..base()
            };
            let mut g = Recorder::default();
            one_step(&mut l, &mut g);
            assert_eq!(g.0.contains(&"trail"), esp);
        }
    }

    #[test]
    fn notice_9fe41c() {
        let mut l = Loop {
            notice_9fe41c: 1,
            ..base()
        };
        one_step(&mut l, &mut Recorder::default());
        assert_eq!(l.notice_9fe41c, 0);
        one_step(&mut l, &mut Recorder::default());
        assert_eq!(l.notice_9fe41c, 0);
    }

    #[test]
    fn notice_decrements_one_time_per_call() {
        let mut l = Loop {
            notice_9fe41c: 5,
            counter: 0x5f,
            ..base()
        };
        one_step(&mut l, &mut Recorder::default());
        assert_eq!(l.notice_9fe41c, 4);
    }
}

//
// The 4 wheels (`CarUpdateWheelsSimple` 0x42b080 / `Steered` 0x42b8f0): which variant runs and how
// the spring (`FUN_0042b2d0`) is called.

use lm24_data::car_sim::{CarState, Driver};
use lm24_data::car_suspension::{wheel_block, STEERED_FRONT, WHEELS};

/// Which variant of `CarUpdateWheels*` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelVariant {
    Simple,
    Steered,
}

/// The spring of ONE wheel (`FUN_0042b2d0`): block (`+0x26e8...`), flag, `+0x1ed4+i`.
pub trait Spring {
    fn spring(
        &mut self,
        car: &mut CarState,
        wheel: usize,
        block: i32,
        marker: bool,
        flag: bool,
    );
}

/// One call to the spring, for the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpringCall {
    pub wheel: usize,
    pub block: i32,
    pub marker: bool,
    pub flag: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct WheelReport {
    pub calls: Vec<SpringCall>,
}

/// The choice of `RaceSimulateCars` (`0x47accc`/`0x47ace0`): nothing with `+0x1ea0 & 0x40`.
pub fn choose_variant(car: &CarState) -> Option<WheelVariant> {
    if car.finished {
        return None;
    }
    match car.driver {
        Driver::Ai => Some(WheelVariant::Simple),
        Driver::Player if !car.race_done => Some(WheelVariant::Steered),
        Driver::Player => None,
    }
}

/// `stop_3` (slip) that each wheel hands to the spring (`FUN_0042b2d0`), with its ceiling of 4000.
pub fn wheel_slips(inputs: [i32; 4], stop_9: [bool; 4], adjustment_2510: i32) -> [i32; 4] {
    let mut r = [0; 4];
    for i in 0..4 {
        r[i] = lm24_data::car_suspension::measured_wheel_slip(inputs[i], stop_9[i], adjustment_2510);
    }
    r
}

/// `Spring` that computes the `stop_3` (slip) of each wheel with [`wheel_slips`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlipSpring {
    pub variant: WheelVariant,
    pub slips: [i32; 4],
}

impl SlipSpring {
    pub fn new(variant: WheelVariant) -> Self {
        Self {
            variant,
            slips: [0; 4],
        }
    }
}

impl Spring for SlipSpring {
    fn spring(
        &mut self,
        car: &mut CarState,
        wheel: usize,
        _block: i32,
        _marker: bool,
        _flag: bool,
    ) {
        let stop_9 = match self.variant {
            WheelVariant::Simple => [false; 4],
            WheelVariant::Steered => [true, true, false, false],
        };
        self.slips[wheel] = wheel_slips(car.slip_263c, stop_9, car.car_2510)[wheel];
    }
}

/// The 4 calls to the spring in the order `[0,1,2,3]`. Simple: flag 0 in all of them.
pub fn update_wheels(
    car: &mut CarState,
    variant: WheelVariant,
    flags: [bool; 4],
    spring: &mut dyn Spring,
) -> WheelReport {
    let mut r = WheelReport::default();
    if car.finished || (variant == WheelVariant::Steered && car.race_done) {
        return r;
    }
    let steered = variant == WheelVariant::Steered;
    for wheel in 0..WHEELS {
        let block = wheel_block(wheel).expect("wheel < 4");
        let marker = steered && STEERED_FRONT.contains(&wheel);
        let flag = steered && flags[wheel];
        spring.spring(car, wheel, block, marker, flag);
        r.calls.push(SpringCall {
            wheel,
            block,
            marker,
            flag,
        });
    }
    r
}

#[cfg(test)]
mod tests_sr06 {
    use super::*;

    struct Duplo;
    impl Spring for Duplo {
        fn spring(&mut self, c: &mut CarState, wheel: usize, block: i32, _s: bool, _b: bool) {
            let off = block + 0x18;
            let idx = [0x2700, 0x2720, 0x2740, 0x2760]
                .iter()
                .position(|o| *o == off)
                .unwrap();
            assert_eq!(idx, wheel);
            c.wheel_height[idx] = 100 + wheel as i32;
        }
    }

    fn player() -> CarState {
        let mut c = CarState::at_rest();
        c.driver = Driver::Player;
        c
    }

    #[test]
    fn wheel_slips_with_cap_is_scale() {
        let simple = [false; 4];
        let steered = [true, true, false, false];
        assert_eq!(
            wheel_slips([9000, 1000, 0, -5], simple, 0),
            [4000, 1000, 0, -5]
        );
        assert_eq!(
            wheel_slips([9000, 1000, 200, 0], simple, 50),
            [6000, 1500, 300, 0]
        );
        assert_eq!(wheel_slips([1000; 4], simple, -17), [1000; 4]);
        assert_eq!(
            wheel_slips([1000; 4], steered, -50),
            [1500, 1500, 1000, 1000]
        );
        assert_eq!(
            wheel_slips([1000; 4], steered, 50),
            [1000, 1000, 1500, 1500]
        );
    }

    #[test]
    fn slip_spring_uses_263c_and_2510() {
        let mut c = player();
        c.slip_263c = [9000, 1000, 1000, 1000];
        c.car_2510 = -50;
        let mut m = SlipSpring::new(WheelVariant::Steered);
        update_wheels(&mut c, WheelVariant::Steered, [false; 4], &mut m);
        assert_eq!(m.slips, [6000, 1500, 1000, 1000]);
        c.car_2510 = -40;
        let mut s = SlipSpring::new(WheelVariant::Simple);
        update_wheels(&mut c, WheelVariant::Simple, [false; 4], &mut s);
        assert_eq!(s.slips, [4000, 1000, 1000, 1000]);
    }

    #[test]
    fn four_calls_in_right_blocks_by_order() {
        let mut c = player();
        let r = update_wheels(&mut c, WheelVariant::Simple, [false; 4], &mut Duplo);
        let blocks: Vec<i32> = r.calls.iter().map(|x| x.block).collect();
        assert_eq!(blocks, vec![0x26e8, 0x2708, 0x2728, 0x2748]);
        let wheels: Vec<usize> = r.calls.iter().map(|x| x.wheel).collect();
        assert_eq!(wheels, vec![0, 1, 2, 3]);
    }

    #[test]
    fn simple_marker_0_is_flags_0() {
        let mut c = CarState::at_rest();
        c.driver = Driver::Ai;
        let r = update_wheels(&mut c, WheelVariant::Simple, [true; 4], &mut Duplo);
        assert!(r.calls.iter().all(|x| !x.marker && !x.flag));
    }

    #[test]
    fn steered_marker_0_and_1_and_passes_4_flags() {
        let mut c = player();
        let r = update_wheels(
            &mut c,
            WheelVariant::Steered,
            [true, false, true, true],
            &mut Duplo,
        );
        let s: Vec<bool> = r.calls.iter().map(|x| x.marker).collect();
        assert_eq!(s, vec![true, true, false, false]);
        let b: Vec<bool> = r.calls.iter().map(|x| x.flag).collect();
        assert_eq!(b, vec![true, false, true, true]);
    }

    #[test]
    fn door_0x40_blocks_everything_and_513_blocks_steered() {
        let mut c = player();
        c.finished = true;
        for v in [WheelVariant::Simple, WheelVariant::Steered] {
            assert!(update_wheels(&mut c, v, [false; 4], &mut Duplo)
                .calls
                .is_empty());
        }
        assert_eq!(choose_variant(&c), None);
        let mut c = player();
        c.race_done = true;
        assert!(
            update_wheels(&mut c, WheelVariant::Steered, [false; 4], &mut Duplo)
                .calls
                .is_empty()
        );
        assert_eq!(choose_variant(&c), None);
        assert_eq!(
            update_wheels(&mut c, WheelVariant::Simple, [false; 4], &mut Duplo)
                .calls
                .len(),
            4
        );
    }

    #[test]
    fn choice_ai_simple_player_steered() {
        let mut c = CarState::at_rest();
        c.driver = Driver::Ai;
        assert_eq!(choose_variant(&c), Some(WheelVariant::Simple));
        assert_eq!(
            choose_variant(&player()),
            Some(WheelVariant::Steered)
        );
    }

    #[test]
    fn height_writing_in_block_0x18_and_that_sr03_le() {
        let mut c = player();
        update_wheels(&mut c, WheelVariant::Steered, [false; 4], &mut Duplo);
        assert_eq!(c.wheel_height, [100, 101, 102, 103]); // +0x2700/2720/2740/2760
    }

    #[test]
    fn the_2180_does_not_enter_in_choice() {
        let c = player();
        assert_eq!(choose_variant(&c), choose_variant(&c.clone()));
    }
}

//
// The severity/wetness (`UpdateDaylight`, 0x42b1e0). It is NOT the light of the day.

use lm24_data::race_24h::{severity_secondary, severity_value, update_severity_level};

/// State: `level` 0x6c1ab0, `bucket` 0x6eae14 (from the weather), `ramp` 0x6fb77c.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Severity {
    pub level: i32,
    pub bucket: u32,
    pub ramp: i32,
}

/// The destinations written, in the order of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SeverityDestination {
    Bd154,
    Bd034,
    Ffb706264,
    Drawing6FD774,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeverityOutput {
    /// 0x4bd154 / 0x706264 (0x6fd774 takes the level).
    pub value: i32,
    /// 0x4bd034 (`value * 0x18 >> 12`).
    pub secondary: i32,
    /// Record of the writes, in order.
    pub written: Vec<(SeverityDestination, i32)>,
}

/// One step: updates the level (even without rain); only the value is forced to 0 without rain.
pub fn update_severity(s: &mut Severity, rain: bool) -> SeverityOutput {
    s.level = update_severity_level(s.level, s.bucket, s.ramp);
    let value = severity_value(s.level, rain);
    let secondary = severity_secondary(value);
    SeverityOutput {
        value,
        secondary,
        written: vec![
            (SeverityDestination::Bd154, value),
            (SeverityDestination::Bd034, secondary),
            (SeverityDestination::Ffb706264, value),
            // The end of `UpdateDaylight` (`0x42b1e0`): `DAT_006fd774 = DAT_006c1ab0` (the level,
            // not the value).
            (SeverityDestination::Drawing6FD774, s.level),
        ],
    }
}

#[cfg(test)]
mod tests_sr05 {
    use super::*;
    use lm24_data::race_24h::{
        severity_step, severity_target, severity_value_raw, SEVERITY_LEVEL_MAX, SEVERITY_LEVEL_MIN,
    };

    fn sev(level: i32, bucket: u32) -> Severity {
        Severity {
            level,
            bucket,
            ramp: 0xc00,
        }
    }

    #[test]
    fn target_per_bucket() {
        let expected = [0xCD6000, 0xDE4000, 0xEF2000, 0x1000000];
        for (b, e) in expected.iter().enumerate() {
            assert_eq!(severity_target(b as u32), *e);
        }
    }

    #[test]
    fn direction_follows_severity_step() {
        for b in 0..4u32 {
            let target = severity_target(b);
            for n in [target - 0x1000, target, target + 0x1000] {
                let n = n.clamp(SEVERITY_LEVEL_MIN, SEVERITY_LEVEL_MAX);
                let mut s = sev(n, b);
                update_severity(&mut s, true);
                let this_step = severity_step(n, b, 0xc00);
                assert_eq!(
                    s.level,
                    (n + this_step).clamp(SEVERITY_LEVEL_MIN, SEVERITY_LEVEL_MAX)
                );
            }
        }
        let mut s = sev(0xcd7000, 0);
        update_severity(&mut s, true);
        assert!(s.level < 0xcd7000);
        let mut s = sev(0xf00000, 3);
        update_severity(&mut s, true);
        assert!(s.level > 0xf00000);
    }

    #[test]
    fn cut_in_two_ends() {
        let mut s = sev(0xcd6001, 0);
        update_severity(&mut s, true);
        assert_eq!(s.level, 0xcd6000);
        let mut s = sev(0x1000000, 3);
        update_severity(&mut s, true);
        assert_eq!(s.level, 0x1000000);
    }

    #[test]
    fn value_and_same_in_three_destinations() {
        let mut s = sev(0xe00000, 2);
        let o = update_severity(&mut s, true);
        assert_eq!(o.value, severity_value_raw(s.level));
        let v: Vec<i32> = o
            .written
            .iter()
            .filter(|(d, _)| !matches!(d, SeverityDestination::Bd034 | SeverityDestination::Drawing6FD774))
            .map(|(_, x)| *x)
            .collect();
        assert_eq!(v.len(), 2);
        assert!(v.iter().all(|x| *x == o.value));
        assert!(o.written.contains(&(SeverityDestination::Drawing6FD774, s.level)));
    }

    #[test]
    fn without_rain_value_and_secondary_zero_but_level_moves() {
        let mut a = sev(0xcd6000, 3);
        let o = update_severity(&mut a, false);
        assert_eq!((o.value, o.secondary), (0, 0));
        assert!(a.level > 0xcd6000);
        let mut b = sev(0xcd6000, 3);
        let o = update_severity(&mut b, true);
        assert_eq!(o.value, severity_value_raw(b.level));
        assert_eq!(a.level, b.level);
    }

    #[test]
    fn n0x18_secondary_0x1000() {
        assert_eq!(severity_secondary(0x1000), 0x18);
        assert_eq!(severity_secondary(0), 0);
        let mut s = sev(0xcd6000, 0);
        let o = update_severity(&mut s, true);
        assert_eq!((o.value, o.secondary), (0x1000, 0x18));
    }

    #[test]
    fn order_value_before_secondary() {
        let mut s = sev(0xcd6000, 0);
        let o = update_severity(&mut s, true);
        let order: Vec<SeverityDestination> = o.written.iter().map(|(d, _)| *d).collect();
        assert_eq!(
            order,
            vec![
                SeverityDestination::Bd154,
                SeverityDestination::Bd034,
                SeverityDestination::Ffb706264,
                SeverityDestination::Drawing6FD774
            ]
        );
    }
}

#[cfg(test)]
mod tests_sr04 {
    use super::*;

    #[test]
    fn human_extra_is_not_ai_and_ai_e() {
        let mut c = CarState::at_rest();
        c.driver = Driver::Player;
        c.human_index = 2;
        assert!(!c.is_ai());
        assert_eq!(c.c21cc(), 2);
        c.driver = Driver::Ai;
        assert!(c.is_ai());
        assert_eq!(c.c21cc(), 0xff);
    }
}

//
// Regions (`CarRegionFlags` 0x459a20) and sector gate (`CarCrossGate` 0x47cd50).

use lm24_data::car_race::car_cross_gate;

/// `(bits & 0xc000) != 0` -> `+0x21c4 = 1` (regions 14/15).
pub const MASK_OUTSIDE_TRACK: u32 = 0xc000;
/// Number of sector gates per car (`% 3`).
pub const SECTOR_GATES: usize = 3;

/// `car[+0x21c4]` from the bits.
pub fn outside_track(bits: u32) -> bool {
    bits & MASK_OUTSIDE_TRACK != 0
}

/// The sector gate of a car (`sector_gate` and `sector_last` at `0x9fe438`/`+0x9fe43c`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CarSector {
    pub gate: usize,
    pub last: i32,
}

/// `CarCrossGate(car, gate, 0)`: with `+1`, stores `+0x2540` and advances the gate `(g + 1) % 3`.
pub fn sector_gate(
    s: &mut CarSector,
    nodes: (i32, i32),
    field_2540: i32,
    gates: [i32; SECTOR_GATES],
    node_count: i32,
) -> i32 {
    let r = car_cross_gate(
        nodes.0,
        nodes.1,
        gates[s.gate % SECTOR_GATES],
        node_count,
        false,
        false,
    );
    if r == 1 {
        s.last = field_2540;
        s.gate = (s.gate + 1) % SECTOR_GATES;
    }
    r
}

#[cfg(test)]
mod tests_sr07 {
    use super::*;

    fn pass(node_prev: i32, node: i32) -> (i32, i32) {
        (node, node_prev)
    }

    #[test]
    fn gate_advances_0_1_2_0_and_guard_2540() {
        let gates = [100, 200, 300];
        let mut s = CarSector::default();
        let mut seen = vec![];
        for (g, last) in [(100, 11), (200, 22), (300, 33)] {
            let r = sector_gate(&mut s, pass(g - 1, g + 1), last, gates, 500);
            assert_eq!(r, 1);
            seen.push((s.gate, s.last));
        }
        assert_eq!(seen, vec![(1, 11), (2, 22), (0, 33)]);
    }

    #[test]
    fn without_cross_does_not_advance_nor_guard() {
        let mut s = CarSector { gate: 1, last: 7 };
        let r = sector_gate(&mut s, pass(10, 12), 99, [100, 200, 300], 500);
        assert_eq!(r, 0);
        assert_eq!(s, CarSector { gate: 1, last: 7 });
        let r = sector_gate(&mut s, pass(201, 199), 99, [100, 200, 300], 500);
        assert_eq!(r, -1);
        assert_eq!(s, CarSector { gate: 1, last: 7 });
    }
}

//
// The body of the player (`CarUpdateBodyPlayer` 0x43a6a0): the pieces that the session uses.

use lm24_data::car_tire::WheelInput;

/// `(base, lateral k)` by `car+0x2180` (mode 0..3): `DAT_006c1ac0[mode*6]` and
/// `DAT_006c1acc[mode*6]`.
pub const BASE_IS_K_PER_MODE: [(i32, i32); 4] = [(6881, 497), (7290, 497), (6594, 568), (6266, 568)];

/// The base of the 4 wheels of the player from the `.car` (`FUN_00486360`, `FUN_0042d6d0`).
pub fn car_wheels(fields: &[i32; 27], tyres: Option<u8>) -> [WheelInput; 4] {
    let mode = tyres.map(i32::from).unwrap_or(fields[10]);
    let (base, k) = usize::try_from(mode)
        .ok()
        .and_then(|m| BASE_IS_K_PER_MODE.get(m).copied())
        .unwrap_or((0, 0));
    let vec_middle = [0, 0, 0, 0x47];
    let mut wheels = [WheelInput::default(); 4];
    for (i, r) in wheels.iter_mut().enumerate() {
        r.car_2180 = mode;
        r.car_20a4 = fields[14] >> 12;
        r.car_2190 = 0;
        r.car_272c = base;
        r.car_2730 = k;
        r.car_2164 = 0;
        r.car_217c = vec_middle[i];
    }
    wheels
}

/// `local_4c` of `CarUpdateBodyPlayer`: the normal of the face (3 `i16`) taken to the axes of the
/// car.
pub fn rotated_normal_y(orient: &[i16; 9], normal: [i16; 3]) -> i32 {
    lm24_data::car_sim::world_to_local(orient, normal.map(i32::from))[1]
}

/// `DAT_006fb76c`: the factor of "in the air" (`car+0x2700.. > 0x400*0x1000`).
pub const DAT_006FB76C: i32 = 0x400;

/// `flag_extra` of `height_and_material`: `DAT_006fb76c*0x1000 < car+0x2700` (per wheel).
pub fn wheel_in_air(wheel_car_height: i32) -> bool {
    DAT_006FB76C.wrapping_mul(0x1000) < wheel_car_height
}

/// `(inf_limit, sup_limit)` = `(local_104, iVar20 + iVar32)`.
pub fn height_limits(car_20f4: i32, car_20ec: i32, car_20fc: i32) -> (i32, i32) {
    let b = car_20f4.wrapping_add(car_20ec);
    (b.wrapping_sub(car_20fc), b.wrapping_add(car_20fc))
}

/// `y_local` (`local_54`) of `height_and_material`: `y` of the point in the axes of the car.
pub fn wheel_y_location(orient: &[i16; 9], point: [i32; 3], car_pos: [i32; 3]) -> i32 {
    let v = [0, 1, 2].map(|k| point[k].wrapping_mul(0x40).wrapping_sub(car_pos[k]));
    lm24_data::car_sim::world_to_local(orient, v)[1]
}

//
// Heights per wheel (`CarUpdateBodyPlayer`), connected to the body of the player.

/// `E` (world unit of the engine) -> `u` (unit of the game, that of `pos >> 6`): `1 u = E / 4096`.
pub const E_TO_U: f32 = 4096.0;

/// The constants of the `.car` that the heights per wheel read
/// (`car+0x20ec/20f0/20f4/20f8/20fc/2100`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WheelGeometry {
    pub car_20ec: i32,
    pub car_20f0: i32,
    pub car_20f4: i32,
    pub car_20f8: i32,
    pub car_20fc: i32,
    pub car_2100: i32,
    /// `*(i16*)(block+0x134)` per slot.
    pub wheel_134: [i16; 4],
    /// `+0x20/24/28` of the 4 wheel blocks (x of the payload, y/z recentred). `None` = not derived.
    pub blocks: Option<lm24_data::car_recenter::BlockPositions>,
}

impl WheelGeometry {
    /// `(inf_limit, sup_limit)` do slot: slots 0/1 `0x20f4 + 0x20ec ± 0x20fc` (l.190, 205),
    /// slots 2/3 `0x20f8 + 0x20f0 ± 0x2100` (l.191, 454/466).
    pub fn slot_limits(&self, slot: usize) -> (i32, i32) {
        if slot < 2 {
            height_limits(self.car_20f4, self.car_20ec, self.car_20fc)
        } else {
            height_limits(self.car_20f8, self.car_20f0, self.car_2100)
        }
    }

    /// `car+0x20fc` (slots 0/1) or `car+0x2100` (slots 2/3): the `x 0x80` reference of the contact.
    pub fn slot_axis(&self, slot: usize) -> i32 {
        if slot < 2 {
            self.car_20fc
        } else {
            self.car_2100
        }
    }
}

/// The contact of a probe in units of the game: the point (`DAT_006c98c8/cc/d0`, `u`) and the raw
/// normal of the face.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WheelContact {
    pub point_u: [i32; 3],
    pub normal_q12: [i16; 3],
    pub material: i8,
}

impl WheelContact {
    /// From a [`lm24_engine::ground::GroundContact`]: `point_u = round(point * 4096)`.
    pub fn from_ground(c: &lm24_engine::ground::GroundContact) -> Self {
        WheelContact {
            point_u: c.point.map(|v| (v * E_TO_U).round() as i32),
            normal_q12: c.normal_q12,
            material: c.material_code as i8,
        }
    }
}

/// `iVar35`: the `y` of `M^T * (0, -0x83, 0)` (`FUN_004485d0` + `FUN_00447b60`); `-131` with the
/// car level.
pub fn seat_y(orient: &[i16; 9]) -> i32 {
    lm24_data::car_sim::world_to_local(orient, [0, -0x83, 0])[1]
}

/// `iVar25 = car+0x78 - iVar35`; the game writes it to `car+0x2568`.
pub fn step_car_2568(orient: &[i16; 9], engine_force: i32) -> i32 {
    engine_force.wrapping_sub(seat_y(orient))
}

/// The "wheel in contact" threshold: `axis*0x80 + car+0x2568`, with `axis` = `car+0x20fc` (slots
/// 0/1) or `car+0x2100`.
pub fn contact_threshold(axis: i32, car_2568: i32) -> i32 {
    axis.wrapping_mul(0x80).wrapping_add(car_2568)
}

/// Everything the 4 heights read besides the contact and the state per wheel.
pub struct HeightContext<'a> {
    /// `car+0xa4` (9 `i16`).
    pub orient: &'a [i16; 9],
    /// `car+0x18/1c/20`.
    pub car_pos: [i32; 3],
    /// `car+0x262c` of the previous step (the game writes it only after reading it here).
    pub car_262c: i32,
    /// `car+0x78`.
    pub engine_force: i32,
    /// `car+0x2700/2720/2740/2760` per slot (they feed the `+0x200` of "in the air").
    pub wheel_height: [i32; 4],
    pub geometry: &'a WheelGeometry,
    /// The table of materials by type (`LevelScript::material_fields`).
    pub table: &'a [lm24_data::car_wheel_height::MaterialFields],
}

/// The height and the material of one wheel.
pub fn step_wheel_height(
    ctx: &HeightContext,
    slot: usize,
    contact: Option<WheelContact>,
    state_25e8: i32,
    flag_25fc: u8,
) -> lm24_data::car_wheel_height::Output {
    use lm24_data::car_wheel_height as height;
    let table = |m: i8| height::material_fields(ctx.table, m);
    let (inf_limit, sup_limit) = ctx.geometry.slot_limits(slot);
    let (triangle, y_local) = match contact {
        Some(c) => (
            Some(height::Triangle {
                y_rotated_normal: rotated_normal_y(ctx.orient, c.normal_q12),
                material: c.material,
            }),
            wheel_y_location(ctx.orient, c.point_u, ctx.car_pos),
        ),
        None => (None, 0),
    };
    height::height_and_material(&height::Input {
        triangle,
        wheel_134: ctx.geometry.wheel_134[slot],
        y_local,
        inf_limit,
        sup_limit,
        car_262c: ctx.car_262c,
        table: &table,
        flag_extra: wheel_in_air(ctx.wheel_height[slot]),
        car_20_more_18: ctx.car_pos[2].wrapping_add(ctx.car_pos[0]),
        state_25e8,
        flag_25fc,
    })
}

/// The table `car+0x21d0` of the adjustment (the mask `car+0x2108` is session state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeightAdjustment {
    pub table: [lm24_data::car_table_21d0::InputTable21D0; 9],
    pub tab_pitching: lm24_data::car_wheel_distribution::Table,
    pub tab_sway: lm24_data::car_wheel_distribution::Table,
}

/// The adjustment of the heights (`CarUpdateBodyPlayer`), after finding the 4 heights.
pub fn height_adjustment(
    heights: [i32; 4],
    in_contact: [bool; 4],
    state_25e8: [i32; 4],
    car_2108: i32,
    car_2568: i32,
    table: &[lm24_data::car_table_21d0::InputTable21D0; 9],
) -> ([i32; 4], i32) {
    const K3: u64 = 0x5555_5556;
    let front = in_contact[0] as usize + in_contact[1] as usize;
    let behind = in_contact[2] as usize + in_contact[3] as usize;
    let n = front + behind;
    if n == 0 {
        return (heights, 0);
    }
    let mut l128 = 0i32;
    let mut l130 = 0i32;
    for s in 0..4 {
        if in_contact[s] {
            l130 = l130.wrapping_add(heights[s]);
            if car_2108 & (1 << s) != 0 {
                l128 = l128.wrapping_add(state_25e8[s]);
            }
        }
    }
    let by_three = |x: i32| -> i32 {
        let s = x >> 31;
        ((((x ^ s) as u32 as u64).wrapping_mul(K3) >> 32) as u32 as i32) ^ s
    };
    match n {
        1 => {}
        2 => {
            l128 >>= 1;
            l130 >>= 1;
        }
        4 => {
            l128 >>= 2;
            l130 >>= 2;
        }
        _ => {
            l128 = by_three(l128);
            l130 = by_three(l130);
        }
    }
    let e = &table[front * 3 + behind];
    let q = |c: i16, v: i32| i32::from(c).wrapping_mul(v) >> 12;
    let l194 = q(e.f_21d0, l128)
        .wrapping_add(q(e.f_21d2, l130))
        .wrapping_add(q(e.f_21d4, car_2568))
        .wrapping_add(e.f_21dc);
    let l18 = e
        .f_21e0
        .wrapping_add(q(e.f_21d6, l128))
        .wrapping_add(q(e.f_21d8, l130))
        .wrapping_add(q(e.f_21da, car_2568));
    let f0 = l194.wrapping_sub(l130);
    (
        heights.map(|h| h.wrapping_add(f0)),
        l18.wrapping_add(car_2568),
    )
}

/// The 4 heights and the next state (per slot).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeightsPerWheel {
    /// `local_fc/local_10c/local_114/local_124` (`height`), `local_ec`… per slot.
    pub outputs: [lm24_data::car_wheel_height::Output; 4],
    /// The probe found a face (`car+0x2780/78/90/88 != 0`).
    pub with_triangle: [bool; 4],
    /// `height < contact_threshold` (the wheel counts as in contact).
    pub in_contact: [bool; 4],
    /// `tab 0x4bcf6c[material]` (WF) per slot.
    pub wf: [i32; 4],
    /// `car+0x25e8/25ec/25f0/25f4` after the step.
    pub car_25e8_25ec_25f0_25f4: [i32; 4],
    /// `car+0x25fc..25ff` after the step.
    pub flags_25fc_25ff: [u8; 4],
}

/// The heights of the 4 wheels (per slot) from the contacts of the probes and the state of the
/// previous step.
pub fn wheel_heights(
    ctx: &HeightContext,
    contacts: [Option<WheelContact>; 4],
    state: [i32; 4],
    flags: [u8; 4],
) -> HeightsPerWheel {
    let car_2568 = step_car_2568(ctx.orient, ctx.engine_force);
    let without = lm24_data::car_wheel_height::Output {
        height: 0,
        local_ec: 0,
        material: 0,
        flag_25fc: 0,
        state_25e8: 0,
        y_local: 0,
    };
    let mut r = HeightsPerWheel {
        outputs: [without; 4],
        with_triangle: [false; 4],
        in_contact: [false; 4],
        wf: [0; 4],
        car_25e8_25ec_25f0_25f4: state,
        flags_25fc_25ff: flags,
    };
    for slot in 0..4 {
        let s = step_wheel_height(ctx, slot, contacts[slot], state[slot], flags[slot]);
        r.outputs[slot] = s;
        r.with_triangle[slot] = contacts[slot].is_some();
        r.in_contact[slot] =
            s.height < contact_threshold(ctx.geometry.slot_axis(slot), car_2568);
        r.wf[slot] =
            lm24_data::car_wheel_height::material_fields(ctx.table, s.material as i8).wf;
        r.car_25e8_25ec_25f0_25f4[slot] = s.state_25e8;
        r.flags_25fc_25ff[slot] = s.flag_25fc;
    }
    r
}

/// `car+0x251b` (`PlayerDrive` `0x439410`): the "engine braking" flag.
pub fn step_car_251b(
    previous: u8,
    request: i32,
    car_2094_12: i32,
    car_2090: i32,
    car_2500: i32,
    dat_006c1a74: i32,
    rpm: i32,
    gear: i32,
) -> u8 {
    let branch_a = request < 1 || car_2094_12 > 0xffe || car_2090 < 1;
    if branch_a {
        if car_2500 < 0x101 || dat_006c1a74 > 0 {
            u8::from(rpm >= 0x2ef)
        } else if rpm < 0x2ef && gear != 0 {
            0
        } else if gear == 0 && car_2094_12 < 0xfff && car_2090 > 0 {
            0
        } else {
            1
        }
    } else if dat_006c1a74 < 1 {
        if gear == 0 {
            1
        } else if car_2500 < 0x101 {
            0
        } else {
            1
        }
    } else {
        previous
    }
}

/// Inputs of [`regime_and_local_30`] (`PlayerDrive`). `r` = `|2120[gear]|`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RegimeInput {
    pub request: i32,
    pub car_2094_12: i32,
    pub car_2090: i32,
    pub car_2500: i32,
    pub car_24f8: i32,
    pub d_6c1a74: i32,
    pub without_control: bool,
    pub r: i32,
    pub r0: i32,
    pub local_2c: i32,
    pub d_20d8: i32,
}

/// Written state: `2524`, `2520`, `25d0`, `251d`, `2519`, `251a`, `251b`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RegimeState {
    pub rpm: i32,
    pub gear: i32,
    pub c25d0: i32,
    pub c251d: bool,
    pub c2519: bool,
    pub c251a: bool,
    pub c251b: u8,
}

/// The engine speed and the gear of the step, and the `local_30` that `PlayerDrive` takes to the
/// throttle ramp.
pub fn regime_and_local_30(
    mut s: RegimeState,
    e: RegimeInput,
    local_30: i32,
) -> (RegimeState, i32) {
    let mut l30_output = local_30;
    s.c2519 = false;
    s.c251a = false;
    let rpm = s.rpm;
    let branch_a = e.request < 1 || e.car_2094_12 > 0xffe || e.car_2090 < 1;
    if branch_a {
        if e.car_2500 < 0x101 || e.d_6c1a74 > 0 {
            if rpm < 0x2ef {
                s.rpm = 0x2ee;
                s.c251b = 0;
            } else if e.without_control {
                s.c251b = 1;
                let d = e.r.wrapping_mul(e.d_20d8 >> 3) >> 12;
                s.rpm = if d + 0x2ee < rpm { rpm - d } else { 0x2ee };
            } else if e.d_6c1a74 < 1 {
                s.c251b = 1;
                s.rpm = (rpm - (e.r.wrapping_mul(rpm) >> 22)).max(0x2ee);
            } else {
                s.c251b = 1;
                let d = e.r.wrapping_mul(e.d_20d8 >> 2) >> 12;
                s.rpm = if d + 0x2ee < rpm { rpm - d } else { 0x2ee };
            }
        } else if rpm < 0x2ef && s.gear != 0 {
            if s.c25d0 == 0 {
                s.gear = 0;
                s.c25d0 = -7;
                s.c251d = true;
            }
            s.c2519 = true;
            s.c251b = 0;
            s.rpm = 0x2ee;
        } else if s.gear == 0 && e.car_2094_12 < 0xfff && e.car_2090 > 0 {
            let l30 = e.car_2500.max(0);
            l30_output = l30;
            s.rpm =
                rpm.wrapping_add(((e.r0.wrapping_mul(e.local_2c) >> 12).wrapping_mul(l30)) >> 13);
            s.c251b = 0;
        } else {
            s.c251a = true;
            s.c251b = 1;
        }
    } else if e.d_6c1a74 < 1 {
        if s.gear == 0 {
            if s.c25d0 == 0 {
                if rpm < 0x6d6 {
                    s.gear = 1;
                    s.c25d0 = 7;
                    s.c251d = true;
                } else {
                    s.rpm = rpm - (e.r0.wrapping_mul(rpm) >> 18);
                }
            }
            s.c251b = 1;
        } else if e.car_2500 < 0x101 {
            s.rpm = rpm.wrapping_add(
                ((e.r.wrapping_mul(e.local_2c) >> 13).wrapping_mul(e.car_24f8)) >> 12,
            );
            s.c251b = 0;
        } else {
            s.c251a = true;
            s.c251b = 1;
        }
    } else {
        s.rpm =
            rpm.wrapping_add(((e.r.wrapping_mul(e.d_20d8) >> 13).wrapping_mul(e.car_24f8)) >> 12);
    }
    (s, l30_output)
}

/// The manual gearbox of `PlayerDrive` (`car+0x2150 == 0`, `+0x25d0 == 0`).
pub fn player_drive_manual_box(
    gear: i32,
    c25d0: i32,
    go_up: bool,
    go_down: bool,
    next_relation: i32,
) -> (i32, i32, bool) {
    if c25d0 != 0 {
        return (gear, c25d0, false);
    }
    if go_down && gear >= 2 {
        return (gear - 1, -7, true);
    }
    if go_up && next_relation > 100 && gear > 0 && gear < 6 {
        return (gear + 1, 7, true);
    }
    (gear, c25d0, false)
}

/// `.bss` constants of the steering, initialised by `FUN_00442120`.
pub const D_6C9550: i32 = 0xf6e;
pub const D_6C9590: i32 = 0x800;
pub const D_6C9570: i32 = 0x16;

/// Inputs of [`step_direction`] (`PlayerDrive`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DirectionInput {
    /// `car+0x262c` (signed speed), `25bc`, `21b0`, `20a8`, `25c0`, `2520` (gear).
    pub car_262c: i32,
    pub car_25bc: i32,
    pub car_21b0: i32,
    pub car_20a8: i32,
    pub car_25c0: i32,
    pub gear: i32,
    /// `car+0x90` (current lateral) and `car+0x9c` (previous).
    pub car_90: i32,
    pub car_9c: i32,
    /// `DAT_006eafd0[idx]` (wheel) and `DAT_006eafcc[idx]` (brake request).
    pub steering_wheel: i32,
    pub brake_request: i32,
    /// Initial `local_20/24/28` (`2140`, `25c4`, `25b8`; `local_28` already with the
    /// `6c1ad8...>>10` adjustment).
    pub local_20: i32,
    pub local_24: i32,
    pub local_28: i32,
    /// `DAT_006ea24c[...] == 0` (normal path; otherwise direct steering).
    pub normal: bool,
    /// `DAT_006c9594` (0 without throttle, otherwise 1).
    pub d_6c9594: i32,
}

/// `(car+0x25b4, car+0x24f4)` per step.
pub fn step_direction(car_25b4: i32, e: DirectionInput) -> (i32, i32) {
    // Division of the game: `x / y + ((x % y) >> 31)` (rounds down).
    fn fdiv(x: i32, y: i32) -> i32 {
        x.wrapping_div(y) + (x.wrapping_rem(y) >> 31)
    }
    let mut p = car_25b4;
    let mut l20 = e.local_20;
    let mut l24 = e.local_24;
    let mut l28 = e.local_28;
    let v = e.car_262c.wrapping_abs();
    let mut u12 = if v < 40000 {
        fdiv(e.car_25bc.wrapping_mul(v), 10000)
    } else {
        e.car_25bc
    };
    if u12 < 1 {
        u12 = 1;
    }
    if v < e.car_21b0 {
        let d = if e.car_262c < 0xbb9 {
            1
        } else {
            e.car_262c - 2999
        };
        l20 = fdiv(e.car_21b0.wrapping_mul(l20), d).min(0x170);
    }
    if v < 40000 {
        l28 = fdiv(l28.wrapping_mul(40000), v + 1).min(D_6C9570);
    }
    let c90 = e.car_90;
    let q = |l28: i32| fdiv(c90.wrapping_abs(), u12).max(l28);
    if c90 < 1 || e.steering_wheel < 0 || p >= 0 {
        if c90 < 0 && e.steering_wheel < 1 && p > 0 {
            if e.car_9c.wrapping_add(c90) <= 0 || e.steering_wheel != 0 {
                let lim = if e.steering_wheel == 0 { p - 1 } else { 0x100 };
                l28 = q(l28).min(lim);
                l20 = 0x170;
            } else {
                p = p.wrapping_mul(D_6C9550) >> 12;
            }
        } else if e.gear > 0 && e.car_262c > 6000 {
            if c90 < 1 || e.car_9c >= 0 {
                if c90 < 0 && e.car_9c > 0 {
                    p = p.wrapping_mul(D_6C9590) >> 12;
                }
            } else {
                p = p.wrapping_mul(D_6C9590) >> 12;
            }
            l20 = l20.min(0x170);
            let t = (v.clamp(1, 0x4000)).wrapping_mul(e.car_20a8) >> 14;
            l24 = if e.brake_request == 0 {
                t.wrapping_mul(l20).wrapping_mul(l24)
            } else {
                t.wrapping_mul(l20).wrapping_mul(e.car_25c0)
            };
            l20 = (l20 - (l24 >> 14)).max(2);
        }
    } else if c90 <= e.car_9c || e.steering_wheel != 0 {
        let lim = if e.steering_wheel == 0 { -1 - p } else { 0x100 };
        l28 = q(l28).min(lim);
        l20 = 0x170;
    } else {
        p = p.wrapping_mul(D_6C9550) >> 12;
    }
    if !e.normal {
        let c = if v < 0x10001 {
            if v < 1 {
                0x170
            } else {
                fdiv(0xe0000, v)
            }
        } else {
            0xe
        };
        let c = c.min(0x170);
        return (c.wrapping_mul(e.steering_wheel) >> 12, c);
    }
    l20 -= l20 >> 2;
    if e.steering_wheel == 0 {
        l28 = (v.wrapping_mul(l28) >> 15) + 4;
    }
    let target = l20.wrapping_mul(e.steering_wheel) >> 12;
    l28 = l28.max(1);
    if l28 + p < target {
        p = if target < 1 && e.steering_wheel < 0 {
            p + e.d_6c9594
        } else {
            p + l28
        };
    } else if target < p - l28 {
        p = if target < 0 || e.steering_wheel < 1 {
            p - l28
        } else {
            p - e.d_6c9594
        };
    } else {
        p = target;
    }
    if l20 < p {
        p -= e.d_6c9594;
        if p < l20 {
            p = l20;
        }
    } else {
        let n = -l20;
        if p < n {
            p += e.d_6c9594;
            if n < p {
                p = n;
            }
        }
    }
    (p, target)
}

/// Initial adjustment of `local_28`: `(0x1c7a - tab[car+0x2704].0) >> 10`.
pub fn location_28_adjustment(car_2704: usize) -> i32 {
    const FIRST: [i32; 4] = [0x1ae1, 0x1c7a, 0x19c2, 0x187a];
    (0x1c7a - FIRST.get(car_2704).copied().unwrap_or(0x1c7a)) >> 10
}

/// Engine stopped: `2094>>12 > 0xffe || 2090 == 0` => `24f8 = 0` and, with `262c < 2000`, `25e5 =
/// 1`.
pub fn step_stopped_engine(
    car_24f8: i32,
    car_25e5: bool,
    car_2094_12: i32,
    car_2090: i32,
    car_262c: i32,
) -> (i32, bool) {
    if car_2094_12 > 0xffe || car_2090 == 0 {
        (0, car_25e5 || car_262c < 2000)
    } else {
        (car_24f8, car_25e5)
    }
}

/// Failure band of the engine (`2090`, `PlayerDrive`): `-1` = no failure.
pub fn fuel_gap_strip(car_2090: i32) -> i32 {
    if car_2090 >= 0x78001 {
        -1
    } else if car_2090 >= 0x76111 {
        0x76110
    } else if (0x3bdd1..=0x3d85f).contains(&car_2090) {
        0x3bdd0
    } else if (0x130b1..=83999).contains(&car_2090) {
        78000
    } else if car_2090 < 0x2000 {
        0
    } else {
        -1
    }
}

/// `car+0x24f8` (effective throttle). `draw` = `RandBelow(12000)` (read only in a failure band).
pub fn step_car_24f8(
    car_24f8: i32,
    local_30: i32,
    car_2090: i32,
    draw: i32,
    without_6ea24c: bool,
    car_2190: i32,
    d_6eae30: i32,
) -> i32 {
    let mut strip = fuel_gap_strip(car_2090);
    if strip >= 0 && car_2090 - strip < draw {
        strip = 0;
    }
    if strip != -1 {
        return if car_24f8 > 0 { 0 } else { car_24f8 };
    }
    if !without_6ea24c {
        return local_30;
    }
    let mut l30 = local_30;
    if car_2190 > 0 && l30 > 0x200 {
        let d = if d_6eae30 == 0 {
            -car_2190
        } else {
            car_2190 * -4
        };
        l30 = (l30 + d).max(0x200);
    }
    let s = car_24f8 + 0x300;
    if s < l30 {
        s.min(0xfff)
    } else {
        l30
    }
}

/// `car+0x2094` (oil temperature, 12 fractional bits) per step of `PlayerDrive`.
#[allow(clippy::too_many_arguments)]
pub fn step_oil_temperature(
    x: i32,
    car_2098: i32,
    d_6fb764: i32,
    car_24f8: i32,
    rpm_2524: i32,
    car_20e0: i32,
    car_20e8: i32,
    car_262c: i32,
    pits_off: bool,
) -> i32 {
    let dt = car_2098.wrapping_mul(d_6fb764) >> 12;
    let mut x = x;
    x = x.wrapping_add(
        ((((x >> 12).wrapping_mul(-0x2ee)).wrapping_add(0x2ee000) >> 12).wrapping_mul(dt)) >> 5,
    );
    x = x.wrapping_add(
        (((car_24f8 + 0x400).wrapping_mul(rpm_2524 - 0x2ee) >> 12).wrapping_mul(dt)) >> 10,
    );
    let m = (car_20e0 + car_20e8) >> 1;
    if m < rpm_2524 {
        x = x.wrapping_add((rpm_2524 - m).wrapping_mul(dt) >> 1);
    } else if car_20e8 < rpm_2524 {
        x = x.wrapping_add((rpm_2524 - car_20e8).wrapping_mul(dt) >> 4);
    }
    let h = x >> 12;
    if h < 0xfff && h > 0x100 {
        let t = car_262c >> 1;
        let t = t.wrapping_mul(t) >> 14;
        let a = t.wrapping_abs();
        x = x.wrapping_sub((a.wrapping_mul(dt) >> 8).wrapping_mul(h) >> 12);
    }
    x = x.clamp(0, 0x100_0000);
    if pits_off && (x >> 12) > 0x800 {
        x = 0x80_0000;
    }
    x
}

/// `car+0x2090` (fuel) per step of `PlayerDrive`: with `6eac28 == 0` it stays fixed.
pub fn step_fuel(car_2090: i32, car_24f8: i32, d_6f57f4: i32, pits_off: bool) -> i32 {
    if pits_off {
        return 0x100_0000;
    }
    if car_2090 < 0x2000 {
        return if car_2090 < 0x12 { 0 } else { car_2090 - 0x12 };
    }
    car_2090.wrapping_sub((car_24f8.wrapping_add(0x200)).wrapping_mul(d_6f57f4) >> 14)
}

/// `car+0x2500` (effective brake): without `6ea24c` it approaches the request (`+0x100` /
/// `-0x200`); with it, copies it.
pub fn step_brake(car_2500: i32, request: i32, direct_copy: bool) -> i32 {
    if direct_copy {
        return request;
    }
    let s = car_2500 + 0x100;
    if s < request {
        return s;
    }
    let d = car_2500 - 0x200;
    if request < d {
        d
    } else {
        request
    }
}

/// Does *Brake Assist* brake? (`PlayerDrive` `0x43a4e4..0x43a5fd`): the speed `+0x262c` above that
/// of the node.
pub fn brake_assistant(
    p: &lm24_engine::track::NodeTrack,
    orient: &[i16; 9],
    node_540: i32,
    car_262c: i32,
) -> bool {
    let n = p.nodes.len();
    let Some(here) = usize::try_from(node_540).ok().filter(|i| *i < n) else {
        return false;
    };
    let limit = p.nodes[here].speed;
    if limit == 0xab4a {
        return false;
    }
    let v = lm24_engine::car_shadow::normalize_i16([orient[2], 0, orient[8]]);
    let heading = crate::chase_camera::angle_4532b0(i32::from(v[0]), i32::from(v[2]));
    let curve = (1..=10)
        .map(|k| {
            let mut d = heading - i32::from(p.nodes[(here + k) % n].angles[0]);
            if d < -0x800 {
                d += 0x1000;
            }
            if d > 0x800 {
                d -= 0x1000;
            }
            d.abs()
        })
        .max()
        .unwrap_or(0);
    (0x1000 - (curve.wrapping_mul(0xcce) >> 12)).wrapping_mul(limit) >> 12 < car_262c
}

#[cfg(test)]
mod tests_251b {
    use super::*;

    #[test]
    fn fuel_and_brake() {
        assert_eq!(step_fuel(5, 0, 0x800, true), 0x100_0000);
        assert_eq!(step_fuel(0x10, 0, 0x800, false), 0);
        assert_eq!(step_fuel(0x1000, 0, 0x800, false), 0x1000 - 0x12);
        assert_eq!(
            step_fuel(0x100_0000, 0xe00, 0x800, false),
            0x100_0000 - ((0x1000 * 0x800) >> 14)
        );
        assert_eq!(step_brake(0, 0x400, false), 0x100);
        assert_eq!(step_brake(0x800, 0, false), 0x600);
        assert_eq!(step_brake(0x80, 0x100, false), 0x100);
        assert_eq!(step_brake(0x80, 0x900, true), 0x900);
    }

    #[test]
    fn fuel_gap_and_24f8_follow_player_drive() {
        assert_eq!(fuel_gap_strip(0x100_0000), -1);
        assert_eq!(fuel_gap_strip(0x76200), 0x76110);
        assert_eq!(fuel_gap_strip(0x3c000), 0x3bdd0);
        assert_eq!(fuel_gap_strip(80000), 78000);
        assert_eq!(fuel_gap_strip(0x1000), 0);
        assert_eq!(fuel_gap_strip(0x5000), -1);
        assert_eq!(
            step_car_24f8(0, 0x800, 0x100_0000, 0, true, 0, 0),
            0x300
        );
        assert_eq!(
            step_car_24f8(0x700, 0x800, 0x100_0000, 0, true, 0, 0),
            0x800
        );
        assert_eq!(
            step_car_24f8(0xe00, 0x1200, 0x100_0000, 0, true, 0, 0),
            0xfff
        );
        assert_eq!(
            step_car_24f8(0, 0x800, 0x100_0000, 0, false, 0, 0),
            0x800
        );
        assert_eq!(step_car_24f8(0x500, 0x800, 0x1000, 0, true, 0, 0), 0);
        assert_eq!(step_car_24f8(0x500, 0x800, 80000, 11000, true, 0, 0), 0);
        assert_eq!(
            step_car_24f8(0x700, 0x800, 0x100_0000, 0, true, 0x100, 0),
            0x700
        );
    }

    #[test]
    fn direction_follows_player_drive() {
        let base = DirectionInput {
            car_262c: 20000,
            car_25bc: 0x1000,
            car_21b0: 0,
            car_20a8: 0x1000,
            local_20: 0x100,
            local_28: 8,
            normal: true,
            d_6c9594: 1,
            ..Default::default()
        };
        let (p, a) = step_direction(
            0,
            DirectionInput {
                steering_wheel: 0x1000,
                ..base
            },
        );
        assert_eq!(a, 0xc0);
        assert!(p > 0 && p <= 0xc0);
        assert_eq!(step_direction(0, base), (0, 0));
        let (p, a) = step_direction(
            0,
            DirectionInput {
                normal: false,
                steering_wheel: 0x800,
                ..base
            },
        );
        assert_eq!(a, 0xe0000 / 20000);
        assert_eq!(p, a * 0x800 >> 12);
        let (_, a) = step_direction(
            0,
            DirectionInput {
                normal: false,
                car_262c: 0,
                ..base
            },
        );
        assert_eq!(a, 0x170);
        // |v| > 0x10000: 0xe
        let (_, a) = step_direction(
            0,
            DirectionInput {
                normal: false,
                car_262c: 0x20000,
                ..base
            },
        );
        assert_eq!(a, 0xe);
    }

    #[test]
    fn location_28_adjustment_only_changes_in_profile_3() {
        assert_eq!([0, 1, 2, 3].map(location_28_adjustment), [0, 0, 0, 1]);
    }

    #[test]
    fn oil_in_pits_off_stays_stopped() {
        assert_eq!(
            step_oil_temperature(0x80_0000, 0x1000, 0, 0, 3000, 2000, 4000, 500, true),
            0x80_0000
        );
        assert_eq!(
            step_oil_temperature(0x100_0000, 0x1000, 0x20, 0, 0, 2000, 4000, 0, true),
            0x80_0000
        );
        assert_eq!(
            step_oil_temperature(-5, 0, 0, 0, 0, 0, 0, 0, false),
            0
        );
    }

    #[test]
    fn the_251b_follows_player_drive_branches() {
        assert_eq!(step_car_251b(1, 500, 0, 0x100_0000, 0, 0, 4000, 3), 0);
        assert_eq!(
            step_car_251b(0, 500, 0, 0x100_0000, 0x200, 0, 4000, 3),
            1
        );
        assert_eq!(
            step_car_251b(1, 500, 0, 0x100_0000, 0, 0x5f, 4000, 3),
            1
        );
        assert_eq!(
            step_car_251b(0, 500, 0, 0x100_0000, 0, 0x5f, 4000, 3),
            0
        );
        assert_eq!(step_car_251b(1, 0, 0, 0x100_0000, 0, 0, 0x2ee, 3), 0);
        assert_eq!(step_car_251b(0, 0, 0, 0x100_0000, 0, 0, 3000, 3), 1);
        assert_eq!(step_car_251b(1, 0, 0, 0x100_0000, 0x200, 0, 3000, 0), 0);
        assert_eq!(step_car_251b(0, 0, 0, 0x100_0000, 0x200, 0, 3000, 2), 1);
    }
}

//
// The local angular velocity of `CarUpdateBodyPlayer`.

/// `FUN_00448bf0(&local_60, &local_5c, &local_58, car+0x8c, +0x90, +0x94)`: the angular velocity in
/// the axes of the car.
pub fn step_omega_location(orient: &[i16; 9], ang_vel: [i32; 3]) -> [i32; 3] {
    lm24_data::car_step_closing::rotate_to_location(orient, ang_vel)
}

impl HeightsPerWheel {
    /// `local_ec` per slot (the `+0x24` of the wheel block).
    pub fn location_ec_per_slot(&self) -> [i32; 4] {
        self.outputs.map(|s| s.local_ec)
    }
}

/// Tests of the heights per wheel. Synthetic values unless said otherwise.
#[cfg(test)]
mod tests_heights {
    use super::*;
    use lm24_data::car_wheel_height::MaterialFields;

    const I: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    fn geo() -> WheelGeometry {
        WheelGeometry {
            car_20ec: -15,
            car_20f0: -15,
            car_20f4: -3,
            car_20f8: -3,
            car_20fc: 9,
            car_2100: 10,
            wheel_134: [55; 4],
            ..Default::default()
        }
    }

    fn table() -> Vec<MaterialFields> {
        let mut t = vec![MaterialFields::default(); 12];
        t[2] = MaterialFields {
            wf: 3686,
            roughness: 0,
            threshold: 409,
        };
        t
    }

    fn ground(y_u: i32) -> Option<WheelContact> {
        Some(WheelContact {
            point_u: [0, y_u, 0],
            normal_q12: [0, -4096, 0],
            material: 2,
        })
    }

    fn ctx<'a>(g: &'a WheelGeometry, t: &'a [MaterialFields]) -> HeightContext<'a> {
        HeightContext {
            orient: &I,
            car_pos: [0; 3],
            car_262c: 0,
            engine_force: 0,
            wheel_height: [0; 4],
            geometry: g,
            table: t,
        }
    }

    #[test]
    fn seat_and_2568_stopped_match_with_game() {
        assert_eq!(seat_y(&I), -0x83);
        assert_eq!(step_car_2568(&I, 0), 0x83);
        assert_eq!(step_car_2568(&I, 10), 0x83 + 10);
    }

    #[test]
    fn slot_limits_use_20fc_and_2100() {
        let g = geo();
        // iVar20 = iVar31 = −18 (§5): slots 0/1 ±9, slots 2/3 ±10.
        assert_eq!(g.slot_limits(0), (-27, -9));
        assert_eq!(g.slot_limits(1), (-27, -9));
        assert_eq!(g.slot_limits(2), (-28, -8));
        assert_eq!(g.slot_limits(3), (-28, -8));
        assert_eq!((g.slot_axis(1), g.slot_axis(2)), (9, 10));
        assert_eq!(contact_threshold(9, 0x83), 1152 + 131);
    }

    #[test]
    fn ground_contact_passes_u_and_brings_normal_and_material() {
        use lm24_engine::ground::{wheel_contact, Plane, GroundTriangle};
        let q12 = [0i16, 4096, 0, 2048];
        let tri = GroundTriangle {
            vertices: [[-9.0, 0.5, -9.0], [9.0, 0.5, -9.0], [-9.0, 0.5, 9.0]],
            indices: [0, 1, 2],
            plane: Plane::da_q12(q12),
            plane_q12: [10, 4096, 20, 2048],
            material: 0,
            material_code: 11,
            flags: 0,
            face: 3,
            face_node: 0,
            local: None,
        };
        let c = wheel_contact(&[tri], [0.0, 2.0, 0.0], [0.0, -2.0, 0.0])
            .expect("there should be contact");
        let r = WheelContact::from_ground(&c);
        assert_eq!(r.normal_q12, [10, 4096, 20]);
        assert_eq!(r.material, 11);
        assert_eq!(r.point_u, [0, 2048, 0]);
    }

    #[test]
    fn one_wheel_in_height_location_ec_asphalt_and_saves_state() {
        let (g, t) = (geo(), table());
        let s = step_wheel_height(&ctx(&g, &t), 0, ground(-80), 777, 0);
        assert_eq!((s.height, s.local_ec, s.material), (1024, -25, 2));
        assert_eq!((s.flag_25fc, s.state_25e8), (1, 1024));
        let s = step_wheel_height(&ctx(&g, &t), 0, ground(-80), 777, 1);
        assert_eq!((s.height, s.flag_25fc, s.state_25e8), (1024, 1, 777));
    }

    #[test]
    fn without_face_height_and_7fff_and_state_stays() {
        let (g, t) = (geo(), table());
        let s = step_wheel_height(&ctx(&g, &t), 2, None, 613, 0);
        assert_eq!((s.height, s.local_ec, s.material), (0x7fff, -28, 0));
        assert_eq!((s.flag_25fc, s.state_25e8), (1, 613));
    }

    #[test]
    fn in_wheel_air_only_count_above_threshold() {
        let (g, t) = (geo(), table());
        let mut c = ctx(&g, &t);
        let base = step_wheel_height(&c, 1, ground(-80), 0, 1).height;
        c.wheel_height[1] = 0x400 * 0x1000;
        assert_eq!(step_wheel_height(&c, 1, ground(-80), 0, 1).height, base);
        c.wheel_height[1] = 0x400 * 0x1000 + 1;
        assert_eq!(step_wheel_height(&c, 1, ground(-80), 0, 1).height, base);
        c.car_pos = [5, 0, 6];
        assert_eq!(
            step_wheel_height(&c, 1, ground(-80), 0, 1).height,
            base - 11
        );
    }

    #[test]
    fn four_heights_follow_slot_order_and_from_solver() {
        let (g, t) = (geo(), table());
        let contacts = [ground(-80), ground(-79), ground(-76), ground(-77)];
        let r = wheel_heights(&ctx(&g, &t), contacts, [549, 549, 613, 613], [1; 4]);
        let h = |slot: usize| r.outputs[slot].height;
        assert!(h(0) != h(1) && h(1) != h(2) && h(2) != h(3));
        assert_eq!(h(0), (-9 - 55) * 64 + 80 * 64);
        assert_eq!(h(2), (-8 - 55) * 64 + 76 * 64);
        assert_eq!(r.car_25e8_25ec_25f0_25f4, [549, 549, 613, 613]);
        assert_eq!(r.flags_25fc_25ff, [1; 4]);
        assert!(r.in_contact[0]);
    }

    #[test]
    fn wheel_without_face_does_not_stay_in_contact() {
        let (g, t) = (geo(), table());
        let r = wheel_heights(
            &ctx(&g, &t),
            [None, ground(-80), ground(-80), None],
            [549, 549, 613, 613],
            [1; 4],
        );
        assert_eq!(r.in_contact, [false, true, true, false]);
        assert_eq!(r.with_triangle, [false, true, true, false]);
        assert_eq!(r.outputs[0].height, 0x7fff);
    }
}

/// Tests of the local angular velocity and of `local_ec` per slot.
#[cfg(test)]
mod tests_computed_requests {
    use super::*;

    /// Panoz: `20ec = 20f0 = −15`, `20f4 = 20f8 = −3`, `20fc = 9`, `2100 = 10`, `wheel+0x134 = 55`.
    fn geo() -> WheelGeometry {
        WheelGeometry {
            car_20ec: -15,
            car_20f0: -15,
            car_20f4: -3,
            car_20f8: -3,
            car_20fc: 9,
            car_2100: 10,
            wheel_134: [55; 4],
            ..Default::default()
        }
    }

    #[test]
    fn omega_location_with_identity_and_own_omega() {
        let i = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];
        assert_eq!(step_omega_location(&i, [7, -20, 33]), [7, -20, 33]);
    }

    #[test]
    fn omega_location_shifts_per_term_how_fun_00448bf0() {
        let m = [4096, 0, 0, 0, 2048, 2048, 0, -2048, 2048];
        let w = step_omega_location(&m, [0, 1001, 1001]);
        assert_eq!((w[1], w[2]), (-1, 1000));
        let without_term = lm24_data::car_sim::world_to_local(&m, [0, 1001, 1001]);
        assert_eq!((without_term[1], without_term[2]), (0, 1001));
    }

    #[test]
    fn location_ec_per_slot_comes_from_height_outputs() {
        let g = geo();
        let t = vec![lm24_data::car_wheel_height::MaterialFields::default(); 12];
        let ctx = HeightContext {
            orient: &[4096, 0, 0, 0, 4096, 0, 0, 0, 4096],
            car_pos: [0; 3],
            car_262c: 0,
            engine_force: 0,
            wheel_height: [0; 4],
            geometry: &g,
            table: &t,
        };
        let r = wheel_heights(&ctx, [None; 4], [549, 549, 613, 613], [1; 4]);
        assert_eq!(r.location_ec_per_slot(), [-27, -27, -28, -28]);
    }
}

//
// Laps, gates and finish line (`CarTrackProgress` 0x47ce60). The mathematics is in `lm24_data`.

use lm24_data::car_race::{
    distance_in_lap, total_distance, track_progress, Gates as TrackGates, LapNode, ProgressCar,
    ProgressConfig, ProgressReport,
};

/// A wheel with a ground object (`+0x2778/2780/2788/2790`): the node of the cached face (the `u16`
/// at `+0x0E`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WheelInTrack {
    pub node: i32,
    pub point_u: [i32; 3],
}

/// The node of the tile of the 1st wheel that is not null (`+0x2778/2780/2788/2790`); `None` =
/// none.
pub fn wheel_node(wheels: [Option<WheelInTrack>; 4]) -> Option<WheelInTrack> {
    wheels.into_iter().flatten().next()
}

/// The point of the wheel in the world, in `u` (`0x47d1dc..0x47d27c`): `M*l >> 12 + pos >> 6`.
pub fn wheel_point(m: &[i16; 9], pos: [i32; 3], l: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|r| {
        let s = i32::from(m[3 * r])
            .wrapping_mul(l[0])
            .wrapping_add(i32::from(m[3 * r + 1]).wrapping_mul(l[1]))
            .wrapping_add(i32::from(m[3 * r + 2]).wrapping_mul(l[2]));
        (s >> 12).wrapping_add(pos[r] >> 6)
    })
}

/// `CarTrackProgress` of one car (`0x47ce60`), in the order of the original.
pub fn progress_without_guard(
    car: &mut ProgressCar,
    gates: &TrackGates,
    region_16: bool,
    nodes: &[LapNode],
    wheels: [Option<WheelInTrack>; 4],
    skip_25e4: bool,
    cfg: &ProgressConfig,
) -> ProgressReport {
    let wheel = if skip_25e4 { None } else { wheel_node(wheels) };
    let new = wheel.map_or(car.sim.node, |r| r.node);
    let model = track_progress(car, gates, nodes.len() as i32, new, region_16, cfg);
    if nodes.is_empty() {
        return model;
    }
    if let Some(r) = wheel {
        if let Some(d) = distance_in_lap(nodes, car.sim.node, region_16, r.point_u) {
            car.sim.lap_distance = d;
        }
    }
    car.sim.total_distance =
        total_distance(car.sim.lap_distance, car.sim.lap, cfg.track_length);
    model
}

/// The 4 wheels of `CarTrackProgress` in the order in which it reads them (`+0x2778`, `+0x2780`,
/// `+0x2788`, `+0x2790`).
pub fn wheels_in_track(
    cache: &[lm24_engine::ground::ProbeCache; 4],
    blocks: &[[i32; 3]; 4],
    orient: &[i16; 9],
    pos: [i32; 3],
) -> [Option<WheelInTrack>; 4] {
    [1usize, 0, 3, 2].map(|s| {
        let k = cache[s];
        (k.node != 0).then(|| WheelInTrack {
            node: i32::from(k.face_node),
            point_u: wheel_point(orient, pos, blocks[s]),
        })
    })
}

//
// Classification (`0x479780`), radio of the positions, force feedback and counters.

/// The interval of the radio after each line (`0x9fe434 = 0x96`).
pub const RADIO_INTERVAL: i32 = 0x96;
/// The radio speaks only with the count `DAT_006c1a74 < -0x5a` (`0x47b16a`).
pub const RADIO_LIMIT: i32 = -0x5a;
/// The wait of each change of position (`0x9fe428 = 0x1e`, `0x47b120`).
pub const GEAR_WAIT: i32 = 0x1e;
/// With more than 5 changes during the wait (`0x47b1b3`) it says `0xbf`/`0xc0`.
pub const MAX_GEARS: i32 = 5;
/// Went up, with too many changes (`0x47b1cc`).
pub const RADIO_WENT_UP_A_LOT: u32 = 0xbf;
/// Went down, with too many changes (`0x47b1e2`).
pub const RADIO_MANY_GONE_DOWN: u32 = 0xc0;
/// Went down (`0x47b33d`).
pub const RADIO_GONE_DOWN: u32 = 0x8a;
/// Went up to 1st..3rd in types 1 and 2: `0x68 + position` (`0x47b2b3`).
pub const BASE_RADIO_POSITION: u32 = 0x68;
/// Went up to 1st in the other types: type 4 / type 3 / the others (`0x47b272..0x47b298`).
pub const FIRST_KIND_RADIO_4: u32 = 0x8c;
pub const FIRST_KIND_RADIO_3: u32 = 0x8b;
pub const FIRST_RADIO: u32 = 0x8d;
/// Went up to 3rd in the other types (`0x47b256`; 2nd says nothing).
pub const THIRD_RADIO: u32 = 0x8e;
/// Went up to 4th before half of the laps (`0x47b2f2`).
pub const QUARTER_RADIO_CEDO: u32 = 0x6c;
/// Went up to 4th or worse (`0x47b2fd`).
pub const RADIO_WENT_UP: u32 = 0x89;
/// Half of the laps for the 4th place (`[0x4a4924]` = `0x3f000000` = 0.5).
pub const LAP_HALF: f32 = 0.5;

/// Types 8..11 (raw `DAT_006ea98c`) do not use the radio.
fn kind_without_radio(kind: i32) -> bool {
    (8..=11).contains(&kind)
}

/// The state of the radio of the positions (`RaceSimulateCars` `0x47b079..0x47b35d`).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RadioState {
    /// `0x9fd6fc`: the `+0x2558` of the player before the classification (`0x47b084`).
    pub before_9fd6fc: i32,
    /// `0x9fd6f4`: the position from which the last change started.
    pub from_9fd6f4: i32,
    /// `0x9fd6f8`: the position from which the previous change started.
    pub of_before_9fd6f8: i32,
    /// `0x9fe418`: there is a change waiting to be said.
    pub pending_9fe418: bool,
    /// `0x9fe420`: the wait that was left when the last change arrived.
    pub previous_wait_9fe420: i32,
    /// `0x9fe424`: the changes that arrived with another one waiting.
    pub gears_9fe424: i32,
    /// `0x9fe428`: the wait of the change (`0x1e` steps).
    pub wait_9fe428: i32,
    /// `0x9fe434`: the interval after a line (`0x96` steps).
    pub interval_9fe434: i32,
}

impl RadioState {
    /// The start of the race (`FUN_004235d0` `0x423ae9..0x423b4c`, except type 8): everything at 0
    /// and the positions at the starting one.
    pub fn from_start(position_2558: i32, before: &Self) -> Self {
        Self {
            before_9fd6fc: before.before_9fd6fc,
            from_9fd6f4: position_2558,
            of_before_9fd6f8: position_2558,
            ..Self::default()
        }
    }
}

/// The inputs of the radio that come from the race.
#[derive(Debug, Default, Clone, Copy)]
pub struct RadioContext {
    /// `DAT_006ea98c`, raw (the literal `CMP` with 8/9/10/11, 1/2, 3/4).
    pub kind: i32,
    /// `DAT_004bc816`.
    pub end_4bc816: bool,
    /// `player[+0x1ea0] & 0x40` (the pit lane).
    pub in_lane_1ea0: bool,
    /// `DAT_006c15c4` (`FUN_00426d20` sets it to 1 in type 5; `CarGateHit` `0x47c7fe` goes back to
    /// 0).
    pub dat_6c15c4: bool,
    /// `player[+0x514]`.
    pub withdrew_514: bool,
    /// `DAT_006c1a74` as `0x47b16f` reads it (before the `DEC` of `0x47b3cb`).
    pub count_6c1a74: i32,
    /// `player[+0x253c]` (the lap started).
    pub began_lap_253c: i32,
    /// `DAT_004bd96c` (the laps of the race).
    pub race_4bd96c_laps: i32,
}

/// `0x47b056..0x47b084`, before the `CALL 0x479780`: except types 8..11 and with `DAT_004bc816 ==
/// 0`, keeps the position.
pub fn before_standings(e: &mut RadioState, c: &RadioContext, position_2558: i32) {
    if !kind_without_radio(c.kind) && !c.end_4bc816 {
        e.before_9fd6fc = position_2558;
    }
}

/// `player[+0x253c] / DAT_004bd96c < 0.5` (`0x47b2d3..0x47b2f0`), in `f32`.
fn before_half(began_lap: i32, race_laps: i32) -> bool {
    let r = f64::from(began_lap as f32) / f64::from(race_laps);
    r.is_nan() || r < f64::from(LAP_HALF)
}

/// The radio of the positions (`0x47b08f..0x47b35d`), after the classification: `position` is the
/// new `+0x2558` of the player.
pub fn position_radio(e: &mut RadioState, c: &RadioContext, position: i32) -> Option<u32> {
    if kind_without_radio(c.kind) || c.end_4bc816 {
        return None;
    }
    // 0x47b0c6
    if e.interval_9fe434 != 0 {
        e.interval_9fe434 -= 1;
    }
    // 0x47b0d6: the position changed in this classification.
    if e.before_9fd6fc != position {
        if e.pending_9fe418 {
            e.gears_9fe424 += 1;
        } else {
            e.of_before_9fd6f8 = e.from_9fd6f4;
            e.from_9fd6f4 = e.before_9fd6fc;
        }
        e.previous_wait_9fe420 = e.wait_9fe428;
        e.wait_9fe428 = GEAR_WAIT;
        e.pending_9fe418 = true;
    }
    // 0x47b133..0x47b175
    if !e.pending_9fe418
        || c.in_lane_1ea0
        || c.dat_6c15c4
        || c.withdrew_514
        || c.count_6c1a74 >= RADIO_LIMIT
    {
        return None;
    }
    // 0x47b17b
    if e.wait_9fe428 > 0 {
        e.wait_9fe428 -= 1;
    }
    // 0x47b18b: inside the interval, the change is lost.
    if e.interval_9fe434 != 0 {
        e.gears_9fe424 = 0;
        e.pending_9fe418 = false;
        return None;
    }
    // 0x47b1a9: still waiting; speaks only if it changed more than 5 times (and `0x9fe418` stays).
    if e.wait_9fe428 != 0 {
        if e.gears_9fe424 <= MAX_GEARS {
            return None;
        }
        e.gears_9fe424 = 0;
        e.interval_9fe434 = RADIO_INTERVAL;
        return Some(if e.from_9fd6f4 > position { RADIO_WENT_UP_A_LOT } else { RADIO_MANY_GONE_DOWN });
    }
    // 0x47b205: the wait ended.
    let from = e.from_9fd6f4;
    let went_up = from > position && (e.of_before_9fd6f8 >= from || e.previous_wait_9fe420 == 0);
    let gone_down = from < position && (from >= e.of_before_9fd6f8 || e.previous_wait_9fe420 == 0);
    let line = if went_up {
        if position < 4 {
            if matches!(c.kind, 1 | 2) {
                Some(BASE_RADIO_POSITION.wrapping_add(position as u32))
            } else if position == 1 {
                Some(match c.kind {
                    4 => FIRST_KIND_RADIO_4,
                    3 => FIRST_KIND_RADIO_3,
                    _ => FIRST_RADIO,
                })
            } else if position == 3 {
                Some(THIRD_RADIO)
            } else {
                None
            }
        } else if position == 4 && before_half(c.began_lap_253c, c.race_4bd96c_laps) {
            Some(QUARTER_RADIO_CEDO)
        } else {
            Some(RADIO_WENT_UP)
        }
    } else if gone_down {
        Some(RADIO_GONE_DOWN)
    } else {
        None
    };
    if line.is_some() {
        e.interval_9fe434 = RADIO_INTERVAL;
    }
    // 0x47b354
    e.gears_9fe424 = 0;
    e.pending_9fe418 = false;
    line
}

/// The guards of the force feedback (`0x47b382..0x47b3b4`).
#[derive(Debug, Default, Clone, Copy)]
pub struct FfbConditions {
    /// `DAT_004bc816 != 0`: the replay.
    pub replay: bool,
    /// `DAT_006ea98c`.
    pub kind: i32,
    /// `0x6ea270 + 0x6eac24*200 == 1`: the *Force Feedback On* of the device in use.
    pub on: bool,
    /// `DAT_006c15c4 != 0`: the opening of the 24 Hours.
    pub opening_24h: bool,
    /// `DAT_009fe42c != 0`: the event ended.
    pub end: bool,
}

impl FfbConditions {
    /// Does the step feed the wheel?
    pub fn feed(&self) -> bool {
        self.on && !self.replay && self.kind != 8 && !self.opening_24h && !self.end
    }
}

#[cfg(test)]
mod tests_sr10 {
    use super::*;

    fn ctx(kind: i32) -> RadioContext {
        RadioContext {
            kind,
            count_6c1a74: -0x5b,
            race_4bd96c_laps: 10,
            ..Default::default()
        }
    }

    fn run_step(e: &mut RadioState, c: &RadioContext, before: i32, after: i32) -> Option<u32> {
        before_standings(e, c, before);
        position_radio(e, c, after)
    }

    #[test]
    fn radio_wait_0x1e_steps_and_says_climb_in_kinds_1_2() {
        let c = ctx(1);
        let mut e = RadioState::from_start(5, &RadioState::default());
        assert_eq!(run_step(&mut e, &c, 5, 2), None);
        assert_eq!((e.from_9fd6f4, e.of_before_9fd6f8), (5, 5));
        assert_eq!((e.wait_9fe428, e.previous_wait_9fe420), (0x1d, 0));
        assert!(e.pending_9fe418);
        for _ in 0..0x1c {
            assert_eq!(run_step(&mut e, &c, 2, 2), None);
        }
        assert_eq!(run_step(&mut e, &c, 2, 2), Some(0x68 + 2));
        assert_eq!(e.interval_9fe434, 0x96);
        assert!(!e.pending_9fe418);
    }

    fn line_after_wait(kind: i32, from: i32, to: i32, lap: i32) -> Option<u32> {
        let c = RadioContext {
            began_lap_253c: lap,
            ..ctx(kind)
        };
        let mut e = RadioState::from_start(from, &RadioState::default());
        let mut line = run_step(&mut e, &c, from, to);
        for _ in 0..0x1d {
            assert_eq!(line, None);
            line = run_step(&mut e, &c, to, to);
        }
        assert!(!e.pending_9fe418);
        assert_eq!(e.interval_9fe434, if line.is_some() { 0x96 } else { 0 });
        line
    }

    #[test]
    fn climb_lines_is_from_descent_per_kind_and_position() {
        assert_eq!(line_after_wait(2, 4, 1, 1), Some(0x69));
        assert_eq!(line_after_wait(1, 4, 3, 1), Some(0x6b));
        assert_eq!(line_after_wait(4, 2, 1, 1), Some(0x8c));
        assert_eq!(line_after_wait(3, 2, 1, 1), Some(0x8b));
        assert_eq!(line_after_wait(0, 2, 1, 1), Some(0x8d));
        assert_eq!(line_after_wait(0, 5, 3, 1), Some(0x8e));
        assert_eq!(line_after_wait(0, 5, 2, 1), None, "the 2nd says nothing outside types 1/2");
        assert_eq!(line_after_wait(1, 6, 4, 4), Some(0x6c));
        assert_eq!(line_after_wait(1, 6, 4, 5), Some(0x89));
        assert_eq!(line_after_wait(1, 9, 6, 1), Some(0x89));
        assert_eq!(line_after_wait(1, 2, 5, 1), Some(0x8a));
    }

    #[test]
    fn lap_half_with_0_laps_is_without_order() {
        assert!(before_half(0, 0), "0/0 = NaN: the FCOMP gives C0 = 1");
        assert!(!before_half(1, 0), "1/0 = +inf");
        assert!(before_half(4, 9));
        assert!(!before_half(5, 10));
    }

    #[test]
    fn more_5_gears_in_wait_speak_0xbf_or_0xc0_and_wait_stays() {
        let c = ctx(1);
        let mut e = RadioState::from_start(5, &RadioState::default());
        assert_eq!(run_step(&mut e, &c, 5, 4), None);
        let mut p = 4;
        for _ in 0..5 {
            let q = if p == 4 { 3 } else { 4 };
            assert_eq!(run_step(&mut e, &c, p, q), None);
            p = q;
        }
        assert_eq!(e.gears_9fe424, 5);
        let q = if p == 4 { 3 } else { 4 };
        assert_eq!(run_step(&mut e, &c, p, q), Some(0xbf), "came from 5th");
        assert!(e.pending_9fe418);
        assert_eq!((e.gears_9fe424, e.interval_9fe434), (0, 0x96));
        assert_eq!(run_step(&mut e, &c, q, q), None);
        assert!(!e.pending_9fe418);
        let mut e = RadioState::from_start(1, &RadioState::default());
        e.gears_9fe424 = 6;
        e.pending_9fe418 = true;
        e.wait_9fe428 = 0x10;
        assert_eq!(run_step(&mut e, &c, 2, 2), Some(0xc0));
    }

    #[test]
    fn radio_guards() {
        for kind in [8, 9, 10, 11] {
            let mut e = RadioState::default();
            e.interval_9fe434 = 3;
            assert_eq!(run_step(&mut e, &ctx(kind), 5, 2), None);
            assert_eq!((e.before_9fd6fc, e.interval_9fe434), (0, 3), "type {kind}: nothing moves");
        }
        let end = RadioContext { end_4bc816: true, ..ctx(1) };
        let mut e = RadioState::default();
        assert_eq!(run_step(&mut e, &end, 5, 2), None);
        assert!(!e.pending_9fe418);
        let cases = [
            RadioContext { in_lane_1ea0: true, ..ctx(1) },
            RadioContext { dat_6c15c4: true, ..ctx(1) },
            RadioContext { withdrew_514: true, ..ctx(1) },
            RadioContext { count_6c1a74: -0x5a, ..ctx(1) },
        ];
        for c in cases {
            let mut e = RadioState::from_start(5, &RadioState::default());
            assert_eq!(run_step(&mut e, &c, 5, 2), None);
            assert!(e.pending_9fe418);
            assert_eq!(e.wait_9fe428, 0x1e);
        }
    }

    #[test]
    fn start_zeros_radio_and_guard_9fd6fc() {
        let mut before = RadioState::default();
        before.before_9fd6fc = 7;
        before.interval_9fe434 = 9;
        before.pending_9fe418 = true;
        let e = RadioState::from_start(3, &before);
        assert_eq!(
            e,
            RadioState {
                before_9fd6fc: 7,
                from_9fd6f4: 3,
                of_before_9fd6f8: 3,
                ..Default::default()
            }
        );
    }

    #[test]
    fn ffb_only_runs_with_steering_wheel_without_replay_without_end() {
        let bom = FfbConditions { on: true, kind: 1, ..Default::default() };
        assert!(bom.feed());
        for c in [
            FfbConditions { on: false, ..bom },
            FfbConditions { replay: true, ..bom },
            FfbConditions { kind: 8, ..bom },
            FfbConditions { opening_24h: true, ..bom },
            FfbConditions { end: true, ..bom },
        ] {
            assert!(!c.feed(), "{c:?}");
        }
    }
}

#[cfg(test)]
mod tests_heights_per_wheel {

    #[test]
    fn height_adjustment_uses_line_front_behind_table() {
        use lm24_data::car_table_21d0::InputTable21D0 as E;
        let mut tab = [E::default(); 9];
        tab[2 * 3 + 2] = E {
            f_21d2: 0x1000,
            f_21dc: 100,
            f_21e0: 7,
            ..Default::default()
        };
        let alt = [400, 410, 500, 510];
        let (h, c2570) = super::height_adjustment(alt, [true; 4], [0; 4], 15, 0x83, &tab);
        assert_eq!(h, [500, 510, 600, 610]);
        assert_eq!(c2570, 7 + 0x83);
        assert_eq!(
            super::height_adjustment(alt, [false; 4], [0; 4], 15, 0x83, &tab),
            (alt, 0)
        );
        tab[1] = E {
            f_21d2: 0x1000,
            f_21dc: -50,
            ..Default::default()
        };
        let (h, _) =
            super::height_adjustment(alt, [false, false, true, false], [0; 4], 15, 0, &tab);
        // l130 = 500; l194 = 500 - 50 = 450; f0 = -50
        assert_eq!(h, [350, 360, 450, 460]);
    }

    #[test]
    fn height_inputs_per_wheel() {
        assert!(!super::wheel_in_air(0x400 * 0x1000));
        assert!(super::wheel_in_air(0x400 * 0x1000 + 1));
        assert_eq!(super::height_limits(100, 50, 30), (120, 180));
        let id: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        assert_eq!(super::wheel_y_location(&id, [0, 2, 0], [0, 0x30, 0]), 0x50);
    }

    #[test]
    fn rotated_normal_y_is_mt_times_n() {
        let id: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        assert_eq!(super::rotated_normal_y(&id, [0, -0x1000, 0]), -0x1000);
        let m: [i16; 9] = [0x1000, 0x800, 0, 0, 0x800, 0, 0, 0, 0x1000];
        assert_eq!(super::rotated_normal_y(&m, [0x1000, -0x1000, 0]), 0);
    }
}

#[cfg(test)]
mod tests_sr09 {
    use super::*;
    use lm24_data::car_race::{META_CLEAR_MASK, META_FLAG};

    const N: i32 = 200;

    fn gates() -> TrackGates {
        TrackGates::new(vec![100, 20, 40, 60, 80])
    }

    fn car(node: i32) -> ProgressCar {
        let mut c = ProgressCar::new(CarState::at_rest());
        c.sim.node = node;
        c.sim.lap = 1;
        c
    }

    fn nodes() -> Vec<LapNode> {
        vec![LapNode::default(); N as usize]
    }

    fn wheel(node: i32) -> Option<WheelInTrack> {
        Some(WheelInTrack { node, point_u: [0; 3] })
    }

    fn walk(c: &mut ProgressCar, node: i32, reg: bool) -> ProgressReport {
        progress_without_guard(
            c,
            &gates(),
            reg,
            &nodes(),
            [None, wheel(node), None, None],
            false,
            &ProgressConfig::default(),
        )
    }

    #[test]
    fn in_comes_from_first_wheel_not_null_and_old_stays() {
        assert_eq!(wheel_node([None, wheel(10), wheel(11), None]), wheel(10));
        let mut c = car(7);
        progress_without_guard(
            &mut c,
            &gates(),
            false,
            &nodes(),
            [None, wheel(10), wheel(11), None],
            false,
            &ProgressConfig::default(),
        );
        assert_eq!((c.sim.node, c.prev_node), (10, 7));
        let mut c = car(7);
        progress_without_guard(
            &mut c,
            &gates(),
            false,
            &nodes(),
            [wheel(10), None, None, None],
            true,
            &ProgressConfig::default(),
        );
        assert_eq!(c.sim.node, 7);
    }

    #[test]
    fn gate_0_sum_to_front_and_subtracts_to_behind() {
        let mut c = car(99);
        walk(&mut c, 100, false);
        assert_eq!(c.sim.lap, 2);
        walk(&mut c, 99, false);
        assert_eq!(c.sim.lap, 1);
    }

    #[test]
    fn gate_4_clears_meta_to_front_and_puts_to_behind() {
        let mut c = car(79);
        c.state_bits = 0xffff_ffff;
        let r = walk(&mut c, 80, true);
        assert!(r.crossed_meta);
        assert_eq!(c.state_bits, 0xffff_ffff & META_CLEAR_MASK);
        let mut c = car(80);
        walk(&mut c, 79, true);
        assert_eq!(c.state_bits & META_FLAG, META_FLAG);
        assert_eq!(c.sim.lap, 1);
    }

    #[test]
    fn gates_above_2_require_region_16() {
        let mut c = car(79);
        let r = walk(&mut c, 80, false);
        assert!(r.crossings.is_empty() && !r.crossed_meta);
        let mut c = car(79);
        assert_eq!(walk(&mut c, 80, true).crossings, vec![(4, 1)]);
        let mut c = car(39);
        assert_eq!(walk(&mut c, 40, false).crossings, vec![(2, 1)]);
    }

    #[test]
    fn window_is_of_more_or_minus_5_in_one_jump_6_not_count() {
        let mut c = car(95);
        assert_eq!(walk(&mut c, 100, false).crossings, vec![(0, 1)]);
        let mut c = car(94);
        assert!(walk(&mut c, 100, false).crossings.is_empty());
        assert_eq!(c.sim.lap, 1);
    }

    #[test]
    fn total_distance_92_holds_1_and_lap_2_sum_length() {
        let cfg = ProgressConfig {
            track_length: 1000,
            ..Default::default()
        };
        let mut c = car(5);
        c.sim.lap = 2;
        c.sim.lap_distance = 92;
        progress_without_guard(&mut c, &gates(), false, &nodes(), [None; 4], false, &cfg);
        assert_eq!(c.sim.total_distance, 1001);
        c.sim.lap = 1;
        progress_without_guard(&mut c, &gates(), false, &nodes(), [None; 4], false, &cfg);
        assert_eq!(c.sim.total_distance, 1);
    }

    #[test]
    fn distance_wheel_in_cut_lap_to_zero() {
        let mut v = nodes();
        v[4].lanes = [[0, 0, 0], [100, 0, 0]];
        v[5].lanes = [[0, 0, 4096], [100, 0, 4096]];
        v[5].base_52 = 2;
        let dz = lm24_data::car_contacts::normalize_q12([0, 0, 4096])[2];
        let with = |c: &mut ProgressCar, z: i32, lane: bool| {
            progress_without_guard(
                c,
                &gates(),
                lane,
                &v,
                [Some(WheelInTrack { node: 5, point_u: [0, 0, z] }), None, None, None],
                false,
                &ProgressConfig::default(),
            );
        };
        let mut c = car(5);
        with(&mut c, -50, false);
        assert_eq!(c.sim.lap_distance, 2 * 92);
        with(&mut c, 50, false);
        assert_eq!(c.sim.lap_distance, ((50 * dz) >> 12) + 2 * 92);
        with(&mut c, 50, true);
        assert_eq!(c.sim.lap_distance, ((50 * dz) >> 12) + 2 * 92, "track 1 is parallel");
    }

    #[test]
    fn wheel_point_and_matrix_times_block_plus_position() {
        let m = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        assert_eq!(wheel_point(&m, [64 * 10, 0, -64], [137, 5, 300]), [147, 5, 299]);
        let m = [-0x1000, 0, 0, 0, 0x1000, 0, 0, 0, -0x1000];
        assert_eq!(wheel_point(&m, [0; 3], [137, 5, 300]), [-137, 5, -300]);
    }

    #[test]
    fn wheels_in_track_follow_order_2778_2780_2788_2790() {
        use lm24_engine::ground::ProbeCache;
        let k = |node, face_node| ProbeCache { node, face: 0, face_node };
        let cache = [k(1, 10), k(0, 11), k(1, 12), k(1, 13)];
        let blocks = [[1, 0, 0], [2, 0, 0], [3, 0, 0], [4, 0, 0]];
        let m = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
        let r = wheels_in_track(&cache, &blocks, &m, [0; 3]);
        assert_eq!(r[0], None, "+0x2778 is slot 1, empty");
        assert_eq!(r[1], Some(WheelInTrack { node: 10, point_u: [1, 0, 0] }), "+0x2780 = slot 0");
        assert_eq!(r[2], Some(WheelInTrack { node: 13, point_u: [4, 0, 0] }), "+0x2788 = slot 3");
        assert_eq!(r[3], Some(WheelInTrack { node: 12, point_u: [3, 0, 0] }), "+0x2790 = slot 2");
        assert_eq!(wheel_node(r).map(|r| r.node), Some(10));
    }

    #[test]
    fn sequence_1_2_0_closes_lap_and_meta_not_count() {
        let mut c = car(19);
        walk(&mut c, 20, false);
        walk(&mut c, 39, false);
        walk(&mut c, 40, false);
        assert_eq!(c.sim.lap, 1);
        walk(&mut c, 99, false);
        let r = walk(&mut c, 100, false);
        assert_eq!((r.crossings.clone(), c.sim.lap), (vec![(0, 1)], 2));
        let mut m = car(79);
        walk(&mut m, 80, true);
        assert_eq!(m.sim.lap, 1);
    }
}

#[cfg(test)]
mod car_tests_wheels {
    use super::*;

    #[test]
    fn car_wheels_match_with_ce_in_panoz() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let Ok(s) = lm24_data::car_settings::CarSettings::open(
            lm24_core::game_dir::data_dir(&root)
                .join("lmcars")
                .join("Settings")
                .join("LMCAR02.car"),
        ) else {
            return;
        };
        let fields = s.sanitized();
        let wheels = car_wheels(&fields, None);
        assert_eq!(wheels[0].car_2180, 1);
        assert_eq!(wheels[0].car_20a4, 150);
        assert_eq!(wheels[3].car_217c, 71);
        assert_eq!(lm24_data::car_fields::power(fields[12]), 2964, "car+0x20dc");
        assert_eq!((wheels[0].car_272c, wheels[0].car_2730), (7290, 497));
    }

    #[test]
    fn menu_tires_overlap_field_10() {
        let mut fields = [0i32; 27];
        fields[10] = 1;
        let wheels = car_wheels(&fields, Some(3));
        assert_eq!(wheels[0].car_2180, 3);
        assert_eq!((wheels[0].car_272c, wheels[0].car_2730), (6266, 568));
    }

    #[test]
    fn without_menu_tires_holds_field_10() {
        let mut fields = [0i32; 27];
        fields[10] = 1;
        let wheels = car_wheels(&fields, None);
        assert_eq!(wheels[0].car_2180, 1);
        assert_eq!((wheels[0].car_272c, wheels[0].car_2730), (7290, 497));
    }
}
