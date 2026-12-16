//! The player's suspension solver (`CarUpdateBodyPlayer`, `0x43a6a0`): it shares the load and the
//! force between the wheels and feeds the blocks A–D of [`crate::car_tire`] with the request, the
//! slice and the material of each wheel.
//!
//! 1. Slices ([`wheel_slices`]): how much of the load each wheel carries, from its height.
//! 2. Requests: what the engine, the brakes and the steering ask of each wheel.
//!
//! (Not to be confused with [`crate::car_suspension`], the geometric contact.)

use crate::car_tire::{abs_c, div_c, vec_scale};
use crate::car_sim::magic_div;

//
// 1. Slices
//

/// The inputs of the slices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SliceInput {
    /// `car+0x2570`: total load (> 0 in this branch).
    pub load_2570: i32,
    /// `car+0x20fc`: reference height of C/D (`× 0x80`).
    pub car_20fc: i32,
    /// `car+0x2100`: reference height of A/B (`× 0x80`).
    pub car_2100: i32,
    /// Heights per wheel `[A, B, C, D]`.
    pub heights: [i32; 4],
    /// `car+0x2194`: ceiling of the slice of each wheel.
    pub car_2194: i32,
    /// The local lateral velocity (stored in `car+0x2630`).
    pub local_24: i32,
    /// `car+0x2154` (l.1034).
    pub car_2154: i32,
    /// `car+0x2600` (l.1049).
    pub car_2600: i32,
    /// `car+0x25d4`, before.
    pub car_25d4: i32,
    /// Only the test `== 0` is used.
    pub local_140: i32,
    /// `car+0x8c`, `0x90`, `0x94` (`*puVar7`, `6`, `5`; l.1037–1041).
    pub w_8c_90_94: [i32; 3],
    /// `car+0x30`, `0x34`, `0x38` (`*puVar3`, `2`, `1`; l.1042–1045).
    pub car_30_34_38: [i32; 3],
    /// `car+0x251a` (byte, l.1056).
    pub car_251a: u8,
    /// `car+0x2500` (l.1056).
    pub car_2500: i32,
    /// `car+0x25e8`, `0x25ec`, `0x25f0`, `0x25f4`: `[C, D, A, B]` (offset order, not that of
    /// [`Wheel`]).
    pub car_25e8_25ec_25f0_25f4: [i32; 4],
}

/// The outputs of the slices.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SliceOutput {
    /// Slice per wheel `[A, B, C, D]`, already limited by `car+0x2194`.
    pub slices: [i32; 4],
    /// A+B; also `car+0x26c8`.
    pub sum_ab: i32,
    /// C+D, 1 if the total is 0; also `car+0x26c4`.
    pub sum_cd: i32,
    /// Shares of the total load `[A, B, C, D]` (Q12).
    pub ratios: [i32; 4],
    /// A and B within their axle (Q12; they add up to `0x1000` except with `sum_ab == 0`, where
    /// they are 0).
    pub local_1b4: i32,
    pub local_1b8: i32,
    /// C and D within their axle.
    pub local_1bc: i32,
    pub local_1c0: i32,
    /// `car+0x25d4` after.
    pub car_25d4: i32,
    /// `car+0x1ed4`, `0x1ed5`, `0x1ed6`, `0x1ed7`: `1ed4`→C, `1ed5`→D, `1ed6`→A, `1ed7`→B.
    pub car_1ed4_a_1ed7: [u8; 4],
    /// `car+0x2630 = local_24` (l.1033).
    pub car_2630: i32,
    /// `car+0x511 = 1` (l.931).
    pub car_511: u8,
}

/// Slices and shares. See the module documentation.
pub fn wheel_slices(e: &SliceInput) -> SliceOutput {
    let [h_a, h_b, h_c, h_d] = e.heights;
    let k32 = e.car_20fc.wrapping_mul(0x80);
    let k34 = e.car_2100.wrapping_mul(0x80);
    // Compression per wheel (0 if the height is above the reference).
    let compr = |k: i32, h: i32| if k < h { 0 } else { k.wrapping_sub(h) };
    let c14c = compr(k32, h_c); // local_14c (C)
    let i38 = compr(k32, h_d); // iVar38 (D)
    let i48 = compr(k34, h_a); // iVar48 (A)
    let i51 = compr(k34, h_b); // iVar51 (B)
    let i37 = c14c.wrapping_add(i38).wrapping_add(i48);
    let i45 = i37.wrapping_add(i51);
    let load = e.load_2570;

    // The sum, without overflow, is <= 0.
    let (mut f_c, mut f_d, mut f_a, mut f_b); // local_14c, 204, 200, 1fc
    if i45 == 0 || (i37 as i64 + i51 as i64) < 0 {
        let q = (load >> 2).wrapping_add(1);
        f_c = q;
        f_d = q;
        f_a = q;
        f_b = q;
    } else if load < 0x40000 {
        let k = div_c(load.wrapping_shl(12), i45);
        f_c = (c14c.wrapping_mul(k) >> 12).wrapping_add(1);
        f_d = (i38.wrapping_mul(k) >> 12).wrapping_add(1);
        f_a = (i48.wrapping_mul(k) >> 12).wrapping_add(1);
        f_b = (k.wrapping_mul(i51) >> 12).wrapping_add(1);
    } else {
        let mut f8 = i45 >> 12;
        if f8 < 1 {
            f8 = 1;
        }
        let k = div_c(load, f8);
        f_c = (c14c >> 12).wrapping_mul(k).wrapping_add(1);
        f_d = (i38 >> 12).wrapping_mul(k).wrapping_add(1);
        f_a = (i48 >> 12).wrapping_mul(k).wrapping_add(1);
        f_b = (i51 >> 12).wrapping_mul(k).wrapping_add(1);
    }
    // Negatives to 0 and the ceiling `car+0x2194`.
    for f in [&mut f_c, &mut f_d, &mut f_a, &mut f_b] {
        if *f < 0 {
            *f = 0;
        }
    }
    let cap = e.car_2194;
    let l208 = if f_c <= cap { f_c } else { cap };
    let l204 = if cap < f_d { cap } else { f_d };
    let l200 = if cap < f_a { cap } else { f_a };
    let l1fc = if cap < f_b { cap } else { f_b };

    // l.1002–1032
    let sum_ab = l200.wrapping_add(l1fc); // iVar37
    let mut sum_cd = l208.wrapping_add(l204); // local_1b0
    let mut total = sum_ab.wrapping_add(sum_cd); // iVar28
    if total == 0 {
        sum_cd = 1;
        total = 1;
    }
    let a_12 = l200.wrapping_shl(12); // iVar45
    let r_a = div_c(a_12, total); // iVar38
    let r_b = div_c(l1fc.wrapping_shl(12), total); // iVar48
    let c_12 = l208.wrapping_shl(12); // iVar52
    let r_c = div_c(c_12, total); // iVar28
    let r_d = ((0x1000i32.wrapping_sub(r_c)).wrapping_sub(r_a)).wrapping_sub(r_b); // iVar51
    let (l1b4, l1b8) = if sum_ab == 0 {
        (0, 0)
    } else {
        let a = div_c(a_12, sum_ab);
        (a, 0x1000 - a)
    };
    let (l1bc, l1c0) = if sum_cd == 0 {
        (0, 0)
    } else {
        let c = div_c(c_12, sum_cd);
        (c, 0x1000 - c)
    };

    // The counter `car+0x25d4`.
    let mut c25d4 = e.car_25d4;
    let mode = e.car_2154;
    let without_force = (mode == 0 && sum_cd < 1) || (mode == 1 && sum_ab < 1) || e.local_140 == 0;
    if without_force {
        let s1 = abs_c(e.w_8c_90_94[0])
            .wrapping_add(abs_c(e.w_8c_90_94[1]))
            .wrapping_add(abs_c(e.w_8c_90_94[2]));
        let s2 = abs_c(e.car_30_34_38[0])
            .wrapping_add(abs_c(e.car_30_34_38[1]))
            .wrapping_add(abs_c(e.car_30_34_38[2]));
        if s1 < 0xc800 && s2 < 0x55a4 {
            c25d4 = c25d4.wrapping_add(1);
        }
    } else if 2 < e.car_2600 && 1 < c25d4 {
        c25d4 = c25d4.wrapping_sub(2);
    }

    // l.1052–1069: flags `car+0x1ed4..7`.
    let mut flags = [0u8; 4];
    if e.car_251a != 0 && 0xc00 < e.car_2500 {
        let [c, d, a, b] = e.car_25e8_25ec_25f0_25f4; // 25e8, 25ec, 25f0, 25f4
        if d.wrapping_mul(2) < c {
            flags[0] = 1;
        } else if c.wrapping_mul(2) < d {
            flags[1] = 1;
        }
        if b.wrapping_mul(2) < a {
            flags[2] = 1;
        } else if a.wrapping_mul(2) < b {
            flags[3] = 1;
        }
    }

    SliceOutput {
        slices: [l200, l1fc, l208, l204],
        sum_ab,
        sum_cd,
        ratios: [r_a, r_b, r_c, r_d],
        local_1b4: l1b4,
        local_1b8: l1b8,
        local_1bc: l1bc,
        local_1c0: l1c0,
        car_25d4: c25d4,
        car_1ed4_a_1ed7: flags,
        car_2630: e.local_24,
        car_511: 1,
    }
}

//
// 2. Requests
//

/// Global constants the solver reads; the game's values are in [`SolverConstants::FROM_GAME`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SolverConstants {
    /// `DAT_0049c6e4`: division magic (`>> 0x2a`).
    pub dat_0049c6e4: u32,
    /// `DAT_0049c6e0`: division magic (`>> 0x20`).
    pub dat_0049c6e0: u32,
    /// `DAT_006c9554`: `−0xc` gives the offset of `car+0x2190`.
    pub dat_006c9554: i32,
    /// `DAT_006c9558`: braking force per flag.
    pub dat_006c9558: i32,
}

impl SolverConstants {
    /// The game's values: `0x49c6e4` = `0x91A2B3C5` (÷1800 with `>> 0x2a`), `0x49c6e0` =
    /// `0x2AAAAAAB` (÷6).
    pub const FROM_GAME: Self = Self {
        dat_0049c6e4: 0x91A2_B3C5,
        dat_0049c6e0: 0x2AAA_AAAB,
        dat_006c9554: 3,
        dat_006c9558: 0x1000,
    };
}

/// `FixedSqrt` (`0x42a900`): `floor(sqrt((float)x / 4096.0) * 4096.0)`.
pub fn fixed_sqrt(x: i32) -> i32 {
    let f = (x as f32) / 4096.0;
    let s = f64::from(f).sqrt();
    (s * 4096.0).floor() as i32
}

#[cfg(test)]
mod fixed_tests_sqrt {
    use super::*;

    #[test]
    fn fixed_sqrt_and_root_in_q12() {
        assert_eq!(fixed_sqrt(0), 0);
        // sqrt(4096/4096)*4096 = 4096
        assert_eq!(fixed_sqrt(4096), 4096);
        // sqrt(16384/4096) = 2 -> 8192
        assert_eq!(fixed_sqrt(16384), 8192);
        // sqrt(1/4096)*4096 = 64
        assert_eq!(fixed_sqrt(1), 64);
        assert_eq!(fixed_sqrt(-5), 0);
    }

    #[test]
    fn game_constants() {
        let k = SolverConstants::FROM_GAME;
        assert_eq!(((1800u64 * 5) * u64::from(k.dat_0049c6e4)) >> 0x2a, 5);
        assert_eq!((600u64 * u64::from(k.dat_0049c6e0)) >> 0x20, 100);
        assert_eq!((k.dat_006c9554, k.dat_006c9558), (3, 0x1000));
    }
}

/// The inputs of the requests (besides [`SliceOutput`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RequestInput<'a> {
    /// `DAT_006c1a74`: the start counter (`< 1` = the race is running).
    pub dat_006c1a74: i32,
    /// `car+0x2519` (byte).
    pub car_2519: u8,
    /// `car+0x2524` (rpm).
    pub car_2524: i32,
    /// `car+0x2154` (drive mode; 0 and 2 ⇒ the "input" branch).
    pub car_2154: i32,
    /// `car+0x2504` (`iVar45`, l.1079).
    pub car_2504: i32,
    /// `car+0x2518` (byte).
    pub car_2518: u8,
    /// `car+0x2520`: the gear.
    pub car_2520: i32,
    /// Ratio table: `ratios_2120[n] = *(car+0x2120 + n*4)`. Outside ⇒ 0.
    pub ratios_2120: &'a [i32],
    /// `car+0x20d0`.
    pub car_20d0: i32,
    /// `car+0x25a4` before (passed on in the branches that do not write it).
    pub car_25a4: i32,
    /// `car+0x25a8` before.
    pub car_25a8: i32,
    /// `car+0x4ac` before.
    pub car_4ac: i32,
    /// `car+0x2508`, `0x250c`, `0x251a` (byte), `0x25a0`.
    pub car_2508: i32,
    pub car_250c: i32,
    pub car_251a: u8,
    pub car_25a0: i32,
    /// `car+0x2190` before.
    pub car_2190: i32,
    /// `car+0x257c`, `0x2580` (from the previous frame), `0x24f8`.
    pub car_257c: i32,
    pub car_2580: i32,
    pub car_24f8: i32,
    /// `car+0x25d0`, `0x2528`, `0x20e8`, `0x1ec8`.
    pub car_25d0: i32,
    pub car_2528: i32,
    pub car_20e8: i32,
    pub car_1ec8: i32,
    /// `*(car+0xc)`: mass.
    pub car_c: i32,
    /// Local longitudinal velocity (= `car+0x262c`).
    pub local_1c: i32,
    /// Local lateral velocity.
    pub local_24: i32,
    /// Local components of `ω`.
    pub local_5c: i32,
    pub local_58: i32,
    /// `local_148` (l.823–830/874), `local_154` (l.795).
    pub local_148: i32,
    pub local_154: i32,
    /// `sin(car+0x25b4)` from the table `DAT_004b619a`, Q12.
    pub sen_25b4: i32,
    /// `*(short*)(obj+0x134)` per wheel `[A, B, C, D]`.
    pub wheel_134: [i32; 4],
    /// `*(obj+0x24) − *(short*)(obj+0x134)` per wheel `[A, B, C, D]`.
    pub wheel_24_minus_134: [i32; 4],
    /// `*(C+0x28)`, `*(A+0x28)`: longitudinal positions.
    pub pos_c_28: i32,
    pub pos_a_28: i32,
    /// `*(C+0x20)`, `*(A+0x20)`: lateral positions.
    pub pos_c_20: i32,
    pub pos_a_20: i32,
    /// Input request `[A, B, C, D]`; it only survives in the branches `car+0x2154 ∈ {0,2}`.
    pub initial_request: [[i32; 2]; 4],
}

/// Which of the three paths ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SolverBranch {
    /// `car+0x2154` is 2 or 0: the request passes through.
    Input,
    /// l.1078–1271.
    MainText,
    /// `car+0x2519 != 0`, or `DAT_006c1a74 >= 1`, or `car+0x2524 == 0x2ee`.
    Alternative,
}

/// The outputs of the requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestOutput {
    /// Final request per wheel `[A, B, C, D]`.
    pub requests: [[i32; 2]; 4],
    /// The rpm on exit.
    pub local_150: i32,
    pub local_154: i32,
    /// `None` in the [`SolverBranch::Input`] branch and in the alternative one (not written).
    pub local_158: Option<i32>,
    /// Only the alternative branch writes it.
    pub local_18: Option<i32>,
    /// `car+0x25a4`, `0x25a8`, `0x4ac`, `0x2190` on exit.
    pub car_25a4: i32,
    pub car_25a8: i32,
    pub car_4ac: i32,
    pub car_2190: i32,
    /// Copy of the input (the wheel block reads it).
    pub local_1c: i32,
    pub branch: SolverBranch,
}

/// `(S >> 2) * ω >> 12`, with `S = Σ (−s + (y − s))` of the 4 wheels.
fn travel_term(e: &RequestInput) -> i32 {
    let mut s = 0i32;
    for i in 0..4 {
        s = s
            .wrapping_sub(e.wheel_134[i])
            .wrapping_add(e.wheel_24_minus_134[i]);
    }
    ((s >> 2).wrapping_mul(e.local_58)) >> 12
}

/// The request solver. `fixed_sqrt` = `FixedSqrt` (`0x42a900`, [`fixed_sqrt`]). See the module
/// documentation.
pub fn wheel_requests(
    e: &RequestInput,
    f: &SliceOutput,
    k: &SolverConstants,
    fixed_sqrt: fn(i32) -> i32,
) -> RequestOutput {
    let ratio = |n: i32| -> i32 {
        usize::try_from(n)
            .ok()
            .and_then(|i| e.ratios_2120.get(i))
            .copied()
            .unwrap_or(0)
    };
    let [mut l38, mut l3c] = e.initial_request[0];
    let [mut l40, mut l44] = e.initial_request[1];
    let [mut l28, mut l2c] = e.initial_request[2];
    let [mut l30, mut l34] = e.initial_request[3];
    let mut local_150 = e.car_2524;
    let mut local_154 = e.local_154;
    let mut local_158: Option<i32> = None;
    let mut local_18: Option<i32> = None;
    let (mut c25a4, mut c25a8, mut c4ac, mut c2190) =
        (e.car_25a4, e.car_25a8, e.car_4ac, e.car_2190);
    let [i38, i48, i28, i51] = f.ratios;
    let i37 = f.sum_ab;
    let l1b0 = f.sum_cd;
    let (l1b4, l1b8, l1bc, l1c0) = (f.local_1b4, f.local_1b8, f.local_1bc, f.local_1c0);
    let flags = f.car_1ed4_a_1ed7; // [1ed4 C, 1ed5 D, 1ed6 A, 1ed7 B]
    let (i31, i25, i33, i14) = (e.pos_c_28, e.pos_a_28, e.pos_c_20, e.pos_a_20);
    let l1c = e.local_1c;
    let branch;

    if e.car_2519 == 0 && e.dat_006c1a74 < 1 && e.car_2524 != 0x2ee {
        if e.car_2154 == 2 || e.car_2154 == 0 {
            // l.1072–1077
            local_154 = 0;
            branch = SolverBranch::Input;
        } else {
            branch = SolverBranch::MainText;
            let i45 = e.car_2504; // l.1079
            if e.car_2518 == 0 {
                // l.1081–1098
                if e.car_2520 == 0 {
                    let u21 = div_c(local_150.wrapping_shl(12), ratio(0).wrapping_neg())
                        .wrapping_mul(0x40000);
                    c25a4 = magic_div(u21, k.dat_0049c6e4, 0x2a).wrapping_neg();
                } else {
                    let u21 =
                        div_c(local_150.wrapping_shl(12), ratio(e.car_2520)).wrapping_mul(0x40000);
                    c25a4 = magic_div(u21, k.dat_0049c6e4, 0x2a);
                }
                c4ac = c25a4.wrapping_mul(e.car_20d0) >> 12;
            } else {
                c4ac = 0;
                c25a4 = 0;
            }
            // l.1104–1109
            c25a8 = div_c(l1c.wrapping_shl(12), e.car_20d0);
            let mut i22 = ((e.sen_25b4.wrapping_mul(l1c)) >> 12).wrapping_mul(i25);
            let i53 = i31.wrapping_sub(i25);
            let mut i29 = div_c(i22, i53);
            i22 = c4ac; // l.1110
            let i54 = i22.wrapping_sub(l1c);
            let i23 = (e.local_24.wrapping_neg().wrapping_sub(i29)).wrapping_sub(travel_term(e));
            i29 = i29.wrapping_mul(-0x1000);
            let i24 = e.local_5c.wrapping_neg();
            let i35 = e.car_c;
            let l158: i32;
            if e.car_2518 == 0 {
                // l.1119–1126
                let mut l = if e.car_251a == 0 {
                    e.car_25a0
                } else {
                    e.car_25a0.wrapping_add(
                        ((e.car_2508.wrapping_mul(i45) >> 13).wrapping_mul(e.car_250c)) >> 12,
                    )
                };
                let i16 = if i22 < 1 { l.wrapping_neg() } else { l };
                let i46 = i22.wrapping_mul(i54.wrapping_add(i16)) >> 12;
                c2190 >>= 2; // l.1132
                if local_154 < i46 {
                    // l.1134–1165
                    i22 = i22.wrapping_sub(i54.wrapping_add(i16));
                    let mut i52 = fixed_sqrt(
                        (i22.wrapping_mul(i22) >> 12).wrapping_add(local_154.wrapping_mul(4)),
                    );
                    i52 = if e.car_2520 == 0 {
                        i22.wrapping_neg().wrapping_sub(i52)
                    } else {
                        i52.wrapping_sub(i22)
                    };
                    i22 = i22.wrapping_add(i52 >> 1);
                    c4ac = i22;
                    let i54b = div_c(i22.wrapping_mul(0x1000), e.car_20d0);
                    c25a4 = i54b;
                    local_150 =
                        ((i54b.wrapping_mul(0x708) >> 0x12).wrapping_mul(ratio(e.car_2520))) >> 12;
                    if 0 < i22 {
                        l = l.wrapping_neg();
                    }
                    l = (i52 >> 1).wrapping_add(l);
                    if 0 < e.car_257c && 0 < e.car_2580 {
                        let mut v = e.car_257c.wrapping_add(e.car_2580).wrapping_mul(e.car_24f8);
                        let sh = k.dat_006c9554.wrapping_sub(0xc);
                        let b = sh as u8 as u32; // `(byte)(DAT_006c9554 + -0xc)`
                        if sh < 0 {
                            v >>= (0u32.wrapping_sub(b)) & 0x1f;
                        } else {
                            v = v.wrapping_shl(b & 0x1f);
                        }
                        c2190 = v;
                        local_150 = local_150.wrapping_add(v);
                    }
                } else if i46 < 0 {
                    // l.1167–1184
                    if e.car_25d0 == 0 {
                        local_154 = 0;
                        l = i54;
                    } else {
                        i22 = i22.wrapping_sub(i54);
                        c4ac = i22;
                        let i52 = div_c(i22.wrapping_mul(0x1000), e.car_20d0);
                        c25a4 = i52;
                        local_150 = ((i52.wrapping_mul(0x708) >> 0x12)
                            .wrapping_mul(ratio(e.car_2520)))
                            >> 12;
                        local_154 = i46;
                        if 0 < i22 {
                            l = l.wrapping_neg();
                        }
                    }
                } else {
                    local_154 = 0;
                    l = i54;
                }
                // The rpm limits.
                let i22b = e.car_2528;
                let mut i52 = e.local_148.wrapping_add(i22b);
                if local_150 <= i52 {
                    let mut pass = true;
                    if !(i22b.wrapping_sub(e.local_148) <= local_150) {
                        i52 = i22b.wrapping_sub(e.local_148);
                        pass = e.car_25d0 < 0;
                    }
                    if pass {
                        i52 = local_150;
                        let g = e.car_2520;
                        if 1 < g {
                            let i46 = e.car_20e8.wrapping_mul(0x1000);
                            let i16 = ratio(g - 1);
                            let u21 = i46.wrapping_sub(div_c(i46, i16).wrapping_mul(ratio(g)));
                            let i22c =
                                i22b.wrapping_sub(magic_div(u21, k.dat_0049c6e0, 0x20) >> 12);
                            if local_150 < i22c {
                                i52 = i22c;
                                if -1 < e.car_25d0 {
                                    i52 = local_150;
                                }
                            }
                        }
                    }
                }
                local_150 = i52;
                l158 = l;
            } else {
                // l.1207–1211
                local_154 = 0;
                // the rpm does not change
                l158 = i54;
            }
            if local_150 < 0x2ee && e.car_1ec8 == 0 {
                local_150 = 0x2ee; // l.1213
            }
            local_158 = Some(l158);

            // l.1216–1218
            let [x38, x40, x28] = vec_scale([i38, i48, i28], i23);
            l38 = x38;
            l40 = x40;
            l28 = x28;
            l30 = vec_scale([i51, 0, 0], i23)[0];
            let [x3c, x44, _] = vec_scale([l1b4, l1b8, 0], l158);
            l3c = x3c;
            l44 = x44;
            let brake = |b: i32| k.dat_006c9558.wrapping_neg().wrapping_mul(b) >> 12;
            if i37 < 1 {
                l40 = 0;
                l38 = 0;
            } else {
                if flags[2] != 0 {
                    l3c = brake(l1b4);
                }
                if flags[3] != 0 {
                    l44 = brake(l1b8);
                }
            }
            if l1b0 < 1 {
                l34 = 0;
                l30 = 0;
                l2c = 0;
                l28 = 0;
            } else {
                if e.car_251a == 0 {
                    l34 = 0;
                    l2c = 0;
                } else {
                    let s = ((0x1000i32.wrapping_sub(e.car_250c))
                        .wrapping_mul(e.car_2508.wrapping_mul(i45) >> 13)
                        >> 12)
                        .wrapping_neg();
                    let [a, b, _] = vec_scale([l1bc, l1c0, 0], s);
                    l2c = a;
                    l34 = b;
                }
                if flags[0] != 0 {
                    l2c = brake(l1bc);
                }
                if flags[1] != 0 {
                    l34 = brake(l1c0);
                }
            }
            // Balance of the yaw moment.
            let t = div_c(i29, i25.wrapping_neg());
            let mut m = l28
                .wrapping_add(l30)
                .wrapping_mul(i31)
                .wrapping_add(((i24.wrapping_sub(t)).wrapping_mul(i35)) >> 6)
                .wrapping_add(l34.wrapping_sub(l2c).wrapping_mul(i33))
                .wrapping_add(l38.wrapping_add(l40).wrapping_mul(i25))
                .wrapping_add(l44.wrapping_sub(l3c).wrapping_mul(i14));
            m = div_c(m, i53);
            let [x48, x4c, x50] = vec_scale([l1b4, l1b8, l1bc], m);
            if 0 < i37 {
                l38 = l38.wrapping_add(x48);
                l40 = l40.wrapping_add(x4c);
            }
            let y48 = vec_scale([l1c0, 0, 0], m)[0];
            if 0 < l1b0 {
                l28 = l28.wrapping_sub(x50);
                l30 = l30.wrapping_sub(y48);
            }
        }
    } else {
        // l.1273–1315
        branch = SolverBranch::Alternative;
        c25a8 = 0;
        c25a4 = 0;
        c4ac = 0;
        let mut i22 = ((e.sen_25b4.wrapping_mul(l1c)) >> 12).wrapping_mul(i25);
        let i45 = i31.wrapping_sub(i25);
        i22 = div_c(i22, i45);
        let i52 = l1c.wrapping_neg();
        let i35 = (e.local_24.wrapping_neg().wrapping_sub(i22)).wrapping_sub(travel_term(e));
        i22 = i22.wrapping_mul(-0x1000);
        let l18 = (e
            .local_5c
            .wrapping_neg()
            .wrapping_sub(div_c(i22, i25.wrapping_neg())))
        .wrapping_mul(e.car_c)
            >> 6;
        local_18 = Some(l18);
        let [x38, x40, x28] = vec_scale([i38, i48, i28], i35);
        l38 = x38;
        l40 = x40;
        l28 = x28;
        l30 = vec_scale([i51, 0, 0], i35)[0];
        if i37 < 1 {
            l44 = 0;
            l3c = 0;
        } else {
            let [a, b, _] = vec_scale([i38, i48, 0], i52);
            l3c = a;
            l44 = b;
        }
        if l1b0 < 1 {
            l34 = 0;
            l2c = 0;
        } else {
            let [a, b, _] = vec_scale([i28, i51, 0], i52);
            l2c = a;
            l34 = b;
        }
        let mut m = l18
            .wrapping_add(l28.wrapping_add(l30).wrapping_mul(i31))
            .wrapping_add(l34.wrapping_sub(l2c).wrapping_mul(i33))
            .wrapping_add(l38.wrapping_add(l40).wrapping_mul(i25))
            .wrapping_add(l44.wrapping_sub(l3c).wrapping_mul(i14));
        m = div_c(m, i45);
        let [x48, x4c, x50] = vec_scale([l1b4, l1b8, l1bc], m);
        l38 = l38.wrapping_add(x48);
        l40 = l40.wrapping_add(x4c);
        l28 = l28.wrapping_sub(x50);
        l30 = l30.wrapping_sub(m).wrapping_add(x50);
        if e.car_2519 != 0 {
            local_150 = 0x2ee;
        }
        local_154 = 0;
    }

    RequestOutput {
        requests: [[l38, l3c], [l40, l44], [l28, l2c], [l30, l34]],
        local_150,
        local_154,
        local_158,
        local_18,
        car_25a4: c25a4,
        car_25a8: c25a8,
        car_4ac: c4ac,
        car_2190: c2190,
        local_1c: l1c,
        branch,
    }
}

//
// 3. The complete solver and the link to blocks A–D
//

/// The vertical push by material (`CarUpdateBodyPlayer` 0x43a6a0), repeated per wheel.
pub fn location_adjustment_f0(material: i32, local_f0: i32, car_262c: i32) -> i32 {
    let s = car_262c >> 31;
    let abs = (car_262c ^ s).wrapping_sub(s);
    match material {
        9 | 1 => (abs >> 4).wrapping_add(0x80),
        0xb => (abs >> 5).wrapping_add(0x80),
        _ => local_f0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjustment_location_f0_per_material() {
        // 9 e 1: |v|>>4 + 0x80
        assert_eq!(location_adjustment_f0(9, 7, 0x1000), 0x100 + 0x80);
        assert_eq!(location_adjustment_f0(1, 7, -0x1000), 0x100 + 0x80);
        // 0xb: |v|>>5 + 0x80
        assert_eq!(location_adjustment_f0(0xb, 7, 0x1000), 0x80 + 0x80);
        assert_eq!(location_adjustment_f0(0xb, 7, -0x1000), 0x80 + 0x80);
        // zero
        assert_eq!(location_adjustment_f0(9, 7, 0), 0x80);
        assert_eq!(location_adjustment_f0(2, 0x55, 0x1000), 0x55);
        assert_eq!(location_adjustment_f0(0, 0x55, -0x1000), 0x55);
    }

    fn k_test() -> SolverConstants {
        SolverConstants {
            dat_0049c6e4: 0x4000_0000,
            dat_0049c6e0: 0x8000_0000,
            dat_006c9554: 10, // −0xc ⇒ −2 ⇒ `>> 2`
            dat_006c9558: 0x2000,
        }
    }

    fn test_root(x: i32) -> i32 {
        x / 2
    }


    fn fat_base() -> SliceInput {
        SliceInput {
            load_2570: 0x1000,
            car_20fc: 0x20,
            car_2100: 0x20,
            heights: [0xE00, 0xE00, 0xF00, 0xD00],
            car_2194: 0x1000,
            car_2154: 1,
            ..Default::default()
        }
    }

    #[test]
    fn slices_without_compression_give_equal_load() {
        let mut e = fat_base();
        e.heights = [0x1100; 4];
        let s = wheel_slices(&e);
        assert_eq!(s.slices, [1025; 4]);
        assert_eq!((s.sum_ab, s.sum_cd), (2050, 2050));
        assert_eq!(s.ratios, [1024; 4]);
        assert_eq!(
            (s.local_1b4, s.local_1b8, s.local_1bc, s.local_1c0),
            (2048, 2048, 2048, 2048)
        );
        assert_eq!(s.car_511, 1);
    }

    #[test]
    fn proportional_compression_slices() {
        // k = 0x1000·4096 / 2048 = 8192 ⇒ C 0x100→513, D 0x300→1537, A,B 0x200→1025.
        let s = wheel_slices(&fat_base());
        assert_eq!(s.slices, [1025, 1025, 513, 1537]);
        assert_eq!((s.sum_ab, s.sum_cd), (2050, 2050));
        // total 4100: A=B=4198400/4100=1024; C=2101248/4100=512; D=4096−512−2048=1536
        assert_eq!(s.ratios, [1024, 1024, 512, 1536]);
        assert_eq!((s.local_1b4, s.local_1b8), (2048, 2048));
        assert_eq!((s.local_1bc, s.local_1c0), (1024, 3072));
    }

    #[test]
    fn slices_are_limited_per_2194() {
        let mut e = fat_base();
        e.car_2194 = 0x300; // 768
        let s = wheel_slices(&e);
        assert_eq!(s.slices, [768, 768, 513, 768]);
        assert_eq!((s.sum_ab, s.sum_cd), (1536, 1281));
    }

    #[test]
    fn slices_with_big_load_use_branch_without_shift_12() {
        let e = SliceInput {
            load_2570: 0x40000,
            car_20fc: 0x1000,
            car_2100: 0x1000,
            heights: [0; 4],
            car_2194: 0x20000,
            car_2154: 1,
            ..Default::default()
        };
        let s = wheel_slices(&e);
        assert_eq!(s.slices, [65537; 4]);
        assert_eq!(s.sum_ab, 131074);
    }

    #[test]
    fn slices_all_to_zero_force_sum_cd_1() {
        let mut e = fat_base();
        e.car_2194 = 0;
        let s = wheel_slices(&e);
        assert_eq!(s.slices, [0; 4]);
        assert_eq!((s.sum_ab, s.sum_cd), (0, 1)); // `local_1b0 = 1`
        assert_eq!(s.ratios, [0, 0, 0, 0x1000]);
        assert_eq!((s.local_1b4, s.local_1b8), (0, 0)); // `iVar37 == 0`
        assert_eq!((s.local_1bc, s.local_1c0), (0, 0x1000));
    }

    #[test]
    fn counter_25d4_goes_up_without_force_and_goes_down_with_force() {
        let mut e = fat_base();
        e.car_2194 = 0;
        e.car_25d4 = 5;
        assert_eq!(wheel_slices(&e).car_25d4, 6);
        e.w_8c_90_94 = [0x8000, 0x4800, 0];
        assert_eq!(wheel_slices(&e).car_25d4, 5);
        e.w_8c_90_94 = [0; 3];
        e.car_30_34_38 = [0x55a4, 0, 0];
        assert_eq!(wheel_slices(&e).car_25d4, 5);
        let mut e = fat_base();
        e.local_140 = 1;
        e.car_25d4 = 5;
        e.car_2600 = 3;
        assert_eq!(wheel_slices(&e).car_25d4, 3);
        e.car_2600 = 2;
        assert_eq!(wheel_slices(&e).car_25d4, 5);
        e.car_2600 = 3;
        e.car_25d4 = 1;
        assert_eq!(wheel_slices(&e).car_25d4, 1);
        e.car_2154 = 0;
        e.car_25d4 = 5;
        assert_eq!(wheel_slices(&e).car_25d4, 3);
    }

    #[test]
    fn flags_1ed4_a_1ed7() {
        let mut e = fat_base();
        e.car_251a = 1;
        e.car_2500 = 0xc01;
        e.car_25e8_25ec_25f0_25f4 = [300, 100, 100, 300];
        // 25ec·2 = 200 < 25e8 = 300 ⇒ 1ed4; 25f0·2 = 200 < 25f4 = 300 ⇒ 1ed7
        assert_eq!(wheel_slices(&e).car_1ed4_a_1ed7, [1, 0, 0, 1]);
        e.car_25e8_25ec_25f0_25f4 = [100, 300, 300, 100];
        assert_eq!(wheel_slices(&e).car_1ed4_a_1ed7, [0, 1, 1, 0]);
        e.car_2500 = 0xc00;
        assert_eq!(wheel_slices(&e).car_1ed4_a_1ed7, [0; 4]);
        e.car_2500 = 0xc01;
        e.car_251a = 0;
        assert_eq!(wheel_slices(&e).car_1ed4_a_1ed7, [0; 4]);
    }


    fn equal_fat() -> SliceOutput {
        SliceOutput {
            slices: [1025; 4],
            sum_ab: 2050,
            sum_cd: 2050,
            ratios: [0x400; 4],
            local_1b4: 0x800,
            local_1b8: 0x800,
            local_1bc: 0x800,
            local_1c0: 0x800,
            car_25d4: 0,
            car_1ed4_a_1ed7: [0; 4],
            car_2630: 0,
            car_511: 1,
        }
    }

    const RELATIONS: [i32; 3] = [-8192, 8192, 6144];

    fn ped_base() -> RequestInput<'static> {
        RequestInput {
            car_2524: 1000,
            car_2154: 1,
            car_2504: 0x1000,
            car_2520: 1,
            ratios_2120: &RELATIONS,
            car_20d0: 0x1000,
            car_25a0: 500,
            car_2190: 0x400,
            car_c: 0x1000,
            local_1c: 0x1000,
            local_24: -8192,
            car_2528: 3000,
            local_148: 300,
            pos_c_28: 100,
            pos_a_28: -100,
            pos_c_20: 50,
            pos_a_20: 50,
            ..Default::default()
        }
    }

    fn run(e: &RequestInput, f: &SliceOutput) -> RequestOutput {
        wheel_requests(e, f, &k_test(), test_root)
    }

    #[test]
    fn branch_input_leaves_request_how_entered() {
        let mut e = ped_base();
        e.initial_request = [[1, 2], [3, 4], [5, 6], [7, 8]];
        e.local_154 = 99;
        for mode in [0, 2] {
            e.car_2154 = mode;
            let s = run(&e, &equal_fat());
            assert_eq!(s.branch, SolverBranch::Input);
            assert_eq!(s.requests, [[1, 2], [3, 4], [5, 6], [7, 8]]);
            assert_eq!(s.local_154, 0);
            assert_eq!(s.local_158, None);
            assert_eq!(s.local_150, 1000);
            assert_eq!(s.car_4ac, 0);
        }
    }

    #[test]
    fn counter_or_2519_or_2ee_choose_alternative_branch() {
        let f = equal_fat();
        let mut e = ped_base();
        e.dat_006c1a74 = 1;
        assert_eq!(run(&e, &f).branch, SolverBranch::Alternative);
        let mut e = ped_base();
        e.car_2519 = 1;
        assert_eq!(run(&e, &f).branch, SolverBranch::Alternative);
        let mut e = ped_base();
        e.car_2524 = 0x2ee;
        assert_eq!(run(&e, &f).branch, SolverBranch::Alternative);
        assert_eq!(run(&ped_base(), &f).branch, SolverBranch::MainText);
    }

    #[test]
    fn alternative_branch_balances_moment() {
        let mut e = ped_base();
        e.car_2519 = 1;
        e.car_2524 = 3000;
        e.pos_a_28 = -200;
        let s = run(&e, &equal_fat());
        assert_eq!(s.branch, SolverBranch::Alternative);
        assert_eq!(
            s.requests,
            [[1365, -1024], [1365, -1024], [2731, -1024], [2731, -1024]]
        );
        assert_eq!(s.local_150, 0x2ee);
        assert_eq!(s.local_154, 0);
        assert_eq!(s.local_18, Some(0));
        assert_eq!((s.car_25a4, s.car_25a8, s.car_4ac), (0, 0, 0));
        assert_eq!(s.local_158, None);
    }

    #[test]
    fn main_with_2518_without_traction_requests_minus_location_1c() {
        let mut e = ped_base();
        e.car_2518 = 1;
        e.car_2524 = 100;
        let s = run(&e, &equal_fat());
        assert_eq!(s.branch, SolverBranch::MainText);
        assert_eq!(
            s.requests,
            [[2048, -2048], [2048, -2048], [2048, 0], [2048, 0]]
        );
        assert_eq!(s.local_158, Some(-4096));
        assert_eq!((s.local_150, s.local_154), (0x2ee, 0));
        assert_eq!((s.car_25a4, s.car_4ac), (0, 0));
        assert_eq!(s.car_25a8, 4096); // 4096·4096/4096
    }

    #[test]
    fn main_with_lateral_wheels_c_251a_is_d() {
        // s = −(((0x1000−0x800)·((0x2000·0x1000)>>13)) >> 12) = −0x800;
        // vec_scale(0x800, −0x800) = −1024.
        let mut e = ped_base();
        e.car_2518 = 1;
        e.car_251a = 1;
        e.car_250c = 0x800;
        e.car_2508 = 0x2000;
        let s = run(&e, &equal_fat());
        assert_eq!(
            s.requests,
            [[2048, -2048], [2048, -2048], [2048, -1024], [2048, -1024]]
        );
    }

    #[test]
    fn main_flag_1ed6_brakes_wheel_a_lateral() {
        let mut e = ped_base();
        e.car_2518 = 1;
        let mut f = equal_fat();
        f.car_1ed4_a_1ed7 = [0, 0, 1, 0];
        let s = run(&e, &f);
        assert_eq!(
            s.requests,
            [[2304, -4096], [2304, -2048], [1792, 0], [1792, 0]]
        );
    }

    #[test]
    fn main_2520_1_resolves_wheel_speed() {
        let mut e = ped_base();
        e.car_257c = 100;
        e.car_2580 = 60;
        e.car_24f8 = 8;
        let s = run(&e, &equal_fat());
        assert_eq!(s.branch, SolverBranch::MainText);
        assert_eq!((s.car_4ac, s.car_25a4), (2587, 2587));
        assert_eq!(s.car_25a8, 4096);
        assert_eq!(s.car_2190, 320);
        assert_eq!(s.local_158, Some(-1509));
        assert_eq!(s.local_150, 2700);
        assert_eq!(s.local_154, 0);
        assert_eq!(
            s.requests,
            [[2048, -755], [2048, -755], [2048, 0], [2048, 0]]
        );
    }

    #[test]
    fn main_without_wheel_skid_shifts_2190_only_per_2() {
        let s = run(&ped_base(), &equal_fat());
        assert_eq!(s.car_2190, 0x100);
    }

    #[test]
    fn main_gear_behind_uses_relation_0_symmetric() {
        let mut e = ped_base();
        e.car_2520 = 0;
        let s = run(&e, &equal_fat());
        assert_eq!((s.car_4ac, s.car_25a4), (1009, 1009));
    }

    #[test]
    fn main_i46_negative_with_25d0_zero_requests_i54() {
        let mut e = ped_base();
        e.local_1c = 65536;
        let s = run(&e, &equal_fat());
        assert_eq!(s.local_158, Some(-33536));
        assert_eq!(s.local_154, 0);
        assert_eq!(s.car_4ac, 32000);
        assert_eq!(s.local_150, 2700);
    }

    #[test]
    fn main_i46_negative_with_25d0_different_of_zero_recomputes() {
        let mut e = ped_base();
        e.local_1c = 65536;
        e.car_25d0 = 6;
        let s = run(&e, &equal_fat());
        assert_eq!((s.car_4ac, s.car_25a4), (65536, 65536));
        assert_eq!(s.local_154, -258094);
        assert_eq!(s.local_158, Some(-500));
        assert_eq!(s.local_150, 2700);
    }

    #[test]
    fn main_gear_above_1_limits_regime_per_low() {
        let mut e = ped_base();
        e.car_2520 = 2;
        e.car_25d0 = -1;
        e.car_20e8 = 40;
        let s = run(&e, &equal_fat());
        assert_eq!(s.car_4ac, 2587);
        assert_eq!(s.local_150, 2995);
        e.car_25d0 = 0;
        let s = run(&e, &equal_fat());
        assert_eq!(s.local_150, 2700);
    }

    #[test]
    fn relation_index_outside_table_of_zero() {
        let mut e = ped_base();
        e.car_2520 = 9;
        let s = run(&e, &equal_fat());
        // div_c(x, 0) = 0 ⇒ 25a4 = 0 ⇒ 4ac = 0
        assert_eq!((s.car_25a4, s.car_4ac), (0, 0));
    }

}
