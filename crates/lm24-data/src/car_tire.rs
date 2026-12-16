//! The wheel block of the tyre model (`CarUpdateBodyPlayer`, `0x43a6a0`).
//!
//! For each wheel the suspension solver gives a request: the 2D vector (longitudinal, lateral) of
//! force the wheel would like to pass to the ground. This block compares its length with the grip
//! limit of the surface (`base × grip × slice`). If the request exceeds the limit, the wheel slips:
//! the force is cut to the limit and the excess goes to the slip.

use crate::car_sim::{magic_div, vec_length};

/// Rows of the surface table (step `0x60`) the block reads, already indexed by the wheel's
/// material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SurfaceTable {
    /// `*(int*)(0x4bcf6c + mat*0x60)`: grip (Q12) that multiplies the base of the limit.
    pub grip: i32,
    /// `*(int*)(0x4bcf74 + mat*0x60)`: effort against speed.
    pub effort: i32,
    /// `*(int*)(0x4bcf84 + mat*0x60)`: slip allowance (scale of `VecScale`).
    pub gap: i32,
}

/// Everything the wheel block reads, each field with its offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WheelInput {
    /// `car+0x4ac`. Only enters the scale `DAT_006c955c` (< 10000).
    pub car_4ac: i32,
    /// Local longitudinal velocity (= `car+0x262c` in the original).
    pub local_1c: i32,
    /// Force slice of this wheel (≤ 0 ⇒ no load).
    pub location_slice_200: i32,
    /// Material (type) of the surface under the wheel.
    pub location_material_16c: i32,
    /// Row of the table `0x4bcf6c`/`74`/`84` for `location_material_16c`.
    pub table: SurfaceTable,
    /// `car+0x272c`: base of the limit of wheel 3 (`0x274c`/… in the others).
    pub car_272c: i32,
    /// `car+0x2520`: if > 0, the base is reduced by the speed.
    pub car_2520: i32,
    /// `car+0x262c`: speed (`|v|` enters the limit).
    pub car_262c: i32,
    /// `car+0x2190` (l.1346).
    pub car_2190: i32,
    /// `car+0x20a4` (l.1346).
    pub car_20a4: i32,
    /// `car+0x2730`: field of wheel 3.
    pub car_2730: i32,
    /// `car+0x2164` (l.1395/1401).
    pub car_2164: i32,
    /// `car+0x217c`: middle component of `VecScale` (wheel 3).
    pub car_217c: i32,
    /// `car+0x2500`: brake (`>> 11`).
    pub car_2500: i32,
    /// `car+0x24f8`: throttle (`>> 12`).
    pub car_24f8: i32,
    /// `car+0x2180`: steering mode (2 ⇒ `>>1`, 3 ⇒ `>>2` when the material is 2).
    pub car_2180: i32,
    /// `car+0x2519` (byte): `!= 0` ⇒ a negative second component is `>> 2`.
    pub car_2519: u8,
    /// The wheel's request on entry (axis 1), from the solver.
    pub request_38: i32,
    /// The wheel's request on entry (axis 2), from the solver.
    pub request_3c: i32,
    /// The divisor of the ratios `(x<<12)/slice` of the Free wheels (C and D do not divide by their
    /// own slice).
    pub location_divider_1fc: i32,
}

/// Variant of the block. There are two families: A and B have brake/throttle
/// (`car+0x2500`/`0x24f8`) and the effort of table `4bcf74`; C and D do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WheelKind {
    /// Blocks A and B.
    Driving,
    /// Blocks C and D.
    Free,
}

/// The four blocks, in the original's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wheel {
    A,
    B,
    C,
    D,
}

impl Wheel {
    pub const ALL: [Wheel; 4] = [Wheel::A, Wheel::B, Wheel::C, Wheel::D];

    pub fn kind(self) -> WheelKind {
        match self {
            Wheel::A | Wheel::B => WheelKind::Driving,
            Wheel::C | Wheel::D => WheelKind::Free,
        }
    }
}

/// The final slip sum (stored `>> 3` in `car+0x25a0`): the sum of the contributions of the four
/// blocks.
pub fn location_sum_188(outputs: &[WheelOutput; 4]) -> i32 {
    outputs.iter().fold(0i32, |a, s| a.wrapping_add(s.local_188))
}

/// Everything the block writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WheelOutput {
    /// `DAT_006c955c` (global, always written).
    pub dat_006c955c: i32,
    /// The slip accumulator (`length − limit`, or 0; 1 in the branches without load/grip).
    pub location_accumulator_190: i32,
    /// `local_38` final (l.1478).
    pub local_38: i32,
    /// `local_3c` final (l.1477).
    pub local_3c: i32,
    /// `None` when the block does not write it (branches without load).
    pub local_178: Option<i32>,
    /// `None` when the block does not write it (branches without load).
    pub local_18c: Option<i32>,
    /// `local_188` (l.1466/1472/1475).
    pub local_188: i32,
    /// Increment of `car+0x20ac`.
    pub inc_20ac: i32,
    /// Increment of `car+0x2644`.
    pub inc_2644: i32,
    /// Increment of `car+0x259c`.
    pub inc_259c: i32,
}

/// `x / y + ((x % y) >> 31)`: the compiler's division (rounds down with a negative remainder). `y
/// == 0` returns 0 (the original would crash).
#[inline]
pub fn div_c(x: i32, y: i32) -> i32 {
    if y == 0 {
        return 0;
    }
    x.wrapping_div(y).wrapping_add(x.wrapping_rem(y) >> 31)
}

/// `(x ^ (x >> 31)) - (x >> 31)`: the compiler's absolute value.
#[inline]
pub(crate) fn abs_c(x: i32) -> i32 {
    let s = x >> 31;
    (x ^ s).wrapping_sub(s)
}

/// `VecScale` (`0x448a70`): `(a·s >> 12, b·s >> 12, c·s >> 12)`.
#[inline]
pub fn vec_scale(v: [i32; 3], s: i32) -> [i32; 3] {
    [
        v[0].wrapping_mul(s) >> 12,
        v[1].wrapping_mul(s) >> 12,
        v[2].wrapping_mul(s) >> 12,
    ]
}

/// `DAT_0049c6ec`: the constant of the division by 10000 of `DAT_006c955c`.
pub const MAGIC_C6EC: u32 = 0x68DB_8BAD;

/// `DAT_006c955c`: `|car+0x4ac|·0x1000/10000 + 1` below 10000, otherwise `0x1000`.
fn slip_scale(car_4ac: i32) -> i32 {
    if car_4ac < 10000 {
        let u = (abs_c(car_4ac) as u32).wrapping_mul(0x1000) as i32;
        // `(((u ^ s) * magic >> 0x2c) ^ s) + 1` with s = u >> 31
        magic_div(u, MAGIC_C6EC, 0x2c).wrapping_add(1)
    } else {
        0x1000
    }
}

/// The grip limit of the wheel, before the slice, already multiplied by the grip. `< 1` ⇒ wheel
/// without grip.
fn limit_without_slice(e: &WheelInput) -> i32 {
    let mut base = e.car_272c;
    if 0 < e.car_2520 {
        let v = abs_c(e.car_262c);
        let sub = ((v.wrapping_mul(e.car_2190)) >> 0xe).wrapping_mul(e.car_20a4) >> 5;
        let reduced = base.wrapping_sub(sub);
        base = base.wrapping_mul(3) >> 2;
        if base <= reduced {
            base = reduced;
        }
    }
    base.wrapping_mul(e.table.grip) >> 0xc
}

/// The "no load" branch: the original's fixed output.
fn without_load(dat: i32) -> WheelOutput {
    WheelOutput {
        dat_006c955c: dat,
        location_accumulator_190: 1,
        ..Default::default()
    }
}

/// The pair of forces before `VecScale`, Driven variant (blocks A and B).
fn driving_pair(e: &WheelInput, limit: i32, u50: i32) -> (i32, i32) {
    let t74 = e.table.effort;
    let mut local_6c = t74
        .wrapping_mul(0x20)
        .wrapping_add((abs_c(e.car_262c).wrapping_mul(t74)) >> 0xc);
    if e.car_2500 < 1 {
        if 0 < e.car_24f8 {
            local_6c = local_6c.wrapping_mul(e.car_24f8) >> 0xc;
        }
    } else {
        local_6c = local_6c.wrapping_mul(e.car_2500) >> 0xb;
    }
    if e.location_material_16c == 2 {
        if e.car_2180 == 2 {
            local_6c >>= 1;
        } else if e.car_2180 == 3 {
            local_6c >>= 2;
        }
    }
    if 0x2000 < local_6c {
        local_6c = 0x2000;
    }
    let abs3c = abs_c(u50); // iVar24
    if abs3c < limit {
        let t = e.car_2730.wrapping_mul(abs3c);
        let l68 = e.car_2730.wrapping_add(div_c(t, limit));
        local_6c = local_6c.wrapping_add(e.car_2164);
        let t = abs3c.wrapping_mul(local_6c);
        (l68, local_6c.wrapping_add(div_c(t, limit)))
    } else {
        (
            e.car_2730.wrapping_mul(2),
            local_6c.wrapping_add(e.car_2164).wrapping_mul(2),
        )
    }
}

/// The pair of forces before `VecScale`, Free variant (blocks C and D): without the table effort
/// and without brake/throttle.
fn free_pair(e: &WheelInput, limit: i32, u50: i32) -> (i32, i32) {
    let abs3c = abs_c(u50);
    if abs3c < limit {
        let t = e.car_2730.wrapping_mul(abs3c);
        let l68 = e.car_2730.wrapping_add(div_c(t, limit));
        let t = abs3c.wrapping_mul(e.car_2164);
        (l68, e.car_2164.wrapping_add(div_c(t, limit)))
    } else {
        (e.car_2730.wrapping_mul(2), e.car_2164.wrapping_mul(2))
    }
}

/// The block of one wheel. `kind` chooses the variant; see the module documentation.
pub fn generic_block(e: &WheelInput, kind: WheelKind) -> WheelOutput {
    let dat = slip_scale(e.car_4ac);
    let i_vel = abs_c(e.local_1c); // iVar28
    let u39 = e.request_38;
    let u50 = e.request_3c;
    // The divisor of the ratios `(x<<12)/slice`: A and B divide by their own slice; C and D by the
    // given divisor.
    let divider = match kind {
        WheelKind::Driving => e.location_slice_200,
        WheelKind::Free => e.location_divider_1fc,
    };

    if e.location_slice_200 < 1 {
        return without_load(dat);
    }
    let limit_a = match kind {
        WheelKind::Driving => limit_without_slice(e),
        // `tab4bcf6c[mat] * car+0x26ec/0x270c >> 12`, without 0x2520.
        WheelKind::Free => e.car_272c.wrapping_mul(e.table.grip) >> 0xc,
    };
    if limit_a < 1 {
        return without_load(dat);
    }
    let limit = limit_a.wrapping_mul(e.location_slice_200) >> 0xc; // iVar35

    let local_68: i32;
    let local_178: i32;
    if i_vel == 0 {
        local_68 = 0;
        local_178 = u39; // local_178 = local_38 (== uVar39)
    } else {
        let (mut l68, mut local_6c) = match kind {
            WheelKind::Driving => driving_pair(e, limit, u50),
            WheelKind::Free => free_pair(e, limit, u50),
        };
        let s = (e.table.gap.wrapping_mul(dat) >> 0xc).wrapping_mul(i_vel) >> 0xe;
        let [n68, local_70, n6c] = vec_scale([l68, e.car_217c, local_6c], s);
        l68 = n68;
        local_6c = n6c;

        let mut iv22 = div_c(l68.wrapping_shl(0xc), divider);
        let mut iv24 = div_c(local_6c.wrapping_shl(0xc), divider);
        iv24 = if iv24 < 1 {
            0x1000
        } else {
            iv24.wrapping_add(0x1000)
        };
        let iv23 = abs_c(u39).wrapping_add(local_70).wrapping_mul(0x1000);
        let mut l38 = div_c(iv23, iv24);
        iv22 = if iv22 < 1 {
            0x1000
        } else {
            iv22.wrapping_add(0x1000)
        };
        let mut l178 = div_c(u39.wrapping_shl(0xc), iv22);
        if -1 < l38 && l38 < abs_c(l178) {
            if l178 < 1 {
                l38 = l38.wrapping_neg();
            }
            l178 = l38;
        }
        local_68 = l68;
        local_178 = l178;
    }

    // l.1432
    let length = vec_length(local_178, 0, u50);
    let acum: i32;
    let l3c: i32;
    let l178f: i32;
    if limit < length {
        let s = div_c(limit.wrapping_shl(0xc), length);
        let [a, _, mut c] = vec_scale([local_178, 0, u50], s);
        if e.car_2519 != 0 && c < 0 {
            c >>= 2;
        }
        acum = length.wrapping_sub(limit);
        l3c = c;
        l178f = a;
    } else {
        acum = 0;
        l3c = u50;
        l178f = local_178;
    }
    // `local_18c == local_3c` final e `local_38 == local_178` final (l.1477–1478)
    let l18c = l3c;

    // l.1449–1476
    let delta = l178f.wrapping_sub(u39); // uVar39
    let abs_delta = abs_c(delta); // iVar35
    let inc_2644 = abs_delta.wrapping_add(abs_c(l18c.wrapping_sub(u50)));
    let mut inc_259c = 0i32;
    if 0x6c < i_vel {
        if local_68.wrapping_mul(2) < abs_delta {
            inc_259c = 0x1000;
        } else if local_68 < abs_delta {
            let t = abs_delta.wrapping_sub(local_68).wrapping_mul(0x1000);
            inc_259c = div_c(t, local_68);
        }
    }
    let local_188 = if i_vel < 0x6d {
        0
    } else if acum == 0 {
        let q = div_c(delta.wrapping_mul(0x4000), i_vel);
        abs_c(q.wrapping_mul(l178f) >> 0xc)
    } else {
        0
    };

    WheelOutput {
        dat_006c955c: dat,
        location_accumulator_190: acum,
        local_38: l178f,
        local_3c: l3c,
        local_178: Some(l178f),
        local_18c: Some(l18c),
        local_188,
        inc_20ac: abs_delta,
        inc_2644,
        inc_259c,
    }
}

/// Input of the tail: what is read to write `car+0x2574/78/7c/80`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TailInput<'a> {
    /// `car+0x262c` (only its absolute value is used).
    pub car_262c: i32,
    /// `*(char*)(car+0x2624..0x2627)`: material index of each position of the tail (`i = 0..3` →
    /// `+0x2574 + 4i`). Signed `char`.
    pub materials: [i8; 4],
    /// Column `0x4bcf70` of the surface table, indexed by the material. An index outside the table
    /// counts as 0.
    pub tab_4bcf70: &'a [i32],
    /// Slip accumulators by position of the tail: `[C, D, A, B]`.
    pub accumulators: [i32; 4],
}

/// Output of the tail.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TailOutput {
    /// `car+0x2574`, `0x2578`, `0x257c`, `0x2580`.
    pub forces: [i32; 4],
    /// `Σ|forces| > 0x40` (smoke flag, signed comparison).
    pub smoke: bool,
}

/// The tail: `force_i = (tab4bcf70[mat_i] * |car+0x262c| >> 14) + accumulator_i`, and `smoke =
/// Σ|force_i| > 0x40`.
pub fn tail(e: &TailInput) -> TailOutput {
    let v = abs_c(e.car_262c);
    let mut forces = [0i32; 4];
    let mut sum = 0i32;
    for i in 0..4 {
        let t = usize::try_from(e.materials[i])
            .ok()
            .and_then(|m| e.tab_4bcf70.get(m))
            .copied()
            .unwrap_or(0);
        let f = (t.wrapping_mul(v) >> 0xe).wrapping_add(e.accumulators[i]);
        forces[i] = f;
        sum = sum.wrapping_add(abs_c(f));
    }
    TailOutput {
        forces,
        smoke: 0x40 < sum,
    }
}

/// Input of the counter decay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DecayInput {
    /// The sum of the wheel slips.
    pub local_188: i32,
    /// `car+0x25b4` (l.1830).
    pub car_25b4: i32,
    /// `car+0x24f4` (l.1830).
    pub car_24f4: i32,
    /// Current `car+0x263c`.
    pub car_263c: i32,
    /// Current `car+0x2640`.
    pub car_2640: i32,
    /// Current `car+0x2644`.
    pub car_2644: i32,
    /// Current `car+0x2648`.
    pub car_2648: i32,
    /// `car+0x2114` (l.1837; `k = car+0x2114 − 1000`).
    pub car_2114: i32,
}

/// Output of the decay: the final values written to the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DecayOutput {
    /// `car+0x25a0 = local_188 >> 3` (l.1829).
    pub car_25a0: i32,
    /// `car+0x263c` final (l.1839/1847).
    pub car_263c: i32,
    /// `car+0x2640` final (l.1841/1850).
    pub car_2640: i32,
    /// `car+0x2644` final (l.1843/1853).
    pub car_2644: i32,
    /// `car+0x2648` final (l.1845/1856).
    pub car_2648: i32,
}

/// Decay of the counters; the factor depends on `|25b4 − 24f4|` (how far the steering is from its
/// target).
pub fn counter_decay(e: &DecayInput) -> DecayOutput {
    let d = e.car_25b4.wrapping_sub(e.car_24f4);
    let f = (abs_c(d) >> 1).wrapping_add(0x1c2);
    let a = e.car_263c.wrapping_mul(f) >> 8;
    let b = f.wrapping_mul(e.car_2640) >> 8;
    let k = e.car_2114.wrapping_add(-1000);
    let a = a.wrapping_add(k.wrapping_mul(a) >> 7);
    let b = b.wrapping_add(k.wrapping_mul(b) >> 7);
    let c = e.car_2644.wrapping_add(e.car_2644.wrapping_mul(k) >> 7);
    let d4 = e.car_2648.wrapping_add(k.wrapping_mul(e.car_2648) >> 7);
    DecayOutput {
        car_25a0: e.local_188 >> 3,
        car_263c: if a < 0 { 0 } else { a },
        car_2640: if b < 0 { 0 } else { b },
        car_2644: if c < 0 { 0 } else { c },
        car_2648: if d4 < 0 { 0 } else { d4 },
    }
}

/// Input of the moment limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LimitInput {
    /// `local_3c` (l.1858).
    pub local_3c: i32,
    /// `local_44` (l.1858).
    pub local_44: i32,
    /// `car+0x2524` (l.1859).
    pub car_2524: i32,
    /// `car+0x20e0` (l.1861; `D = car+0x20e0 − 0x2ee`).
    pub car_20e0: i32,
    /// `car+0x2190` (l.1862).
    pub car_2190: i32,
    /// `car+0x4ac` (ceiling `0x7fff`, signed).
    pub car_4ac: i32,
}

/// Output of the moment limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LimitOutput {
    /// `iVar22 = local_3c + local_44` (l.1858).
    pub sum: i32,
    /// With a ceiling of `0x7fff` (no floor).
    pub local_f8: i32,
    /// The factor `(…>>14)+0x800`.
    pub factor: i32,
    /// `local_1d0` (l.1872–1888).
    pub local_1d0: i32,
}

/// The moment limits. `D == 0` (the original would crash) returns 0 in the division, as in
/// [`div_c`].
pub fn moment_limits(e: &LimitInput) -> LimitOutput {
    let sum = e.local_3c.wrapping_add(e.local_44);
    let q = e.car_2524.wrapping_add(-0x2ee);
    let q = q.wrapping_mul(q);
    let d = e.car_20e0.wrapping_add(-0x2ee);
    let q = div_c(q, d).wrapping_mul(e.car_2190);
    let mut local_f8 = div_c(q, d);
    if 0x7fff < local_f8 {
        local_f8 = 0x7fff;
    }
    let m = if 0x7fff < e.car_4ac {
        0x7fff
    } else {
        e.car_4ac
    };
    let factor = (m.wrapping_mul(-0x800).wrapping_add(0x200_0000) >> 0xe).wrapping_add(0x800);
    let local_1d0;
    if sum < 1 {
        let mut r = sum;
        if sum < 0 {
            r = local_f8.wrapping_add(sum);
            let t = sum.wrapping_mul(factor) >> 0xc;
            if t < r {
                r = t;
            }
        }
        local_1d0 = r;
    } else {
        let mut r = sum.wrapping_sub(local_f8);
        let t = sum.wrapping_mul(factor) >> 0xc;
        if r < t {
            r = t;
        }
        local_1d0 = r;
    }
    LimitOutput {
        sum,
        local_f8,
        factor,
        local_1d0,
    }
}

#[cfg(test)]
mod scale_tests {
    use super::slip_scale;

    #[test]
    fn slip_scale_grows_until_10000() {
        assert_eq!(slip_scale(0), 1);
        assert_eq!(slip_scale(5000), 2049);
        assert_eq!(slip_scale(-5000), 2049);
        assert_eq!(slip_scale(9000), 3687);
        assert_eq!(slip_scale(10000), 0x1000);
    }
}
