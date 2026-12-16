//! Tests of the `.car` fields (`lm24_data::car_fields`) against the real files:
//!
//! 1. each field, in the unit the table gives it, is plausible in all 68 `.car`;
//! 2. field `12` of `LMCAR02` gives the `+0x20dc = 2964` measured in the running game;
//! 3. the engine speeds (base, peak, top) are consistent in the 48 `.car` with 27 fields.

use std::path::PathBuf;

use lm24_data::car_fields::{
    oil_scale, inertia, power, rpm, derived_534, 
};
use lm24_data::car_settings::{CarSettings, MAX, MIN};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn car_files() -> Option<Vec<(String, CarSettings)>> {
    let root = game_root()?;
    let dir = root.join("Data/lmcars/Settings");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        let name = p.file_name()?.to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().ends_with(".car") {
            continue;
        }
        let Ok(car) = CarSettings::open(&p) else {
            continue;
        };
        out.push((name, car));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (!out.is_empty()).then_some(out)
}

fn field_gama(index: usize, raw: i32) -> Option<(&'static str, i32, i32, i32)> {
    Some(match index {
        0 => ("position", raw, 2, 6),
        1 | 2 => ("Q12", raw >> 12, 10, 30),
        3 => ("Q12 (signed)", (-raw) >> 12, -25, 15),
        4 | 5 => ("Q12", raw >> 12, 7, 14),
        6 => ("position", raw, 0, 2),
        7 => ("raw", raw, 1000, 1200),
        8 => ("raw", raw, 5, 1024),
        9 => ("raw", raw, 0, 4095),
        10 => ("index", raw, 0, 3),
        11 => ("raw>>6", inertia(raw), 960, 4608),
        12 => ("effective power", power(raw), 0, 25_000),
        13 => ("Q12", raw >> 12, 1, 30),
        14 => ("Q12", raw >> 12, 0, 1024),
        15..=20 => ("raw (×field21)", raw, 1024, 24_576),
        21 => ("Q12", raw >> 12, 1, 12),
        22 | 23 => ("rpm", rpm(raw), 5000, 10_000),
        24 => ("rpm", rpm(raw), 3000, 9000),
        25 => ("position", raw, 0, 6),
        26 => ("Q12", raw >> 12, 0, 2),
        _ => return None,
    })
}

#[test]
fn each_field_has_unit_that_table_says() {
    let Some(files) = car_files() else {
        eprintln!("NOTE: installation not found; field test skipped.");
        return;
    };
    assert!(files.len() >= 68, "expected 68 .car: {}", files.len());

    let mut violations: Vec<String> = Vec::new();
    let mut outside_limits = 0usize;
    for (name, car) in &files {
        for i in 0..car.len() {
            let raw = car.field(i).unwrap();
            if raw < MIN[i] || raw > MAX[i] {
                outside_limits += 1;
                continue;
            }
            let Some((unit, v, lo, hi)) = field_gama(i, raw) else {
                continue;
            };
            if v < lo || v > hi {
                violations.push(format!(
                    "{name}: field_{i:02} = {raw} → {v} ({unit}) outside [{lo}, {hi}]"
                ));
            }
        }
    }
    for v in &violations {
        eprintln!("  - {v}");
    }
    assert!(
        violations.is_empty(),
        "{} field(s) outside the unit of the table",
        violations.len()
    );
    assert_eq!(
        outside_limits, 2,
        "the same 2 fields outside the limits that `car_settings` measures (LMCAR90)"
    );
    eprintln!(
        "NOTE: {} .car; all units plausible ({outside_limits} fields outside the limits, skipped).",
        files.len()
    );
}

#[test]
fn lmcar02_closes_with_that_traction_proved() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: installation not found; LMCAR02 test skipped.");
        return;
    };
    let p = root.join("Data/lmcars/Settings/LMCAR02.car");
    let Ok(car) = CarSettings::open(&p) else {
        eprintln!("NOTE: {} does not exist; test skipped.", p.display());
        return;
    };
    let fields: [i32; 27] = car.sanitized();

    assert_eq!(power(fields[12]), 2964, "the +0x20dc measured at run time");
    assert_eq!(rpm(fields[22]), 8600, "+0x20e0 (top of the red zone)");
    assert_eq!(rpm(fields[23]), 7600, "+0x20e8 (bottom of the red zone)");
    assert_eq!(rpm(fields[24]), 7800, "+0x20e4 (peak)");
    assert_eq!(derived_534(fields[3], fields[6], fields[7]), 233, "car+0x534");
    assert_eq!(oil_scale(fields[25]), 0x1000 + 2 * 0x600, "+0x2098");

}

#[test]
fn peak_and_base_stay_red_zone_top_below() {
    let Some(files) = car_files() else {
        eprintln!("NOTE: installation not found; rpm test skipped.");
        return;
    };
    let mut big = 0usize;
    for (name, car) in &files {
        if car.len() != 27 {
            continue;
        }
        big += 1;
        let c: [i32; 27] = car.sanitized();
        let top = rpm(c[22]);
        let base = rpm(c[23]);
        let peak = rpm(c[24]);
        assert!(
            peak < top,
            "{name}: peak {peak} must be below the top {top}"
        );
        assert!(
            base < top,
            "{name}: base {base} must be below the top {top}"
        );
        assert_ne!(base, peak, "{name}: base and peak are equal ({base})");
    }
    assert_eq!(big, 48, "the .car with 27 fields");
}

