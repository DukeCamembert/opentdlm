//! The tables `car+0x22a8` and `car+0x23c8` (3×3 [`Coef`], step `0x60` per `front`, `0x20` per
//! `rear`), from `FUN_00427d90`. Complements [`crate::car_table_21d0`];
//! [`crate::car_wheel_distribution`] uses them.

use crate::car_wheel_distribution::{Coef, Table};
use crate::car_suspension_solver::fixed_sqrt;
use crate::car_table_21d0::{cos_game, dv, dv16, sen_game};
use crate::cos::CosFile;

/// Parameters read by this part (and by the `0x21d0` block that gives it the cos/sin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableParameters {
    /// `car+8`.
    pub car_08: i32,
    /// `car+0x20fc`.
    pub car_20fc: i32,
    /// `car+0x2100`.
    pub car_2100: i32,
    /// `car+0x2104`.
    pub car_2104: i32,
    /// `car+0x210c`.
    pub car_210c: i32,
    /// `car+0x2110`.
    pub car_2110: i32,
    /// `*(car+0x2768) + 0x20`.
    pub obj_2768_20: i32,
    /// `*(car+0x2768) + 0x28`.
    pub obj_2768_28: i32,
    /// `*(car+0x2770) + 0x20`.
    pub obj_2770_20: i32,
    /// `*(car+0x2770) + 0x28`.
    pub obj_2770_28: i32,
}

/// Cosine and sine: state kept between blocks and entries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Trig {
    pub l24: i32,
    pub l28: i32,
}

fn m(a: i32, b: i32) -> i32 {
    a.wrapping_mul(b)
}

/// For the common end of both blocks: see the callers.
struct Common {
    l1c: i32,
    i4: i32,
}

/// Common part: the reciprocals and the conditional update of the cos/sin.
fn resolve_trig(cos: &CosFile, l1c: i32, i3: i32, trig: &mut Trig) -> Common {
    let l_var1 = i3.wrapping_add(0x1000).wrapping_add(m(i3, i3) >> 13);
    let mut l1c = l1c;
    if 0 < l1c {
        l1c = fixed_sqrt(l1c) >> 1;
        trig.l24 = cos_game(cos, l1c);
        trig.l28 = sen_game(cos, l1c);
    }
    Common {
        l1c,
        i4: dv(0x100_0000, l_var1),
    }
}

/// The cos/sin the `0x21d0` block leaves for entry `(f,t)` (`sum != 0`).
fn block_21d0_trig(cos: &CosFile, p: &TableParameters, f: i32, t: i32) -> Trig {
    let sum = f + t;
    let a = m(m(p.car_210c, f), 0x40);
    let b = m(m(p.car_2110, t), 0x40);
    let i4 = dv(a, p.car_20fc).wrapping_add(dv(b, p.car_2100));
    let i10 = m(p.car_2104, sum) >> 2;
    let i3 = fixed_sqrt(m(i4, 4).wrapping_sub(m(i10, i10) >> 12)) >> 1;
    Trig {
        l24: cos_game(cos, i3),
        l28: sen_game(cos, i3),
    }
}

/// Block `car+0x22a8` for entry `(f,t)` with `f + t != 0`. Updates `trig` like the original.
pub fn coef_22a8(cos: &CosFile, p: &TableParameters, f: i32, t: i32, trig: &mut Trig) -> Coef {
    let l30 = if f == 0 { 0 } else { p.car_20fc };
    let l34 = if t == 0 { 0 } else { p.car_2100 };
    let l38 = if f == 0 {
        0
    } else {
        dv(p.car_210c << 6, p.car_20fc)
    };
    let l3c = if t == 0 {
        0
    } else {
        dv(p.car_2110 << 6, p.car_2100)
    };
    let l40 = if f == 0 { 0 } else { p.car_2104 >> 2 };
    let l44 = if t == 0 { 0 } else { p.car_2104 >> 2 };

    let i11 = m(p.obj_2768_28, 0x40);
    let i16 = m(p.obj_2770_28, -0x40);
    let i10 = m(i11, l40) >> 12;
    let i17 = m(i16, l44) >> 12;
    let i12 = m(i11, l38) >> 12;
    let i18 = m(i16, l3c) >> 12;
    let i13 = (m(m(l34, l3c) >> 12, i16) >> 12).wrapping_sub(m(m(l30, l38) >> 12, i11) >> 12);
    let sum_ij = i16.wrapping_add(i11);
    let i3 = dv(m(sum_ij, i10.wrapping_add(i17) >> 6) >> 1, p.car_08);
    let i9 = dv(m(sum_ij, i12.wrapping_add(i18) >> 6) >> 1, p.car_08);
    let l1c = m(i9, 4).wrapping_sub(m(i3, i3) >> 12);
    let c = resolve_trig(cos, l1c, i3, trig);
    let (l1c, i4) = (c.l1c, c.i4);
    let i9 = dv(m(dv(0x80_0000, i9), 0x1000), p.car_08);
    let (l24, l28) = (trig.l24, trig.l28);
    let i5 = m(i4, l24) >> 12;
    let i14 = m(i4, l28) >> 12;
    let i6 = (m(i5, l1c) >> 12).wrapping_sub(m(i14, i3) >> 12);
    let i4n = 0i32
        .wrapping_sub(m(i14, l1c) >> 12)
        .wrapping_sub(m(i5, i3) >> 12);
    let div = i11.wrapping_add(i16);

    let i7 = m(i3.wrapping_sub(0x1000), i6);
    let i7 = m(i4n.wrapping_add(0x1000).wrapping_add(dv(i7, l1c)), 0x4_0000);
    let o0a = dv16(i7, div);
    let x = dv(m(i6, i3), l1c);
    let a = m(m(x.wrapping_add(i4n), i9), 2);
    let ka = a >> 12;
    let o08 = (m(i10.wrapping_sub(i17), ka) >> 13) as i16;
    let o14 = (m(i12.wrapping_sub(i18), ka) >> 13) as i16;
    let i18c = m(ka, i13) >> 12;
    let o06 = ((a >> 13) as i16).wrapping_neg();
    let o16 = dv16(
        m(dv(m(i6, 0x1000), l1c).wrapping_sub(0x1000), 0x2_0000),
        div,
    );
    let i4c = m(i3.wrapping_sub(0x1000), i14);
    let o04 = dv16(m(dv(i4c, l1c).wrapping_add(i5), 0x1000), div);
    let y = dv(m(i14, i3), l1c);
    let b = m(m(i5.wrapping_sub(0x1000).wrapping_add(y), i9), 2);
    let kb = b >> 12;
    let o02 = (m(i10.wrapping_sub(i17), kb) >> 19) as i16;
    let o0e = (m(i12.wrapping_sub(i18), kb) >> 19) as i16;
    let i1c = m(kb, i13) >> 18;
    let o00 = ((b >> 18) as i16).wrapping_neg();
    let o10 = dv16(
        m(dv(i14.wrapping_shl(12), l1c).wrapping_sub(0x1000), 0x1000),
        div,
    );
    Coef {
        o00,
        o02,
        o04,
        o06,
        o08,
        o0a,
        o0e,
        o10,
        o14,
        o16,
        i18: i18c,
        i1c,
    }
}

/// Block `car+0x23c8` for entry `(f,t)` with `f + t != 0`.
pub fn coef_23c8(cos: &CosFile, p: &TableParameters, f: i32, t: i32, trig: &mut Trig) -> Coef {
    let middle = p.car_2100.wrapping_add(p.car_20fc) >> 1;
    let l30 = if f == 0 { 0 } else { middle };
    let l34 = if t == 0 { 0 } else { middle };
    let weight = dv(
        m(p.car_2110.wrapping_add(p.car_210c), 0x40),
        p.car_2100.wrapping_add(p.car_20fc),
    );
    let l38 = if f == 0 { 0 } else { weight };
    let l3c = if t == 0 { 0 } else { weight };
    let l40 = if f == 0 { 0 } else { p.car_2104 >> 2 };
    let l44 = if t == 0 { 0 } else { p.car_2104 >> 2 };

    let u15 = m(p.obj_2770_20.wrapping_add(p.obj_2768_20), 0x20);
    let s = u15 >> 31;
    let i17 = (u15 ^ s).wrapping_sub(s);
    let i12 = m(l40, i17) >> 12;
    let i3 = m(i17, l44) >> 12;
    let i13 = m(i17, l38) >> 12;
    let i9 = m(i17, l3c) >> 12;
    let i16 = (m(m(l34, l3c) >> 12, i17) >> 12).wrapping_sub(m(m(l30, l38) >> 12, i17) >> 12);
    let i4 = dv(m(m(i17, 2), i12.wrapping_add(i3) >> 6), p.car_08);
    let i11 = dv(m(m(i17, 2), i13.wrapping_add(i9) >> 6), p.car_08);
    let l1c = m(i11, 4).wrapping_sub(m(i4, i4) >> 12);
    let c = resolve_trig(cos, l1c, i4, trig);
    let (l1c, i10) = (c.l1c, c.i4);
    let i11 = dv(m(dv(0x100_0000, i11), 0x1000), p.car_08);
    let (l24, l28) = (trig.l24, trig.l28);
    let i18 = m(i10, l24) >> 12;
    let i7 = m(i10, l28) >> 12;
    let i5 = (m(i18, l1c) >> 12).wrapping_sub(m(i7, i4) >> 12);
    let i10n = 0i32
        .wrapping_sub(m(i7, l1c) >> 12)
        .wrapping_sub(m(i18, i4) >> 12);

    let i6 = m(i4.wrapping_sub(0x1000), i5);
    let i6 = m(
        i10n.wrapping_add(0x1000).wrapping_add(dv(i6, l1c)),
        0x2_0000,
    );
    let o0a = dv16(i6, i17);
    let x = dv(m(i5, i4), l1c);
    let a = m(m(x.wrapping_add(i10n), i11), 2);
    let ka = a >> 12;
    let o08 = (m(i12.wrapping_sub(i3), ka) >> 13) as i16;
    let o14 = (m(i13.wrapping_sub(i9), ka) >> 13) as i16;
    let i18c = m(ka, i16) >> 12;
    let o06 = (a >> 13) as i16;
    let o16 = dv16(
        m(dv(m(i5, 0x1000), l1c).wrapping_sub(0x1000), 0x2_0000),
        m(i17, 2),
    );
    let i10c = m(i4.wrapping_sub(0x1000), i7);
    let o04 = dv16(m(dv(i10c, l1c).wrapping_add(i18), 0x800), i17);
    let y = dv(m(i7, i4), l1c);
    let b = m(m(i18.wrapping_sub(0x1000).wrapping_add(y), i11), 2);
    let kb = b >> 12;
    let o02 = (m(i12.wrapping_sub(i3), kb) >> 19) as i16;
    let o0e = (m(i13.wrapping_sub(i9), kb) >> 19) as i16;
    let i1c = m(kb, i16) >> 18;
    let o00 = (b >> 18) as i16;
    let o10 = dv16(
        m(dv(i7.wrapping_shl(12), l1c).wrapping_sub(0x1000), 0x1000),
        m(i17, 2),
    );
    Coef {
        o00,
        o02,
        o04,
        o06,
        o08,
        o0a,
        o0e,
        o10,
        o14,
        o16,
        i18: i18c,
        i1c,
    }
}

/// The two tables `[front][rear]` (`0x22a8`, `0x23c8`). Entry `(0,0)` stays at zero.
pub fn compute_tables(cos: &CosFile, p: &TableParameters) -> (Table, Table) {
    let mut t22 = Table::default();
    let mut t23 = Table::default();
    for f in 0..3i32 {
        for t in 0..3i32 {
            if f + t == 0 {
                continue;
            }
            let mut trig = block_21d0_trig(cos, p, f, t);
            t22[f as usize][t as usize] = coef_22a8(cos, p, f, t, &mut trig);
            t23[f as usize][t as usize] = coef_23c8(cos, p, f, t, &mut trig);
        }
    }
    (t22, t23)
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

    const P: TableParameters = TableParameters {
        car_08: 4,
        car_20fc: 800,
        car_2100: 0,
        car_2104: 4096,
        car_210c: 800,
        car_2110: 0,
        obj_2768_20: 64,
        obj_2768_28: 64,
        obj_2770_20: 64,
        obj_2770_28: 32,
    };

    type Fields = ([i16; 10], [i32; 2]);

    fn fields(c: &Coef) -> Fields {
        (
            [
                c.o00, c.o02, c.o04, c.o06, c.o08, c.o0a, c.o0e, c.o10, c.o14, c.o16,
            ],
            [c.i18, c.i1c],
        )
    }

    #[test]
    fn block_22a8_computed_hand() {
        let mut trig = Trig { l24: 4096, l28: 0 };
        let c = coef_22a8(&synthetic_cos(), &P, 1, 0, &mut trig);
        assert_eq!(trig, Trig { l24: 4096, l28: 0 });
        assert_eq!(
            fields(&c),
            (
                // o00,o02,o04,o06,o08,o0a,o0e,o10,o14,o16
                [6656, -832, 3276, 8192, -2048, -13056, -52, -8192, -128, -26304],
                [48, 19]
            )
        );
    }

    #[test]
    fn block_23c8_computed_hand() {
        // f=1,t=0: i17=4096, i12=1024, i13=64, i3=i9=0, i16=-6, i4=32768, i11=2048,
        // l1c=-253952, i10=99, i18=99, i7=0, i5=-6138, i10'=-792, X=792 (A=0),
        // B=99·2^24, kB=405504.
        let mut trig = Trig { l24: 4096, l28: 0 };
        let c = coef_23c8(&synthetic_cos(), &P, 1, 0, &mut trig);
        assert_eq!(
            fields(&c),
            ([6336, 792, 49, 0, 0, -3168, 49, -2048, 0, 1584], [0, -10])
        );
    }

    #[test]
    fn input_zero_is_not_writing() {
        let (a, b) = compute_tables(&synthetic_cos(), &P);
        assert_eq!(fields(&a[0][0]), fields(&Coef::default()));
        assert_eq!(fields(&b[0][0]), fields(&Coef::default()));
    }
}
