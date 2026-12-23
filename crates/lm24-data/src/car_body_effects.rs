//! Body effects of `CarUpdateBodyPlayer` (`0x43a6a0`): tyre smoke, splashes and the rolling sound.
//! Pure functions; `RandModulo` is a parameter and the order of the draws is the original's (x, y,
//! z of each point).

use crate::car_wheel_effects::{smoke_point, splash_point};
pub use crate::car_tire::{tail, TailInput, TailOutput};

/// An effect requested from the engine, with its final position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// `SpawnWheelSmoke(car, pos)`.
    Smoke([i32; 3]),
    /// `SpawnWheelSmoke2(car, pos)`.
    Smoke2([i32; 3]),
    /// `SpawnWheelSpray(car, pos)`.
    Spray([i32; 3]),
    /// `SpawnSurfaceEffect(car, pos, kind, bVar55)`.
    Surface {
        pos: [i32; 3],
        kind: i32,
        smoke: bool,
    },
}

/// Inputs of the smoke and splashes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectInput {
    /// `car+0x1e9c` != 0 (l.1907).
    pub f1e9c: bool,
    /// `car+0x1e9d` != 0 (l.1949).
    pub f1e9d: bool,
    /// `car+0x206c/70/74` (smoke base).
    pub base_smoke: [i32; 3],
    /// Matrix `car+0xa4,a6,a8,aa,ac,ae,b0,b2,b4` (row by row).
    pub matrix: [i16; 9],
    /// `car+0x18/1c/20` (before `>> 6`).
    pub pos_18_1c_20: [i32; 3],
    /// `DAT_006eade4` (l.1989).
    pub mode_eade4: i32,
    /// `car+0x262c` (signed).
    pub vel_262c: i32,
    /// `DAT_006fd860`.
    pub counter_fd860: i32,
    /// `car+0x21c4 == 0`.
    pub car_21c4_zero: bool,
    /// `DAT_006c1ab0` (compared `< 0x1000000`, signed).
    pub dat_6c1ab0: i32,
    /// Material of wheel A.
    pub local_16c: i32,
    /// Material of wheel B.
    pub local_174: i32,
    /// `*(car+0x2770)+0x20/24/28`.
    pub wheel_2770: [i32; 3],
    /// `*(car+0x2774)+0x20/24/28`.
    pub wheel_2774: [i32; 3],
    /// The smoke flag from [`tail`].
    pub smoke: bool,
}

/// `DAT_006eade4 == 1`, `3000 < car+0x262c` (signed) and `DAT_006fd860 % max(20000/v, 1) == 0`.
pub fn fire_splashes(mode: i32, vel_262c: i32, counter: i32) -> bool {
    if mode != 1 || vel_262c <= 3000 {
        return false;
    }
    let q = 20000i32 / vel_262c;
    let period = if q == 0 { 1 } else { q };
    counter.wrapping_rem(period) == 0
}

fn draw_smoke(e: &EffectInput, r: &mut impl FnMut(i32) -> i32) -> [i32; 3] {
    let s0 = r(200);
    let s1 = r(100);
    let s2 = r(100);
    smoke_point(e.base_smoke, [s0, s1, s2], &e.matrix, e.pos_18_1c_20)
}

fn draw_splash(e: &EffectInput, base: [i32; 3], r: &mut impl FnMut(i32) -> i32) -> [i32; 3] {
    let s0 = r(100);
    let s1 = r(0x32);
    let s2 = r(0x32);
    splash_point(base, [s0, s1, s2], &e.matrix, e.pos_18_1c_20)
}

/// Smoke (2 bursts per flag) and splashes, in the original's order.
pub fn body_effects(e: &EffectInput, rand_module: impl FnMut(i32) -> i32) -> Vec<Event> {
    body_effects_with(e, rand_module, None)
}

/// **Who spawns each particle** at the moment the body asks for it: the original's `Spawn*` runs
/// right after the draws of its point, inside the body, and draws from the same `RandModulo`.
/// It gets the effect and the `car+0x262c` of that moment (what the `Spawn*` reads).
pub type Spawn<'a> = &'a dyn Fn(Event, i32);

/// [`body_effects`] with who spawns each particle right after its point.
pub fn body_effects_with(
    e: &EffectInput,
    rand_module: impl FnMut(i32) -> i32,
    spawn: Option<Spawn>,
) -> Vec<Event> {
    // `0x43f3cd..0x43f3e6`: spray with `+0x21c4 == 0` and `DAT_006c1ab0 < 0x1000000`.
    let spray = e.car_21c4_zero && e.dat_6c1ab0 < 0x100_0000;
    effects(e, spray, rand_module, spawn)
}

/// The effects of `CarUpdateBodyAi`: the same block as the player (the same smoke bursts), with the
/// dust and spray of both wheels.
pub fn body_ai_effects(
    e: &EffectInput,
    rain_706268: bool,
    rand_module: impl FnMut(i32) -> i32,
) -> Vec<Event> {
    body_ai_effects_with(e, rain_706268, rand_module, None)
}

/// [`body_ai_effects`] with who spawns each particle right after its point.
pub fn body_ai_effects_with(
    e: &EffectInput,
    rain_706268: bool,
    rand_module: impl FnMut(i32) -> i32,
    spawn: Option<Spawn>,
) -> Vec<Event> {
    effects(e, rain_706268 && e.car_21c4_zero, rand_module, spawn)
}

fn effects(
    e: &EffectInput,
    spray: bool,
    mut rand_module: impl FnMut(i32) -> i32,
    spawn: Option<Spawn>,
) -> Vec<Event> {
    let r = &mut rand_module;
    let mut ev = Vec::new();
    // Each `Spawn*` right after its point (before the draws of the next point).
    let mut ask = |x: Event| {
        ev.push(x);
        if let Some(s) = spawn {
            s(x, e.vel_262c);
        }
    };
    if e.f1e9c {
        for _ in 0..2 {
            let p = draw_smoke(e, r);
            ask(Event::Smoke(p));
            ask(Event::Smoke2(p));
        }
    }
    if e.f1e9d {
        for _ in 0..2 {
            let p = draw_smoke(e, r);
            ask(Event::Smoke2(p));
        }
    }
    if fire_splashes(e.mode_eade4, e.vel_262c, e.counter_fd860) {
        if spray {
            if e.local_16c == 2 {
                let p = draw_splash(e, e.wheel_2770, r);
                ask(Event::Spray(p));
            }
            if e.local_174 == 2 {
                let p = draw_splash(e, e.wheel_2774, r);
                ask(Event::Spray(p));
            }
        } else {
            let pos = draw_splash(e, e.wheel_2770, r);
            ask(Event::Surface {
                pos,
                kind: e.local_16c,
                smoke: e.smoke,
            });
            let pos = draw_splash(e, e.wheel_2774, r);
            ask(Event::Surface {
                pos,
                kind: e.local_174,
                smoke: e.smoke,
            });
        }
    }
    ev
}

/// `DAT_006c9560` (flag) and `DAT_006c9564` (counter).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct StateSoundOfRotate {
    /// `DAT_006c9560`.
    pub active: bool,
    /// `DAT_006c9564`.
    pub counter: i32,
}

/// The rolling sound: only acts if `DAT_004bc816 == 0` and the four materials are equal.
pub fn step_sound_of_rotate(
    state: &mut StateSoundOfRotate,
    dat_4bc816_zero: bool,
    materials: [i32; 4],
) -> Option<u32> {
    let [m174, m16c, m164, m160] = materials;
    if !(dat_4bc816_zero && m174 == m16c && m164 == m160 && m160 == m16c) {
        return None;
    }
    if m16c == 2 || m16c == 5 {
        state.counter = 0;
        state.active = true;
        return None;
    }
    if !state.active {
        return None;
    }
    state.counter = state.counter.wrapping_add(1);
    if state.counter <= 0x1e {
        return None;
    }
    state.active = false;
    Some(match m16c {
        0xb => 0x91,
        9 | 1 => 0x90,
        _ => 0x92,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    fn base() -> EffectInput {
        EffectInput {
            f1e9c: false,
            f1e9d: false,
            base_smoke: [1000, 2000, 3000],
            matrix: ID,
            pos_18_1c_20: [0; 3],
            mode_eade4: 1,
            vel_262c: 5000,
            counter_fd860: 0,
            car_21c4_zero: true,
            dat_6c1ab0: 0,
            local_16c: 2,
            local_174: 2,
            wheel_2770: [500, 100, 200],
            wheel_2774: [600, 110, 210],
            smoke: true,
        }
    }

    #[test]
    fn smoke_1e9c_two_gusts_with_draw_order() {
        let mut e = base();
        e.f1e9c = true;
        e.mode_eade4 = 0;
        let mut seq = Vec::new();
        let mut n = 0;
        let ev = body_effects(&e, |m| {
            seq.push(m);
            n += 1;
            n
        });
        assert_eq!(seq, [200, 100, 100, 200, 100, 100]);
        let p1 = [1000 - 100 + 1, 2000 + 2, 3000 + 3];
        let p2 = [1000 - 100 + 4, 2000 + 5, 3000 + 6];
        assert_eq!(
            ev,
            [
                Event::Smoke(p1),
                Event::Smoke2(p1),
                Event::Smoke(p2),
                Event::Smoke2(p2)
            ]
        );
    }

    #[test]
    fn smoke_1e9d_only_smoke2() {
        let mut e = base();
        e.f1e9d = true;
        e.mode_eade4 = 0;
        let ev = body_effects(&e, |_| 0);
        assert_eq!(ev.len(), 2);
        assert!(ev.iter().all(|x| matches!(x, Event::Smoke2(_))));
    }

    #[test]
    fn fire_with_sign() {
        assert!(!fire_splashes(1, 3000, 0));
        assert!(!fire_splashes(1, -5000, 0));
        assert!(!fire_splashes(0, 5000, 0));
        assert!(fire_splashes(1, 5000, 8));
        assert!(!fire_splashes(1, 5000, 9));
        assert!(fire_splashes(1, 5000, -8));
        assert!(fire_splashes(1, 30000, 7));
    }

    #[test]
    fn spray_only_in_wheels_kind_2() {
        let mut e = base();
        e.local_174 = 3;
        let ev = body_effects(&e, |_| 0);
        assert_eq!(ev, [Event::Spray([500 - 0x32, 100, 200])]);
        e.local_174 = 2;
        let mut seq = Vec::new();
        let ev = body_effects(&e, |m| {
            seq.push(m);
            0
        });
        assert_eq!(seq, [100, 0x32, 0x32, 100, 0x32, 0x32]);
        assert_eq!(ev.len(), 2);
    }

    #[test]
    fn surface_in_another_branch() {
        let mut e = base();
        e.car_21c4_zero = false;
        e.local_16c = 7;
        e.local_174 = 8;
        let ev = body_effects(&e, |_| 0);
        assert_eq!(
            ev,
            [
                Event::Surface {
                    pos: [450, 100, 200],
                    kind: 7,
                    smoke: true
                },
                Event::Surface {
                    pos: [550, 110, 210],
                    kind: 8,
                    smoke: true
                },
            ]
        );
        e.car_21c4_zero = true;
        e.dat_6c1ab0 = 0x100_0000;
        assert_eq!(body_effects(&e, |_| 0).len(), 2);
    }

    #[test]
    fn sound_of_rotate_machine() {
        let mut s = StateSoundOfRotate::default();
        let m = |t| [t; 4];
        assert_eq!(step_sound_of_rotate(&mut s, true, m(0xb)), None);
        assert_eq!(s.counter, 0);
        assert_eq!(step_sound_of_rotate(&mut s, true, m(2)), None);
        assert!(s.active);
        for _ in 0..0x1e {
            assert_eq!(step_sound_of_rotate(&mut s, true, m(0xb)), None);
        }
        assert_eq!(step_sound_of_rotate(&mut s, true, m(0xb)), Some(0x91));
        assert!(!s.active);
        for (t, id) in [(9, 0x90), (1, 0x90), (4, 0x92)] {
            s = StateSoundOfRotate {
                active: true,
                counter: 0x1e,
            };
            assert_eq!(step_sound_of_rotate(&mut s, true, m(t)), Some(id));
        }
        s = StateSoundOfRotate {
            active: true,
            counter: 0x1e,
        };
        assert_eq!(step_sound_of_rotate(&mut s, false, m(4)), None);
        assert_eq!(step_sound_of_rotate(&mut s, true, [4, 4, 4, 5]), None);
        assert_eq!(s.counter, 0x1e);
    }

    #[test]
    fn ai_chooses_spray_by_rain_and_not_by_6c1ab0() {
        let mut e = base();
        e.dat_6c1ab0 = 0x100_0000;
        let ev = body_ai_effects(&e, true, |_| 0);
        assert_eq!(ev.len(), 2);
        assert!(ev.iter().all(|x| matches!(x, Event::Spray(_))));
        let ev = body_ai_effects(&e, false, |_| 0);
        assert!(matches!(ev[..], [Event::Surface { kind: 2, .. }, Event::Surface { .. }]));
        e.car_21c4_zero = false;
        let ev = body_ai_effects(&e, true, |_| 0);
        assert!(ev.iter().all(|x| matches!(x, Event::Surface { .. })));
        e.f1e9c = true;
        e.mode_eade4 = 0;
        assert_eq!(body_ai_effects(&e, true, |_| 0), body_effects(&e, |_| 0));
    }

    /// P3: with a spawner, each `Spawn*` runs right after the 3 draws of its point (the `Smoke`
    /// and the `Smoke2` of the same point together), before the draws of the next point, and gets
    /// the `car+0x262c` of that moment.
    #[test]
    fn each_particle_spawns_right_after_its_point() {
        let mut e = base();
        e.f1e9c = true;
        e.f1e9d = true;
        e.mode_eade4 = 0;
        e.vel_262c = 1234;
        let order = std::cell::RefCell::new(String::new());
        let spawn = |ev: Event, v: i32| {
            assert_eq!(v, 1234);
            order.borrow_mut().push(match ev {
                Event::Smoke(_) => 'F',
                Event::Smoke2(_) => 'G',
                _ => '?',
            });
        };
        let ev = body_effects_with(
            &e,
            |_| {
                order.borrow_mut().push('r');
                0
            },
            Some(&spawn),
        );
        assert_eq!(order.into_inner(), "rrrFGrrrFGrrrGrrrG");
        assert_eq!(ev.len(), 6, "the events still come out");
    }
}
