//! Tests of collisions, laps and finish line (`lm24_data::car_race`) against the real files.
//!
//! The gates are neither in the `.trk` nor in the `.exe`: they come from the level script, command
//! `CHECKPOINT <node>`, and `RunLevelScript` (`0x48c362`) just appends them to the table.

use std::path::PathBuf;

use lm24_data::car_race::{car_cross_gate, track_progress, Gates, ProgressCar, ProgressConfig};
use lm24_data::car_sim::CarState;
use lm24_data::ls::LevelScript;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_scripts() -> Option<Vec<(String, LevelScript)>> {
    let root = game_root()?;
    let dir = root.join("Data");
    let mut out = Vec::new();
    for e in std::fs::read_dir(&dir).ok()?.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let name = p.file_name()?.to_string_lossy().into_owned();
        if !name.to_ascii_lowercase().starts_with("track") {
            continue;
        }
        let file = p.join(format!("{name}.ls"));
        if !file.is_file() {
            continue;
        }
        let Ok(ls) = LevelScript::open(&file) else {
            continue;
        };
        out.push((name, ls));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    (!out.is_empty()).then_some(out)
}

#[test]
fn gates_of_all_tracks_are_ls_checkpoint() {
    let Some(tracks) = track_scripts() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };

    for (name, ls) in &tracks {
        let gates = Gates::from_level_script(ls);
        assert_eq!(gates.nodes[0], 0, "{name}: gate 0 is node 0");
        assert!(
            gates.nodes[1] > 0 && gates.nodes[1] < gates.nodes[2],
            "{name}: {:?}",
            gates.nodes
        );
        assert!(
            gates.nodes[2] < gates.nodes[3],
            "{name}: {:?}",
            gates.nodes
        );
        assert!(
            (1..=0x40).contains(&gates.nodes[4]),
            "{name}: the finish {:?} is a node right after 0",
            gates.nodes[4]
        );
    }

    let t02 = tracks.iter().find(|(n, _)| n == "track02").expect("track02");
    assert_eq!(
        Gates::from_level_script(&t02.1).nodes,
        vec![0, 86, 221, 328, 8]
    );
}

#[test]
fn with_track02_gates_give_lap_count_one_lap() {
    let Some(tracks) = track_scripts() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some((_, ls)) = tracks.iter().find(|(n, _)| n == "track02") else {
        eprintln!("NOTE: track02.ls not found; test skipped.");
        return;
    };
    let gates = Gates::from_level_script(ls);
    let node_count = 2000;

    let cfg = ProgressConfig {
        race_laps: 10,
        ..Default::default()
    };
    let mut car = ProgressCar::new(CarState::at_rest());
    car.sim.node = 0;
    car.sim.lap = 1;

    let mut dirs: Vec<(usize, i32)> = Vec::new();
    for node in [85, 90, 220, 225, 325, 330, 5, 12, 1995, 1999, 0] {
        let r = track_progress(&mut car, &gates, node_count, node, true, &cfg);
        dirs.extend(r.crossings);
    }
    assert_eq!(
        dirs,
        vec![(1, 1), (2, 1), (3, 1), (4, 1), (0, 1)],
        "the 5 gates of track02, forwards"
    );
    assert_eq!(car.sim.lap, 2, "one lap");

    let mut dirs: Vec<(usize, i32)> = Vec::new();
    car.sim.node = 0;
    for node in [1999, 1995, 12, 5, 330, 325, 225, 220, 90, 85, 0] {
        let r = track_progress(&mut car, &gates, node_count, node, true, &cfg);
        dirs.extend(r.crossings);
    }
    assert_eq!(
        dirs,
        vec![(0, -1), (4, -1), (3, -1), (2, -1), (1, -1)],
        "the same gates, backwards"
    );
    assert_eq!(car.sim.lap, 1, "the lap was taken back");
}

#[test]
fn gate_window_and_same_in_any_track() {
    assert_eq!(car_cross_gate(333, 327, 328, 2000, false, false), 1, "front");
    assert_eq!(car_cross_gate(323, 333, 328, 2000, false, false), -1, "behind");
    assert_eq!(car_cross_gate(333, 328, 328, 2000, false, false), 0, "already there");
    assert_eq!(car_cross_gate(334, 333, 328, 2000, false, false), 0, "outside the window");
    assert_eq!(car_cross_gate(322, 323, 328, 2000, false, false), 0, "outside the window");
    assert_eq!(car_cross_gate(323, 322, 328, 2000, false, false), 0, "the previous one outside");
}
