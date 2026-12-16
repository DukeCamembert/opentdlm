//! The sample table (`.trk`) and `SAMPLESET` (`lmcars.ls`) in the real files. Without the
//! installation the tests pass with a note.

use std::path::PathBuf;

use lm24_data::engine_audio::{sets_per_model, set_ids, SampleTable};
use lm24_data::ls::LevelScript;
use lm24_data::sam::SampleBank;

fn data() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let d = root.join("Data");
    d.is_dir().then_some(d)
}

/// The table is at the end of each `.trk` with `S = 56`, the same in the 14 tracks, and each `+0`
/// points to a `RIFF` in `LeMans.sam`.
#[test]
fn sample_table_and_equal_in_tracks_and_points_to_sam() {
    let Some(d) = data() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut first: Option<SampleTable> = None;
    let mut n = 0;
    for e in std::fs::read_dir(&d).unwrap().flatten() {
        let p = e.path();
        let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
        if !p.is_dir() || !name.to_ascii_lowercase().starts_with("track") {
            continue;
        }
        let trk = p.join(format!("{name}.trk"));
        if !trk.is_file() {
            continue;
        }
        let t = SampleTable::open_trk(&trk).unwrap_or_else(|| panic!("{name}: no table"));
        assert_eq!(t.records.len(), 56, "{name}: S");
        match &first {
            None => first = Some(t),
            Some(p0) => assert_eq!(&t, p0, "{name}: the table should be the same in all tracks"),
        }
        n += 1;
    }
    assert!(n >= 1);
    let t = first.unwrap();
    let sam = d.join("LeMans.sam");
    if !sam.is_file() {
        eprintln!("NOTE: LeMans.sam not found; link to the bank not checked.");
        return;
    }
    let bank = SampleBank::open(&sam).unwrap();
    for (id, r) in t.records.iter().enumerate() {
        let w = bank.waves().iter().find(|w| w.offset == r.offset as usize);
        assert!(w.is_some(), "id {id}: offset {} without RIFF in the .sam", r.offset);
    }
    for c in 0..=8u8 {
        for id in set_ids(c) {
            assert!(t.record(id).is_some(), "set {c}: id {id}");
        }
    }
    for id in 0..27 {
        let r = t.record(id).unwrap();
        eprintln!(
            "NOTE: id {id}: offset {} gain {} slope {} base {}",
            r.offset, r.gain, r.slope, r.base
        );
    }
    eprintln!("NOTE: {n} tracks with the same table of 56.");
}

#[test]
fn lmcars_ls_sampleset_matches_with_ghidra() {
    let Some(d) = data() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let ls = LevelScript::open(d.join("lmcars").join("lmcars.ls")).expect("lmcars.ls");
    let m = sets_per_model(&ls);
    let cases = [
        ("LMCAR01", 0u8),
        ("LMCAR02", 0),
        ("LMCAR13", 0),
        ("LMCAR03", 1),
        ("LMCAR09", 1),
        ("LMCAR16", 1),
        ("LMCAR17", 1),
        ("LMCAR10", 2),
        ("LMCAR11", 2),
        ("LMCAR12", 2),
        ("LMCAR18", 2),
        ("LMCAR19", 2),
        ("LMCAR31", 3),
        ("LMCAR32", 4),
        ("LMCAR61", 6),
        ("LMCAR63", 6),
        ("LMCAR62", 7),
        ("LMCAR64", 8),
    ];
    for (model, expected) in cases {
        assert_eq!(m.get(model), Some(&expected), "{model}");
    }
    assert!(m.values().all(|v| *v <= 8), "values 0..8");
    eprintln!("NOTE: {} models with SAMPLESET: {m:?}", m.len());
}
