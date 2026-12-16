//! The 24 h clock, the daylight and the fog of the 24 Hours race, read from `lemans.exe`.
//!
//! The race has three different clocks: the time of day (`0x007062e0`, `FUN_004669e0`), the race
//! counter and the length of the race. This module is about the first: the time of day gives the
//! day factor and, through `UpdateDaylight` (`0x42b1e0`), the rain level.

// 1. THE 24 H CLOCK

/// Seconds in a day (`0x15180` at `0x4a2528`; the modulus of the time).
pub const DAY_SECONDS: i32 = 0x1_5180;
/// The divisor of the time scale: `scale` is in game seconds per 30 frames.
pub const TIME_SCALE_DIVIDER: i32 = 30;
/// The default starting time of the race: `0xc4e0` = 50400 = 14:00 (`0x45088f` → `0x450894` →
/// `0x006eae04`).
pub const DEFAULT_START_SECONDS: i32 = 0xc4e0;
/// Session type of the 24 Hours (`0x006ea98c == 5`).
pub const SESSION_24H: i32 = 5;
/// Session type in which the clock does not move (`0x466a43`).
pub const SESSION_CLOCK_FROZEN: i32 = 0xb;

/// Positive modulus (the C `%` truncates towards zero; the exe corrects it, `0x466aa8`).
#[inline]
pub fn positive_mod(value: i32, modulus: i32) -> i32 {
    let r = value % modulus;
    if r < 0 {
        r + modulus
    } else {
        r
    }
}

/// The clock: the time of day in seconds, exactly as in `FUN_004669e0`.
pub fn hour_of_day(start_seconds: i32, time_scale: i32, frames: i32) -> i32 {
    let advance = (time_scale as i64 * frames as i64) / TIME_SCALE_DIVIDER as i64;
    let raw = (start_seconds as i64 + advance) % DAY_SECONDS as i64;
    let raw = if raw < 0 {
        raw + DAY_SECONDS as i64
    } else {
        raw
    };
    raw as i32
}

// 2. THE DAYLIGHT (the day factor) AND THE RAIN LEVEL

/// The default sunrise: `0x5460` = 21600 = 06:00 (`0x42dec3`).
pub const DEFAULT_SUNRISE: i32 = 0x5460;
/// The default sunset: `0x13560` = 79200 = 22:00 (`0x42deb8`).
pub const DEFAULT_SUNSET: i32 = 0x13560;
/// 12 h: the shift from noon to midnight (`_DAT_0070fd24`).
pub const HALF_DAY: i32 = 0xa8c0;
/// 1 h (`_DAT_0070fd28`).
pub const HOUR: i32 = 0xe10;
/// `255.0f` at `0x004a25b4` (the conversion of the factor to 0..255).
pub const BYTE_SCALE: f64 = 255.0;

/// The noon of the race day (`_DAT_0070fd00`): `spawn + (sunset − spawn)/2`.
pub fn midday(sunrise: i32, sunset: i32) -> i32 {
    sunrise + (sunset - sunrise) / 2
}

/// The width of the day ramp (`DAT_0070fd2c`): `(sunset − spawn)/2 + 1 h`.
pub fn day_window(sunrise: i32, sunset: i32) -> i32 {
    (sunset - sunrise) / 2 + HOUR
}

/// Circular distance between two times (the `min` of both ways, `0x466ab9` and `0x466ad1`).
pub fn circular_distance(hour: i32, target: i32) -> i32 {
    let fwd = positive_mod(hour + DAY_SECONDS - target, DAY_SECONDS);
    let bwd = positive_mod(target + (DAY_SECONDS - hour), DAY_SECONDS);
    fwd.min(bwd)
}

/// The day factor `_DAT_004a92b0`: 1.0 at noon, 0.0 in the 6 dark hours (23:00→05:00 with the
/// defaults).
pub fn day_factor(hour: i32, sunrise: i32, sunset: i32) -> f64 {
    let window = day_window(sunrise, sunset);
    let d = circular_distance(hour, midday(sunrise, sunset));
    if d < window {
        (window - d) as f64 / window as f64
    } else {
        0.0
    }
}

/// `DAT_006fd79c` = `trunc(factor × 255)` (`FUN_00494cd0`, MSVC's `_ftol`: truncates towards zero).
pub fn day_byte(factor: f64) -> i32 {
    (factor * BYTE_SCALE) as i32
}

/// `DAT_006c9c7c` = `255 − day` (the darkness the drawing uses).
pub fn night_byte(day: i32) -> i32 {
    255 - day
}

// ---- the level (inside UpdateDaylight, `0x42b1e0`) ----

/// The "clear" end of the level (`0xcd6000`) and the "dark" one (`0x1000000`).
pub const SEVERITY_LEVEL_MIN: i32 = 0x00cd_6000;
pub const SEVERITY_LEVEL_MAX: i32 = 0x0100_0000;
/// Each step of the bucket is worth `0x10e` = 270 level units (`0x42b1f4`).
pub const SEVERITY_STEP_PER_LEVEL: i32 = 0x10e;
/// The base level of the ramp: `0xcd6` = 3286 (`0x42b1fa`).
pub const SEVERITY_LEVEL_BASE: i32 = 0xcd6;
/// The magic constant that maps the level to 0..0x1000 (`0x0049bf7c` = `0x50E89CC3`, `>> 0x28`).
pub const SEVERITY_MAGIC: u32 = 0x50e8_9cc3;

/// The threshold of the bucket in the level: `(bucket × 0x10e + 0xcd6) × 0x1000`.
pub fn severity_target(bucket: u32) -> i32 {
    (bucket as i32 * SEVERITY_STEP_PER_LEVEL + SEVERITY_LEVEL_BASE) * 0x1000
}

/// The change of the level in a simulation step (`0x42b1f4`–`0x42b266`): the bucket decides the
/// direction (above the threshold it goes down, below it goes up).
pub fn severity_step(level: i32, bucket: u32, ramp: i32) -> i32 {
    let b = bucket as i32;
    let below_target = level <= severity_target(bucket);
    if below_target {
        if bucket < 3 {
            // 0x42b242: DAT_006fb77c >> ((-(b-3)) & 0x1f)
            ramp >> ((-(b - 3)) & 0x1f)
        } else {
            // 0x42b25a: DAT_006fb77c << ((b-3) & 0x1f)
            ramp.wrapping_shl((b - 3) as u32 & 0x1f)
        }
    } else if bucket < 1 {
        // 0x42b20e: DAT_006fb77c << ((-b) & 0x1f), negated
        -ramp.wrapping_shl((-b) as u32 & 0x1f)
    } else {
        // 0x42b1f8: DAT_006fb77c >> (b & 0x1f), negated
        -(ramp >> (b & 0x1f))
    }
}

/// The level after a step (clamped to `[0xcd6000, 0x1000000]`, `0x42b271`–`0x42b28a`).
pub fn update_severity_level(level: i32, bucket: u32, ramp: i32) -> i32 {
    (level + severity_step(level, bucket, ramp)).clamp(SEVERITY_LEVEL_MIN, SEVERITY_LEVEL_MAX)
}

/// The value derived from the level (`_DAT_004bd154`, `0x42b2a0`–`0x42b2b1`): `0x1000 − ((level>>12
/// − 0xcd6) × 0x1000 × 0x50E89CC3) >> 40`.
pub fn severity_value_raw(level: i32) -> i32 {
    let k = level >> 12;
    let x = (k - SEVERITY_LEVEL_BASE) as i64 * 0x1000;
    let sign = (x >> 63) as i32;
    let magnitude = (x ^ (sign as i64)) as u64;
    let quotient = ((magnitude * SEVERITY_MAGIC as u64) >> 0x28) as i32;
    0x1000 - (quotient ^ sign)
}

/// The value that goes to the drawing, with the rain gate (`0x42b25b`: if `DAT_00706268 == 0`, no
/// rain, the value is 0).
pub fn severity_value(level: i32, raining: bool) -> i32 {
    if raining {
        severity_value_raw(level)
    } else {
        0
    }
}

/// `_DAT_004bd034` = `value × 0x18 >> 12` (`0x42b2ab`).
pub fn severity_secondary(value: i32) -> i32 {
    value * 0x18 >> 12
}

// 3. THE FOG

// 4. THE COMMENTARY OF THE 24 H (the 13 marks)

#[cfg(test)]
mod tests {
    use super::*;

    fn hm(h: i32, m: i32) -> i32 {
        h * 3600 + m * 60
    }

    #[test]
    fn clock_advances_monotonic_and_closes_24h() {
        for scale in [1, 7, 15, 30, 60, 300] {
            let base = DEFAULT_START_SECONDS;
            let frames = (DAY_SECONDS * 30 + scale - 1) / scale;
            let mut laps = 0;
            let mut previous = hour_of_day(base, scale, 0);
            assert_eq!(previous, base, "frame 0 = the base (scale {scale})");
            for f in 1..=frames {
                let h = hour_of_day(base, scale, f as i32);
                assert!((0..DAY_SECONDS).contains(&h), "time outside the day: {h}");
                if h < previous {
                    laps += 1;
                    assert_eq!(
                        laps, 1,
                        "the clock went around more than once (scale {scale})"
                    );
                    assert!(h < 60, "after the turn the time is small: {h}");
                } else {
                    assert!(h >= previous);
                }
                previous = h;
            }
            assert_eq!(
                laps, 1,
                "it must go around exactly once (scale {scale})"
            );
            assert_eq!(
                hour_of_day(base, scale, frames as i32),
                base,
                "after {frames} frames the time is back at the base (scale {scale})"
            );
        }
    }

    #[test]
    fn step_number_that_closes_24h() {
        assert_eq!(
            hour_of_day(DEFAULT_START_SECONDS, 0, 10_000),
            DEFAULT_START_SECONDS
        );
    }

    #[test]
    fn hour_matches_with_count() {
        assert_eq!(hour_of_day(0xc4e0, 30, 60), 0xc4e0 + 60);
        assert_eq!(hour_of_day(0xc4e0, 30, 60), hm(14, 1));
        assert_eq!(hour_of_day(0xc4e0, 60, 30), hm(14, 1));
        assert_eq!(hour_of_day(86_390, 30, 20), 10);
    }

    #[test]
    fn day_light_in_ends() {
        let (n, p) = (DEFAULT_SUNRISE, DEFAULT_SUNSET);
        assert_eq!(midday(n, p), 50_400); // 14:00
        assert_eq!(day_window(n, p), 32_400); // 9 h

        assert_eq!(day_factor(0, n, p), 0.0);
        assert_eq!(day_factor(hm(4, 0), n, p), 0.0);
        assert_eq!(day_factor(midday(n, p), n, p), 1.0);
        assert_eq!(day_factor(hm(14, 0), n, p), 1.0);
        let f12 = day_factor(hm(12, 0), n, p);
        assert!(f12 > 0.7 && f12 < 0.8, "factor at 12:00 = {f12}");

        assert_eq!(day_byte(1.0), 255);
        assert_eq!(day_byte(0.0), 0);
        assert_eq!(night_byte(255), 0);
        assert_eq!(night_byte(day_byte(f12)), 255 - day_byte(f12));

        assert_eq!(
            day_factor(midday(n, p) - 10_000, n, p),
            day_factor(midday(n, p) + 10_000, n, p)
        );
        assert_eq!(day_factor(hm(5, 0) - 1, n, p), 0.0);
        assert_eq!(day_factor(hm(23, 0) + 1, n, p), 0.0);
    }

    #[test]
    fn severity_in_ends_is_per_step() {
        assert_eq!(severity_value_raw(SEVERITY_LEVEL_MIN), 0x1000);
        assert_eq!(severity_value_raw(SEVERITY_LEVEL_MAX), 0);
        let expected = [4096, 2731, 1366, 0];
        for (bucket, expected) in expected.iter().enumerate() {
            let level = severity_target(bucket as u32);
            if bucket == 0 {
                assert_eq!(severity_value_raw(SEVERITY_LEVEL_MIN), *expected);
            } else if bucket == 3 {
                assert_eq!(severity_value_raw(SEVERITY_LEVEL_MAX), *expected);
            } else {
                assert_eq!(
                    severity_value_raw(level),
                    *expected,
                    "bucket {bucket} settles at {level:#x}"
                );
            }
        }
        assert_eq!(severity_target(0), 0x00cd_6000);
        assert_eq!(severity_target(1), 0x00de_4000);
        assert_eq!(severity_target(2), 0x00ef_2000);
        assert_eq!(severity_target(3), 0x0100_0000);
    }

    #[test]
    fn severity_level_respects_limits() {
        for bucket in 0..4u32 {
            let target = severity_target(bucket);
            for ramp in [0x400, 0xc00] {
                let mut level = SEVERITY_LEVEL_MIN;
                for _ in 0..20_000 {
                    level = update_severity_level(level, bucket, ramp);
                    assert!(
                        (SEVERITY_LEVEL_MIN..=SEVERITY_LEVEL_MAX).contains(&level),
                        "level out of range: {level:#x}"
                    );
                }
                let expected = match bucket {
                    0 => SEVERITY_LEVEL_MIN,
                    3 => SEVERITY_LEVEL_MAX,
                    _ => target,
                };
                let distance = (level - expected).abs();
                assert!(
                    distance <= ramp,
                    "bucket {bucket}, ramp {ramp:#x}: settled at {level:#x} (target {expected:#x})"
                );
            }
        }
        assert_eq!(
            update_severity_level(SEVERITY_LEVEL_MIN, 0, 0xc00),
            SEVERITY_LEVEL_MIN + 0xc00 / 8
        );
    }

    #[test]
    fn without_rain_severity_is_zero() {
        assert_eq!(severity_value(SEVERITY_LEVEL_MIN, false), 0);
        assert_eq!(severity_value(SEVERITY_LEVEL_MIN, true), 0x1000);
        assert_eq!(severity_value_raw(SEVERITY_LEVEL_MIN), 0x1000);
        assert_eq!(severity_secondary(0x1000), 0x1000 * 0x18 >> 12);
        assert_eq!(severity_secondary(0x1000), 24);
        assert_eq!(severity_secondary(0), 0);
    }
}
