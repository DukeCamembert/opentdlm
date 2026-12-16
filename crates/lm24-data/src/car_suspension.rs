//! The geometric suspension: the contact of each wheel with the ground (`WheelGroundContact`,
//! `0x442250`, and `WheelContactFallback`, `0x442c30`) and the slip of each wheel block
//! (`FUN_0042b2d0`), with the addresses and constants they use.

//
// Addresses (`lemans.exe`)
//

//
// The wheel block (the `int *param_1` of FUN_0042b2d0)
//

/// The number of wheels.
pub const WHEELS: usize = 4;

/// `+0x26e8`: the base of the 1st wheel block.
pub const WHEEL_BLOCK: i32 = 0x26e8;
/// The step of a wheel block: `+0x26e8`, `+0x2708`, `+0x2728`, `+0x2748`.
pub const WHEEL_BLOCK_STRIDE: i32 = 0x20;

//
// CAR fields read by FUN_0042b2d0 (and those it does NOT read)
//

/// Initial value of `car+0x2510` in the parser `FUN_00486360`: `DAT_006f57f8` = −40.
pub const ADJUSTMENT_2510_INITIAL: i32 = -40;

/// The rule of `car+0x2510` / `car+0x2514` of the parser `FUN_00486360`, by model `car+0x5b4`
/// (`LMCARnn`).
pub fn model_adjustment_2510_2514(model_5b4: i32, initial: i32) -> (i32, i32) {
    if model_5b4 < 30 {
        (-17, 0x1000)
    } else if model_5b4 > 60 {
        (-21, 0x1000)
    } else {
        (initial - 6, 0xe00)
    }
}

#[cfg(test)]
mod tests_adjustment_2510 {
    use super::*;

    #[test]
    fn rule_per_model() {
        let i = ADJUSTMENT_2510_INITIAL;
        assert_eq!(model_adjustment_2510_2514(30, i), (-46, 0xe00));
        assert_eq!(model_adjustment_2510_2514(60, i), (-46, 0xe00));
        assert_eq!(model_adjustment_2510_2514(29, i), (-17, 0x1000));
        assert_eq!(model_adjustment_2510_2514(61, i), (-21, 0x1000));
    }

    #[test]
    fn car_in_rest_has_initial() {
        let c = crate::car_sim::CarState::at_rest();
        assert_eq!(c.car_2510, -40);
        assert_eq!(c.slip_263c, [0; 4]);
    }
}

// -- only in the steered variant (the player's car)

// -- fields that are NOT touched here

//
// The contact globals (the state kept between calls)
//

//
// The surface slots per wheel (where the contact stores the result)
//

//
// The geometry of the contact (tile, face and grid)
//

//
// The constants of the contact maths
//

//
// The constants of FUN_0042b2d0
//

/// The ceiling of the input value: `if (4000 < v) v = 4000` (`0x42b2d6`).
pub const TRAVEL_CLAMP: i32 = 4000;

//
// What the function does
//

/// The ceiling of the input value (`0x42b2d6`).
#[inline]
pub fn clamp_input(v: i32) -> i32 {
    if v > TRAVEL_CLAMP {
        TRAVEL_CLAMP
    } else {
        v
    }
}

/// `DAT_006eac28` and `DAT_006eae10` of `FUN_0042b2d0` are always 1 (only `FUN_00450320` writes
/// them).
pub const SLIP_ON_FLAGS: bool = true;

/// The wheel slip branch of `FUN_0042b2d0`: the input with a ceiling of 4000 and THEN `× (|adj| +
/// 100) / 100` (`adj` = `car+0x2510`).
pub fn wheel_slip(
    stop_3: i32,
    stop_9: bool,
    stop_10: i32,
    eac28: bool,
    eae10: bool,
) -> Option<i32> {
    if !(eac28 && eae10) {
        return None;
    }
    let v = clamp_input(stop_3);
    let scale = (stop_9 && stop_10 < 0) || (!stop_9 && stop_10 > 0);
    Some(if scale {
        v.wrapping_mul(stop_10.wrapping_abs().wrapping_add(100)) / 100
    } else {
        v
    })
}

/// [`wheel_slip`] with both flags at 1.
pub fn measured_wheel_slip(stop_3: i32, stop_9: bool, stop_10: i32) -> i32 {
    wheel_slip(
        stop_3,
        stop_9,
        stop_10,
        SLIP_ON_FLAGS,
        SLIP_ON_FLAGS,
    )
    .expect("flags on")
}

#[cfg(test)]
mod wheel_slip_tests {
    use super::*;

    #[test]
    fn only_actua_with_two_flags() {
        assert_eq!(wheel_slip(100, false, 0, false, true), None);
        assert_eq!(wheel_slip(100, false, 0, true, false), None);
        assert_eq!(wheel_slip(100, false, 0, true, true), Some(100));
    }

    #[test]
    fn cap_4000_and_scale_according_to_stop_9_and_sign() {
        assert_eq!(measured_wheel_slip(9000, false, 0), 4000);
        assert_eq!(measured_wheel_slip(9000, false, -17), 4000);
        assert_eq!(measured_wheel_slip(1000, false, 50), 1500);
        assert_eq!(measured_wheel_slip(9000, false, 25), 5000);
        assert_eq!(measured_wheel_slip(9000, true, 25), 4000);
        assert_eq!(measured_wheel_slip(9000, true, 0), 4000);
        assert_eq!(measured_wheel_slip(1000, true, -50), 1500);
        assert_eq!(measured_wheel_slip(9000, true, -25), 5000);
    }
}

/// The base of the block of `wheel` (`+0x26e8` + `wheel × 0x20`), or `None` if `wheel >= 4`.
#[inline]
pub fn wheel_block(wheel: usize) -> Option<i32> {
    if wheel < WHEELS {
        Some(WHEEL_BLOCK + (wheel as i32) * WHEEL_BLOCK_STRIDE)
    } else {
        None
    }
}

/// The steered wheels: wheel 0 and wheel 1.
pub const STEERED_FRONT: [usize; 2] = [0, 1];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_value_is_limited_4000() {
        assert_eq!(clamp_input(0), 0);
        assert_eq!(clamp_input(3999), 3999);
        assert_eq!(clamp_input(4000), 4000);
        assert_eq!(clamp_input(4001), 4000);
        assert_eq!(clamp_input(i32::MAX), 4000);
        assert_eq!(clamp_input(-5), -5, "the .exe only clamps from above");
    }
}
