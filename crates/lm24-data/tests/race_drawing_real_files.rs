//! Tests of `race_drawing` against the real `Data\Weather\june.ws`. They assert structure and
//! counts; without the installation they pass with a note.
//!
//! The ambient layer (the rain) only runs when the `R` column of `WCOND` is on (`DAT_00706268`),
//! and its density class grows with the density.

use std::path::PathBuf;

use lm24_data::race_drawing::{
    environment_layer_runs, intensity_class, spray_interval,
    RAIN_GRID_STEP_PER_DEFAULT,
};
use lm24_data::ws::WeatherScript;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn june_ws() -> Option<WeatherScript> {
    let root = game_root()?;
    let p = root.join("Data/Weather/june.ws");
    p.is_file().then(|| WeatherScript::open(&p).expect("june.ws should open"))
}

#[test]
fn environment_layer_follows_column_r_of_each_condition() {
    let Some(ws) = june_ws() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert!(!ws.conditions.is_empty(), "june.ws should have conditions");
    let mut with_rain = 0usize;
    for c in &ws.conditions {
        let on = environment_layer_runs(c.rain != 0);
        assert_eq!(
            on,
            c.rain != 0,
            "condition {} ({}): `R` = {} should give rain = {}",
            c.index,
            c.name.as_deref().unwrap_or("?"),
            c.rain,
            c.rain != 0
        );
        if on {
            with_rain += 1;
        }
    }
    eprintln!(
        "NOTE: {} conditions in june.ws, {with_rain} with rain on (`R` != 0).",
        ws.conditions.len()
    );
}

#[test]
fn intensity_class_never_goes_down_with_density() {
    let Some(ws) = june_ws() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut by_condition: Vec<(u32, u8, String)> = ws
        .conditions
        .iter()
        .map(|c| {
            (
                c.rain_density,
                intensity_class(c.rain_density),
                format!(
                    "{} (R={}, {} /4096)",
                    c.name.as_deref().unwrap_or("?"),
                    c.rain,
                    c.fog_distance
                ),
            )
        })
        .collect();
    for (d, class, name) in &by_condition {
        let expected = if *d <= 0xc8 {
            0
        } else if *d <= 0xfa {
            1
        } else if *d <= 0x258 {
            2
        } else {
            3
        };
        assert_eq!(*class, expected, "{name}: density {d}");
    }
    by_condition.sort_by_key(|(d, _, _)| *d);
    let mut last = 0u8;
    for (d, class, name) in &by_condition {
        assert!(
            *class >= last,
            "{name}: density {d} gave class {class} after {last}"
        );
        last = *class;
    }
    eprintln!("NOTE: densities/class (ascending): {by_condition:?}");
}

#[test]
fn density_per_engine_default_is_from_class_more_low() {
    assert_eq!(RAIN_GRID_STEP_PER_DEFAULT, 0x7d);
    assert_eq!(intensity_class(RAIN_GRID_STEP_PER_DEFAULT), 0);
    for f in 0..16 {
        assert!(spray_interval(0, f), "frame {f} should come out");
    }
    if let Some(ws) = june_ws() {
        for c in &ws.conditions {
            assert!(intensity_class(c.rain_density) <= 3);
        }
    } else {
        eprintln!("NOTE: installation not found; the part with the real conditions was skipped.");
    }
}
