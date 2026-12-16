//! The closing of `CarUpdateBodyPlayer` (`0x43a6a0`): the damping with the car almost stopped and
//! the rpm limiter (`car+0x2524/0x2528/0x252c`), as pure functions. The original's integer
//! arithmetic: arithmetic `>>`, `wrapping_*`, the compiler's division [`div_c`] and `DAT_0049c6e0 =
//! 0x2AAAAAAB` (÷6) through [`magic_div`].

use crate::car_tire::div_c;
use crate::car_sim::magic_div;

/// `DAT_0049c6e0`.
const MAGIC_C6E0: u32 = 0x2AAA_AAAB;

/// The 6 values the damping changes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LocalSpeeds {
    /// Local rotation.
    pub rot: [i32; 3],
    /// Local velocity.
    pub vel: [i32; 3],
}

/// Step towards zero with a dead band: `v >= p → v-p`, `v < -(p-1) → v+p`, otherwise 0.
fn to_zero(v: i32, p: i32) -> i32 {
    if v >= p {
        v - p
    } else if v < 1 - p {
        v + p
    } else {
        0
    }
}

/// The stopped car branch: `car+0x4ac == 0 && car+0x2600 > 2` and the sum of the lateral and
/// longitudinal speeds `< 0x62`.
pub fn stopped_damping(
    car_4ac: i32,
    car_2600: i32,
    rot: [i32; 3],
    vel_24_20: [i32; 2],
    local_214: i32,
) -> LocalSpeeds {
    let l24 = vel_24_20[0];
    let stopped = car_4ac == 0
        && car_2600 > 2
        && l24.wrapping_abs().wrapping_add(local_214.wrapping_abs()) < 0x62;
    if stopped {
        LocalSpeeds {
            rot: rot.map(|v| to_zero(v, 0x200)),
            vel: [
                to_zero(l24, 0x10),
                to_zero(vel_24_20[1], 0x10),
                to_zero(local_214, 0x10),
            ],
        }
    } else {
        let r = |v: i32| {
            if v < 0x200 {
                if v < -0x3f {
                    v + 0x40
                } else {
                    0
                }
            } else {
                v - 0x40
            }
        };
        LocalSpeeds {
            rot: rot.map(r),
            vel: [
                to_zero(l24, 4),
                to_zero(vel_24_20[1], 4),
                to_zero(local_214, 4),
            ],
        }
    }
}

/// What the limiter reads.
#[derive(Debug, Clone, Copy, Default)]
pub struct LimiterInput {
    /// `car+0x25e5` (finished/stopped).
    pub car_25e5: u8,
    /// `car+0x2524` (rpm) before.
    pub car_2524: i32,
    /// `car+0x209c` (cut rpm).
    pub car_209c: i32,
    /// `car+0x20a0` (byte, "in the cut") before.
    pub car_20a0: bool,
    /// The rpm asked for by the budget.
    pub local_150: i32,
    /// `local_148`.
    pub local_148: i32,
    /// `car+0x2528` (rpm of the previous step).
    pub car_2528: i32,
    /// `car+0x2519`.
    pub car_2519: u8,
    /// `car+0x25d0`.
    pub car_25d0: i32,
    /// `car+0x20e8`.
    pub car_20e8: i32,
    /// `car+0x2520` (gear).
    pub car_2520: i32,
    /// `[car+0x211c + g*4]` and `[car+0x2120 + g*4]` (0 outside the table).
    pub ratio_211c: i32,
    pub ratio_2120: i32,
}

/// What the limiter writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LimiterOutput {
    pub car_2524: i32,
    pub car_20a0: bool,
    pub car_252c: i32,
    pub car_2528: i32,
    pub local_150: i32,
    /// `true` if it consumed `RandBelow(0xc)`.
    pub drawn: bool,
}

/// The limiter. `rand_below_12` = `RandBelow(0xc)`, called only when the game calls it.
pub fn rotation_limiter(
    e: &LimiterInput,
    mut rand_below_12: impl FnMut() -> i32,
) -> LimiterOutput {
    let mut l150 = e.local_150;
    let mut c20a0 = e.car_20a0;
    if e.car_25e5 == 0 {
        if e.car_2524 < 0x2ee {
            l150 = 0x2ee;
        } else if e.car_209c <= e.car_2524 {
            if e.car_209c < l150 {
                c20a0 = true;
                l150 = e.car_209c;
            } else if l150 < 0x2ee {
                l150 = 0x2ee;
            }
        }
    } else {
        l150 = 0x2ee;
    }
    let i14 = e.car_2528;
    let mut i28 = e.local_148.wrapping_add(i14);
    let mut pass = l150 <= i28;
    if pass && e.car_2519 != 0 {
        i28 = i14.wrapping_sub(e.local_148.wrapping_mul(5));
        pass = i28 <= l150;
    }
    if pass && !(i14.wrapping_sub(e.local_148) <= l150) {
        i28 = i14.wrapping_sub(e.local_148);
        pass = e.car_25d0 < 0;
    }
    if pass {
        i28 = l150;
        if 1 < e.car_2520 {
            let a = e.car_20e8.wrapping_mul(0x1000);
            let u = a.wrapping_sub(div_c(a, e.ratio_211c).wrapping_mul(e.ratio_2120));
            let i36 = i14.wrapping_sub(magic_div(u, MAGIC_C6E0, 0x20) >> 12);
            if l150 < i36 {
                i28 = i36;
                if -1 < e.car_25d0 {
                    i28 = l150;
                }
            }
        }
    }
    l150 = i28.max(0x2ee);
    let mut c2524 = l150;
    let i28b = e.car_209c;
    if i28b.wrapping_sub(0x14) < l150 || !c20a0 {
        if l150 < i28b {
            if l150 < 0x2ee {
                c2524 = 0x2ee;
            }
        } else {
            c20a0 = true;
            c2524 = i28b;
        }
    } else {
        c20a0 = false;
    }
    let mut drawn = false;
    if c20a0 && c2524.wrapping_sub(0x14) < c2524 {
        drawn = true;
        c2524 = i14
            .wrapping_sub(0x28)
            .wrapping_add(rand_below_12().wrapping_mul(-0x14));
    }
    LimiterOutput {
        car_2524: c2524,
        car_20a0: c20a0,
        car_252c: e.car_2528,
        car_2528: l150,
        local_150: l150,
        drawn,
    }
}

// The final heights live in `car_torque_forces::slot_heights`.

/// `FUN_00448b50` (`0x448b50`): `w = M · v` with the matrix `DAT_006c9b20` (= `car+0xa4`,
/// local→world). The 3 products are summed before the shift.
pub fn rotate_to_world(m: &[i16; 9], v: [i32; 3]) -> [i32; 3] {
    let line = |i: usize| {
        (m[i] as i32)
            .wrapping_mul(v[0])
            .wrapping_add((m[i + 1] as i32).wrapping_mul(v[1]))
            .wrapping_add((m[i + 2] as i32).wrapping_mul(v[2]))
            >> 12
    };
    [line(0), line(3), line(6)]
}

/// `FUN_00448bf0` (`0x448bf0`): `w = Mᵀ · v` (world→local) with `m = car+0xa4`.
pub fn rotate_to_location(m: &[i16; 9], v: [i32; 3]) -> [i32; 3] {
    let t = [m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]];
    let line = |i: usize| {
        ((t[i] as i32).wrapping_mul(v[0]) >> 12)
            .wrapping_add((t[i + 1] as i32).wrapping_mul(v[1]) >> 12)
            .wrapping_add((t[i + 2] as i32).wrapping_mul(v[2]) >> 12)
    };
    [line(0), line(3), line(6)]
}

/// The 2 final calls: `FUN_00448b50` writes the rotation to `car+0x8c/0x90/0x94` and the velocity
/// to `car+0x30/34/38`.
#[allow(clippy::too_many_arguments)]
pub fn apply_closing_rotations(
    m: &[i16; 9],
    local_60: i32,
    local_5c: i32,
    local_58: i32,
    local_24: i32,
    local_20: i32,
    local_1c: i32,
) -> ([i32; 3], [i32; 3]) {
    (
        rotate_to_world(m, [local_60, local_5c, local_58]),
        rotate_to_world(m, [local_24, local_20, local_1c]),
    )
}

#[cfg(test)]
mod tests_rotate {
    use super::*;
    use crate::car_sim::local_to_world;

    const ID: [i16; 9] = [0x1000, 0, 0, 0, 0x1000, 0, 0, 0, 0x1000];
    const R90: [i16; 9] = [0, -0x1000, 0, 0x1000, 0, 0, 0, 0, 0x1000];

    #[test]
    fn identity() {
        assert_eq!(rotate_to_world(&ID, [5, -7, 123]), [5, -7, 123]);
    }

    #[test]
    fn rotation_90() {
        assert_eq!(rotate_to_world(&R90, [10, 20, 30]), [-20, 10, 30]);
    }

    #[test]
    fn negative_round_to_low() {
        let m = [0x800, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(rotate_to_world(&m, [-3, 0, 0]), [-2, 0, 0]);
    }

    #[test]
    fn sum_before_shift_differs_from_location_to_world() {
        let m = [0x800, 0x800, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(rotate_to_world(&m, [1, 1, 0])[0], 1);
        assert_eq!(local_to_world(&m, [1, 1, 0])[0], 0);
    }

    #[test]
    fn wrapping_does_not_enter_in_panic() {
        let m = [0x7fff; 9];
        let _ = rotate_to_world(&m, [i32::MAX, i32::MAX, i32::MAX]);
    }

    #[test]
    fn closing_writes_rotation_and_speed() {
        let (rot, vel) = apply_closing_rotations(&R90, 1, 2, 3, 10, 20, 30);
        assert_eq!(rot, [-2, 1, 3]);
        assert_eq!(vel, [-20, 10, 30]);
    }

    #[test]
    fn identity_location() {
        assert_eq!(rotate_to_location(&ID, [5, -7, 123]), [5, -7, 123]);
    }

    #[test]
    fn location_90_is_world_inverse() {
        assert_eq!(rotate_to_location(&R90, [10, 20, 30]), [20, -10, 30]);
        let w = rotate_to_world(&R90, [10, 20, 30]);
        assert_eq!(rotate_to_location(&R90, w), [10, 20, 30]);
    }

    #[test]
    fn negative_location_is_shift_per_term() {
        let m = [0x800, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(rotate_to_location(&m, [-3, 0, 0]), [-2, 0, 0]);
        let m2 = [0x800, 0, 0, 0x800, 0, 0, 0, 0, 0];
        assert_eq!(rotate_to_location(&m2, [1, 1, 0])[0], 0);
        let _ = rotate_to_location(&[0x7fff; 9], [i32::MAX; 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> LimiterInput {
        LimiterInput {
            car_2524: 3000,
            car_209c: 8000,
            local_150: 3500,
            local_148: 100,
            car_2528: 3400,
            car_20e8: 5000,
            ..Default::default()
        }
    }

    #[test]
    fn inside_band_follows_request() {
        let s = rotation_limiter(&base(), || panic!("no draw"));
        assert_eq!(
            (s.car_2524, s.car_2528, s.car_252c, s.car_20a0),
            (3500, 3500, 3400, false)
        );
    }

    #[test]
    fn above_band_cuts_2528_more_148() {
        let mut e = base();
        e.local_150 = 4000;
        let s = rotation_limiter(&e, || 0);
        assert_eq!(s.car_2528, 3500);
    }

    #[test]
    fn minimum_below_goes_up_2ee() {
        let mut e = base();
        e.local_150 = 10;
        e.car_2528 = 100;
        e.local_148 = 1000;
        let s = rotation_limiter(&e, || 0);
        assert_eq!(s.local_150, 0x2ee);
    }

    #[test]
    fn cut_turns_on_20a0_and_draws() {
        let mut e = base();
        e.car_2524 = 9000;
        e.local_150 = 9500;
        e.car_2528 = 9400;
        e.local_148 = 1000;
        let s = rotation_limiter(&e, || 3);
        assert!(s.car_20a0 && s.drawn);
        assert_eq!(s.car_2524, 9400 - 0x28 - 3 * 0x14);
        assert_eq!(s.car_2528, 8400);
    }

    #[test]
    fn finished_puts_2ee() {
        let mut e = base();
        e.car_25e5 = 1;
        e.car_2528 = 0x2ee;
        e.local_148 = 0;
        let s = rotation_limiter(&e, || 0);
        assert_eq!(s.car_2528, 0x2ee);
    }

    #[test]
    fn stopped_uses_dead_band_and_big_step() {
        let s = stopped_damping(0, 3, [0x300, -0x300, 5], [0x20, -0x20], 7);
        assert_eq!(s.rot, [0x100, -0x100, 0]);
        assert_eq!(s.vel, [0x10, -0x10, 0]);
    }

    #[test]
    fn move_uses_threshold_0x200_quirk() {
        let s = stopped_damping(5, 3, [0x100, 0x300, -0x100], [10, -10], 3);
        assert_eq!(s.rot, [0, 0x2c0, -0x100 + 0x40]);
        assert_eq!(s.vel, [6, -6, 0]);
    }
}
