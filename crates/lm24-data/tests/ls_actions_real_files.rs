//! Invariants of `ls_actions` against every `.ls` of the installation (the 14 tracks + `lmcars.ls`)
//! and the material tables of the `.trk`. Only counts and invariants; without the installation the
//! tests pass with a note.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::ls::LevelScript;
use lm24_data::ls_actions::{
    self, MaterialShape, 
};
use lm24_data::trk::TrkFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_ls_files() -> Option<Vec<(String, PathBuf)>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if !name.starts_with("track") {
            continue;
        }
        let ls = dir.join(format!("{name}.ls"));
        if ls.is_file() {
            out.push((name, ls));
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

fn lmcars_ls() -> Option<PathBuf> {
    let p = game_root()?.join("Data/lmcars/lmcars.ls");
    p.is_file().then_some(p)
}

fn track_trk_files() -> Option<Vec<(String, PathBuf)>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if !name.starts_with("track") {
            continue;
        }
        let trk = dir.join(format!("{name}.trk"));
        if trk.is_file() {
            out.push((name, trk));
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

#[test]
fn every_command_in_every_ls_is_known() {
    let Some(tracks) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut files: Vec<(String, PathBuf)> = tracks.clone();
    if let Some(lm) = lmcars_ls() {
        files.push(("lmcars".to_string(), lm));
    }

    let mut all: BTreeSet<String> = BTreeSet::new();
    for (name, p) in &files {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let r = ls_actions::report(&ls);
        assert!(
            r.unknown.is_empty(),
            "{name}: unknown commands: {:?}",
            r.unknown
        );
        all.extend(r.counts.keys().cloned());
    }
    eprintln!(
        "NOTE: {} .ls files, {} distinct commands, all in the table.",
        files.len(),
        all.len()
    );
}

#[test]
fn the_missing_newline_glues_a_camera_onto_a_pointsound() {
    let Some(tracks) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };

    let mut with_default = 0usize;
    for (name, p) in &tracks {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert_eq!(
            ls_actions::glued_lines(&ls),
            match name.as_str() {
                "track07" | "track09" | "track13" | "track19" => 0,
                _ => 1,
            },
            "{name}: glued lines"
        );
        for c in &ls.commands {
            let stuck: Vec<(usize, &str)> = c
                .args
                .iter()
                .enumerate()
                .filter(|(_, a)| ls_actions::stuck_token(a))
                .map(|(i, a)| (i, a.as_str()))
                .collect();
            for (i, tok) in stuck {
                assert_eq!(c.keyword, "POINTSOUND", "{name} L{}: {}", c.line, c.keyword);
                assert_eq!(i, 3, "{name} L{}: the glued token is not the 4th", c.line);
                assert!(
                    tok.ends_with("CAMERAFIXED") || tok.ends_with("CAMERAFOLLOW"),
                    "{name} L{}: unexpected glued token", c.line
                );
                with_default += 1;
            }
        }
    }
    assert_eq!(with_default, 10, "expected the defect in 10 of the 14 tracks");
    eprintln!("NOTE: separator defect measured in {with_default} of the 14 tracks.");
}

#[test]
fn every_setmaterial_uses_a_known_type_and_one_of_the_three_shapes() {
    let Some(tracks) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };

    let mut by_shape = std::collections::BTreeMap::new();
    let mut kinds = BTreeSet::new();
    let mut total = 0usize;
    for (name, p) in &tracks {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let r = ls_actions::report(&ls);
        assert_eq!(r.materials.len(), 9, "{name}: expected 9 SETMATERIAL");
        for m in &r.materials {
            assert!(
                m.kind.is_some(),
                "{name}: material without a known type: {}",
                m.name
            );
            assert!(
                m.shape.is_some(),
                "{name}: {} has {} fields (not 16, 19 or 30)",
                m.name,
                m.numeric_fields
            );
            let key = match m.shape.unwrap() {
                MaterialShape::WithoutSkidWithoutClouds => "16 (no Skid, no clouds)",
                MaterialShape::WithSkidWithoutClouds => "19 (with Skid, no clouds)",
                MaterialShape::WithSkidWithClouds => "30 (with Skid, with clouds)",
            };
            *by_shape.entry(key).or_insert(0usize) += 1;
            kinds.insert(m.kind.unwrap());
            total += 1;
        }
    }
    assert_eq!(total, 126, "expected 126 materials in the 14 tracks");
    eprintln!("NOTE: 126 materials; shapes {by_shape:?}; types used {kinds:?}");
}

#[test]
fn the_trk_material_type_byte_is_valid_index_into_the_setmaterial_table() {
    let Some(trks) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };

    let mut used_kinds: BTreeSet<u8> = BTreeSet::new();
    let mut records = 0usize;
    for (name, p) in &trks {
        let trk = TrkFile::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        let mats = trk.materials();
        assert!(!mats.is_empty(), "{name}: no material records");
        for m in &mats {
            let kind = m.raw[3];
            assert!(
                kind <= 11,
                "{name}: material type {kind} outside 0..=11"
            );
            used_kinds.insert(kind);
            records += 1;
        }
    }
    assert!(records > 1000, "too few material records: {records}");
    eprintln!(
        "NOTE: {records} material records; types used {used_kinds:?} (the type without a name is 3)"
    );
}

#[test]
fn lmcars_ls_uses_car_for_the_cars_and_loadmover_for_scenery() {
    let Some(p) = lmcars_ls() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let ls = LevelScript::open(&p).expect("lmcars.ls should open");
    let r = ls_actions::report(&ls);
    let n = |k: &str| r.counts.get(k).copied().unwrap_or(0);

    assert_eq!(n("CAR"), 48);
    assert_eq!(n("CG1"), 48);
    assert_eq!(n("CG2"), 48);
    assert_eq!(n("CAMPOS"), 48);
    assert_eq!(n("CAMPOS2"), 48);
    assert_eq!(n("CAMPOS3"), 48);
    assert_eq!(n("SAMPLESET"), 48);
    assert_eq!(n("SHORTINTRO"), 48);
    assert_eq!(n("LONGINTRO"), 48);
    assert_eq!(n("LEMANSINTRO"), 48);
    assert_eq!(n("MAXSPEED"), 48);
    assert_eq!(n("AISPEED"), 672);
    assert_eq!(n("QUALIFY"), 672);
    assert_eq!(n("LOADMOVER"), 2, "the LOADMOVER of lmcars.ls are scenery");

    assert!(r.widths["CAR"].iter().all(|v| *v >= 1));
}

#[test]
fn every_loadmover_has_eight_numbers_after_the_name() {
    let Some(tracks) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut files: Vec<(String, PathBuf)> = tracks;
    if let Some(lm) = lmcars_ls() {
        files.push(("lmcars".to_string(), lm));
    }

    let mut total = 0usize;
    let mut names: Vec<String> = Vec::new();
    for (name, p) in &files {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        for c in ls.with("LOADMOVER") {
            assert_eq!(
                c.args.len(),
                9,
                "{name} L{}: LOADMOVER with {} tokens (expected name + 8 numbers)",
                c.line,
                c.args.len()
            );
            names.push(c.arg(0).unwrap_or("").to_string());
            total += 1;
        }
    }
    assert!(total >= 3, "expected at least 3 LOADMOVER, found {total}");
    eprintln!("NOTE: {total} LOADMOVER, distinct names {names:?}");
}

#[test]
fn car_scoped_commands_only_appear_in_the_car_script() {
    let Some(tracks) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (name, p) in &tracks {
        let ls = LevelScript::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        for c in &ls.commands {
            if ls_actions::scope(&c.keyword) == Some(ls_actions::Scope::Car) {
                panic!("{name} L{}: {} has car scope", c.line, c.keyword);
            }
        }
    }
    eprintln!("NOTE: {} tracks without car-scope commands.", tracks.len());
}
