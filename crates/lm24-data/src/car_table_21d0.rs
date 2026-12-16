//! The table `car+0x21d0` (3×3 entries of 24 bytes), from `FUN_00427d90` (`0x427d90`).
//!
//! It is computed once, when the `.car` is loaded, from five car parameters
//! (`car+0x20fc/2100/2104/210c/2110`) and two game constants (`DAT_0049ace0 = 2`, `DAT_0049acdc =
//! 4`). The height adjustment of `CarUpdateBodyPlayer` then reads it.

use crate::car_suspension_solver::fixed_sqrt;
use crate::cos::CosFile;

/// `DAT_0049ea88`: multiplier that converts the argument to an angle.
pub const DAT_0049EA88: u32 = 0xA2F4_8843;
/// `DAT_0049ace0`.
pub const DAT_0049ACE0: i32 = 2;
/// `DAT_0049acdc`.
pub const DAT_0049ACDC: i32 = 4;

/// The `.car` parameters the function reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParametersTable21D0 {
    /// `car+0x20fc` (Panoz: 9).
    pub car_20fc: i32,
    /// `car+0x2100` (Panoz: 10).
    pub car_2100: i32,
    /// `car+0x2104` (Panoz: 3500).
    pub car_2104: i32,
    /// `car+0x210c` (Panoz: 572).
    pub car_210c: i32,
    /// `car+0x2110` (Panoz: 900).
    pub car_2110: i32,
}

impl ParametersTable21D0 {
    /// The values of the Panoz.
    pub const PANOZ: Self = Self {
        car_20fc: 9,
        car_2100: 10,
        car_2104: 3500,
        car_210c: 572,
        car_2110: 900,
    };
}

/// An entry of 24 bytes (only the fields `0x00..0x18` the function writes).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InputTable21D0 {
    pub f_21d0: i16,
    pub f_21d2: i16,
    pub f_21d4: i16,
    pub f_21d6: i16,
    pub f_21d8: i16,
    pub f_21da: i16,
    pub f_21dc: i32,
    pub f_21e0: i32,
    pub f_21e4: i32,
}

/// `x / y + (x % y >> 0x1f)` in `i32`. Divisor 0 → 0 (the original would crash).
pub(crate) fn dv(x: i32, y: i32) -> i32 {
    if y == 0 {
        return 0;
    }
    x.wrapping_div(y).wrapping_add(x.wrapping_rem(y) >> 31)
}

/// `(short)(x / y) + ((short)(r >> 0x10) >> 0xf)`: the same division, in `i16`.
pub(crate) fn dv16(x: i32, y: i32) -> i16 {
    if y == 0 {
        return 0;
    }
    (x.wrapping_div(y) as i16).wrapping_add(if x.wrapping_rem(y) < 0 { -1 } else { 0 })
}

fn trig_index(p: i32) -> u32 {
    let v = p.wrapping_shl(12);
    let s = (v >> 31) as u32;
    let m = (((v as u32) ^ s) as u64).wrapping_mul(u64::from(DAT_0049EA88)) >> 46;
    (m as u32) ^ s
}

/// `FUN_004533a0`: the game's sine.
pub fn sen_game(cos: &CosFile, p: i32) -> i32 {
    i32::from(cos.sin[(trig_index(p) & 0xfff) as usize])
}

/// `FUN_00453370`: the game's cosine.
pub fn cos_game(cos: &CosFile, p: i32) -> i32 {
    i32::from(cos.sin[(trig_index(p).wrapping_add(0x400) & 0xfff) as usize])
}

/// Computes the 9 entries (`[front·3 + rear]`) of `FUN_00427d90`.
pub fn compute_table_21d0(cos: &CosFile, p: &ParametersTable21D0) -> [InputTable21D0; 9] {
    let mut tab = [InputTable21D0::default(); 9];
    let c2 = DAT_0049ACE0;
    let c4 = DAT_0049ACDC;
    for f in 0..3i32 {
        for t in 0..3i32 {
            let sum = f + t;
            let e = &mut tab[(f * 3 + t) as usize];
            if sum == 0 {
                e.f_21e4 = 0;
                continue;
            }
            let mut i9 = p
                .car_20fc
                .wrapping_mul(f)
                .wrapping_add(p.car_2100.wrapping_mul(t))
                .wrapping_mul(0x40);
            i9 = dv(i9, sum);
            let a = p.car_210c.wrapping_mul(f).wrapping_mul(0x40);
            let b = p.car_2110.wrapping_mul(t).wrapping_mul(0x40);
            let i4 = dv(a, p.car_20fc).wrapping_add(dv(b, p.car_2100));
            let s3 = p.car_2104.wrapping_mul(sum);
            let i10 = s3 >> 2;
            let i12 = (0x1000 - (s3 >> 3)).wrapping_add(i10.wrapping_mul(i10) >> 15);
            let root = fixed_sqrt(i4.wrapping_mul(4).wrapping_sub(i10.wrapping_mul(i10) >> 12));
            let i3 = root >> 1;
            let l24 = cos_game(cos, i3);
            let l28 = sen_game(cos, i3);
            e.f_21e4 = i9;

            let i11 = dv(l28.wrapping_mul(i10), i3);
            e.f_21d0 = (l24
                .wrapping_sub(dv(l28.wrapping_shl(12), i3))
                .wrapping_sub(dv(i11, c2))
                .wrapping_mul(i12)
                >> 12) as i16;
            e.f_21d2 = dv16(i12.wrapping_mul(l28), i3);

            let i11 = dv(i12.wrapping_mul(l28), i3).wrapping_mul(i10);
            let i11 = dv(i11, i4);
            e.f_21d4 = dv16(i12.wrapping_mul(l24), i4)
                .wrapping_sub(dv16(i11, c2))
                .wrapping_sub(dv16(0x100_0000, i4));

            let i11 = (i12.wrapping_mul(l28) >> 12).wrapping_mul(i10);
            e.f_21dc = i9
                .wrapping_sub((i12.wrapping_mul(l24) >> 12).wrapping_mul(i9) >> 12)
                .wrapping_add(dv(i11, i3).wrapping_mul(i9) >> 13);

            let i11 = dv(i10, c2).wrapping_add(0x1000).wrapping_mul(l28);
            let i11 = dv(i11, i3);
            let neg_sen = i3.wrapping_mul(l28) >> 12;
            e.f_21d6 = ((0i32
                .wrapping_sub(neg_sen)
                .wrapping_sub(dv(l24, c2))
                .wrapping_add(dv(i11, c2))
                .wrapping_sub(dv(i10, c2).wrapping_add(0x1000).wrapping_mul(l24) >> 12))
            .wrapping_mul(i12)
                >> 12) as i16;

            let i11 = dv(i12.wrapping_mul(l28), i3);
            e.f_21d8 = ((i12.wrapping_mul(l24) >> 12) as i16).wrapping_sub(dv16(i11, c2));

            let i11 = dv(i10.wrapping_mul(l28), i3);
            let i11 = (0i32
                .wrapping_sub(neg_sen)
                .wrapping_sub(dv(l24, c2))
                .wrapping_add(dv(i11, c4))
                .wrapping_sub(dv(i10.wrapping_mul(l24), c2) >> 12))
            .wrapping_mul(i12);
            e.f_21da = dv16(i11, i4);

            let i4b = dv(i10.wrapping_mul(i12), i3);
            let term_a = (i12.wrapping_mul(i3) >> 12).wrapping_mul(l28) >> 12;
            let term_b = dv(i12.wrapping_mul(l24), c2) >> 12;
            let term_c = dv(i4b, c4).wrapping_mul(l28) >> 12;
            let term_d = (i10.wrapping_mul(i12) >> 13).wrapping_mul(l24) >> 12;
            e.f_21e0 = i9.wrapping_mul(
                term_a
                    .wrapping_add(term_b)
                    .wrapping_sub(term_c)
                    .wrapping_add(term_d),
            ) >> 12;
        }
    }
    tab
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cos::{cos_of_sin_exact, sin_exact_q12, ENTRIES, FILE_SIZE};

    fn synthetic_cos() -> CosFile {
        let mut v = Vec::with_capacity(FILE_SIZE);
        for i in 0..ENTRIES {
            v.extend_from_slice(&sin_exact_q12(i).to_le_bytes());
        }
        for i in 0..ENTRIES {
            v.extend_from_slice(&cos_of_sin_exact(i).to_le_bytes());
        }
        CosFile::parse(&v).unwrap()
    }

    const ORACLE: [([i16; 6], [i32; 3]); 8] = [
        ([-1787, 2881, -2133, -4678, -37, -3353], [469, 736, 640]),
        ([-2712, 1983, -1715, -3762, -1297, -1799], [754, 790, 640]),
        ([-1416, 3105, -2423, -4578, 469, -4139], [338, 577, 576]),
        ([-2492, 2158, -1847, -3986, -952, -2059], [658, 733, 608]),
        ([-2963, 1459, -1470, -2557, -1765, -1136], [845, 651, 618]),
        ([-2250, 2341, -2016, -4135, -579, -2373], [563, 662, 576]),
        ([-2835, 1602, -1571, -2904, -1521, -1305], [776, 644, 597]),
        ([-2996, 1060, -1257, -1281, -2013, -687], [896, 488, 608]),
    ];

    #[test]
    fn game_sine_coincides_with_cos_rs_sin_q12() {
        let c = synthetic_cos();
        for p in 0..20000 {
            let idx = (((i64::from(p) << 12) as u64 * u64::from(DAT_0049EA88)) >> 46) as i32;
            assert_eq!(sen_game(&c, p), i32::from(c.sin_q12(idx)));
            assert_eq!(cos_game(&c, p), i32::from(c.cos_q12(idx)));
        }
    }

    #[test]
    fn input_zero_only_has_field_21e4_to_zero() {
        let t = compute_table_21d0(&synthetic_cos(), &ParametersTable21D0::PANOZ);
        assert_eq!(t[0], InputTable21D0::default());
    }

    #[test]
    fn match_with_measured_oracle_in_game() {
        let t = compute_table_21d0(&synthetic_cos(), &ParametersTable21D0::PANOZ);
        for (i, (s, l)) in ORACLE.iter().enumerate() {
            let e = &t[i + 1];
            let obtained = (
                [e.f_21d0, e.f_21d2, e.f_21d4, e.f_21d6, e.f_21d8, e.f_21da],
                [e.f_21dc, e.f_21e0, e.f_21e4],
            );
            assert_eq!(obtained, (*s, *l), "entry {}", i + 1);
        }
    }
}
