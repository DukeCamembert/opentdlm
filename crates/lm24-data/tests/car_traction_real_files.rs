//! Tests of the player's traction (`lm24_data::car_traction`) against the real files.
//!
//! The chain `throttle → force` is pure arithmetic (`0x43c461`–`0x43c48e`). Its inputs, the power
//! `+0x20dc` and the peak engine speed `+0x20e4`, come from fields `12` and `24` of the `.car`
//! (`FUN_00486360`).

use std::path::PathBuf;

use lm24_data::car_settings::CarSettings;
use lm24_data::car_traction::{
    drive_force, torque_curve, TORQUE_FULL,
};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn car_27_files() -> Option<Vec<(String, CarSettings)>> {
    let root = game_root()?;
    let dir = root.join("Data/lmcars/Settings");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        let name = p.file_name()?.to_string_lossy().into_owned();
        if !name.to_ascii_uppercase().starts_with("LMCAR") {
            continue;
        }
        if !name.to_ascii_lowercase().ends_with(".car") {
            continue;
        }
        let Ok(car) = CarSettings::open(&p) else {
            continue;
        };
        if car.len() == 27 {
            out.push((name, car));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (!out.is_empty()).then_some(out)
}

fn power_of(fields: &[i32; 27]) -> i32 {
    (((fields[12] >> 12) * 0x2ea) / 1000) * 0x26000 >> 12
}

fn rpm_peak_of(fields: &[i32; 27]) -> i32 {
    fields[24] >> 12
}

fn lmcar02() -> Option<CarSettings> {
    let root = game_root()?;
    let p = root.join("Data/lmcars/Settings/LMCAR02.car");
    CarSettings::open(&p).ok()
}

#[test]
fn lmcar02_power_matches_with_measure_in_execution() {
    let Some(car) = lmcar02() else {
        eprintln!("note: no installation; traction test skipped");
        return;
    };
    let fields: [i32; 27] = car.sanitized();
    assert_eq!(fields[12], 430_080, "field 12 of LMCAR02");
    assert_eq!(power_of(&fields), 2964, "o +0x20dc do LMCAR02");
    assert_eq!(rpm_peak_of(&fields), 7800, "o +0x20e4 do LMCAR02");
    let full = drive_force(0x0100_0000, power_of(&fields), TORQUE_FULL, 0xfff);
    assert_eq!(full, 2870, "full-throttle force of LMCAR02");
}

#[test]
fn all_real_cars_has_monotonic_chain_in_pedal() {
    let Some(cars) = car_27_files() else {
        eprintln!("note: no installation; traction test skipped");
        return;
    };
    assert!(
        cars.len() >= 48,
        "expected the 48 `.car` of 27 fields: {}",
        cars.len()
    );
    let mut with_force = 0usize;
    for (name, car) in &cars {
        let fields: [i32; 27] = car.sanitized();
        let power = power_of(&fields);
        let peak = rpm_peak_of(&fields);
        assert!(power >= 0, "{name}: negative power ({power})");
        assert!(peak > 0, "{name}: peak speed {peak}");
        for &rpm in &[0, peak / 4, peak, peak * 2, peak * 4] {
            assert_eq!(
                drive_force(0x0100_0000, power, torque_curve(rpm, peak), 0),
                0,
                "{name}: with the pedal at 0 the force must be 0 (speed {rpm})"
            );
        }
        assert_eq!(
            torque_curve(peak, peak),
            TORQUE_FULL,
            "{name}: at the peak (speed {peak}) the torque is 0x1000"
        );
        let f = |pedal| drive_force(0x0100_0000, power, TORQUE_FULL, pedal);
        if power > 0 {
            with_force += 1;
            assert!(
                f(0x400) > f(0x200),
                "{name}: 0x400 must give more than 0x200"
            );
            assert!(f(0xfff) > f(0x400), "{name}: full throttle gives even more");
        } else {
            assert_eq!(f(0xfff), 0, "{name}: power 0 ⇒ force 0");
        }
    }
    assert!(with_force >= 48, "cars with power > 0: {with_force}");
}

