//! The sound table `4b107c` read from the real `lemans.exe` and the `MATERIALSOUND` commands of the
//! `.ls` files. Without the installation the tests pass with a note.

use std::path::PathBuf;

use lm24_data::audio_effects::{material_sound, SoundsTable};
use lm24_data::engine_audio::SampleTable;
use lm24_data::ls::LevelScript;

fn root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.join("Data").is_dir().then_some(root)
}

/// Values measured in the running game (track07): the `+4/+8/+0xc` fields of the sample table at
/// the end of the `.trk`.
#[test]
fn sounds_table_matches_with_measured_in_ce() {
    let Some(root) = root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some(samples) = SampleTable::from_data_folder(&root.join("Data"), Some("track07"))
    else {
        eprintln!("NOTE: track07.trk without the table; test skipped.");
        return;
    };
    let t = SoundsTable::from_sample_table(&samples);
    let abc = |id| {
        let e = t.input(id).unwrap();
        (e.a, e.b, e.c)
    };
    assert_eq!(abc(0x1f), (0x36b0, 0x5622, 0x5622));
    assert_eq!(abc(0x20), (0x36b0, 0x5622, 0x5622));
    assert_eq!(abc(0x21), (0x2ee0, 0xac44, 0x5622));
    assert_eq!(abc(0x22), (0x36b0, 0x5622, 0x5622));
    assert_eq!(samples.record(0x1f).unwrap().size, 0x4488);
    assert_eq!(samples.record(0x20).unwrap().size, 0x196e);
    assert_eq!(samples.record(0x21).unwrap().size, 0xafee);
    assert_eq!(samples.record(0x22).unwrap().size, 0xf514);
}

#[test]
fn where_this_materialsound() {
    let Some(root) = root() else {
        return;
    };
    let data = root.join("Data");
    let ws = LevelScript::open(data.join("weather").join("june.ws"));
    if let Ok(ws) = ws {
        let mut kw: std::collections::BTreeMap<String, usize> = Default::default();
        for c in &ws.commands {
            *kw.entry(c.keyword.clone()).or_default() += 1;
        }
        eprintln!("NOTE: june.ws: {kw:?}");
    }
    if let Ok(ls) = LevelScript::open(data.join("track07").join("track07.ls")) {
        for c in ls.with("SETMATERIAL") {
            eprintln!("NOTE: SETMATERIAL {:?}", c.args);
        }
    }
    for sub in ["lmcars", "track07", "track02"] {
        let p = data.join(sub).join(format!("{sub}.ls"));
        let Ok(ls) = LevelScript::open(&p) else {
            continue;
        };
        let mut kw: std::collections::BTreeMap<String, usize> = Default::default();
        for c in &ls.commands {
            *kw.entry(c.keyword.clone()).or_default() += 1;
        }
        eprintln!("NOTE: {sub}: includes {:?}; commands {kw:?}", ls.includes());
    }
}

#[test]
fn track_materialsound_fits_in_table() {
    let Some(root) = root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let data = root.join("Data");
    let mut n = 0;
    for e in std::fs::read_dir(&data).unwrap().flatten() {
        let p = e.path();
        let name = p
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !p.is_dir() || !name.to_ascii_lowercase().starts_with("track") {
            continue;
        }
        let ls = p.join(format!("{name}.ls"));
        let Ok(ls) = LevelScript::open(&ls) else {
            continue;
        };
        let m = material_sound(&ls);
        eprintln!("NOTE: {name}: {m:?}");
        for id in m {
            assert!(
                (0..0x38).contains(&id),
                "{name}: sound id {id} outside the table"
            );
        }
        n += 1;
    }
    assert!(n >= 1 || std::fs::read_dir(&data).is_err());
}
