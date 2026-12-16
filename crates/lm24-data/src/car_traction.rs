//! The traction chain of the PLAYER's car (throttle → force → velocity) inside
//! `CarUpdateBodyPlayer` (`0x43a6a0`).
//!
//! Warning: in the original this chain is DEAD CODE. The game does the sum and discards the result
//! (`0x43c48e` writes a stack slot nobody reads), so do not use this module as the game's traction:
//! the wheel forces come from [`crate::car_suspension_solver`] and [`crate::car_tire`]. It is kept
//! for its torque curve and its matrix transforms.

use crate::car_sim::{self, ONE};

//
// Constants (each with the address it was read from)
//

/// The shift of the engine state in the gain: `engine >> 0x11` (`0x43c46f`).
pub const ENGINE_SHIFT: u32 = 0x11;

/// The numerator of the torque curve: `0x1000000` (`0x43c3fc`, `0x43c43b`).
pub const TORQUE_NUM: i32 = 0x0100_0000;

/// The width of the plateau of the torque curve: `0x1f4` (500), `0x43c41a`.
pub const TORQUE_WINDOW: i32 = 0x1f4;

/// The full value of the torque curve: `0x1000` (`0x43c424`).
pub const TORQUE_FULL: i32 = 0x1000;

/// The minimum of the torque curve in the upper branch: `0x64` (100), `0x43c457`.
pub const TORQUE_FLOOR: i32 = 0x64;

// -- the car fields the chain reads (offsets, not values)

// -- the two matrices, the two transforms and the four copy functions

//
// The torque curve, `0x43c3d2`–`0x43c45c`
//

/// The torque curve of the engine: how much force it gives at a given rpm (`0x43c3f1`–`0x43c45c`).
/// It rises to the peak, has a plateau of 500 rpm and then falls.
pub fn torque_curve(rpm: i32, rpm_peak: i32) -> i32 {
    if rpm_peak <= 0 {
        return 0;
    }
    if rpm < rpm_peak {
        let t = ((TORQUE_NUM / rpm_peak).wrapping_mul(rpm)) >> 12;
        t.wrapping_mul(t) >> 12
    } else if rpm < rpm_peak + TORQUE_WINDOW {
        TORQUE_FULL
    } else {
        let t = ((TORQUE_NUM / rpm_peak).wrapping_mul(rpm_peak * 2 - rpm + TORQUE_WINDOW)) >> 12;
        let t = t.wrapping_mul(t) >> 12;
        t.max(TORQUE_FLOOR)
    }
}

//
// The traction force, `0x43c461`–`0x43c48e`
//

/// The player's traction force, stored in `[ESP+0x23c]` by `0x43c48e`.
#[inline]
pub fn drive_force(engine: i32, power: i32, torque_curve: i32, throttle: i32) -> i32 {
    let gain = ONE.wrapping_sub(engine >> ENGINE_SHIFT);
    let a = gain.wrapping_mul(power) >> 12;
    let b = a.wrapping_mul(torque_curve) >> 12;
    b.wrapping_mul(throttle) >> 12
}

/// The traction cut: `+0x251b != 0` or `+0x25d0 > 0` ⇒ the force is `0` (`0x43c3d9`).
#[inline]
pub fn traction_cut(cut_flag: bool, gear_timer: i32) -> bool {
    cut_flag || gear_timer > 0
}

//
// The 2nd place where the pedal multiplies, `0x43cf7c`–`0x43cfbc` (`+0x2190`)
//

//
// The two transforms, the transpose and both directions
//

/// Local → world of the car velocity (`0x43c49d`, `0x43c4a3`).
#[inline]
pub fn local_velocity_to_world(m: &[i16; 9], local: [i32; 3]) -> [i32; 3] {
    car_sim::local_to_world(m, local)
}

/// World → local of the car velocity, `FUN_00448ab0` (`0x448ab0`) with the transposed copy of the
/// matrix.
#[inline]
pub fn world_velocity_to_local(m: &[i16; 9], world: [i32; 3]) -> [i32; 3] {
    car_sim::world_to_local(m, world)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGINE_FULL_MEASURED: i32 = 0x0100_0000;
    const POWER_LMCAR02: i32 = 2964;
    const RPM_PEAK_LMCAR02: i32 = 7800;

    #[test]
    fn throttle_to_zero_not_from_impulse() {
        for &engine in &[0, 0x2000, ENGINE_FULL_MEASURED, 0x0080_0000] {
            for &power in &[0, 1, POWER_LMCAR02, 0x7fff] {
                for &t in &[0, TORQUE_FLOOR, TORQUE_FULL, 0x1000] {
                    assert_eq!(
                        drive_force(engine, power, t, 0),
                        0,
                        "engine {engine:#x}, power {power}, torque {t}: without pedal there is no force"
                    );
                }
            }
        }
        assert!(!traction_cut(false, 0));
        assert!(traction_cut(true, 0));
        assert!(traction_cut(false, 1));
    }

    #[test]
    fn more_throttle_is_more_impulse() {
        let mut prev = -1;
        for pedal in 0..=0x1000 {
            let f = drive_force(ENGINE_FULL_MEASURED, POWER_LMCAR02, TORQUE_FULL, pedal);
            assert!(
                f >= prev,
                "it must be monotonic: {f} < {prev} at pedal {pedal}"
            );
            prev = f;
        }
        let f = |pedal| drive_force(ENGINE_FULL_MEASURED, POWER_LMCAR02, TORQUE_FULL, pedal);
        assert_eq!(f(0), 0);
        assert_eq!(f(1), 0, "the first step of the pedal is less than 1/0x1000");
        assert!(f(2) > 0, "the second step already shows: {}", f(2));
        assert_eq!(f(0xfff), 2870, "full force of LMCAR02: {}", f(0xfff));
        assert!(f(0x800) < f(0xfff));
        assert!(drive_force(ENGINE_FULL_MEASURED, -POWER_LMCAR02, TORQUE_FULL, 0xfff) <= 0);
        let f1 = drive_force(ENGINE_FULL_MEASURED, POWER_LMCAR02, TORQUE_FULL, 0x200);
        let f2 = drive_force(ENGINE_FULL_MEASURED, POWER_LMCAR02, TORQUE_FULL, 0x400);
        assert!((f2 - 2 * f1).abs() <= 2, "{f2} vs 2×{f1}");
    }

    #[test]
    fn torque_curve_has_peak_in_read_regime() {
        let p = RPM_PEAK_LMCAR02;
        assert_eq!(torque_curve(p, p), TORQUE_FULL);
        for d in 0..TORQUE_WINDOW {
            assert_eq!(
                torque_curve(p + d, p),
                TORQUE_FULL,
                "on the plateau ({d} above the peak) it must be 0x1000"
            );
        }
        let half = torque_curve(p / 2, p);
        assert!(
            (half - TORQUE_FULL / 4).abs() <= 2,
            "at half rpm: {half} (expected ~0x400)"
        );
        let mut prev = -1;
        for rpm in (p / 4..p).step_by(97) {
            let v = torque_curve(rpm, p);
            assert!(v >= prev, "going up it must grow: {v} < {prev} at {rpm}");
            prev = v;
        }
        let d = 1000;
        assert_eq!(
            torque_curve(p + d + TORQUE_WINDOW, p),
            torque_curve(p - d, p),
            "the same deviation up and down gives the same torque"
        );
        assert_eq!(torque_curve(2 * p + TORQUE_WINDOW, p), TORQUE_FLOOR);
        assert!(
            torque_curve(5 * p, p) > TORQUE_FULL,
            "above ~2·peak the parabola grows again: {}",
            torque_curve(5 * p, p)
        );
        assert_eq!(torque_curve(3000, 0), 0);
        assert_eq!(torque_curve(3000, -1), 0);
    }

    #[test]
    fn engine_enters_in_traction_and_full_engine_gain_and_measured() {
        assert_eq!(ENGINE_FULL_MEASURED >> ENGINE_SHIFT, 0x80);
        assert_eq!(ONE - (ENGINE_FULL_MEASURED >> ENGINE_SHIFT), 0xf80);
        let full = drive_force(ENGINE_FULL_MEASURED, 0x1000, 0x1000, 0x1000);
        let middle = drive_force(ENGINE_FULL_MEASURED / 2, 0x1000, 0x1000, 0x1000);
        assert!(
            middle > full,
            "the gain rises when the engine drops: {middle} > {full}"
        );
        assert_eq!(
            drive_force(0, POWER_LMCAR02, TORQUE_FULL, 0xfff),
            (POWER_LMCAR02 * 0xfff) >> 12
        );
    }

    #[test]
    fn transposes_and_ida_lap_and_lap() {
        let m: [i16; 9] = [0xddb, 0, 0x800, 0, ONE as i16, 0, -0x800, 0, 0xddb];
        let v = [0x1234, -0x0abc, 0x2000];
        let local = world_velocity_to_local(&m, v);
        let back = local_velocity_to_world(&m, local);
        for i in 0..3 {
            assert!((back[i] - v[i]).abs() < 0x20, "axis {i}: {back:?} vs {v:?}");
        }
    }
}
