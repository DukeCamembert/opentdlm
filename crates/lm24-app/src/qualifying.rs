//! The qualifying times of the opponents (`FUN_00425da0`, "Checking car qualify times"), which
//! variants 9/10/11 of `FUN_004235d0` (`0x426240`, `0x4264c0`, `0x4267c0`) call after
//! `FUN_00424350`, and the starting `+0x24f0` of each car (`QUALIFY <track> t1 t2 t3` of
//! `lmcars.ls`).

use lm24_engine::particles::Random;

/// The `+0x24f0` of a car without `QUALIFY` for the track: the `0xee` with which `FUN_00489240`
/// fills the block.
pub const WITHOUT_QUALIFY_24F0: i32 = 0xeeee_eeee_u32 as i32;

/// The initial pole time (`DAT_004bc624 = 0x98967f` before the minimum).
pub const INITIAL_POLE: i32 = 0x0098_967f;

/// `0x49ad04` (`0x3f91eb85`): Pits Off.
pub const K_PITS_OFF: f32 = f32::from_bits(0x3f91_eb85);
/// `0x49ad08` (`0x3f88f5c3`): Pits On, amateur.
pub const K_PITS_AMATEUR: f32 = f32::from_bits(0x3f88_f5c3);
/// `0x49ad0c` (`0x3f870a3d`): rain 2 and sky `>= 12`.
pub const K_1055: f32 = f32::from_bits(0x3f87_0a3d);
/// `0x49ad10` (`0x3f8a3d71`): rain 1.
pub const K_108: f32 = f32::from_bits(0x3f8a_3d71);
/// `0x49ad14` (`0x3f8ccccd`): rain 0.
pub const K_11: f32 = f32::from_bits(0x3f8c_cccd);

/// `FUN_00494cd0`: the floor of a `double`, with the limits at `0x4a74cc` (−2^31) and `0x4a74c4`.
pub fn floor_494cd0(x: f64) -> Option<i32> {
    if !(x >= -2_147_483_648.0 && x <= 2_147_483_647.0) {
        return None;
    }
    Some(x.floor() as i32)
}

/// `FUN_00494d90(x, 0x80000000, 0x7fffffff)`: truncation towards zero within the given limits.
pub fn truncation_494d90(x: f64) -> Option<i32> {
    if !(x >= -2_147_483_648.0 && x <= 2_147_483_647.0) {
        return None;
    }
    Some(x.trunc() as i32)
}

/// What `FUN_00425da0` reads from the frontend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualifyingConditions {
    /// `DAT_006eae14` (the rain class, 0..3).
    pub rain_6eae14: i32,
    /// `DAT_006eabf8` (the sky / `.coN` index).
    pub sky_6eabf8: i32,
    /// `DAT_006eac28` (Pits On = 1).
    pub pits_6eac28: i32,
    /// `DAT_006eae10` (Professional = 1).
    pub pro_6eae10: i32,
}

/// One product `FLD f32; FIMUL [+0x24f0]; FSTP double; FUN_00494cd0`. The exact product fits the
/// precision used here.
fn times(k: f32, t: i32) -> i32 {
    floor_494cd0(f64::from(k) * f64::from(t)).unwrap_or(t)
}

/// The `+0x24f0` of an opponent after `FUN_00425da0` (`0x425dcc..0x426093`).
pub fn qualifying_time(t: i32, c: &QualifyingConditions, rng: &mut impl Random) -> i32 {
    let mut t = match c.rain_6eae14 {
        3 => times(1.0, t),
        2 => times(K_1055, t),
        1 => times(K_108, t),
        0 => times(K_11, t),
        _ => t,
    };
    if c.sky_6eabf8 >= 12 {
        t = times(K_1055, t);
    }
    t = match (c.pits_6eac28, c.pro_6eae10) {
        (0, _) => times(K_PITS_OFF, t),
        (1, 0) => times(K_PITS_AMATEUR, t),
        _ => times(1.0, t),
    };
    if rng.rand_module(2) != 0 {
        t.wrapping_sub(rng.rand_module(15))
    } else {
        t.wrapping_add(rng.rand_module(15))
    }
}

/// The pole `DAT_004bc624` (the lowest time, starting from [`INITIAL_POLE`]) and the splits
/// `DAT_004bc628..`.
pub fn pole_and_partial(times: &[i32], splits: Option<[f32; 2]>) -> (i32, Option<[Option<i32>; 2]>) {
    let pole = times.iter().copied().fold(INITIAL_POLE, i32::min);
    let partial = splits.map(|s| s.map(|k| truncation_494d90(f64::from(pole) * f64::from(k))));
    (pole, partial)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::particles::Generator;

    #[test]
    fn constants_are_from_exe() {
        assert_eq!(K_PITS_OFF, 1.14);
        assert_eq!(K_PITS_AMATEUR, 1.07);
        assert_eq!(K_1055, 1.055);
        assert_eq!(K_108, 1.08);
        assert_eq!(K_11, 1.1);
    }

    #[test]
    fn floor_and_truncation_differ_in_negative() {
        assert_eq!(floor_494cd0(-2.5), Some(-3));
        assert_eq!(truncation_494d90(-2.5), Some(-2));
        assert_eq!(floor_494cd0(2.5), Some(2));
        assert_eq!(truncation_494d90(2.5), Some(2));
        assert_eq!(floor_494cd0(2_147_483_648.0), None);
        assert_eq!(floor_494cd0(-2_147_483_648.0), Some(i32::MIN));
        assert_eq!(floor_494cd0(f64::NAN), None);
    }

    #[test]
    fn dry_time_with_pits_off() {
        let c = QualifyingConditions { rain_6eae14: 3, sky_6eabf8: 4, pits_6eac28: 0, pro_6eae10: 0 };
        let mut g = Generator::with_state(1234);
        let mut mirror = g;
        let t = qualifying_time(2205, &c, &mut g);
        let base = (f64::from(K_PITS_OFF) * 2205.0).floor() as i32;
        assert_eq!(base, 2513);
        let s = mirror.rand_module(2);
        let d = mirror.rand_module(15);
        assert_eq!(t, if s != 0 { base - d } else { base + d });
        assert_eq!(g, mirror, "two numbers per opponent");
    }

    #[test]
    fn rain_sky_and_pits_multiply_per_order() {
        let c = QualifyingConditions { rain_6eae14: 0, sky_6eabf8: 12, pits_6eac28: 1, pro_6eae10: 0 };
        let p = |k: f32, t: i32| (f64::from(k) * f64::from(t)).floor() as i32;
        let expected = p(K_PITS_AMATEUR, p(K_1055, p(K_11, 2000)));
        let mut g = Generator::with_state(99);
        let mut mirror = g;
        let t = qualifying_time(2000, &c, &mut g);
        let s = mirror.rand_module(2);
        let d = mirror.rand_module(15);
        assert_eq!(t, if s != 0 { expected - d } else { expected + d });
        let c = QualifyingConditions { rain_6eae14: 7, sky_6eabf8: 11, pits_6eac28: 1, pro_6eae10: 1 };
        let mut g = Generator::with_state(99);
        let t = qualifying_time(2000, &c, &mut g);
        assert_eq!(t, if s != 0 { 2000 - d } else { 2000 + d });
    }

    #[test]
    fn without_qualify_0xeeeeeeee_grows_in_module() {
        let c = QualifyingConditions { rain_6eae14: 3, sky_6eabf8: 0, pits_6eac28: 0, pro_6eae10: 0 };
        let mut g = Generator::with_state(5);
        let t = qualifying_time(WITHOUT_QUALIFY_24F0, &c, &mut g);
        let base = (f64::from(K_PITS_OFF) * f64::from(WITHOUT_QUALIFY_24F0)).floor() as i32;
        assert!((base - 14..=base + 14).contains(&t));
        assert!(t < WITHOUT_QUALIFY_24F0);
    }

    #[test]
    fn pole_and_less_and_partial_truncate() {
        let (pole, p) = pole_and_partial(&[2600, 2513, 2700], Some([0.310_058_6, 0.703_857_4]));
        assert_eq!(pole, 2513);
        let k = |s: f32| (f64::from(2513) * f64::from(s)).trunc() as i32;
        assert_eq!(p, Some([Some(k(0.310_058_6)), Some(k(0.703_857_4))]));
        assert_eq!(pole_and_partial(&[], None), (INITIAL_POLE, None));
        assert_eq!(pole_and_partial(&[2513, WITHOUT_QUALIFY_24F0], None).0, WITHOUT_QUALIFY_24F0);
    }
}
