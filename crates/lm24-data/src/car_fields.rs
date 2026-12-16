//! What each `.car` field does: the table of the 27 `i32`, the 8 groups of the `.cl` and the limits
//! table (`0xA227D0`).
//!
//! This module is data and formulas: the field table (name, destination in the car object, who
//! reads it, unit) and the conversions done by `FUN_00486360` (`0x486360`, which applies the
//! settings).


/// The divisor `DAT_004a6270` (925), of the formula of `+0x534`.
pub const DIVIDER_534: i32 = 925;

/// The divisor `DAT_004a6274` (1000), of the power formula.
pub const POWER_DIVIDER: i32 = 1000;

/// `+0x20dc` (effective power) from field `12` (`FUN_00486360`, `0x486722`):
/// `(((field>>12)·0x2EA)/1000)·0x26000 >> 12`.
pub fn power(field12: i32) -> i32 {
    (((field12 >> 12) * 0x2ea) / POWER_DIVIDER) * 0x26000 >> 12
}

/// The rpm of an rpm field: `+0x20e0` (field `22`), `+0x20e8` (field `23`) and `+0x20e4` (field
/// `24`) are all `field >> 12`.
pub fn rpm(rpm_field: i32) -> i32 {
    rpm_field >> 12
}

/// `+0x08` (inertia) from field `11`: `field >> 6`.
pub fn inertia(field11: i32) -> i32 {
    field11 >> 6
}

/// `+0x2098` (oil temperature scale) from field `25`: the three-piece ladder of `FUN_00486360`
/// (`0x4868cd`).
pub fn oil_scale(field25: i32) -> i32 {
    if field25 < 3 {
        field25 * 0x280 + 0x880
    } else if field25 == 3 {
        0x1000
    } else {
        (field25 - 3) * 0x600 + 0x1000
    }
}

/// The derived `+0x534` (end of `FUN_00486360`, `0x486821`): `(4000 + 2·field03 + (field06·140 +
/// field07)·150) / 925`.
pub fn derived_534(field03: i32, field06: i32, field07: i32) -> i32 {
    let a = -field03;
    let b = -field03;
    (4000 - (a + b) + (field06 * 0x8c + field07) * 0x96) / DIVIDER_534
}

//
// The `.cl`: the list of cars
//

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fun_00486360_functions_match_with_lmcar02() {
        assert_eq!(power(430_080), 2964, "+0x20dc do LMCAR02");
        assert_eq!(rpm(35_225_600), 8600, "+0x20e0 (top of the red zone)");
        assert_eq!(rpm(31_129_600), 7600, "+0x20e8 (bottom of the red zone)");
        assert_eq!(rpm(31_948_800), 7800, "+0x20e4 (peak rpm)");
        assert_eq!(inertia(184_320), 2880, "+0x08");
        assert_eq!(derived_534(12_288, 1, 1110), 233);
        assert_eq!(oil_scale(5), 0x1000 + 2 * 0x600);
        assert_eq!(oil_scale(3), 0x1000);
        assert_eq!(oil_scale(0), 0x880);
    }

    #[test]
    fn rpm_order_and_from_engine() {
        let (top, base, peak) = (35_225_600, 31_129_600, 31_948_800);
        assert!(rpm(base) < rpm(peak));
        assert!(rpm(peak) < rpm(top));
    }
}
