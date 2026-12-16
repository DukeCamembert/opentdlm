//! Tests of `.ls` against the real files. Without the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::ls::LevelScript;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

/// Every `Data\trackNN\trackNN.ls` of the installation.
fn track_ls_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    let data = root.join("Data");
    for e in std::fs::read_dir(&data).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("track") {
            continue;
        }
        let ls = dir.join(format!("{name}.ls"));
        if ls.is_file() {
            out.push(ls);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

#[test]
fn every_track_ls_parses() {
    let Some(files) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(!ls.commands.is_empty(), "{}: no commands", p.display());
        assert!(
            ls.includes().iter().any(|s| s == "lmcars\\lmcars.ls"),
            "{}: does not include lmcars\\lmcars.ls",
            p.display()
        );
    }
    eprintln!(
        "NOTE: {} track .ls files parsed.",
        files.len()
    );
}

#[test]
fn track02_ls_has_expected_commands() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/track02/track02.ls");
    if !path.is_file() {
        eprintln!("NOTE: track02.ls not found; test skipped.");
        return;
    }
    let ls = LevelScript::open(&path).expect("track02.ls should open");
    let counts = ls.keyword_counts();
    assert_eq!(counts.get("SETMATERIAL"), Some(&9));
    assert_eq!(counts.get("CAMERAFOLLOW"), Some(&22));
    let first_material = ls.with("SETMATERIAL").next().expect("SETMATERIAL");
    assert_eq!(first_material.arg(0), Some("TARMAC"));
}

#[test]
fn elasticity_q12_equal_to_game_parser_in_ls_installed() {
    use lm24_data::car_contacts::{elasticity_q12, elasticity_q12_text};
    let Some(files) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut n = 0;
    for p in &files {
        let ls = LevelScript::open(p).expect("abrir .ls");
        let es = ls.elasticities();
        for (c, e) in ls.with("SETMATERIAL").zip(es) {
            let text = c.arg(5).expect("field E");
            assert_eq!(
                elasticity_q12(e),
                elasticity_q12_text(text),
                "{}: E = {text}",
                p.display()
            );
            n += 1;
        }
    }
    eprintln!("NOTE: {n} elasticities checked.");
}

#[test]
fn lmcars_ls_has_cars_and_ai() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/lmcars/lmcars.ls");
    if !path.is_file() {
        eprintln!("NOTE: lmcars.ls not found; test skipped.");
        return;
    }
    let ls = LevelScript::open(&path).expect("lmcars.ls should open");
    let counts = ls.keyword_counts();
    assert_eq!(counts.get("CAR"), Some(&48));
    assert_eq!(counts.get("AISPEED"), Some(&672));
}

#[test]
fn track02_materials_fires_sprays_are_typed() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/track02/track02.ls");
    if !path.is_file() {
        eprintln!("NOTE: track02.ls not found; test skipped.");
        return;
    }
    let ls = LevelScript::open(&path).expect("track02.ls should open");

    let materials = ls.materials().expect("SETMATERIAL should be typed");
    assert_eq!(materials.len(), 9);
    let tarmac = &materials[0];
    assert_eq!(tarmac.name, "TARMAC");
    assert!((tarmac.wheel_friction - 0.90).abs() < 1e-6);
    assert_eq!(tarmac.skid.on, 1);

    assert_eq!(ls.fires().unwrap().len(), 1);
    assert_eq!(ls.sprays().unwrap().len(), 1);
}

#[test]
fn every_setmaterial_has_the_16_leading_fields() {
    let Some(files) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for p in &files {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let materials = ls
            .materials()
            .unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        total += materials.len();
    }
    assert!(total > 0);
    eprintln!("NOTE: {total} typed materials in {} tracks.", files.len());
}
