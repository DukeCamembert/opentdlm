//! Distribution of the forces per wheel, pitch and roll, from `CarUpdateBodyPlayer` (`0x43a6a0`).
//! Pure functions over `Input`/`State`.
//!
//! `VecRecord` models `DAT_006c9aa0/a4/a8` and the matrix `DAT_006c9ae0..` (`[i16; 9]` row-major).

use crate::car_tire::vec_scale;

/// Coefficients of a table row (`car+0x22a8` or `car+0x23c8`). Names = offsets.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Coef {
    pub o00: i16,
    pub o02: i16,
    pub o04: i16,
    pub o06: i16,
    pub o08: i16,
    pub o0a: i16,
    pub o0e: i16,
    pub o10: i16,
    pub o14: i16,
    pub o16: i16,
    pub i18: i32,
    pub i1c: i32,
}

/// Table indexed `[front][rear]` (0..=2 each).
pub type Table = [[Coef; 3]; 3];

/// External inputs.
pub struct Input<'a> {
    /// `car+0x2108` (l.2169)
    pub flags_2108: u32,
    /// `local_134` (l.2202)
    pub local_134: u32,
    /// `iVar15` (l.2181)
    pub ivar15: i32,
    /// `iVar20` (l.2187)
    pub ivar20: i32,
    /// `iVar32` (l.2194)
    pub ivar32: i32,
    /// `iVar34` (l.2200)
    pub ivar34: i32,
    /// `iVar31` (l.2262)
    pub ivar31: i32,
    /// `iVar25` (l.2262)
    pub ivar25: i32,
    /// `iVar33` (l.2381)
    pub ivar33: i32,
    /// `iVar14` (l.2381)
    pub ivar14: i32,
    /// `car+0x2568` (l.2194)
    pub car_2568: i32,
    /// `car+0xc` (l.2292)
    pub car_0c: i32,
    /// `car+0x520` (l.2292)
    pub car_520: i32,
    /// Already with its ceiling.
    pub local_e8: i32,
    /// `local_e0` (l.2292)
    pub local_e0: i32,
    /// `local_20c` (l.2243)
    pub local_20c: i32,
    /// `local_194` (l.2244)
    pub local_194: i32,
    /// Table `car+0x22a8`
    pub tab_pitching: &'a Table,
    /// Table `car+0x23c8`
    pub tab_sway: &'a Table,
    /// The matrix `DAT_006c9b20` of RotateVectorNormalize
    pub mat_b20: [i16; 9],
    /// `DAT_004b619a[i & 0xfff]` (index already masked)
    pub sen: &'a dyn Fn(usize) -> i32,
    /// The ceiling of the roll increment before it is subtracted: `None` for the player;
    /// `Some(500)` for the AI (`CarUpdateBodyAi`).
    pub sway_ceiling: Option<i32>,
}

/// Updated state.
#[derive(Debug, Clone, Copy)]
pub struct State {
    pub local_fc: i32,
    pub local_10c: i32,
    pub local_114: i32,
    pub local_124: i32,
    pub local_60: i32,
    pub local_58: i32,
    /// Enters the pitch and is rewritten by the roll
    pub local_17c: i32,
    /// Enters the pitch and is rewritten by the roll
    pub local_180: i32,
    /// `car+0xa4..0xb4` (9 × i16)
    pub matrix: [i16; 9],
}

/// `DAT_006c9aa0/a4/a8` + matrix `DAT_006c9ae0`.
#[derive(Debug, Clone, Copy, Default)]
pub struct VecRecord {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub m: [i16; 9],
}

impl VecRecord {
    fn set(&mut self, x: i32, y: i32, z: i32) {
        self.x = x;
        self.y = y;
        self.z = z;
    }

    /// `FUN_004485d0`: v = M·v (>>12, no ceiling).
    pub fn mult_matrix(&mut self) {
        let m = |i: usize| self.m[i] as i32;
        let (x, y, z) = (self.x, self.y, self.z);
        let nx = (m(0).wrapping_mul(x))
            .wrapping_add(m(1).wrapping_mul(y))
            .wrapping_add(m(2).wrapping_mul(z))
            >> 12;
        let ny = (m(3).wrapping_mul(x))
            .wrapping_add(m(4).wrapping_mul(y))
            .wrapping_add(m(5).wrapping_mul(z))
            >> 12;
        let nz = (m(6).wrapping_mul(x))
            .wrapping_add(m(7).wrapping_mul(y))
            .wrapping_add(m(8).wrapping_mul(z))
            >> 12;
        self.set(nx, ny, nz);
    }

    /// `RotateVectorNormalize` with the matrix `b20`; the result is limited to `[-0x8000, 0x7fff]`
    /// (`FUN_004489a0`).
    pub fn rotate_normalize(&mut self, b: &[i16; 9]) {
        let m = |i: usize| b[i] as i32;
        let (x, y, z) = (self.x, self.y, self.z);
        let r = |a: usize| {
            (m(a).wrapping_mul(x))
                .wrapping_add(m(a + 1).wrapping_mul(y))
                .wrapping_add(m(a + 2).wrapping_mul(z))
                >> 12
        };
        let lim = |v: i32| v.clamp(-0x8000, 0x7fff);
        let (nx, ny, nz) = (lim(r(0)), lim(r(3)), lim(r(6)));
        self.set(nx, ny, nz);
    }
}

/// Sum of two parts conditioned by bits + count.
fn sum2(on_a: bool, a: i32, on_b: bool, b: i32) -> (i32, u32) {
    let mut s = if on_a { a } else { 0 };
    let mut c = on_a as u32;
    if on_b {
        s = s.wrapping_add(b);
        c += 1;
    }
    (s, c)
}

/// 2 → `>> 1`; 0 → `fallback`; 1 → soma.
fn reduce(s: i32, c: u32, fallback: i32) -> i32 {
    match c {
        2 => s >> 1,
        0 => fallback,
        _ => s,
    }
}

/// Ceiling ±0x514.
fn ceiling(u: i32) -> i32 {
    u.clamp(-0x514, 0x514)
}

/// The angle: `u = l50>>6; if (u ^ (l50>>31)) <= (l50>>31) u = 0`.
pub fn angle(local_50: i32) -> i32 {
    let mut u = local_50 >> 6;
    let s = local_50 >> 31;
    if (u ^ s) <= s {
        u = 0;
    }
    u
}

/// Pitch.
pub fn pitching(e: &Input, s: &mut State) {
    let f = e.flags_2108;
    let (a, ca) = sum2(f & 1 != 0, s.local_17c, f & 2 != 0, s.local_180);
    let (b, cb) = sum2(f & 4 != 0, e.ivar15, f & 8 != 0, e.ivar20);
    let uvar43 = reduce(a, ca, e.car_2568.wrapping_add(e.ivar32.wrapping_mul(0x80)));
    let ivar28 = reduce(b, cb, e.car_2568.wrapping_add(e.ivar34.wrapping_mul(0x80)));

    let g = e.local_134;
    let (u21, c12) = sum2(g & 1 != 0, s.local_fc, g & 2 != 0, s.local_10c);
    let (u39, c144) = sum2(g & 4 != 0, s.local_114, g & 8 != 0, s.local_124);
    if c12 + c144 == 0 {
        s.local_60 = s.local_60.wrapping_add(e.local_e8);
        return;
    }
    let u21 = reduce(
        u21,
        c12,
        e.car_2568.wrapping_add(e.ivar32.wrapping_mul(0x80)),
    );
    let u39 = reduce(
        u39,
        c144,
        e.car_2568.wrapping_add(e.ivar34.wrapping_mul(0x80)),
    );
    let dd = u21.wrapping_sub(u39).wrapping_mul(2);
    let t = &e.tab_pitching[c12 as usize][c144 as usize];
    let diff = uvar43.wrapping_sub(ivar28);
    let mul = |c: i16, v: i32| (c as i32).wrapping_mul(v) >> 12;

    let u = mul(t.o04, diff)
        .wrapping_add(mul(t.o02, e.local_20c))
        .wrapping_add(mul(t.o0e, e.local_194))
        .wrapping_add(mul(t.o00, e.local_e8))
        .wrapping_add(mul(t.o10, dd))
        .wrapping_add(t.i1c);
    let iv27 = (t.o06 as i32).wrapping_mul(e.local_e8);
    let local_18 = mul(t.o16, dd);
    let u = ceiling(u);

    let [v48, v4c, v50] = vec_scale([e.ivar31, e.ivar25, 0x28b], u << 6);
    s.local_fc = s.local_fc.wrapping_add(v48);
    s.local_10c = s.local_10c.wrapping_add(v48);
    s.local_114 = s.local_114.wrapping_add(v4c);
    s.local_124 = s.local_124.wrapping_add(v4c);
    let u = angle(v50);
    let sen = (e.sen)((u & 0xfff) as usize);
    let cos = (e.sen)((((u & 0xfff) + 0x400) & 0xfff) as usize);

    let mut r = VecRecord::default();
    r.set(0, cos, sen.wrapping_neg());
    r.rotate_normalize(&e.mat_b20);
    s.matrix[1] = r.x as i16;
    s.matrix[4] = r.y as i16;
    s.matrix[7] = r.z as i16;
    r.set(0, sen, cos);
    r.rotate_normalize(&e.mat_b20);
    s.matrix[2] = r.x as i16;
    s.matrix[5] = r.y as i16;
    s.matrix[8] = r.z as i16;

    s.local_60 = t
        .i18
        .wrapping_add(local_18)
        .wrapping_add(s.local_60)
        .wrapping_add(mul(t.o0a, diff))
        .wrapping_add(mul(t.o08, e.local_20c))
        .wrapping_add(mul(t.o14, e.local_194))
        .wrapping_add(iv27 >> 12);
}

/// Roll. Uses the matrix already written by the pitch.
pub fn sway(e: &Input, s: &mut State) {
    let ivar28 = (e.local_e0 >> 5).wrapping_add(e.car_0c.wrapping_mul(e.car_520) >> 13);
    let f = e.flags_2108;
    let fb = e
        .car_2568
        .wrapping_add(e.ivar32.wrapping_add(e.ivar34).wrapping_mul(0x40));
    if f & 1 == 0 {
        s.local_17c = 0;
    }
    let (a, ca) = sum2(true, s.local_17c, f & 4 != 0, e.ivar15);
    // `sum2(true, ..)`: the base part counts only if bit1
    let ca = ca - (f & 1 == 0) as u32;
    s.local_17c = reduce(a, ca, fb);
    if f & 2 == 0 {
        s.local_180 = 0;
    }
    let (b, cb) = sum2(true, s.local_180, f & 8 != 0, e.ivar20);
    let cb = cb - (f & 2 == 0) as u32;
    s.local_180 = reduce(b, cb, fb);

    let g = e.local_134;
    let (u21, c12) = sum2(g & 1 != 0, s.local_fc, g & 4 != 0, s.local_114);
    let (u43, c144) = sum2(g & 2 != 0, s.local_10c, g & 8 != 0, s.local_124);
    if c12 + c144 == 0 {
        s.local_58 = s.local_58.wrapping_add(ivar28);
        return;
    }
    let u21 = reduce(u21, c12, fb);
    let u43 = reduce(u43, c144, fb);
    let dd = u21.wrapping_sub(u43).wrapping_mul(2);
    let t = &e.tab_sway[c12 as usize][c144 as usize];
    let diff = s.local_17c.wrapping_sub(s.local_180);
    let mul = |c: i16, v: i32| (c as i32).wrapping_mul(v) >> 12;

    let u = mul(t.o04, diff)
        .wrapping_add(mul(t.o02, e.local_20c))
        .wrapping_add(mul(t.o0e, e.local_194))
        .wrapping_add(mul(t.o00, ivar28))
        .wrapping_add(mul(t.o10, dd))
        .wrapping_add(t.i1c);
    let local_18 = mul(t.o16, dd);
    let u = ceiling(u);

    let [v48, v4c, v50] = vec_scale([e.ivar33, e.ivar14, 0x28b], u << 6);
    s.local_fc = s.local_fc.wrapping_add(v48);
    s.local_10c = s.local_10c.wrapping_sub(v48);
    s.local_114 = s.local_114.wrapping_add(v4c);
    s.local_124 = s.local_124.wrapping_sub(v4c);
    let u = angle(v50);
    let idx = u.wrapping_neg() & 0xfff;
    let sen = (e.sen)(idx as usize);
    let cos = (e.sen)(((idx + 0x400) & 0xfff) as usize);

    let mut r = VecRecord {
        m: s.matrix,
        ..Default::default()
    }; // FUN_00447a60
    r.set(cos, sen.wrapping_neg(), 0);
    r.mult_matrix();
    s.matrix[0] = r.x as i16;
    s.matrix[3] = r.y as i16;
    s.matrix[6] = r.z as i16;
    r.set(sen, cos, 0);
    r.mult_matrix();
    s.matrix[1] = r.x as i16;
    s.matrix[4] = r.y as i16;
    s.matrix[7] = r.z as i16;

    match e.sway_ceiling {
        None => {
            s.local_58 = s
                .local_58
                .wrapping_sub(mul(t.o0a, diff))
                .wrapping_sub(mul(t.o08, e.local_20c))
                .wrapping_sub(mul(t.o14, e.local_194))
                .wrapping_sub(mul(t.o06, ivar28))
                .wrapping_sub(local_18)
                .wrapping_sub(t.i18);
        }
        Some(cap) => {
            // AI: the same sum in a single value, limited before the subtraction.
            let inc = mul(t.o0a, diff)
                .wrapping_add(mul(t.o08, e.local_20c))
                .wrapping_add(mul(t.o14, e.local_194))
                .wrapping_add(mul(t.o06, ivar28))
                .wrapping_add(local_18)
                .wrapping_add(t.i18);
            s.local_58 = s.local_58.wrapping_sub(inc.clamp(-cap, cap));
        }
    }
}

/// Pitch followed by roll.
pub fn distribute(e: &Input, s: &mut State) {
    pitching(e, s);
    sway(e, s);
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];

    fn state() -> State {
        State {
            local_fc: 0,
            local_10c: 0,
            local_114: 0,
            local_124: 0,
            local_60: 10,
            local_58: 20,
            local_17c: 0,
            local_180: 0,
            matrix: [7; 9],
        }
    }

    fn input<'a>(t: &'a Table, sen: &'a dyn Fn(usize) -> i32) -> Input<'a> {
        Input {
            flags_2108: 0,
            local_134: 0,
            ivar15: 0,
            ivar20: 0,
            ivar32: 0,
            ivar34: 0,
            ivar31: 0x1000,
            ivar25: 0,
            ivar33: 0,
            ivar14: 0,
            car_2568: 0,
            car_0c: 0,
            car_520: 0,
            local_e8: 5,
            local_e0: 64,
            local_20c: 0,
            local_194: 0,
            tab_pitching: t,
            tab_sway: t,
            mat_b20: ID,
            sen,
            sway_ceiling: None,
        }
    }

    #[test]
    fn without_wheels_only_accumulates() {
        let t = Table::default();
        let sen = |i: usize| i as i32;
        let e = input(&t, &sen);
        let mut s = state();
        distribute(&e, &mut s);
        assert_eq!(s.local_60, 15);
        assert_eq!(s.local_58, 22); // (64>>5) + 0
        assert_eq!(s.matrix, [7; 9]);
    }

    #[test]
    fn ai_sway_has_ceiling_500() {
        let mut t = Table::default();
        t[2][2].i18 = 3000;
        let sen = |i: usize| i as i32;
        let mut e = input(&t, &sen);
        e.local_134 = 0xf;
        let mut s = state();
        sway(&e, &mut s);
        assert_eq!(s.local_58, 20 - 3000);
        e.sway_ceiling = Some(500);
        let mut s = state();
        sway(&e, &mut s);
        assert_eq!(s.local_58, 20 - 500);
        t[2][2].i18 = -3000;
        let e = Input {
            sway_ceiling: Some(500),
            ..input(&t, &sen)
        };
        let mut s = state();
        s.local_58 = 0;
        let e = Input {
            local_134: 0xf,
            ..e
        };
        sway(&e, &mut s);
        assert_eq!(s.local_58, 500);
    }

    #[test]
    fn letter_angle() {
        assert_eq!(angle(0), 0);
        assert_eq!(angle(100), 1);
        assert_eq!(angle(-1), -1);
        assert_eq!(angle(-64), -1);
    }

    #[test]
    fn ceiling_pitching_and_matrix() {
        let mut t = Table::default();
        t[2][2].i1c = 5000;
        t[2][2].i18 = 3;
        let sen = |i: usize| i as i32;
        let mut e = input(&t, &sen);
        e.local_134 = 0xf;
        let mut s = state();
        pitching(&e, &mut s);
        // u = 0x514 → <<6 = 0x14500; a = 0x1000*0x14500>>12
        assert_eq!(s.local_fc, 0x14500);
        assert_eq!(s.local_114, 0);
        assert_eq!(s.local_60, 10 + 3);
        assert_eq!(&s.matrix[1], &0);
        assert_eq!(s.matrix[4], 1230);
        assert_eq!(s.matrix[7], -206);
        assert_eq!(s.matrix[5], 206);
        assert_eq!(s.matrix[8], 1230);
    }

    #[test]
    fn one_only_bit_does_not_divide() {
        let mut t = Table::default();
        t[1][0].i1c = 8;
        let sen = |_: usize| 0;
        let mut e = input(&t, &sen);
        e.local_134 = 1;
        let mut s = state();
        pitching(&e, &mut s);
        assert_eq!(s.local_fc, 8 << 6);
    }

    #[test]
    fn count_sway_17c_180() {
        let t = Table::default();
        let sen = |_: usize| 0;
        let mut e = input(&t, &sen);
        e.car_2568 = 100;
        e.ivar32 = 1;
        e.ivar34 = 2;
        e.ivar15 = 20;
        e.ivar20 = 40;
        // 0 bits → fallback (32+34)*0x40 + 2568
        let mut s = state();
        s.local_17c = 9;
        s.local_180 = 9;
        sway(&e, &mut s);
        assert_eq!((s.local_17c, s.local_180), (100 + 3 * 0x40, 100 + 3 * 0x40));
        e.flags_2108 = 0xf;
        s.local_17c = 10;
        s.local_180 = -100;
        sway(&e, &mut s);
        assert_eq!((s.local_17c, s.local_180), (15, -30));
        e.flags_2108 = 1 | 8;
        s.local_17c = 10;
        s.local_180 = 77;
        sway(&e, &mut s);
        assert_eq!((s.local_17c, s.local_180), (10, 40));
    }

    #[test]
    fn pitching_count_zero_is_two() {
        let mut t = Table::default();
        t[0][0].i1c = 1;
        t[2][2].i1c = 2;
        let sen = |_: usize| 0;
        let mut e = input(&t, &sen);
        e.ivar31 = 0x1000;
        e.local_134 = 0xf; // [2][2]
        let mut s = state();
        s.local_fc = 8;
        s.local_10c = 4;
        pitching(&e, &mut s);
        assert_eq!(s.local_fc, 8 + (2 << 6));
        e.local_134 = 0;
        let mut s = state();
        pitching(&e, &mut s);
        assert_eq!(s.local_60, 15);
    }

    #[test]
    fn sign_sway() {
        let mut t = Table::default();
        t[2][2].i1c = 64;
        t[2][2].i18 = 4;
        let sen = |_: usize| 0;
        let mut e = input(&t, &sen);
        e.local_134 = 0xf;
        e.ivar33 = 0x1000;
        e.ivar14 = 0x1000;
        let mut s = state();
        s.matrix = ID;
        sway(&e, &mut s);
        let d = 64 << 6;
        assert_eq!(s.local_fc, d);
        assert_eq!(s.local_10c, -d);
        assert_eq!(s.local_114, d);
        assert_eq!(s.local_124, -d);
        assert_eq!(s.local_58, 20 - 4);
    }
}
