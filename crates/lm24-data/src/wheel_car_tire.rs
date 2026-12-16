//! The tyre of a wheel per frame: `FUN_0042b2d0` (`0x42b2d0`–`0x42b8e2`), called four times by
//! `CarUpdateWheelsSimple` (`0x42b080`, the AI) and by `CarUpdateWheelsSteered` (`0x42b8f0`, the
//! player), one per block `car+0x26e8/0x2708/0x2728/0x2748`.
//!
//! Each wheel has a block of eight integers: the grip of the tyre (`[1]`, copied to `[0]`), the
//! lateral coefficient (`[2]`), and the wear, load and puncture accumulators. The grip depends on
//! the wear, the load, the rain, the time of day and the speed.

use crate::car_tire::div_c;

/// A row of the table by tyre type (`DAT_006c1ac0 + kind·0x18`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TireLine {
    /// `+0x00` (`6c1ac0`): the grip with a new tyre.
    pub ac0: i32,
    /// `+0x04` (`6c1ac4`): the grip with a worn tyre.
    pub ac4: i32,
    /// `+0x08` (`6c1ac8`): written by `RaceEngineInit`, not read by this function.
    pub ac8: i32,
    /// `+0x0c` (`6c1acc`): the coefficient `[2]`.
    pub acc: i32,
    /// `+0x10` (`6c1ad0`): the base of the resistance to wear.
    pub ad0: i32,
    /// `+0x14` (`6c1ad4`): the weight of the rain on the grip.
    pub ad4: i32,
}

/// `RaceEngineInit` `0x4840f7..0x484181`: the 4 rows (types 0..3).
pub const TIRE_TABLE: [TireLine; 4] = [
    TireLine { ac0: 0x1ae1, ac4: 0x1428, ac8: 0x1f1, acc: 0x1f1, ad0: 0x8c8, ad4: 0x352 },
    TireLine { ac0: 0x1c7a, ac4: 0x155c, ac8: 0x1f1, acc: 0x1f1, ad0: 0x464, ad4: 800 },
    TireLine { ac0: 0x19c2, ac4: 0x1351, ac8: 0x238, acc: 0x238, ad0: 0x60c, ad4: 0x4e2 },
    TireLine { ac0: 0x187a, ac4: 0x125c, ac8: 0x238, acc: 0x238, ad0: 0x800, ad4: 0x866 },
];

/// The globals the function reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TireGlobal {
    /// `DAT_006eac28` and `DAT_006eae10` (both 1 in a race, `FUN_00450320`).
    pub eac28: i32,
    pub eae10: i32,
    /// `DAT_006c1ab0` (the rain ramp, `0..0x1000000`; the function reads `>> 12`).
    pub c1ab0: i32,
    /// `DAT_007062e0`: the time of day in seconds.
    pub hour: i32,
    /// `DAT_006fba20`, `DAT_006fba18`, `DAT_006fba1c` (`FUN_00455320`, by the length of the race).
    pub fba20: i32,
    pub fba18: i32,
    pub fba1c: i32,
    /// `DAT_006fba14 = 0x1000`, `DAT_006f43c0 = 6000`, `DAT_006fb788 = 6000`,
    /// `DAT_006fb76c = 0x400` (`FUN_00455320`).
    pub fba14: i32,
    pub f43c0: i32,
    pub fb788: i32,
    pub fb76c: i32,
    /// `DAT_006c7988 = 0x4e2`, `DAT_006c798c = 48000` (`FUN_0042ddf0`).
    pub c7988: i32,
    pub c798c: i32,
    /// `DAT_006f57fc = 10000` (`FUN_004572b0`).
    pub f57fc: i32,
}

impl TireGlobal {
    /// The startup values, with a race without a length limit (`n = 8` in `FUN_00455320`).
    pub fn from_start(c1ab0: i32, hour: i32) -> Self {
        Self {
            eac28: 1,
            eae10: 1,
            c1ab0,
            hour,
            fba20: 0xfa,
            fba18: 0x1000,
            fba1c: 0x9c4,
            fba14: 0x1000,
            f43c0: 6000,
            fb788: 6000,
            fb76c: 0x400,
            c7988: 0x4e2,
            c798c: 48000,
            f57fc: 10000,
        }
    }
}

/// What the callers pass (wheel `i`, block `car+0x26e8 + i·0x20`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TireInput {
    /// `car+0x263c + i·4`: the slip of the wheel.
    pub slip: i32,
    /// `(char) car+0x2624 + i`: the ground material.
    pub material: i32,
    /// `param_5` = `car+0x262c`.
    pub c262c: i32,
    /// `param_8` = `car+0x2630`.
    pub c2630: i32,
    /// 1 for wheels 0 and 1 of `Steered`, 0 for the rest and in `Simple`.
    pub front_steered: bool,
    /// `stop_10` = `car+0x2510`.
    pub c2510: i32,
    /// `param_11` = `car+0x1ed4 + i` no `Steered`; 0 no `Simple`.
    pub flag_1ed4: bool,
    /// `param_12` = `car+0x2514`.
    pub c2514: i32,
}

/// `(x ^ s)·0x51eb851f >> 37 ^ s` with `s = x >> 31` (`0x42b351`): the `÷100` with the sign `xor`.
pub fn div_100(x: i32) -> i32 {
    let s = x >> 31;
    let u = (x ^ s) as u32;
    ((((u as u64) * 0x51eb_851f) >> 37) as u32 ^ s as u32) as i32
}

/// `(x ^ s)·0x30c30c31 >> 35 ^ s` (`0x42b4a7`): the `÷42` of the time.
pub fn div_42(x: i32) -> i32 {
    let s = x >> 31;
    let u = (x ^ s) as u32;
    ((((u as u64) * 0x30c3_0c31) >> 35) as u32 ^ s as u32) as i32
}

/// `|x|` like the exe (`(x ^ s) − s`, wrapping at `i32::MIN`).
fn abs_c(x: i32) -> i32 {
    let s = x >> 31;
    (x ^ s).wrapping_sub(s)
}

/// `FUN_0042d6d0` (the 4 blocks `+0x26e8/2708/2728/2748`) with `FUN_0042d690` on each one: a new
/// tyre.
pub fn new_tires(kind: i32) -> [[i32; 8]; 4] {
    let t = usize::try_from(kind).ok().and_then(|k| TIRE_TABLE.get(k));
    let (ac0, acc) = t.map_or((0, 0), |t| (t.ac0, t.acc));
    [[ac0, ac0, acc, 0x100_0000, 0, 0, 0, kind]; 4]
}

/// What the function writes besides the block.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TireOutput {
    /// `DAT_006c7990 = 1` (`0x42b787`): the accumulator `[6]` reached the ceiling
    /// `0x6fb76c·0x1000`.
    pub pierced: bool,
}

/// `FUN_0042b2d0` on block `b` (`b[0..8]` = `+0x00..+0x1c`).
pub fn wheel_tire(b: &mut [i32; 8], e: &TireInput, g: &TireGlobal) -> TireOutput {
    let mut output = TireOutput::default();
    // 0x42b2d7..0x42b38f: the slip, with the ceiling of 4000 and the adjustment of `car+0x2510`.
    let mut slip = e.slip.min(4000);
    let p10 = e.c2510;
    let factor = abs_c(p10).wrapping_add(100);
    if (e.front_steered && p10 < 0) || (p10 > 0 && !e.front_steered) {
        slip = div_100(factor.wrapping_mul(slip));
    }
    let rain = g.c1ab0 >> 12;
    // 0x42b39b: outside a race the block goes back to new.
    if g.eac28 == 0 || (g.eac28 == 1 && g.eae10 == 0) {
        b[4] = 0x1000;
        b[3] = 0x100_0000;
        b[6] = 0;
        b[5] = 0;
    }
    // 0x42b3d4..0x42b441: the grip between the new and the worn tyre.
    let load = b[4];
    let load_1000 = load.min(0x1000);
    let wear = b[3];
    let gap = b[5];
    let mut a = (0x1000i32.wrapping_sub(gap)).wrapping_mul(
        ((wear >> 12).wrapping_mul(e.c2514) >> 12).wrapping_mul(load_1000) >> 12,
    ) >> 12;
    let kind = b[7];
    let t = usize::try_from(kind)
        .ok()
        .and_then(|k| TIRE_TABLE.get(k))
        .copied()
        .unwrap_or(TireLine { ac0: 0, ac4: 0, ac8: 0, acc: 0, ad0: 0, ad4: 0 });
    a = t.ac0.wrapping_mul(a).wrapping_add((0x1000i32.wrapping_sub(a)).wrapping_mul(t.ac4)) >> 12;
    b[1] = a;
    // 0x42b444..0x42b477: the resistance to wear.
    let mut resist = t.ad0.wrapping_mul(g.fba20) >> 4;
    // 0x42b47b..0x42b529: the time of day.
    let mut h = g.hour;
    if h > 0xa8c0 {
        h = 0x15180i32.wrapping_sub(h);
    }
    let hq = div_42(h);
    if hq != 0 {
        let k = if kind == 1 { 0x23 } else { 0xf };
        resist = resist.wrapping_sub(
            (div_100(resist.wrapping_mul(k)).wrapping_mul(hq) >> 10).wrapping_mul(g.fba14) >> 12,
        );
    }
    // 0x42b52d..0x42b59e: the rain by type.
    match kind {
        0 | 1 => {
            resist = resist.wrapping_add((0x1000i32.wrapping_sub(rain)).wrapping_mul(resist) >> 12);
            b[1] = a.wrapping_mul(rain) >> 12;
        }
        2 => {
            resist = resist.wrapping_add((0x1000i32.wrapping_sub(rain)).wrapping_mul(resist) >> 12);
        }
        3 => {
            let c = rain.max(0xdac);
            resist = resist.wrapping_sub((c - 0xdac).wrapping_mul(resist) >> 10);
        }
        _ => {}
    }
    if e.flag_1ed4 {
        resist >>= 2;
    }
    // 0x42b5ae..0x42b5da: the weight of the rain on the grip.
    let p1 = b[1];
    let mut ad = (t.ad4.wrapping_mul(p1) >> 12).wrapping_add(
        (0x1000i32.wrapping_sub(t.ad4)).wrapping_mul(p1.wrapping_mul(rain) >> 12) >> 12,
    );
    b[1] = ad;
    b[0] = ad;
    // 0x42b5dc..0x42b64b: the steered front with `car+0x2510`.
    if e.c262c < g.f57fc && e.front_steered {
        let q = div_c(p10.wrapping_mul(e.c262c), g.f57fc);
        b[1] = div_100(q.wrapping_add(100).wrapping_mul(ad));
    } else if e.front_steered {
        b[1] = div_100(p10.wrapping_add(100).wrapping_mul(ad));
    }
    // 0x42b64e..0x42b6c5: `car+0x2630` over `car+0x262c`.
    let base = abs_c(e.c262c).wrapping_add(1);
    let mut r = div_c(abs_c(e.c2630).wrapping_mul(0x1000), base);
    if r < 0 {
        r = r.wrapping_neg();
    }
    r = r.min(0x1000);
    let x = r.wrapping_mul(g.c798c);
    let s = x >> 31;
    let mut cut = (((x >> 12) ^ s).wrapping_sub(s)).wrapping_mul(base) >> 16;
    if g.c7988 < cut {
        cut = g.c7988;
    }
    ad = b[1];
    ad = ad.wrapping_sub(cut.wrapping_mul(ad) >> 12);
    b[1] = ad;
    // 0x42b6c8..0x42b70b: o material 0xb.
    if e.material == 0xb {
        b[1] = (0x1000i32.wrapping_sub(e.c262c >> 5)).wrapping_mul(ad) >> 12;
        b[2] = ((e.c262c >> 6).wrapping_add(0x1000)).wrapping_mul(t.acc) >> 12;
    } else {
        b[2] = t.acc;
    }
    // 0x42b70e..0x42b8d8: the wear, the load and the puncture (only in a race).
    if g.eac28 == 1 && g.eae10 == 1 {
        if resist < 1 {
            resist = 1;
        }
        let d = resist.wrapping_mul(g.fba18) >> 12;
        let usage = div_c(slip.wrapping_shl(14), d);
        let new = wear.wrapping_sub(usage);
        b[3] = new;
        if wear < usage {
            let ac = b[6];
            let cap = g.fb76c.wrapping_mul(0x1000);
            if ac < cap && cap <= ac.wrapping_sub(new) {
                b[6] = cap;
                output.pierced = true;
            } else {
                b[6] = ac.wrapping_sub(new);
            }
            b[3] = 0;
        }
        if g.fb76c.wrapping_mul(0x1000) < b[6] {
            b[1] = 0xfa;
            b[2] = 1;
        }
        let c = ((-2i32).wrapping_add(slip >> 6).wrapping_mul(g.fba1c) >> 12).wrapping_add(load);
        b[4] = c.clamp(0, 0x2000);
        let gap_usage = slip.wrapping_mul(g.fb788) >> 19;
        b[5] = if gap < gap_usage { 0 } else { gap.wrapping_sub(gap_usage) };
        if matches!(e.material, 1 | 9 | 0xb) {
            let u = e.c262c.wrapping_mul(g.f43c0) >> 20;
            let v = slip.wrapping_mul(g.f43c0) >> 16;
            let f = abs_c(u).wrapping_add(b[5]).wrapping_add(v);
            b[5] = f.min(0xfff);
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new(kind: i32) -> [i32; 8] {
        [0, 0, 0, 0x100_0000, 0x1000, 0, 0, kind]
    }

    #[test]
    fn new_blocks_are_from_fun_0042d690() {
        let b = new_tires(2);
        assert_eq!(b[3], [0x19c2, 0x19c2, 0x238, 0x100_0000, 0, 0, 0, 2]);
        assert!(b.iter().all(|x| *x == b[0]));
    }

    #[test]
    fn magic_divisions_are_from_exe() {
        assert_eq!(div_100(250), 2);
        assert_eq!(div_100(-1), -1, "the sign xor rounds down");
        assert_eq!(div_100(-100), -1);
        assert_eq!(div_100(-101), -2);
        assert_eq!(div_42(43200), 1028);
        assert_eq!(div_42(41), 0);
    }

    #[test]
    fn stopped_new_tire_does_not_spend() {
        let g = TireGlobal::from_start(0x100_0000, 0);
        let mut b = new(0);
        let e = TireInput { c2514: 0x1000, ..Default::default() };
        let s = wheel_tire(&mut b, &e, &g);
        assert!(!s.pierced);
        let t = TIRE_TABLE[0];
        let expected = ((t.ad4 * t.ac0) >> 12) + (((0x1000 - t.ad4) * t.ac0) >> 12);
        assert_eq!(expected, t.ac0 - 1);
        assert_eq!(b[1], expected);
        assert_eq!(b[0], b[1]);
        assert_eq!(b[2], TIRE_TABLE[0].acc);
        assert_eq!(b[3], 0x100_0000);
        assert_eq!(b[4], 0x1000 - 2);
        assert_eq!(b[5], 0);
    }

    #[test]
    fn slip_spends_tire_and_warms() {
        let g = TireGlobal::from_start(0x100_0000, 0);
        let mut b = new(2);
        let e = TireInput { slip: 4000, c2514: 0x1000, ..Default::default() };
        wheel_tire(&mut b, &e, &g);
        let resist = (0x60c * 0xfa) >> 4;
        assert_eq!(b[3], 0x100_0000 - div_c(4000 << 14, resist));
        assert_eq!(b[4], ((60 * 0x9c4) >> 12) + 0x1000);
    }

    #[test]
    fn tire_usage_until_to_end_pierces_and_loses_grip() {
        let g = TireGlobal::from_start(0x100_0000, 0);
        let mut b = [0, 0, 0, 10, 0x1000, 0, 0x400 * 0x1000 - 5, 0];
        let e = TireInput { slip: 4000, c2514: 0x1000, ..Default::default() };
        let s = wheel_tire(&mut b, &e, &g);
        assert!(s.pierced);
        assert_eq!(b[3], 0);
        assert_eq!(b[6], 0x400 * 0x1000);
        assert_ne!(b[1], 0xfa);
        let s = wheel_tire(&mut b, &e, &g);
        assert!(!s.pierced);
        assert_eq!((b[1], b[2]), (0xfa, 1));
    }

    #[test]
    fn outside_of_one_race_block_lap_to_new_and_does_not_spend() {
        let mut g = TireGlobal::from_start(0x100_0000, 0);
        g.eae10 = 0;
        let mut b = [0, 0, 0, 5, 7, 9, 11, 0];
        let e = TireInput { slip: 4000, c2514: 0x1000, ..Default::default() };
        wheel_tire(&mut b, &e, &g);
        assert_eq!((b[3], b[4], b[5], b[6]), (0x100_0000, 0x1000, 0, 0));
    }
}
