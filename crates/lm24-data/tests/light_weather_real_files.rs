//! The scene light comes from `track.coN` ([`lm24_data::colour_map`]: `track_light`, `scene_light`,
//! `sun_vector`). Tests with the real files; skipped without the installation.

use std::path::PathBuf;

use lm24_data::colour::TrackColour;
use lm24_data::colour_map::{
    seconds_day_hour, scene_light, track_light, sun_vector, SKY_ENVIRONMENT,
    SLOT_ENVIRONMENT, SLOT_SUN,
};

fn folder() -> Option<PathBuf> {
    // The same path as the other real-file tests (`LM24_GAME_DIR` or the usual installation).
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let dir = root.join("Data").join("Colour");
    dir.is_dir().then_some(dir)
}

fn open(dir: &PathBuf, index: u32) -> TrackColour {
    let path = dir.join(format!("track.co{index}"));
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    TrackColour::from_bytes(index, &bytes).expect("352 bytes")
}

#[test]
fn sky_environment_and_equal_in_34_and_sun_changes_with_weather() {
    let Some(dir) = folder() else {
        eprintln!("[skip] no Data\\Colour");
        return;
    };
    let mut n = 0usize;
    for index in 0..=33u32 {
        let tc = open(&dir, index);
        let Some(t) = track_light(&tc) else {
            panic!("track.co{index}: the sun/ambient triplet does not fit in 0..255");
        };
        assert_eq!(
            [t.environment.r, t.environment.g, t.environment.b],
            SKY_ENVIRONMENT,
            "track.co{index}: the sky ambient (slot 19..21)"
        );
        n += 1;
    }
    assert_eq!(n, 34, "the 34 track.coN");

    let sun = |i: u32| {
        let t = track_light(&open(&dir, i)).unwrap();
        [t.sun.r, t.sun.g, t.sun.b]
    };
    assert_eq!(sun(1), [255, 255, 255], "co1 = sunny");
    assert_eq!(sun(13), [200, 200, 200], "co13 = light rain");
    assert_eq!(sun(11), [0, 0, 0], "co11 = foggy");
    assert_eq!(sun(20), [0, 0, 0], "co20 = night");
    assert_eq!(sun(5), [255, 175, 190], "co5 = sunrise");
}

#[test]
fn co1_light_in_day_two_tips_and_that_fun_0045efc0_le() {
    let Some(dir) = folder() else {
        eprintln!("[skip] no Data\\Colour");
        return;
    };
    let tc = open(&dir, 1);
    let day = scene_light(&tc, 1.0).unwrap();
    assert_eq!(day.red, [16320, 0, 16320]);
    assert_eq!(day.green, [16320, 0, 16320]);
    assert_eq!(day.blue, [16320, 0, 12800]);
    let night = scene_light(&tc, 0.0).unwrap();
    assert_eq!(night.red, [4032, 0, 0]);
    assert_eq!(night.blue, [4032, 0, 0]);
}

#[test]
fn file_hour_and_slot_3_and_co1_sun_this_15_31() {
    let Some(dir) = folder() else {
        eprintln!("[skip] no Data\\Colour");
        return;
    };
    // `slot 3 = 165` no `track.co1` ⇒ `165 · 86400 / 255 = 55 905 s` = 15:31:45.
    assert_eq!(seconds_day_hour(&open(&dir, 1)), Some(55_905));
    assert_eq!(seconds_day_hour(&open(&dir, 0)), Some(50_823));
}

#[test]
fn co13_sun_carries_slot_5_angle() {
    let Some(dir) = folder() else {
        eprintln!("[skip] no Data\\Colour");
        return;
    };
    let t = track_light(&open(&dir, 13)).unwrap();
    assert_eq!(t.angle, 289, "slot 5 of co13 (not 0 as in co1)");
    let pin = sun_vector(50_400, 21_600, 79_200, t.angle);
    assert_eq!(pin, [0, 3000, 0], "at midday the angle does not matter");
    let plane = sun_vector(36_000, 21_600, 79_200, 0);
    let tilted = sun_vector(36_000, 21_600, 79_200, t.angle);
    assert_eq!(plane, [-2121, 2121, 0], "10:00 with the angle at 0");
    assert_ne!(tilted, plane, "the angle of the file changes the vector");
    assert!(tilted.iter().all(|v| v.abs() <= 3000));
}

#[test]
fn light_slots_are_from_map() {
    assert_eq!(SLOT_SUN, 7);
    assert_eq!(SLOT_ENVIRONMENT, 19);
    assert_eq!(SLOT_ENVIRONMENT, SLOT_SUN + 12);
}
