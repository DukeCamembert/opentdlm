//! The AI maths read from `lemans.exe`: the sensor `AiSenseTrack` (`0x42e590`) and the
//! classification (`FUN_00479780`).
//!
//! Pure functions in fixed point:
//!
//! * angles: `0x1000` per turn, differences in `[-0x800, 0x800]`;
//! * factors: Q12 (`0x1000` = 1.0);
//! * speeds: the units of `car+0x262c`.

/// A full turn in angle units.
pub const ANGLE_FULL: i32 = 0x1000;

/// Limit of the normal steering (`+0x24f4` after the sensor, in `AiDrive`).
pub const STEER_CLAMP: i32 = 0x80;
/// Limit of the steering in the recovery/pit mode (`+0x267c != 0`, `AiSenseTrack` 0x4301f7).
pub const STEER_CLAMP_FALLBACK: i32 = 0x100;

/// Speed ceiling with damaged tyres (`+0x1e9d != 0`, 0x42f769).
pub const SPEED_FLAT_TYRES: i32 = 0x19b1;
/// Normal speed ceiling in the "own path" branch (`+0x26b0 <= 0x2ad1`, 0x42f75a).
pub const SPEED_CAP_NORMAL: i32 = 0x2ad1;
/// Node speed marker: `> 0xab49` means no limit (a straight), and then the tyre maths does not
/// apply (`FUN_00435cc0`).
pub const NODE_SPEED_UNLIMITED: i32 = 0xab4a;
/// The ceiling in the pit lane (`0x435cf1`: with `+0x1ea0 & 0x40` it is `0x2242`, skipping the node
/// ceiling and the tyres).
pub const SPEED_PIT_LANE: i32 = 0x2242;

/// Brings an angle into `[-0x800, 0x800]`.
#[inline]
pub fn wrap_half(delta: i32) -> i32 {
    let mut d = delta;
    if d < -0x800 {
        d += ANGLE_FULL;
    }
    if d > 0x800 {
        d -= ANGLE_FULL;
    }
    d
}

/// Steering difference = `own heading − target heading`, already in `[-0x800, 0x800]`.
#[inline]
pub fn steering(own_heading: i32, target_heading: i32) -> i32 {
    wrap_half(own_heading.wrapping_sub(target_heading))
}

/// Limits the steering (`AiDrive` 0x42dfab and the sensor 0x4301df/0x4301f7).
#[inline]
pub fn clamp_steering(steer: i32, fallback_mode: bool) -> i32 {
    let m = if fallback_mode {
        STEER_CLAMP_FALLBACK
    } else {
        STEER_CLAMP
    };
    steer.clamp(-m, m)
}

/// 1.0 in fixed point, to compose factors.
#[inline]
fn scale(a: i32, b: i32) -> i32 {
    (a * b) >> 12
}

/// Curve factor: how much the target speed is reduced because the track ahead turns
/// (`AiSenseTrack`, 0x42f8xx).
#[inline]
pub fn corner_speed_scale(max_deviation: i32) -> i32 {
    let d = max_deviation.abs().min(ANGLE_FULL);
    ANGLE_FULL - scale(d, 0xCCE)
}

/// Steering factor in the recovery mode (`+0x267c != 0`, 0x42f974): `0x1000 − min(3*|steering|,
/// 0x400)`.
#[inline]
pub fn steering_speed_scale(steer: i32) -> i32 {
    let excess = (steer.abs().saturating_mul(3)).min(0x400);
    ANGLE_FULL - excess
}

/// Grip from the tyres (0x436060–0x4360b8): takes the minimum of the 4 wheel values
/// (`car+0x26e8/0x2708/0x2728/0x2748`) and turns it into a Q12 factor.
#[inline]
pub fn tyre_speed_scale(wheels: [i32; 4], reference: i32, smoothing: i32) -> i32 {
    if reference <= 0 {
        return ANGLE_FULL;
    }
    let mut w = wheels[0];
    for v in &wheels[1..] {
        if *v < w {
            w = *v;
        }
    }
    let w = w + scale(reference - w, smoothing);
    if w < reference {
        ((w as i64 * ANGLE_FULL as i64) / reference as i64) as i32
    } else {
        ANGLE_FULL
    }
}

/// Node speed ceiling: `min(node+0x5c * car+0x2184 >> 12, car+0x5a0)` (0x436052–0x4360d4).
#[inline]
pub fn node_speed_limit(node_speed: i32, car_scale: i32, car_cap: i32) -> i32 {
    scale(node_speed, car_scale).min(car_cap)
}

/// Joins everything: returns the target speed `+0x26b0`, which `AiDrive` compares with `+0x262c`.
/// The factors are applied in the original's order.
#[allow(clippy::too_many_arguments)]
pub fn target_speed(
    node_speed: i32,
    car_scale: i32,
    car_cap: i32,
    wheels: [i32; 4],
    reference: i32,
    smoothing: i32,
    max_corner_deviation: i32,
    steer: i32,
    fallback_mode: bool,
    flat_tyres: bool,
) -> i32 {
    let unlimited = node_speed > NODE_SPEED_UNLIMITED - 1;
    let mut v = node_speed_limit(node_speed, car_scale, car_cap);
    if !unlimited {
        v = scale(v, tyre_speed_scale(wheels, reference, smoothing));
    }
    sensor_factors(v, max_corner_deviation, steer, fallback_mode, flat_tyres)
}

/// `param_8` of `FUN_00435cc0`: the node ceiling and the tyre penalty (not on a `0xab4a` node),
/// without the sensor factors.
pub fn speed_435cc0(
    node_speed: i32,
    car_scale: i32,
    car_cap: i32,
    wheels: [i32; 4],
    reference: i32,
    smoothing: i32,
) -> i32 {
    let mut v = node_speed_limit(node_speed, car_scale, car_cap);
    if node_speed <= NODE_SPEED_UNLIMITED - 1 {
        v = scale(v, tyre_speed_scale(wheels, reference, smoothing));
    }
    v
}

/// `param_8` of `FUN_00435cc0` in the pit lane: `min(0x2242, +0x5a0)`.
pub fn speed_435cc0_in_lane(car_cap: i32) -> i32 {
    SPEED_PIT_LANE.min(car_cap)
}

/// The ceiling of the formation lap (`0x435cea`).
pub const SPEED_FORMATION: i32 = 0x4484;

/// `param_8` of `FUN_00435cc0` in the formation lap (`DAT_006c15c4 != 0`, outside the pit lane):
/// without the node ceiling or the tyres.
pub fn speed_435cc0_in_formation(car_cap: i32, slow: bool) -> i32 {
    (if slow { SPEED_PIT_LANE } else { SPEED_FORMATION }).min(car_cap)
}

/// `v · factor >> 12` (the sensor factors).
pub fn with_factor(v: i32, factor: i32) -> i32 {
    scale(v, factor)
}

/// The factors the sensor applies to `param_8` of `FUN_00435cc0` (the curve, and the steering in
/// recovery mode), without the fixed ceilings.
fn sensor_factors(
    v: i32,
    max_corner_deviation: i32,
    steer: i32,
    fallback_mode: bool,
    _flat_tyres: bool,
) -> i32 {
    let mut v = scale(v, corner_speed_scale(max_corner_deviation));
    if fallback_mode {
        v = scale(v, steering_speed_scale(steer));
    }
    v
}

/// A car for the classification (`FUN_00479780`): what it reads and writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarInStandings {
    /// `+0x264c`: total distance.
    pub total_264c: i32,
    /// `+0x2550`: distance within the lap.
    pub lap_2550: i32,
    /// `+0x5b4`: model number (the `nn` of `LMCARnn`).
    pub number_5b4: i32,
    /// `+0x24f0`: the counter of types 9/10/11 (`-1` = out).
    pub counter_24f0: i32,
    /// `+0x512`: the car is "far".
    pub far_512: bool,
    /// `+0x513`: the car finished the race.
    pub finished_513: bool,
    /// `+0x514`.
    pub c514: bool,
    /// `+0x25e5`.
    pub c25e5: bool,
    /// `+0x2558`: the position (1 = first). Read and written: a car that finished keeps its own.
    pub position_2558: i32,
    /// `+0x255c`: copy of the position, written only for cars reclassified by distance.
    pub position_255c: i32,
}

impl CarInStandings {
    /// Counts for the classification by distance (`0x4797f6..`): `+0x514 == 0`, (`+0x512 == 0` or
    /// `+0x513 != 0`) and `+0x25e5 == 0`.
    fn count(&self) -> bool {
        !self.c514 && (!self.far_512 || self.finished_513) && !self.c25e5
    }
}

/// The classification (`FUN_00479780`). Cars that finished keep their place; the others are sorted
/// by total distance and take the free places. Session types 9/10/11 are sorted by `+0x24f0`.
pub fn standings_479780(
    cars: &mut [CarInStandings],
    kind_6ea98c: i32,
    has_nodes: bool,
) -> Option<Vec<Option<usize>>> {
    if !has_nodes {
        return None;
    }
    let n = cars.len();
    if matches!(kind_6ea98c, 9..=11) {
        let mut classified = 0;
        for i in 0..n {
            let ci = cars[i].counter_24f0;
            if ci == -1 {
                continue;
            }
            classified += 1;
            let mut p = 1;
            for (j, cj) in cars.iter().enumerate() {
                let cj = cj.counter_24f0;
                if j != i && cj != -1 && (cj < ci || (cj == ci && j < i)) {
                    p += 1;
                }
            }
            cars[i].position_2558 = p;
        }
        let mut next = classified + 1;
        for c in cars.iter_mut().filter(|c| c.counter_24f0 == -1) {
            c.position_2558 = next;
            next += 1;
        }
    } else {
        let mut count = 0;
        for i in 0..n {
            if !cars[i].count() {
                continue;
            }
            count += 1;
            if cars[i].finished_513 {
                continue;
            }
            let a = cars[i];
            let mut p = 1;
            for (j, b) in cars.iter().enumerate() {
                if j == i || !b.count() {
                    continue;
                }
                let behind = if b.finished_513 {
                    true
                } else if a.total_264c < b.total_264c {
                    true
                } else if a.total_264c < b.total_264c.wrapping_add(1) {
                    a.lap_2550 < b.lap_2550
                        || (a.lap_2550 == b.lap_2550 && a.number_5b4 < b.number_5b4)
                } else {
                    false
                };
                if behind {
                    p += 1;
                }
            }
            cars[i].position_2558 = p;
            cars[i].position_255c = p;
        }
        let mut next = count + 1;
        for c in cars.iter_mut().filter(|c| !c.count()) {
            c.position_2558 = next;
            next += 1;
        }
    }
    // Table `DAT_004bd998` (`0x479a35..`). A place outside `0..=n` does not fit in the table and is
    // ignored.
    let mut table: Vec<Option<usize>> = vec![None; n + 1];
    let place = |p: i32| usize::try_from(p).ok().filter(|&p| p <= n);
    for (i, c) in cars.iter().enumerate() {
        if let Some(p) = place(c.position_2558) {
            table[p] = Some(i);
        }
    }
    // The count per place (`0x479b44..0x479b69`).
    let mut how_many = vec![0u32; n + 1];
    for c in cars.iter() {
        if let Some(p) = place(c.position_2558) {
            how_many[p] += 1;
        }
    }
    let complete = (1..=n).all(|p| table[p].is_some());
    if !complete {
        for p in 1..=n {
            if how_many[p] <= 1 {
                continue;
            }
            for i in 0..n {
                if table[p] != Some(i) && cars[i].position_2558 == p as i32 {
                    for q in 1..=n {
                        if how_many[q] == 0 {
                            table[q] = Some(i);
                            cars[i].position_2558 = q as i32;
                        }
                    }
                }
            }
        }
    }
    Some(table)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(total: i32, lap: i32, number: i32) -> CarInStandings {
        CarInStandings {
            total_264c: total,
            lap_2550: lap,
            number_5b4: number,
            ..Default::default()
        }
    }

    #[test]
    fn wrap_puts_the_angle_in_half_a_turn() {
        assert_eq!(wrap_half(0), 0);
        assert_eq!(wrap_half(0x900), 0x900 - 0x1000);
        assert_eq!(wrap_half(-0x900), 0x700);
        assert_eq!(wrap_half(0x800), 0x800);
        assert_eq!(wrap_half(0x1001), 1);
    }

    #[test]
    fn steering_is_own_minus_target_and_clamped() {
        assert_eq!(steering(0x200, 0x100), 0x100);
        assert_eq!(steering(0x100, 0x200), -0x100);
        assert_eq!(steering(0x900, 0), -0x700);
        assert_eq!(clamp_steering(0x500, false), 0x80);
        assert_eq!(clamp_steering(-0x500, true), -0x100);
    }

    #[test]
    fn corner_scale_drops_to_one_fifth_at_half_a_turn() {
        assert_eq!(corner_speed_scale(0), 0x1000);
        // 0xCCE * 0x1000 >> 12 = 0xCCE
        assert_eq!(corner_speed_scale(0x1000), 0x1000 - 0xCCE);
        assert_eq!(corner_speed_scale(-0x800), 0x1000 - ((0x800 * 0xCCE) >> 12));
    }

    #[test]
    fn steering_scale_never_takes_more_than_a_quarter() {
        assert_eq!(steering_speed_scale(0), 0x1000);
        assert_eq!(steering_speed_scale(0x80), 0x1000 - 0x180);
        assert_eq!(steering_speed_scale(0x200), 0xC00);
    }

    #[test]
    fn in_pits_cap_lane_is_0x2242_without_in_nor_tires() {
        let usages = [0x400; 4];
        let outside = target_speed(0x2242, 0x1000, 0x8377, usages, 0x1000, 550, 0, 0, false, false);
        assert!(outside < SPEED_PIT_LANE);
    }

    #[test]
    fn tyre_scale_is_the_worst_wheel_interpolated_to_the_reference() {
        let refv = 0x1000;
        assert_eq!(tyre_speed_scale([refv; 4], refv, 550), 0x1000);
        let w = 0x800 + ((0x1000 - 0x800) * 550 >> 12);
        assert_eq!(
            tyre_speed_scale([refv, refv, 0x800, refv], refv, 550),
            (w * 0x1000) / refv
        );
        assert_eq!(tyre_speed_scale([refv * 2; 4], refv, 550), 0x1000);
    }

    #[test]
    fn node_limit_is_scaled_then_capped() {
        assert_eq!(node_speed_limit(0x2000, 0x1000, 0x8d51), 0x2000);
        assert_eq!(node_speed_limit(0x2000, 0x800, 0x8d51), 0x1000);
        assert_eq!(node_speed_limit(0x30000, 0x1000, 0x8d51), 0x8d51);
        assert_eq!(
            node_speed_limit(NODE_SPEED_UNLIMITED, 0x1000, 0x8d51),
            0x8d51
        );
    }

    #[test]
    fn target_speed_without_fixed_caps_stays_in_car_cap() {
        let clean = target_speed(
            0x8000,
            0x1000,
            0x8d51,
            [0x1000; 4],
            0x1000,
            550,
            0,
            0,
            false,
            false,
        );
        assert_eq!(clean, 0x8000, "without the 0x2ad1 ceiling");
        let flat = target_speed(
            0x8000,
            0x1000,
            0x8d51,
            [0x1000; 4],
            0x1000,
            550,
            0,
            0,
            false,
            true,
        );
        assert_eq!(flat, 0x8000, "without the 0x19b1 ceiling");
        let curved = target_speed(
            0x1000,
            0x1000,
            0x8d51,
            [0x1000; 4],
            0x1000,
            550,
            0x800,
            0,
            false,
            false,
        );
        assert_eq!(curved, scale(0x1000, corner_speed_scale(0x800)));
        let unlimited = target_speed(
            NODE_SPEED_UNLIMITED,
            0x1000,
            0x8d51,
            [0; 4],
            0x1000,
            550,
            0,
            0,
            false,
            false,
        );
        assert_eq!(unlimited, 0x8d51, "the car ceiling +0x5a0");
    }

    fn positions(c: &[CarInStandings]) -> Vec<i32> {
        c.iter().map(|c| c.position_2558).collect()
    }

    #[test]
    fn standings_sorts_by_distance_after_by_lap_and_by_number() {
        let mut c = [car(100, 50, 7), car(100, 50, 3), car(200, 10, 9)];
        let t = standings_479780(&mut c, 1, true).unwrap();
        assert_eq!(positions(&c), vec![2, 3, 1]);
        assert_eq!(c.map(|c| c.position_255c), [2, 3, 1]);
        assert_eq!(t, vec![None, Some(2), Some(0), Some(1)]);
    }

    #[test]
    fn number_only_breaks_tie_with_total_equal_distance() {
        let mut c = [car(300, 50, 3), car(200, 50, 9)];
        standings_479780(&mut c, 1, true);
        assert_eq!(positions(&c), vec![1, 2]);
    }

    #[test]
    fn that_do_not_count_stay_behind_by_table_order() {
        let mut c = [car(200, 10, 9), car(300, 5, 2), car(100, 50, 7), car(900, 0, 1)];
        c[1].c514 = true;
        c[3].far_512 = true;
        standings_479780(&mut c, 1, true);
        assert_eq!(positions(&c), vec![1, 3, 2, 4]);
    }

    #[test]
    fn that_finished_guard_place_and_count_front_of_other() {
        let mut c = [car(100, 0, 1), car(50, 0, 2), car(999, 0, 3)];
        c[1].finished_513 = true;
        c[1].far_512 = true;
        c[1].position_2558 = 1;
        c[1].position_255c = 7;
        standings_479780(&mut c, 1, true);
        assert_eq!(positions(&c), vec![3, 1, 2]);
        assert_eq!(c[1].position_255c, 7, "+0x255c of a car that finished does not change");
    }

    #[test]
    fn repeated_places_gap_to_empty() {
        let mut c = [car(0, 0, 1), car(0, 0, 2), car(10, 0, 3)];
        for k in 0..2 {
            c[k].finished_513 = true;
            c[k].position_2558 = 1;
        }
        let t = standings_479780(&mut c, 1, true).unwrap();
        assert_eq!(positions(&c), vec![2, 1, 3]);
        assert_eq!(t, vec![None, Some(1), Some(0), Some(2)]);
    }

    #[test]
    fn in_kinds_9_11_count_24f0_and_minus_1_stays_behind() {
        let mut c = [car(0, 0, 1), car(0, 0, 2), car(0, 0, 3)];
        c[0].counter_24f0 = 5;
        c[1].counter_24f0 = -1;
        c[2].counter_24f0 = 2;
        standings_479780(&mut c, 10, true);
        assert_eq!(positions(&c), vec![2, 3, 1]);
        assert_eq!(c.map(|c| c.position_255c), [0; 3]);
    }

    #[test]
    fn without_in_does_not_classify() {
        let mut c = [car(100, 0, 1), car(200, 0, 2)];
        assert_eq!(standings_479780(&mut c, 1, false), None);
        assert_eq!(positions(&c), vec![0, 0]);
    }
}
