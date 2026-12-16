//! Contacts of the car with the track objects (`FUN_00474f60`, `0x474f60`): the solver that writes
//! the impulse `car+0x518/+0x51c/+0x520`.
//!
//! It takes the contacts found by `car_detection` (box of the car against the faces of the track
//! mesh), resolves each one as a rigid body impulse (elasticity and friction by material), corrects
//! the penetration and, against walls, realigns the matrix.
//!
//! Everything is in Q12 integers, with the original's rounding and overflow.

/// The ±0x10 band of phase 1 (`0x475903`, `0x475911`), in position units.
pub const CONTACT_BAND: i32 = 0x10;

pub const MASK_FLATTENED_NORMAL: u32 = 0x642; // bits 1, 6, 9 e 10
/// The material must fit in `0..=0x1f` to use the table (`0x47821d`).
pub const MAX_MATERIAL: i32 = 0x1f;

/// The slide limit: the projection is clamped to `±0x5dc` (`0x47bd43`/`0x47bd49`).
pub const MAX_SLIP: i32 = 0x5dc;
/// The velocity vanishes when `|vx|+|vy|+|vz| < 0x8000` and `v·v < 100` (`0x47bd57`/`0x47bd62`).
pub const SUM_TO_ZERO: i32 = 0x8000;
pub const SQUARE_TO_ZERO: i64 = 100;

/// The vectors of this module are Q12 (`0x1000` = 1.0).
pub type Vec3 = [i64; 3];

/// Whether the material flattens the contact normal (`0x478219`–`0x47822e`): only materials in
/// `0..=0x1f` with the bit set.
#[must_use]
pub fn flattened_normal(material: i32, flags: u32) -> bool {
    (0..=MAX_MATERIAL).contains(&material) && (flags & MASK_FLATTENED_NORMAL) != 0
}

/// `0x4782dc`–`0x478318`: the normal (world, Q12) with the `y` component halved (`SAR 1`) and
/// normalised again to `0x1000`.
#[must_use]
pub fn flatten_normal(n: [i64; 3]) -> [i64; 3] {
    normalize_q12([n[0] as i32, (n[1] >> 1) as i32, n[2] as i32]).map(i64::from)
}

/// Mask of the material gate of `WheelGroundContact` (`0x44248a`; the same in `BodyGroundContact`
/// `0x4429ba`).
pub const WHEEL_GATE_MASK: u32 = 0x18;

/// The material gate of the wheel (`0x44248a`/`0x4429ba`): with `cat = byte[+3]` of the material
/// record, the face is ignored if its bit is in the mask.
#[must_use]
pub fn wheel_material_blocks(category: i8) -> bool {
    let cat = category as i32 as u32;
    cat < 0x20 && ((1u32 << cat) & WHEEL_GATE_MASK) != 0
}

#[cfg(test)]
mod wheel_tests_gate {
    use super::*;

    #[test]
    fn only_categories_3_and_4_block() {
        for c in 0i8..0x20 {
            assert_eq!(wheel_material_blocks(c), c == 3 || c == 4, "cat {c}");
        }
    }

    #[test]
    fn outside_table_passes() {
        assert!(!wheel_material_blocks(0x20));
        assert!(!wheel_material_blocks(0x7f));
        assert!(!wheel_material_blocks(-1));
        assert!(!wheel_material_blocks(-125));
    }

    #[test]
    fn mask_0x18_are_bits_3_and_4() {
        assert_eq!(WHEEL_GATE_MASK, (1 << 3) | (1 << 4));
        assert_ne!(WHEEL_GATE_MASK, MASK_FLATTENED_NORMAL);
    }
}

/// Threshold of the approach speed `s` above which there is a bounce (`0x478715`–`0x478754`).
pub const BOUNCE_THRESHOLD: i64 = 0xc4;

/// Window of the matrix realignment (`FUN_0047bdc0`): only acts with `3 < d <= 0x800`.
pub const REALIGN_D_MIN: i64 = 3;

/// `d` (0x4766f7..0x476762): `(pos_object − off) − (pos_raw_car >> 6)` per axis, with `off =
/// [0x9fd6d8/dc/e0]`.
#[must_use]
pub fn offset_d(pos_object_u: [i32; 3], off: [i32; 3], pos_raw_car: [i32; 3]) -> [i32; 3] {
    let mut d = [0; 3];
    for k in 0..3 {
        d[k] = pos_object_u[k]
            .wrapping_sub(off[k])
            .wrapping_sub(pos_raw_car[k] >> 6);
    }
    d
}

/// `a_i` (0x476865..0x4768d9): `(((corner_i − v0 − d)·f) >> 12)` per corner, i32 with wrapping.
#[must_use]
pub fn corner_distances(
    corners: [[i32; 3]; 8],
    v0: [i32; 3],
    d: [i32; 3],
    f: [i32; 3],
) -> [i32; 8] {
    let mut a = [0; 8];
    for (i, c) in corners.iter().enumerate() {
        let mut s = 0i32;
        for k in 0..3 {
            let t = c[k].wrapping_sub(v0[k]).wrapping_sub(d[k]);
            s = s.wrapping_add(t.wrapping_mul(f[k]));
        }
        a[i] = s >> 12;
    }
    a
}

/// `IDIV` + `SAR EDX,31; ADD EAX,EDX`: truncated quotient, minus 1 with a negative remainder.
fn idiv_with_rest(num: i32, den: i32) -> i32 {
    let (n, d) = (i64::from(num), i64::from(den));
    let mut q = n / d;
    if n % d < 0 {
        q -= 1;
    }
    q as i32
}

/// `[ESP+0x410]` (0x476b4b..0x476eb0): the smallest `t` of the 12 box edges that change sign in
/// `a`.
#[must_use]
pub fn minimum_depth(a: [i32; 8], p: [i32; 8]) -> i32 {
    let mut minimum = 0x7fff_ffff_i32;
    let mut edge = |i: usize, j: usize, direct_if_negative: bool| {
        let (a0, a1) = (a[i], a[j]);
        if (a0 >= 0) == (a1 >= 0) {
            return;
        }
        let (p0, p1) = (p[i], p[j]);
        let dp = p1.wrapping_sub(p0);
        let diff = a0.wrapping_sub(a1);
        let direct = if direct_if_negative {
            diff < 0
        } else {
            diff > 0
        };
        let q = if direct {
            idiv_with_rest(dp.wrapping_mul(a0), diff)
        } else {
            idiv_with_rest(a0.wrapping_neg().wrapping_mul(dp), a1.wrapping_sub(a0))
        };
        let t = p0.wrapping_add(q);
        if t < minimum {
            minimum = t;
        }
    };
    for i in 0..4 {
        edge(i, i + 4, true);
    }
    for i in [0, 2, 4, 6] {
        edge(i, i + 1, true);
    }
    for i in 0..2 {
        edge(i, i + 2, false);
    }
    for i in 4..6 {
        edge(i, i + 2, false);
    }
    minimum
}

/// Corner `index` (0..7) of the body box (`0x477503..0x47764b`): bit 0 chooses x max, bit 1 y max,
/// bit 2 z max.
#[must_use]
pub fn box_corner(box_: &crate::car_race::BodyBox, index: u8) -> [i32; 3] {
    std::array::from_fn(|i| {
        if (index >> i) & 1 == 0 {
            box_.min[i]
        } else {
            box_.max[i]
        }
    })
}

/// The box swept by the step displacement (`FUN_004434f0`).
#[must_use]
pub fn swept_box(
    box_: &crate::car_race::BodyBox,
    orient: &[i16; 9],
    delta_u: [i32; 3],
    scale: i32,
) -> crate::car_race::BodyBox {
    let loc = crate::car_sim::world_to_local(orient, delta_u);
    let mut b = *box_;
    for c in 0..3 {
        if loc[c] < 1 {
            b.max[c] = b.max[c].wrapping_sub(loc[c].wrapping_mul(scale));
        } else {
            b.min[c] = b.min[c].wrapping_sub(loc[c].wrapping_mul(scale));
        }
    }
    b
}

#[cfg(test)]
mod swept_tests {
    use super::*;
    use crate::car_race::BodyBox;
    const I: [i16; 9] = [4096, 0, 0, 0, 4096, 0, 0, 0, 4096];

    #[test]
    fn sweep_to_behind_motion() {
        let b = BodyBox::new([-10, -10, -10], [10, 10, 10]);
        let v = swept_box(&b, &I, [0, 0, 5], 1);
        assert_eq!(v.min, [-10, -10, -15]);
        assert_eq!(v.max, [10, 10, 10]);
        let v = swept_box(&b, &I, [0, 0, -5], 1);
        assert_eq!(v.max, [10, 10, 15]);
        assert_eq!(v.min, [-10, -10, -10]);
        let v = swept_box(&b, &I, [0, 0, 5], 64);
        assert_eq!(v.min[2], -10 - 320);
    }

    #[test]
    fn null_delta_does_not_change_and_corner_order_stays() {
        let b = BodyBox::new([-1, -2, -3], [4, 5, 6]);
        assert_eq!(swept_box(&b, &I, [0; 3], 1), b);
        let v = swept_box(&b, &I, [2, 0, 0], 1);
        assert_eq!(box_corner(&v, 0), [-3, -2, -3]);
        assert_eq!(box_corner(&v, 7), [4, 5, 6]);
    }
}

/// Correction vector (`0x477484..0x4774dd`): `k = −((depth·n_ref) >> 12)` and each component
/// `clamp_i16((n_c·k) >> 12)`.
#[must_use]
pub fn correction_vector(n: [i32; 3], depth: i32, n_ref: i32) -> [i32; 3] {
    let k = (depth.wrapping_mul(n_ref) >> 12).wrapping_neg();
    n.map(|c| clamp_i16(c.wrapping_mul(k) >> 12))
}

/// A contact object slot of the call (`0x478c39..0x478de6`): the stored normal, the depth and the
/// vector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveContact {
    pub normal: [i32; 3],
    pub depth: i32,
    pub previous_corr: [i32; 3],
    pub active: bool,
}

/// State of the push back (`0x478f57..0x479006`): `car+0x3c..44`, `car+0x18..20` (current and
/// previous raw position, `>>6` = `u`) and `off`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecoilState {
    pub current_pos: [i32; 3],
    pub previous_pos: [i32; 3],
    pub off: [i32; 3],
}

impl RecoilState {
    /// `[4b4..4bc] = (current>>6) − (previous>>6) − off`.
    fn vector(&self) -> [i32; 3] {
        std::array::from_fn(|c| {
            (self.current_pos[c] >> 6)
                .wrapping_sub(self.previous_pos[c] >> 6)
                .wrapping_sub(self.off[c])
        })
    }
}

/// Which branch of `0x478de6` ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionBranch {
    /// `depth >= 0` (`0x4792e6`): zero vector.
    WithoutPenetration,
    /// `counter < 2`, not 1 (`0x479301`): the vector of the object.
    Simple,
    /// `counter == 1` (`0x479074`): slides along the tangent.
    OneObject,
    /// `counter >= 2` (`0x478e3f`).
    TwoOrMore,
}

/// Result of [`correct_penetration`]: `vector` is stored in `[ctx+0xa18b98+12k]` and added to
/// `off`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PenetrationCorrection {
    pub vector: [i32; 3],
    pub moved_back: bool,
    pub branch: CorrectionBranch,
}

fn sum_q12(a: [i32; 3], b: [i32; 3]) -> i32 {
    (0..3).fold(0i32, |s, c| s.wrapping_add(a[c].wrapping_mul(b[c]))) >> 12
}

fn fdiv(num: i32, den: i32) -> i32 {
    if den == 0 {
        0
    } else {
        idiv_with_rest(num, den)
    }
}

/// Penetration correction of a contact (`0x478c39..0x479350`).
#[must_use]
pub fn correct_penetration(
    n: [i32; 3],
    depth: i32,
    n_ref: i32,
    previous: &[ActiveContact],
    current_old_corr: [i32; 3],
    recoil: &RecoilState,
) -> PenetrationCorrection {
    if depth >= 0 {
        return PenetrationCorrection {
            vector: [0; 3],
            moved_back: false,
            branch: CorrectionBranch::WithoutPenetration,
        };
    }
    let own = correction_vector(n, depth, n_ref);
    let done = |vector, moved_back, branch| PenetrationCorrection {
        vector,
        moved_back,
        branch,
    };

    // Count (0x478cec..0x478de6).
    let mut corr = own;
    let mut w = [0i32; 3];
    let mut counter = 0;
    for s in previous.iter().rev() {
        let m = s.normal;
        if s.active && s.depth != 0x7fff_ffff && sum_q12(n, m) < -0x20 {
            let c = (0..3).fold(0i32, |a, i| {
                a.wrapping_add(corr[i].wrapping_mul(m[i]) >> 12)
            });
            if c.wrapping_add(s.depth) < 0 {
                for i in 0..3 {
                    w[i] = w[i].wrapping_add(m[i]);
                }
                counter += 1;
            }
        }
        for i in 0..3 {
            corr[i] = corr[i].wrapping_add(s.previous_corr[i]);
        }
    }

    if counter == 1 {
        // 0x479074..0x4792e4.
        let u = w.map(i32::wrapping_neg);
        let t = [
            n[1].wrapping_mul(u[2])
                .wrapping_sub(n[2].wrapping_mul(u[1]))
                >> 12,
            n[2].wrapping_mul(u[0])
                .wrapping_sub(n[0].wrapping_mul(u[2]))
                >> 12,
            n[0].wrapping_mul(u[1])
                .wrapping_sub(n[1].wrapping_mul(u[0]))
                >> 12,
        ];
        let t = normalize_q12(t);
        let b = [
            t[1].wrapping_mul(u[2])
                .wrapping_sub(t[2].wrapping_mul(u[1]))
                >> 12,
            t[2].wrapping_mul(u[0])
                .wrapping_sub(t[0].wrapping_mul(u[2]))
                >> 12,
            u[1].wrapping_mul(t[0])
                .wrapping_sub(u[0].wrapping_mul(t[1]))
                >> 12,
        ];
        let p = sum_q12(own, n).wrapping_neg();
        let q = sum_q12(n, b).wrapping_neg();
        if q < 0x100 {
            return done(recoil.vector(), true, CorrectionBranch::OneObject);
        }
        let k = fdiv(p.wrapping_shl(12), q);
        return done(
            b.map(|c| c.wrapping_mul(k) >> 12),
            false,
            CorrectionBranch::OneObject,
        );
    }
    if counter < 2 {
        return done(own, false, CorrectionBranch::Simple);
    }

    // 0x478e08..0x47900b: w = Σm + n, normalised; corr restarts at 0.
    let w = normalize_q12([
        w[0].wrapping_add(n[0]),
        w[1].wrapping_add(n[1]),
        w[2].wrapping_add(n[2]),
    ]);
    let mut corr = [0i32; 3];
    let mut max = 0i32;
    let current = ActiveContact {
        normal: n,
        depth,
        previous_corr: current_old_corr,
        active: true,
    };
    for s in previous.iter().chain(std::iter::once(&current)) {
        if !s.active {
            continue;
        }
        for i in 0..3 {
            corr[i] = corr[i].wrapping_add(s.previous_corr[i]);
        }
        let num = sum_q12(corr, s.normal);
        let den = sum_q12(s.normal, w);
        if den <= 0x100 {
            return done(recoil.vector(), true, CorrectionBranch::TwoOrMore);
        }
        max = max.max(fdiv(num.wrapping_shl(12), den));
    }
    let vector = std::array::from_fn(|c| {
        (w[c].wrapping_mul(max) >> 12)
            .wrapping_add(own[c])
            .wrapping_sub(corr[c])
    });
    done(vector, false, CorrectionBranch::TwoOrMore)
}

#[cfg(test)]
mod tests_penetration {
    use super::*;

    const NOT_APPLICABLE: [i32; 3] = [-2897, 0, 2896];
    const NB: [i32; 3] = [3465, 0, 2186];
    const RECOIL: RecoilState = RecoilState {
        current_pos: [64 * 10, 0, 64 * 3],
        previous_pos: [64 * 4, 0, 64],
        off: [1, 0, 0],
    };

    fn slot(normal: [i32; 3], depth: i32, corr: [i32; 3], active: bool) -> ActiveContact {
        ActiveContact {
            normal,
            depth,
            previous_corr: corr,
            active,
        }
    }

    #[test]
    fn isolated_wall_stays_with_simple_correction() {
        let r = correct_penetration(NB, -10, 4096, &[], [0; 3], &RECOIL);
        assert_eq!(r.vector, [8, 0, 5]);
        assert_eq!(r.branch, CorrectionBranch::Simple);
        let r = correct_penetration(NOT_APPLICABLE, -8, 4096, &[], [0; 3], &RECOIL);
        assert_eq!(r.vector, [-6, 0, 5]);
        let r = correct_penetration(NOT_APPLICABLE, 3, 4096, &[], [0; 3], &RECOIL);
        assert_eq!((r.vector, r.branch), ([0; 3], CorrectionBranch::WithoutPenetration));
    }

    #[test]
    fn counter_ignores_normal_parallel_or_without_residual_penetration() {
        let r = correct_penetration(
            NB,
            -4,
            4096,
            &[slot(NB, -10, [8, 0, 5], true)],
            [0; 3],
            &RECOIL,
        );
        assert_eq!(r.branch, CorrectionBranch::Simple);
        let a = [slot(NB, -10, [8, 0, 5], false)];
        assert_eq!(
            correct_penetration(NOT_APPLICABLE, -4, 4096, &a, [0; 3], &RECOIL).branch,
            CorrectionBranch::Simple
        );
        let a = [slot(NB, 0x7fff_ffff, [8, 0, 5], true)];
        assert_eq!(
            correct_penetration(NOT_APPLICABLE, -4, 4096, &a, [0; 3], &RECOIL).branch,
            CorrectionBranch::Simple
        );
        let a = [slot(NB, 5, [8, 0, 5], true)];
        assert_eq!(
            correct_penetration(NOT_APPLICABLE, -4, 4096, &a, [0; 3], &RECOIL).branch,
            CorrectionBranch::Simple
        );
    }

    #[test]
    fn corner_in_v_plays_ce_oracles() {
        let previous = [
            slot(NB, -10, [8, 0, 5], true),
            slot([0; 3], 0x7fff_ffff, [0; 3], false),
        ];
        let r = correct_penetration(NOT_APPLICABLE, -4, 4096, &previous, [0; 3], &RECOIL);
        assert_eq!(r.branch, CorrectionBranch::OneObject);
        assert!(!r.moved_back);
        assert_eq!(r.vector, [-3, 0, 3]);

        let previous = [
            slot(NB, -3, [2, 0, 1], true),
            slot([0; 3], 0x7fff_ffff, [0; 3], false),
        ];
        let r = correct_penetration(NOT_APPLICABLE, -7, 4096, &previous, [0; 3], &RECOIL);
        assert_eq!(r.vector, [-4, 0, 5]);
    }

    #[test]
    fn branch_of_one_object_moves_back_if_q_small() {
        let n = [4096, 0, 0];
        let m = [-4096, 0, 0];
        let r = correct_penetration(n, -4, 4096, &[slot(m, -9, [0; 3], true)], [0; 3], &RECOIL);
        assert_eq!(r.branch, CorrectionBranch::OneObject);
        assert!(r.moved_back);
        assert_eq!(r.vector, [10 - 4 - 1, 0, 3 - 1]);
    }

    #[test]
    fn two_branch_or_more_moves_back_with_small_den() {
        let n = [4096, 0, 0];
        let m = [-4096, 0, 0];
        let a = [slot(m, -5, [0; 3], true), slot(m, -5, [0; 3], true)];
        let r = correct_penetration(n, -4, 4096, &a, [0; 3], &RECOIL);
        assert_eq!(r.branch, CorrectionBranch::TwoOrMore);
        assert!(r.moved_back);
        assert_eq!(r.vector, [5, 0, 2]);
    }

    #[test]
    fn two_branch_or_more_without_recoil_uses_w_and_max() {
        let n = [4096, 0, 0];
        let m = [-100, 0, -4095];
        let a = [slot(m, -5, [0; 3], true), slot(m, -5, [0; 3], true)];
        let r = correct_penetration(n, -4, 4096, &a, [1, 0, 1], &RECOIL);
        assert_eq!(r.branch, CorrectionBranch::TwoOrMore);
        assert!(!r.moved_back);
        let w = normalize_q12([2 * m[0] + n[0], 0, 2 * m[2] + n[2]]);
        let corr = [1, 0, 1];
        let max = [(m, [0; 3]), (m, [0; 3]), (n, corr)]
            .iter()
            .map(|&(s, corr)| {
                let num = sum_q12(corr, s);
                let s = &s;
                let den = sum_q12(*s, w);
                assert!(den > 0x100);
                fdiv(num << 12, den)
            })
            .fold(0, i32::max);
        let own = correction_vector(n, -4, 4096);
        for c in 0..3 {
            assert_eq!(r.vector[c], ((w[c] * max) >> 12) + own[c] - corr[c]);
        }
    }
}

#[cfg(test)]
mod tests_point {
    use super::*;
    use crate::car_race::BodyBox;

    #[test]
    fn box_bit_corner_choose_min_max() {
        let b = BodyBox::new([-1, -2, -3], [4, 5, 6]);
        assert_eq!(box_corner(&b, 0), [-1, -2, -3]);
        assert_eq!(box_corner(&b, 1), [4, -2, -3]);
        assert_eq!(box_corner(&b, 2), [-1, 5, -3]);
        assert_eq!(box_corner(&b, 4), [-1, -2, 6]);
        assert_eq!(box_corner(&b, 7), [4, 5, 6]);
    }

    #[test]
    fn correction_k_negative_vector_is_clamp() {
        // k = -((0x1000*0x1000)>>12) = -0x1000; n_c*k>>12 = -n_c.
        assert_eq!(
            correction_vector([0x1000, 0, -5], 0x1000, 0x1000),
            [-0x1000, 0, 5]
        );
        assert_eq!(
            correction_vector([0x7fff, 0, 0], 0x10000, 0x1000)[0],
            -0x8000
        );
    }
}

#[cfg(test)]
mod tests_depth {
    use super::*;

    #[test]
    fn offset_d_subtracts_off_and_pos_car_shr6() {
        assert_eq!(
            offset_d([100, 200, 300], [1, 2, 3], [64 * 10, -64, 0]),
            [89, 199, 297]
        );
    }

    #[test]
    fn i_and_product_scale_q12() {
        let mut c = [[0; 3]; 8];
        c[3] = [0x2000, 0, 0];
        let a = corner_distances(c, [0; 3], [0x1000, 0, 0], [0x1000, 0, 0]);
        assert_eq!(a[3], 0x1000);
        assert_eq!(a[0], -0x1000);
    }

    #[test]
    fn without_crossing_stays_in_sentinel() {
        assert_eq!(minimum_depth([1; 8], [5; 8]), 0x7fff_ffff);
    }

    #[test]
    fn edge_i_i_plus_4_interpolates_to_middle() {
        let mut a = [-5; 8];
        a[0] = 5;
        let mut p = [0; 8];
        p[0] = 0;
        p[4] = 100;
        assert_eq!(minimum_depth(a, p), 0);
        let mut p2 = [90; 8];
        p2[0] = 50;
        p2[4] = 100;
        let t = minimum_depth(a, p2);
        assert_eq!(t, 70);
    }

    #[test]
    fn negative_rest_goes_down_one() {
        let mut a = [-1; 8];
        a[4] = 2;
        a[0] = -1;
        let mut p = [0; 8];
        p[4] = 10;
        p[5] = 100;
        p[6] = 100;
        p[1] = 100;
        p[2] = 100;
        p[3] = 100;
        p[7] = 100;
        assert_eq!(minimum_depth(a, p), 2);
    }
}

/// The elasticity `E` of `SETMATERIAL` (field 5, `DAT_004bcf7c[material·0x60]`) as a Q12 integer.
#[must_use]
pub fn elasticity_q12(e: f32) -> i64 {
    elasticity_q12_text(&format!("{e}"))
}

/// [`elasticity_q12`] from the decimal text of the `.ls` (`"0.25"`, `"-1.5"`).
#[must_use]
pub fn elasticity_q12_text(text: &str) -> i64 {
    let t = text.trim();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t),
    };
    let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
    let mut q: i64 = whole.parse::<i64>().unwrap_or(0) * 0x1000;
    let mut pot: i64 = 1;
    for c in frac.chars() {
        let Some(d) = c.to_digit(10) else { break };
        pot = pot.saturating_mul(10);
        q += i64::from(d) * 0x1000 / pot;
    }
    if neg {
        -q
    } else {
        q
    }
}

/// The bounce by material (`0x478715`–`0x478754`): if `s > 0xc4`, then `s += s * E >> 12`.
#[must_use]
pub fn bounce(s: i64, elasticity: i64) -> i64 {
    if s > BOUNCE_THRESHOLD {
        s + ((s * elasticity) >> 12)
    } else {
        s
    }
}

/// A body matrix: `m[c]` is column `c` (`i16` Q12), as `FUN_0047bdc0` reads it.
pub type ColumnMatrix = [[i16; 3]; 3];

/// `FUN_0047b7f0` in `i64`: saturates to `[-0x8000, 0x7fff]`.
#[must_use]
fn sat16(x: i64) -> i64 {
    x.clamp(-0x8000, 0x7fff)
}

/// `VecNormalize(·, 4)` (`0x42a570`) of the realignment, on 3 `i16`.
#[must_use]
fn normalize_base(v: Vec3) -> Vec3 {
    normalize_q12(v.map(|c| c as i32)).map(i64::from)
}

/// The original's division, `x / y + (x % y >> 31)`: truncated quotient, minus 1 with a negative
/// remainder.
#[must_use]
fn div_rest(x: i64, y: i64) -> i64 {
    x / y + ((x % y) >> 63)
}

/// `FUN_0047bdc0(M, n, i, j, k, w)`: rotates the matrix so that axis `i` aligns with the normal,
/// and removes the matching part of the angular velocity `w`.
pub fn reorient_by_contact(
    m: &mut ColumnMatrix,
    n: Vec3,
    i: usize,
    j: usize,
    k: usize,
    w: &mut Vec3,
) -> bool {
    let ci = m[i].map(i64::from);
    let d = dot(ci, n) >> 12;
    if d.abs() >= 0x801 {
        return false;
    }
    let mut redone = false;
    let mut ei = ci;
    if d.abs() > REALIGN_D_MIN {
        let new = [
            ci[0] - sat16((n[0] * d) >> 12),
            ci[1] - sat16((n[1] * d) >> 12),
            ci[2] - sat16((n[2] * d) >> 12),
        ];
        let new = normalize_base(new);
        let ck = m[k].map(i64::from);
        let cj = vector(ck, new).map(|x| sat16(x >> 12));
        let cj = normalize_base(cj);
        let ck_new = vector(new, cj).map(|x| sat16(x >> 12));
        let ck_new = normalize_base(ck_new);
        m[i] = new.map(|x| x as i16);
        m[j] = cj.map(|x| x as i16);
        m[k] = ck_new.map(|x| x as i16);
        ei = new;
        redone = true;
    }
    let t = vector(ei, n).map(|x| sat16(x >> 12));
    let sum = w[0].abs() + w[1].abs() + w[2].abs();
    if sum < i64::from(SUM_TO_ZERO) && dot(*w, *w) < SQUARE_TO_ZERO {
        *w = [0; 3];
    } else {
        let s = (dot(*w, t) >> 12).clamp(-i64::from(MAX_SLIP), i64::from(MAX_SLIP));
        for c in 0..3 {
            w[c] -= sat16((t[c] * s) >> 12);
        }
    }
    redone
}

/// `FUN_0047bdc0` on the requested axes (`axes[e]` ↔ `ORDERS_REALIGNS[e]`), in order 0, 1, 2, with
/// the same `w`.
pub fn reorient_axes(m: &mut ColumnMatrix, n: Vec3, w: &mut Vec3, axes: [bool; 3]) -> usize {
    let mut done = 0;
    for (axis, &(i, j, k)) in ORDERS_REALIGNS.iter().enumerate() {
        if axes[axis] && reorient_by_contact(m, n, i, j, k, w) {
            done += 1;
        }
    }
    done
}

/// The linear approach of `FUN_00474f60`: `vn = ((vel.x·n.x >> 12) + (vel.y·n.y >> 12) + (vel.z·n.z
/// >> 12))`.
#[must_use]
pub fn linear_approximation(vel: Vec3, n: Vec3) -> Option<i64> {
    let vn = (((vel[0] * n[0]) >> 12) + ((vel[1] * n[1]) >> 12) + ((vel[2] * n[2]) >> 12)) >> 6;
    let aprox = -vn;
    (aprox != 0 && vn < 1).then_some(aprox)
}

/// What the corner cut block of `FUN_00474f60` decides, per axis `x, y, z`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CornerCuts {
    /// Clears the component of the winning corner (`6c97dc`, `6c97e0`, `6c97e4`).
    pub zero: [bool; 3],
    /// Calls `FUN_0047bdc0` on that axis (only with 1 live contact; axis 1 only with `car+0x511 ==
    /// 0`).
    pub axes: [bool; 3],
}

/// The corner cut block of `FUN_00474f60`. `prof` = the 8 corner distances with their sign.
#[must_use]
pub fn corner_cuts(
    side: u8,
    prof: &[i64; 8],
    c: usize,
    aprox: i64,
    live: usize,
    car_25e4: i64,
    flag_511: bool,
) -> CornerCuts {
    let mut r = CornerCuts::default();
    let c = c & 7;
    let door = aprox > 0 && car_25e4 == 0;
    let fire: fn(i64, i64) -> i64 = match side {
        1 if door => |d, p| d - p,
        0xff if door && live == 1 => |d, p| p - d,
        _ => return r,
    };
    let d = prof[c];
    for k in 0..3 {
        if fire(d, prof[c ^ (1 << k)]) < aprox {
            r.zero[k] = true;
            r.axes[k] = live == 1 && !(k == 1 && flag_511);
        }
    }
    r
}

/// The three orders `(i,j,k)` of `FUN_00474f60`: `(0,1,2)`, `(1,2,0)`, `(2,0,1)`.
pub const ORDERS_REALIGNS: [(usize, usize, usize); 3] = [(0, 1, 2), (1, 2, 0), (2, 0, 1)];

/// The cross product (Q12), in the order of `0x478b66`–`0x478bd4`.
#[must_use]
pub fn vector(a: Vec3, b: Vec3) -> Vec3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[must_use]
fn dot(a: Vec3, b: Vec3) -> i64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// `FUN_0047b7f0(x)`: narrows to i16, `[-0x8000, 0x7fff]`.
#[must_use]
pub fn clamp_i16(x: i32) -> i32 {
    x.clamp(-0x8000, 0x7fff)
}

/// `FUN_0042a660`: null -> `(0x1000,0,0)`; otherwise it prescales and normalises.
#[must_use]
pub fn normalize_q12(mut v: [i32; 3]) -> [i32; 3] {
    let mut m = v.iter().map(|&x| x.wrapping_abs()).max().unwrap_or(0);
    if m == 0 {
        return [0x1000, 0, 0];
    }
    if m > 0x800 {
        loop {
            for c in v.iter_mut() {
                *c >>= 1;
            }
            m >>= 1;
            if m <= 0x800 {
                break;
            }
        }
    } else if m < 0x400 {
        loop {
            for c in v.iter_mut() {
                *c *= 2;
            }
            m *= 2;
            if m >= 0x400 {
                break;
            }
        }
    }
    let idx = ((v[0] * v[0] + v[1] * v[1] + v[2] * v[2]) >> 12) as usize;
    let t = crate::car_sim::recip_table(idx as u32);
    for c in v.iter_mut() {
        *c = c.wrapping_mul(t) >> 12;
    }
    v
}

#[cfg(test)]
mod tests_normal {
    use super::*;

    #[test]
    fn clamp_i16_in_limits() {
        assert_eq!(clamp_i16(0x8000), 0x7fff);
        assert_eq!(clamp_i16(-0x8001), -0x8000);
        assert_eq!(clamp_i16(-5), -5);
    }

    #[test]
    fn normalize_q12_null_and_scale() {
        assert_eq!(normalize_q12([0, 0, 0]), [0x1000, 0, 0]);
        let n = normalize_q12([0, 0x20, 0]);
        assert_eq!(n[0], 0);
        assert_eq!(n[2], 0);
        assert!((n[1] - 0x1000).abs() <= 8, "{n:?}");
        let g = normalize_q12([0, -0x4000, 0]);
        assert!((g[1] + 0x1000).abs() <= 8, "{g:?}");
    }

}

/// The material fields (`SETMATERIAL`) the contact resolution reads (all Q12).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContactMaterial {
    /// `E` (`+0x7c`).
    pub elasticity: i64,
    /// `BF` (`+0x0c`).
    pub body_friction: i64,
    /// `MaxBF` (`4bcf88`, `+0x1c`).
    pub max_friction: i64,
    /// `(4a7900[kind] & 0x642) != 0`: the normal has half its `y`.
    pub y_half: bool,
    /// `tab 0x4bcf6c[m*0x60]`: added to `DAT_00a18b88` per applied contact (`s > 0`).
    pub sum_a18b88: i64,
    /// `+0x65` (`DAT_004bcfc5 + m·0x60`, `Others.S` of `SETMATERIAL`): a hit on this material makes
    /// sparks (`FUN_0047b980`).
    pub sparks: bool,
}

/// A contact (vertex `i`) of `FUN_00474f60`, Q12, in the body frame.
#[derive(Clone, Copy, Debug)]
pub struct ContactInput {
    /// The face normal already rotated by the body matrix (step 1, before `y>>1`).
    pub normal: Vec3,
    /// The arm `r` (step 2).
    pub arm: Vec3,
    /// `omega` and `v_local` accumulated in the step (step 3).
    pub omega: Vec3,
    pub v_local: Vec3,
    /// `car+8`.
    pub mass: i64,
    /// `DAT_00a18b84` (`car+0x511`): `true` => `omega_y` does not change.
    pub cut_yaw: bool,
    /// `car+0x25e4 != 0`: the friction is not subtracted from `J`.
    pub without_friction_in_j: bool,
    pub material: ContactMaterial,
}

/// What the resolution of a contact produces.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContactResponse {
    /// Final `s` (with the bounce). `<= 0` => no response (all zero).
    pub s: i64,
    pub j: Vec3,
    pub t: Vec3,
    pub t_module: i64,
    /// `v_local += dv` (`J - T`, or `J`).
    pub dv: Vec3,
    /// `omega += d_omega`.
    pub d_omega: Vec3,
}

const ANGULAR_SCALE: [i64; 3] = [0x40, 0x40, 0x80];

/// `n` with half its `y`, normalised again to `0x1000` (`FUN_0042a660`).
#[must_use]
pub fn normal_with_y_half(n: Vec3) -> Vec3 {
    flatten_normal(n)
}

/// The resolution of a contact of `FUN_00474f60`: velocity at the point, approach speed, bounce,
/// normal impulse, friction and the change of linear and angular velocity.
#[must_use]
pub fn resolve_contact(c: &ContactInput) -> ContactResponse {
    let n = if c.material.y_half {
        normal_with_y_half(c.normal)
    } else {
        c.normal
    };
    let r = c.arm;
    let w = vector(r, n).map(|x| x >> 12);
    let w2 = dot(w, w);
    // It is `r × ω`, not `ω × r`.
    let wr = vector(r, c.omega).map(|x| x >> 12);
    let vp = [
        wr[0] + c.v_local[0],
        wr[1] + c.v_local[1],
        wr[2] + c.v_local[2],
    ];
    // The shift is applied per term.
    let s0 = -((vp[0] * n[0]) >> 12) - ((vp[1] * n[1]) >> 12) - ((vp[2] * n[2]) >> 12);
    let m = c.mass.max(1);
    let (ri, ni) = (r.map(|x| x as i32), n.map(|x| x as i32));
    let nxr = [
        ri[2].wrapping_mul(ni[1]).wrapping_sub(ri[1].wrapping_mul(ni[2])),
        ri[0].wrapping_mul(ni[2]).wrapping_sub(ri[2].wrapping_mul(ni[0])),
        ri[1].wrapping_mul(ni[0]).wrapping_sub(ri[0].wrapping_mul(ni[1])),
    ];
    let u_z = i64::from(normalize_q12(nxr)[2]);
    let d = ((0x1000 - (u_z.abs() >> 1)) * m) >> 12;
    let k = if d == 0 { 0 } else { div_rest(w2 * 0x40, d) };
    let s = if k + 0x1000 == 0 {
        0
    } else if k < -0x1000 {
        -div_rest(s0 * 0x1000, -(k + 0x1000))
    } else {
        div_rest(s0 * 0x1000, k + 0x1000)
    };
    if s <= 0 {
        return ContactResponse {
            s,
            ..Default::default()
        };
    }
    let s = bounce(s, c.material.elasticity);
    let j = n.map(|x| (x * s) >> 12);
    let mut t = [0i64; 3];
    let mut t_module = 0;
    if w2 >= 1 {
        // `A = ((r × J)·esc) / m` (without `>> 12`); `T = vp − ((r × A) >> 12)`.
        let rj = vector(r, j);
        let a = [
            div_rest(rj[0] * ANGULAR_SCALE[0], m),
            div_rest(rj[1] * ANGULAR_SCALE[1], m),
            div_rest(rj[2] * ANGULAR_SCALE[2], m),
        ];
        let ra = vector(r, a).map(|x| x >> 12);
        t = [vp[0] - ra[0], vp[1] - ra[1], vp[2] - ra[2]];
        // The shift is applied per term.
        let tn = -((t[0] * n[0]) >> 12) - ((t[1] * n[1]) >> 12) - ((t[2] * n[2]) >> 12);
        for e in 0..3 {
            t[e] += (n[e] * tn) >> 12;
        }
        t_module = i64::from(crate::car_sim::vec_length(t[0] as i32, t[1] as i32, t[2] as i32));
        let cap = ((c.material.body_friction * s) >> 12).min(c.material.max_friction);
        if cap < t_module && t_module > 0 {
            let f = div_rest(cap << 12, t_module);
            t = t.map(|x| (x * f) >> 12);
            t_module = cap;
        }
    }
    let dv = if c.without_friction_in_j {
        j
    } else {
        [j[0] - t[0], j[1] - t[1], j[2] - t[2]]
    };
    let cr = vector(r, dv.map(|x| -x));
    let mut d_omega = [0i64; 3];
    for e in 0..3 {
        if e == 1 && c.cut_yaw {
            continue;
        }
        d_omega[e] = div_rest(cr[e] * ANGULAR_SCALE[e], m);
    }
    ContactResponse {
        s,
        j,
        t,
        t_module,
        dv,
        d_omega,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_material_with_flag_0x642_answers_with_flattened_normal() {
        assert!(!flattened_normal(3, 0));
        for bit in [0x2u32, 0x40, 0x200, 0x400] {
            assert!(flattened_normal(3, bit), "bit {bit:#x}");
        }
        assert!(!flattened_normal(3, 0x1));
        assert!(!flattened_normal(3, 0x4));
        assert!(!flattened_normal(0x20, u32::MAX), "outside the table: the face normal");
        assert!(!flattened_normal(-1, u32::MAX), "negative (MOVSX + JA): the face normal");
        assert_eq!(flatten_normal([0, 0xb50, 0xb50]), [0, 1831, 3663]);
        assert_eq!(flatten_normal([0x1000, 0, 0]), [0x1000, 0, 0]);
    }

    #[test]
    fn product_vector_matches_with_engine_three_counts() {
        let l: Vec3 = [0x123, -0x456, 0x789];
        let n: Vec3 = [-0x321, 0x654, -0x987];
        let from_engine = {
            let esi = n[1] * (-l[2]);
            let edx = n[2] * (-l[1]);
            let c0 = esi - edx;
            let ecx = (-l[2]) * n[0];
            let edx = n[2] * (-l[0]);
            let c1 = edx - ecx;
            let eax = (-l[1]) * n[0];
            let ebx = (-l[0]) * n[1];
            let c2 = eax - ebx;
            [c0, c1, c2]
        };
        assert_eq!(vector(l, n), from_engine);
    }

    fn base() -> ContactInput {
        ContactInput {
            normal: [0, 0, 0x1000],
            arm: [0, 0, 0],
            omega: [0; 3],
            v_local: [0, 0, -0x400],
            mass: 0x1000,
            cut_yaw: false,
            without_friction_in_j: false,
            material: ContactMaterial {
                elasticity: 0,
                body_friction: 0x1000,
                max_friction: 0x1000,
                y_half: false,
                sum_a18b88: 0,
                sparks: false,
            },
        }
    }

    #[test]
    fn contact_of_front_without_arm_s_and_approximation_speed() {
        let r = resolve_contact(&base());
        assert_eq!(r.s, 0x400); // w2 = 0 => k = 0 => s = s0
        assert_eq!(r.j, [0, 0, 0x400]);
        assert_eq!(r.t_module, 0); // |w|^2 < 1 => T = 0
        assert_eq!(r.dv, [0, 0, 0x400]);
    }

    #[test]
    fn contact_with_arm_is_omega_vp_and_t_how_node_474f60() {
        let mut c = base();
        c.arm = [0x100, 0, 0];
        c.omega = [0, 0x4000, 0];
        c.v_local = [0x100, 0, -0x800];
        let r = resolve_contact(&c);
        assert_eq!(r.s, 0x333);
        assert_eq!(r.j, [0, 0, 0x333]);
        assert_eq!(r.t, [0x100, 0, 0]);
        assert_eq!(r.t_module, 0x100);
        assert_eq!(r.dv, [-0x100, 0, 0x333]);
        assert_eq!(r.d_omega, [0, 3276, 0]);
    }

    #[test]
    fn d_uses_n_times_r_normalized_and_never_and_negative() {
        let mut c = base();
        c.normal = [-3703, 59, -1760];
        c.arm = [181, 0, 394];
        c.omega = [9, -11130, -362];
        c.v_local = [-1530, -61, 14156];
        c.material.elasticity = 1228;
        c.material.body_friction = 2048;
        c.material.max_friction = 3930;
        let r = resolve_contact(&c);
        assert!(r.s > 0 && r.s < 5456 + (5456 * 1228 >> 12), "s = {}", r.s);
    }

    #[test]
    fn s_not_positive_does_not_answer() {
        let mut c = base();
        c.v_local = [0, 0, 0x400];
        assert_eq!(
            resolve_contact(&c),
            ContactResponse {
                s: -0x400,
                ..Default::default()
            }
        );
    }

    #[test]
    fn effective_mass_reduce_s() {
        let mut c = base();
        c.arm = [0x100, 0, 0]; // w = r x n => |w|^2 > 0
        let r = resolve_contact(&c);
        assert!(r.s > 0 && r.s < 0x400, "s = {}", r.s);
    }

    #[test]
    fn bounce_only_above_0xc4() {
        let mut c = base();
        c.material.elasticity = 0x800;
        c.v_local = [0, 0, -0xc4];
        assert_eq!(resolve_contact(&c).s, 0xc4);
        c.v_local = [0, 0, -0x400];
        assert_eq!(resolve_contact(&c).s, 0x400 + 0x200);
    }

    #[test]
    fn friction_cap_and_bf_s_minimum_is_maxbf() {
        let mut c = base();
        c.arm = [0x100, 0, 0];
        c.v_local = [0x2000, 0, -0x400];
        c.material.body_friction = 0x100;
        c.material.max_friction = 0x1000;
        let a = resolve_contact(&c);
        assert_eq!(a.t_module, (0x100 * a.s) >> 12);
        c.material.max_friction = 5;
        let b = resolve_contact(&c);
        assert_eq!(b.t_module, 5);
    }

    #[test]
    fn with_25e4_friction_does_not_exit_from_j() {
        let mut c = base();
        c.arm = [0x100, 0, 0];
        c.v_local = [0x2000, 0, -0x400];
        let with = resolve_contact(&c);
        assert_ne!(with.t, [0; 3]);
        c.without_friction_in_j = true;
        let without = resolve_contact(&c);
        assert_eq!(without.dv, without.j);
        assert_ne!(with.dv, without.dv);
    }

    #[test]
    fn omega_y_only_with_511_to_zero() {
        let mut c = base();
        c.arm = [0, 0x100, 0x100];
        c.normal = [0x1000, 0, 0];
        c.v_local = [-0x400, 0, 0];
        let a = resolve_contact(&c);
        c.cut_yaw = true;
        let b = resolve_contact(&c);
        assert_ne!(a.d_omega[1], 0);
        assert_eq!(b.d_omega[1], 0);
        assert_eq!(a.d_omega[2], b.d_omega[2]);
    }

    #[test]
    fn material_642_puts_normal_half_y_and_renormalizes() {
        let n = normal_with_y_half([0, 0x1000, 0]);
        assert_eq!(n, [0, 0x1000, 0]);
        let n = normal_with_y_half([0x1000, 0x1000, 0]);
        assert!(n[1] < n[0]);
        let len = ((n[0] * n[0] + n[1] * n[1]) as f64).sqrt();
        assert!((len - 4096.0).abs() < 2.0);
    }

    #[test]
    fn elasticity_truncates_how_parser_48a140() {
        assert_eq!(elasticity_q12_text("0.2"), 819);
        assert_eq!(elasticity_q12_text("0.25"), 819 + 5 * 4096 / 100);
        assert_eq!(elasticity_q12_text("0.25"), 1023);
        assert_eq!(elasticity_q12_text("1.5"), 4096 + 2048);
        assert_eq!(elasticity_q12_text("-0.5"), -2048);
        assert_eq!(elasticity_q12_text("0.3"), 1228);
        assert_eq!(elasticity_q12(0.3), 1228);
        // 0.33: 1228 + 3*4096/100 = 1228 + 122 = 1350 (round(0.33*4096) = 1352)
        assert_eq!(elasticity_q12(0.33), 1350);
    }

    #[test]
    fn bounce_sum_s_times_is_shifted_12() {
        assert_eq!(bounce(1000, 0x800), 1000 + ((1000 * 0x800) >> 12));
        assert_eq!(bounce(1000, 0x800), 1500);
        assert_eq!(elasticity_q12(0.5), 0x800);
    }

    fn identity() -> ColumnMatrix {
        [[0x1000, 0, 0], [0, 0x1000, 0], [0, 0, 0x1000]]
    }

    const N_TILTED: Vec3 = [0x800, 0xDDB, 0];

    #[test]
    fn document_letter_product_inverts_base() {
        let before = identity();
        let mut m = identity();
        assert!(reorient_by_contact(
            &mut m,
            N_TILTED,
            0,
            1,
            2,
            &mut [0; 3]
        ));
        let ei = m[0].map(i64::from);
        let ek = before[2].map(i64::from);
        let ej_old = before[1].map(i64::from);
        let letter = vector(ei, ek).map(|x| x >> 12);
        assert!(dot(letter, ej_old) < 0, "literal: {letter:?}");
        let used = m[1].map(i64::from);
        assert!(dot(used, ej_old) > 0, "used: {used:?}");
        let k = vector(ei, used).map(|x| x >> 12);
        for c in 0..3 {
            assert!(
                (k[c] - i64::from(m[2][c])).abs() <= 16,
                "{k:?} vs {:?}",
                m[2]
            );
        }
        for col in m {
            let c = col.map(i64::from);
            assert!((dot(c, c) - 0x1000 * 0x1000).abs() < 0x1000 * 16);
        }
    }

    #[test]
    fn w_small_goes_to_zero_and_big_loses_part_to_t_long() {
        // |w|₁ < 0x8000 e |w|² < 100 ⇒ w = 0.
        let mut m = identity();
        let mut w: Vec3 = [3, 4, 5];
        reorient_by_contact(&mut m, N_TILTED, 0, 1, 2, &mut w);
        assert_eq!(w, [0; 3]);
        let mut m = identity();
        let mut w: Vec3 = [0, 0, 0x4000];
        assert!(!reorient_by_contact(
            &mut m,
            [2, 0x1000, 0],
            0,
            1,
            2,
            &mut w
        ));
        assert_eq!(m, identity());
        // s = clamp(0x4000·0x1000 >> 12, ±0x5dc) = 0x5dc; w −= (0x1000·0x5dc) >> 12.
        assert_eq!(w, [0, 0, 0x4000 - 0x5dc]);
        let mut w: Vec3 = [0, 0, -0x4000];
        reorient_by_contact(&mut identity(), [2, 0x1000, 0], 0, 1, 2, &mut w);
        assert_eq!(w, [0, 0, -0x4000 + 0x5dc]);
        let mut w: Vec3 = [0, 0, 0x100];
        reorient_by_contact(&mut identity(), [2, 0x1000, 0], 0, 1, 2, &mut w);
        assert_eq!(w, [0, 0, 0]);
    }

    #[test]
    fn w_uses_and_i_redone_to_t() {
        let mut m = identity();
        let mut w: Vec3 = [0, 0, 0x4000];
        reorient_by_contact(&mut m, N_TILTED, 0, 1, 2, &mut w);
        let ei = m[0].map(i64::from);
        let tz = (ei[0] * N_TILTED[1] - ei[1] * N_TILTED[0]) >> 12;
        let s = ((0x4000 * tz) >> 12).clamp(-0x5dc, 0x5dc);
        assert_eq!(w[2], 0x4000 - ((tz * s) >> 12));
        assert_eq!(s.abs(), 0x5dc);
    }

    #[test]
    fn reorient_axes_only_plays_in_axes_requests_and_changes_w_in_place() {
        let mut m = identity();
        let mut w: Vec3 = [0, 0, 0x4000];
        assert_eq!(reorient_axes(&mut m, N_TILTED, &mut w, [false; 3]), 0);
        assert_eq!(m, identity());
        assert_eq!(w, [0, 0, 0x4000]);
        let mut m = identity();
        assert_eq!(
            reorient_axes(&mut m, N_TILTED, &mut w, [true, false, false]),
            1
        );
        assert_ne!(
            w,
            [0, 0, 0x4000],
            "w should have lost the part along t"
        );
    }

    #[test]
    fn approximation_linear_vn_and_door() {
        // vn = (-6400) >> 6 = -100 ⇒ aprox 100.
        assert_eq!(linear_approximation([0, 0, 6400], [0, 0, -0x1000]), Some(100));
        assert_eq!(
            linear_approximation([6400, 0, 6400], [-0x1000, 0, -0x1000]),
            Some(200)
        );
        assert_eq!(linear_approximation([0, 0, -6400], [0, 0, -0x1000]), None);
        assert_eq!(linear_approximation([0, 0, 10], [0, 0, 0x1000]), None);
        assert_eq!(linear_approximation([0; 3], [0, 0, 0x1000]), None);
        assert_eq!(linear_approximation([0, 0, 10], [0, 0, -0x1000]), Some(1));
    }

    fn prof_example() -> [i64; 8] {
        let mut p = [0i64; 8];
        p[1] = -10; // c^1: prof[0] − prof[1] = 10
        p[2] = -30;
        p[4] = -50;
        p
    }

    #[test]
    fn cuts_side_1_zero_without_need_of_one_live() {
        let p = prof_example();
        let r = corner_cuts(1, &p, 0, 40, 3, 0, false);
        assert_eq!(r.zero, [true, true, false]);
        assert_eq!(r.axes, [false; 3]);
        let r = corner_cuts(1, &p, 0, 40, 1, 0, false);
        assert_eq!(
            (r.zero, r.axes),
            ([true, true, false], [true, true, false])
        );
        let r = corner_cuts(1, &p, 0, 40, 1, 0, true);
        assert_eq!(
            (r.zero, r.axes),
            ([true, true, false], [true, false, false])
        );
        let r = corner_cuts(1, &p, 0, 60, 1, 0, false);
        assert_eq!(r.zero, [true; 3]);
        assert_eq!(r.axes, [true; 3]);
        assert_eq!(
            corner_cuts(1, &p, 0, 0, 1, 0, false),
            CornerCuts::default()
        );
        assert_eq!(
            corner_cuts(1, &p, 0, 60, 1, 1, false),
            CornerCuts::default()
        );
        let r = corner_cuts(1, &p, 0, 10, 1, 0, false);
        assert_eq!(r.zero, [false; 3]);
    }

    #[test]
    fn one_fast_impact_zeros_arm_all() {
        let p = [11, 322, 17, 329, 11, 322, 17, 329].map(i64::from);
        let r = corner_cuts(1, &p, 3, 459, 1, 0, false);
        assert_eq!(r.zero, [true; 3]);
        let r = corner_cuts(1, &p, 3, 100, 1, 0, false);
        assert_eq!(r.zero, [false, true, true]);
    }

    #[test]
    fn cuts_side_ff_invert_comparison_and_require_one_live() {
        let mut p = [0i64; 8];
        p[1] = 10;
        p[2] = 30;
        p[4] = 50;
        let r = corner_cuts(0xff, &p, 0, 40, 1, 0, false);
        assert_eq!(
            (r.zero, r.axes),
            ([true, true, false], [true, true, false])
        );
        let r = corner_cuts(0xff, &p, 0, 40, 1, 0, true);
        assert_eq!(
            (r.zero, r.axes),
            ([true, true, false], [true, false, false])
        );
        assert_eq!(
            corner_cuts(0xff, &p, 0, 40, 2, 0, false),
            CornerCuts::default()
        );
        assert_eq!(
            corner_cuts(0xff, &p, 0, 40, 1, 1, false),
            CornerCuts::default()
        );
        assert_eq!(
            corner_cuts(0, &p, 0, 99, 1, 0, false),
            CornerCuts::default()
        );
        let mut q = [0i64; 8];
        q[4] = 1; // 5^1
        q[7] = 100; // 5^2
        q[1] = 100; // 5^4
        let r = corner_cuts(0xff, &q, 5, 40, 1, 0, false);
        assert_eq!(r.zero, [true, false, false]);
    }
}

//
// Separator `s >= -8` + OR of the masks (`0x475c06..0x475c6d`) and reuse of the stored contact
//
