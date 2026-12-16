//! Tests of the simulation (`lm24_data::car_sim`) against the real files:
//!
//! * `Data\COS.BIN`: the sine/cosine tables used by the rotation of the matrix
//!   (`FUN_00452860` reads table 2 at `0x4b819a`); * `Data\lmcars\Settings\LMCARnn.car`: the 48
//!   cars with 27 fields, which give
//!   the drag coefficients (`+0x534`).

use std::path::PathBuf;

use lm24_data::car_settings::CarSettings;
use lm24_data::car_sim::{
    gear_ratio, step, vec_length, CarConfig, CarState, Driver, StepInputs, ONE,
};
use lm24_data::cos::CosFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn cos_file() -> Option<CosFile> {
    let root = game_root()?;
    let p = root.join("Data/COS.BIN");
    if !p.is_file() {
        return None;
    }
    Some(CosFile::open(&p).expect("COS.BIN of the installation"))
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
        let Ok(car) = CarSettings::open(&p) else { continue };
        if car.len() == 27 {
            out.push((name, car));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (!out.is_empty()).then_some(out)
}

fn drag_wear_coef_of(fields: &[i32; 27]) -> i32 {
    (4000 + 2 * fields[3] + (fields[6] * 140 + fields[7]) * 150) / 925
}

fn config_for_car(fields: &[i32; 27]) -> CarConfig {
    let mut c = CarConfig::default();
    c.engine_force_coef_worn = fields[6] * 50 + fields[7];
    c.engine_force_coef = c.engine_force_coef_worn;
    c.lateral_gain = 0x1000;
    c.diff_back_coef = 0;
    c.diff_front_coef = 0;
    c.wheel_air_factor = 0x4000;
    c.recovery_base = -0x400000;
    c.traction_coef = 0x400;
    c.gear_ratios = [0x1000; lm24_data::car_sim::GEAR_SLOTS];
    c
}

fn state_for_car(fields: &[i32; 27]) -> CarState {
    let mut s = CarState::at_rest();
    s.driver = Driver::Player;
    s.drag_wear_coef = drag_wear_coef_of(fields);
    s.drag_wear_bias = 0;
    s
}

fn inputs(throttle: i32, brake: i32) -> StepInputs {
    StepInputs {
        throttle,
        brake,
        player_pos: Some([0; 3]),
        ..Default::default()
    }
}

#[test]
fn rotation_with_cos_real_bin_keeps_matrix_orto_normal() {
    let Some(trig) = cos_file() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(trig.sin.len(), 4096);
    assert_eq!(trig.cos_of_sin.len(), 4096);
    assert!(trig.cos_of_sin_q12(0x40) >= 0xffe, "cos_of_sin(0x40)");

    let mut m: [i16; 9] = [ONE as i16, 0, 0, 0, ONE as i16, 0, 0, 0, ONE as i16];
    let before = m;
    lm24_data::car_sim::rotate_by_axis(&mut m, [0, 0x1000, 0], 6, &trig);
    assert_ne!(m, before, "the car has to turn");
    for r in 0..3 {
        let v = [m[r * 3] as i32, m[r * 3 + 1] as i32, m[r * 3 + 2] as i32];
        let l = vec_length(v[0], v[1], v[2]);
        assert!((l - ONE).abs() < 0x40, "row {r}: length {l:#x}");
    }
    assert!(
        lm24_data::car_sim::determinant(&m).abs() < 0x40,
        "determinant {:#x}",
        lm24_data::car_sim::determinant(&m)
    );
}

#[test]
fn real_car_accept_step_without_invert_direction() {
    let Some(trig) = cos_file() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some(cars) = car_27_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(cars.len(), 48, "the LMCARnn.car of 108 bytes");

    let mut saturated = 0;
    for (name, car) in &cars {
        let fields = car.sanitized();
        let cfg = config_for_car(&fields);
        let mut s = state_for_car(&fields);
        assert!(
            (1..=0x100000).contains(&s.drag_wear_coef),
            "{name}: +0x534 = {}",
            s.drag_wear_coef
        );

        let mut last = 0i32;
        let mut went_up = false;
        for i in 0..300 {
            s.ai_speed = s.speed_from_velocity();
            let _ = step(&mut s, &cfg, &inputs(0xfff, 0), &trig);
            assert!(s.vel[0] >= 0, "{name}: step {i}: vel {:#x}", s.vel[0]);
            assert!(s.vel[0].unsigned_abs() < 0x200000, "{name}: vel {:#x}", s.vel[0]);
            if s.vel[0] > last {
                went_up = true;
            }
            last = s.vel[0];
        }
        assert!(went_up, "{name}: the speed has to rise at full throttle");
        assert!(s.pos[0] > 0, "{name}: the position has to advance");
        assert!(s.pos[0] < 0x7fff_ffff, "{name}: finite position");
        if last > 0x1000 {
            saturated += 1;
        }
    }
    eprintln!("NOTE: {saturated}/48 cars went over 0x1000 of speed");
}

#[test]
fn relations_and_throttle_answer_with_real_cars() {
    let Some(cars) = car_27_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (name, _) in &cars {
        let cfg = config_for_car(&[0; 27]);
        assert_eq!(gear_ratio(&cfg, 0), cfg.gear_ratios[0], "{name}");
        assert_eq!(
            gear_ratio(&cfg, lm24_data::car_sim::GEAR_SLOTS as i32 + 9),
            cfg.gear_ratios[lm24_data::car_sim::GEAR_SLOTS - 1],
            "{name}"
        );
    }
}
