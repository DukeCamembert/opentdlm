//! Forces and torques of `CarUpdateBodyPlayer` (`0x43a6a0`): the sum of forces and torques, the
//! ±0x8000 ceilings and the heights per slot, as pure functions with the original's integer
//! arithmetic.

use crate::car_tire::{div_c, vec_scale};

/// `VecCross`: `(out1, out2, out3)` for `(a,b,c)×(x,y,z)`, WITHOUT `>> 12`.
pub fn vec_cross(a: i32, b: i32, c: i32, x: i32, y: i32, z: i32) -> [i32; 3] {
    [
        c.wrapping_mul(y).wrapping_sub(b.wrapping_mul(z)),
        z.wrapping_mul(a).wrapping_sub(c.wrapping_mul(x)),
        b.wrapping_mul(x).wrapping_sub(a.wrapping_mul(y)),
    ]
}

/// Input of the force sum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SumInput {
    /// Before the sum.
    pub local_24: i32,
    /// `local_28`, `local_30`, `local_38`, `local_40` (l.2116).
    pub forces_x: [i32; 4],
    /// `local_1d0` (l.2117).
    pub local_1d0: i32,
    /// `local_2c` (l.2117/2118).
    pub local_2c: i32,
    /// `local_34` (l.2117/2119).
    pub local_34: i32,
    /// `local_1c` (l.2117).
    pub local_1c: i32,
    /// `local_3c` (l.2123) — `c` do 3.º `VecCross`.
    pub local_3c: i32,
    /// `local_44` (l.2127) — `c` do 4.º `VecCross`.
    pub local_44: i32,
    /// `iVar33` (l.2118/2119).
    pub i_var33: i32,
    /// `iVar44` (l.2118).
    pub i_var44: i32,
    /// `iVar31` (l.2118/2119).
    pub i_var31: i32,
    /// `iVar26` (l.2119).
    pub i_var26: i32,
    /// `iVar14` (l.2123/2127).
    pub i_var14: i32,
    /// `iVar27` (l.2123).
    pub i_var27: i32,
    /// `iVar25` (l.2123/2127).
    pub i_var25: i32,
    /// `iVar36` (l.2127).
    pub i_var36: i32,
    /// Before.
    pub local_5c: i32,
    /// `*(int*)(car+0xc)`: divisor.
    pub car_0c: i32,
}

/// Output of the force sum.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SumOutput {
    pub local_24: i32,
    pub local_214: i32,
    pub local_e8: i32,
    pub local_e0: i32,
    pub local_5c: i32,
}

/// l.2116–2132.
pub fn sum_binary_forces(e: &SumInput) -> SumOutput {
    let [f28, f30, f38, f40] = e.forces_x;
    let local_24 = e
        .local_24
        .wrapping_add(f28)
        .wrapping_add(f30)
        .wrapping_add(f38)
        .wrapping_add(f40);
    let local_214 = e
        .local_1d0
        .wrapping_add(e.local_2c)
        .wrapping_add(e.local_34)
        .wrapping_add(e.local_1c);
    let n = |v: i32| v.wrapping_neg();
    let c1 = vec_cross(f28, 0, e.local_2c, n(e.i_var33), n(e.i_var44), n(e.i_var31));
    let c2 = vec_cross(f30, 0, e.local_34, e.i_var33, n(e.i_var26), n(e.i_var31));
    let c3 = vec_cross(f38, 0, e.local_3c, n(e.i_var14), n(e.i_var27), n(e.i_var25));
    let c4 = vec_cross(f40, 0, e.local_44, e.i_var14, n(e.i_var36), n(e.i_var25));
    let local_e8 = c3[0]
        .wrapping_add(c1[0])
        .wrapping_add(c2[0])
        .wrapping_add(c4[0]);
    let local_e0 = c3[2]
        .wrapping_add(c2[2])
        .wrapping_add(c1[2])
        .wrapping_add(c4[2]);
    let i28 = c3[1]
        .wrapping_add(c1[1])
        .wrapping_add(c2[1])
        .wrapping_add(c4[1])
        .wrapping_mul(0x40);
    SumOutput {
        local_24,
        local_214,
        local_e8,
        local_e0,
        local_5c: e.local_5c.wrapping_add(div_c(i28, e.car_0c)),
    }
}

/// Input of the ceilings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CeilingInput {
    /// `*(int*)(car+0x2564)` (l.2140).
    pub car_2564: i32,
    /// `*(int*)(car+0x256c)` (l.2141).
    pub car_256c: i32,
    /// From [`sum_binary_forces`].
    pub local_e8: i32,
    /// `*(int*)(car+0xc)` (l.2159).
    pub car_0c: i32,
    /// `*(int*)(car+0x518)` (l.2159).
    pub car_518: i32,
    /// `*(int*)(car+0x7c)` (l.2160).
    pub car_7c: i32,
}

/// Output of the ceilings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CeilingOutput {
    pub local_20c: i32,
    pub local_194: i32,
    pub local_e8: i32,
}

fn ceiling(v: i32, inf: i32) -> i32 {
    if v < 0x8000 {
        v.max(inf)
    } else {
        0x7fff
    }
}

/// The ceilings: two values stay in `[-0x8000, 0x7fff]` and one in `[-0x7fff, 0x7fff]`.
pub fn ceilings(e: &CeilingInput) -> CeilingOutput {
    let alt = (e.car_0c.wrapping_mul(e.car_518) >> 0x12).wrapping_add(e.car_7c);
    let l = (e.local_e8.wrapping_mul(5) >> 6).wrapping_add(alt.wrapping_mul(0x40));
    CeilingOutput {
        local_20c: ceiling(e.car_2564, -0x8000),
        local_194: ceiling(e.car_256c, -0x8000),
        local_e8: ceiling(l, -0x7fff),
    }
}

/// Input of the heights.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeightInput {
    /// `local_fc` (l.2554).
    pub local_fc: i32,
    /// `local_10c` (l.2558).
    pub local_10c: i32,
    /// `local_114` (l.2562).
    pub local_114: i32,
    /// `local_124` (l.2565).
    pub local_124: i32,
    /// `(short)car+0xa6`, `+0xac`, `+0xb2` (l.2570–2571).
    pub axis: [i32; 3],
    /// `car+0x18`, `+0x1c`, `+0x20` before.
    pub car_pos: [i32; 3],
}

/// Output of the heights.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HeightOutput {
    /// `local_f0`.
    pub local_f0: i32,
    /// `uVar21` final.
    pub u_var21: i32,
    /// `car+0x18/1c/20` after.
    pub car_pos: [i32; 3],
    /// `car+0x25e8`, `0x25ec`, `0x25f0`, `0x25f4`.
    pub car_25e8: [i32; 4],
}

/// The heights per slot (signed comparisons).
pub fn slot_heights(e: &HeightInput) -> HeightOutput {
    let mut f0 = e.local_fc.wrapping_neg();
    if f0 == 0 || 0 < e.local_fc {
        f0 = 0;
    }
    let mut u = e.local_10c.wrapping_neg();
    if u <= f0 {
        u = f0;
    }
    for h in [e.local_114, e.local_124] {
        if u.wrapping_neg() != h && u <= h.wrapping_neg() {
            u = h.wrapping_neg();
        }
    }
    let s14 = e.local_114.wrapping_add(u);
    let l18 = e.local_124.wrapping_add(u);
    let d = vec_scale(e.axis, u);
    HeightOutput {
        local_f0: f0,
        u_var21: u,
        car_pos: [
            e.car_pos[0].wrapping_add(d[0]),
            e.car_pos[1].wrapping_add(d[1]),
            e.car_pos[2].wrapping_add(d[2]),
        ],
        car_25e8: [
            e.local_fc.wrapping_add(u),
            e.local_10c.wrapping_add(u),
            s14,
            l18,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cross_without_displacement() {
        // (1,0,2)×(3,4,5): out1=2*4-0=8, out2=5*1-2*3=-1, out3=0-1*4=-4
        assert_eq!(vec_cross(1, 0, 2, 3, 4, 5), [8, -1, -4]);
    }

    #[test]
    fn basic_sum() {
        let e = SumInput {
            local_24: 1,
            forces_x: [2, 3, 4, 5],
            local_1d0: 10,
            local_2c: 1,
            local_34: 2,
            local_1c: 3,
            i_var33: 1,
            car_0c: 64,
            local_5c: 7,
            ..Default::default()
        };
        let s = sum_binary_forces(&e);
        assert_eq!(s.local_24, 15);
        assert_eq!(s.local_214, 16);
        // out2: c1 = 0 - c*x = 0 - 1*(-1) = 1; c2 = 0 - 2*1 = -2 → (1-2)*0x40/64 = -1
        assert_eq!(s.local_5c, 7 + div_c(-0x40, 64));
        assert_eq!(s.local_5c, 6);
    }

    #[test]
    fn limit_ceilings() {
        let t = ceilings(&CeilingInput {
            car_2564: 0x9000,
            car_256c: -0x9000,
            local_e8: -0x100000,
            ..Default::default()
        });
        assert_eq!(
            (t.local_20c, t.local_194, t.local_e8),
            (0x7fff, -0x8000, -0x7fff)
        );
        let t = ceilings(&CeilingInput {
            local_e8: 64,
            car_0c: 1 << 12,
            car_518: 1 << 12,
            car_7c: 1,
            ..Default::default()
        });
        assert_eq!(t.local_e8, 5 + (64 + 1) * 0x40);
    }

    #[test]
    fn crossed_sum_and_wrapping() {
        let e = SumInput {
            forces_x: [1, 2, 3, 4],
            local_2c: 5,
            local_34: 6,
            local_3c: 7,
            local_44: 8,
            i_var33: 1,
            i_var44: 2,
            i_var31: 3,
            i_var26: 4,
            i_var14: 5,
            i_var27: 6,
            i_var25: 7,
            i_var36: 8,
            car_0c: 1,
            ..Default::default()
        };
        let s = sum_binary_forces(&e);
        let c1 = vec_cross(1, 0, 5, -1, -2, -3);
        let c2 = vec_cross(2, 0, 6, 1, -4, -3);
        let c3 = vec_cross(3, 0, 7, -5, -6, -7);
        let c4 = vec_cross(4, 0, 8, 5, -8, -7);
        assert_eq!(s.local_e8, c1[0] + c2[0] + c3[0] + c4[0]);
        assert_eq!(s.local_e0, c1[2] + c2[2] + c3[2] + c4[2]);
        assert_eq!(s.local_5c, (c1[1] + c2[1] + c3[1] + c4[1]) * 0x40);
        let w = SumInput {
            local_24: i32::MAX,
            forces_x: [1, 0, 0, 0],
            ..Default::default()
        };
        assert_eq!(sum_binary_forces(&w).local_24, i32::MIN);
    }

    #[test]
    fn branch_ceilings() {
        let t = |a, b, c| {
            let r = ceilings(&CeilingInput {
                car_2564: a,
                car_256c: b,
                local_e8: c,
                ..Default::default()
            });
            (r.local_20c, r.local_194, r.local_e8)
        };
        assert_eq!(t(0x7fff, 0x7fff, 0), (0x7fff, 0x7fff, 0));
        assert_eq!(t(0x8000, 0x8000, 0x80000), (0x7fff, 0x7fff, 0x7fff));
        assert_eq!(t(-0x8000, -0x8000, -0x80000), (-0x8000, -0x8000, -0x7fff));
        assert_eq!(t(-0x8001, -0x8001, -0x7000), (-0x8000, -0x8000, -2240));
        assert_eq!(t(0, 0, -64).2, -5);
    }

    #[test]
    fn branch_heights() {
        let s = slot_heights(&HeightInput {
            local_fc: 3,
            local_10c: -7,
            ..Default::default()
        });
        assert_eq!((s.local_f0, s.u_var21), (0, 7));
        // -10c = -4 <= f0 → u = f0 = 0.
        let s = slot_heights(&HeightInput {
            local_10c: 4,
            ..Default::default()
        });
        assert_eq!((s.local_f0, s.u_var21), (0, 0));
        // 114 = -9 → u = 9; 124 = -12 → u = 12.
        let s = slot_heights(&HeightInput {
            local_114: -9,
            local_124: -12,
            ..Default::default()
        });
        assert_eq!(s.u_var21, 12);
        assert_eq!(s.car_25e8, [12, 12, 3, 0]);
        let s = slot_heights(&HeightInput {
            local_10c: -5,
            local_114: 5,
            ..Default::default()
        });
        assert_eq!(s.u_var21, 5);
    }

    #[test]
    fn heights() {
        let s = slot_heights(&HeightInput {
            local_fc: -5,
            axis: [4096, 0, -4096],
            car_pos: [1, 2, 3],
            ..Default::default()
        });
        assert_eq!(s.local_f0, 5);
        assert_eq!(s.u_var21, 5);
        assert_eq!(s.car_pos, [6, 2, -2]);
        assert_eq!(s.car_25e8, [0, 5, 5, 5]);
    }
}
