//! The darkness value (`0x6FD79C`): the formula time of day → light.
//!
//! Reproduces `FUN_004669e0` (`0x4669e0`) with its constants:
//!
//! - sunrise `0x4bc804` = `0x5460` = 06:00 (`0x42dec3`);
//! - sunset `0x4bc810` = `0x13560` = 22:00 (`0x42deb8`);
//! - middle `0x70fd00` = 14:00 (`0x466a1b`);
//! - window `0x70fd2c` = 32400 s (`0x466a37`);
//! - factor `0x466d2a`–`0x466d66`; `light = trunc(factor·255)` (`0x466d8e`–`0x466da0`,
//!   constant 255.0 at `0x4a25b4`); minimum 4 (`0x466dfa`);
//! - darkness `= 255 − light` (`0x466ed6`).

const DAY: i64 = 86_400;const SPAWN: i64 = 21_600;
const SUNSET: i64 = 79_200;
const MIDDLE: i64 = (SPAWN + SUNSET) / 2;
const WINDOW: i64 = (SUNSET - SPAWN) / 2 + 3_600;

fn factor(hour: i64) -> f32 {
    let d = (hour - MIDDLE).rem_euclid(DAY).min((MIDDLE - hour).rem_euclid(DAY));
    if d < WINDOW {
        (WINDOW - d) as f32 / WINDOW as f32
    } else {
        0.0
    }
}

fn light(hour: i64) -> i32 {
    ((factor(hour) * 255.0) as i32).max(4)
}

fn esc(hour: i64) -> i32 {
    255 - light(hour)
}

fn h(hh: i64, mm: i64, ss: i64) -> i64 {
    hh * 3600 + mm * 60 + ss
}

#[test]
fn formula_explains_15_31_211_and_211_and_light_not_darkness() {
    assert_eq!((SPAWN, SUNSET, MIDDLE, WINDOW), (21_600, 79_200, 50_400, 32_400));
    assert_eq!(light(h(14, 0, 0)), 255, "midday of the race day");
    assert_eq!(esc(h(14, 0, 0)), 0);
    assert_eq!(light(h(15, 31, 30)), 211);
    assert_eq!(esc(h(15, 31, 30)), 44);
    assert_eq!(light(h(15, 31, 0)), 212);
    assert_eq!(light(h(15, 31, 10)), 211);
    eprintln!(
        "NOTE: 15:31:00 light={} dark={} · 15:31:30 light={} dark={}",
        light(h(15, 31, 0)),
        esc(h(15, 31, 0)),
        light(h(15, 31, 30)),
        esc(h(15, 31, 30))
    );
}

#[test]
fn night_has_minimum_4_and_day_maximum_255() {
    assert_eq!(light(0), 4);
    assert_eq!(light(h(23, 0, 0)), 4);
    assert_eq!(light(h(3, 0, 0)), 4);
    assert_eq!(esc(0), 251);
    let mut previous = -1;
    for t in (h(5, 0, 0)..=h(14, 0, 0)).step_by(600) {
        let v = light(t);
        assert!(v >= previous, "the light fell while rising at {}", t);
        previous = v;
    }
    let mut previous = i32::MAX;
    for t in (h(14, 0, 0)..=h(23, 0, 0)).step_by(600) {
        let v = light(t);
        assert!(v <= previous, "the light rose while falling at {}", t);
        previous = v;
    }
    for dt in (0..8).map(|i| i * 1800) {
        assert_eq!(light(MIDDLE - dt), light(MIDDLE + dt), "dt={dt}");
    }
}

#[test]
fn read_value_in_screen_can_not_be_darkness() {
    let t = h(15, 31, 30);
    assert_eq!((light(t), esc(t)), (211, 44));
    assert!(light(t) + esc(t) == 255, "the two globals add up to 255");
    assert!(light(t) > 128, "211 is day, not night");
}
