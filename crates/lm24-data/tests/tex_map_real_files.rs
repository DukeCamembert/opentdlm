//! Checks the texture table (`tex_map`) against the real `.tex`, from the files only:
//!
//! - the ids do not repeat and have a name;
//! - the table is only returned for the track it belongs to;
//! - every name in the table exists in `track02.tex`, which catches typos.
//!
//! Without the game the tests that need its files pass with a note.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::tex::TexFile;
use lm24_data::tex_map::{MAP_TRACK02, track_map, tex_rule_to_id};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

#[test]
fn engine_rule_is_zero_based() {
    let table = vec![Some(99), Some(137), Some(100)];
    assert_eq!(tex_rule_to_id(&table, 0), Some(0));
    assert_eq!(tex_rule_to_id(&table, 1), Some(38));
    assert_eq!(tex_rule_to_id(&table, 2), Some(1));
    assert_eq!(tex_rule_to_id(&table, -1), None, "negative id");
    assert_eq!(tex_rule_to_id(&table, 3), None, "outside the table");
    assert_eq!(tex_rule_to_id(&table, 9), None, "outside the table");
    assert_eq!(tex_rule_to_id(&[Some(98)], 0), None);
    assert_eq!(tex_rule_to_id(&[None, Some(99)], 0), None);
}

#[test]
fn id_0_material_record_and_mich2() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game not installed; test skipped");
        return;
    };
    let folder = root.join("Data").join("track02");
    let (Ok(trk), Ok(tex)) = (
        lm24_data::trk::TrkFile::open(folder.join("track02.trk")),
        TexFile::open(folder.join("track02.tex")),
    ) else {
        eprintln!("NOTE: could not read the track02 files; test skipped");
        return;
    };
    let b = trk.bytes();
    let count = u32::from_le_bytes([b[0x20], b[0x21], b[0x22], b[0x23]]) as usize;
    assert_eq!(count, 153, "material records of track02");
    let engine_id = |id: usize| -> Option<i32> {
        let o = 0x24 + id * 28;
        let v = u16::from_le_bytes([*b.get(o + 8)?, *b.get(o + 9)?]) as i32;
        Some(v)
    };
    assert_eq!(engine_id(0), Some(134));
    let record_tex = |id: usize| -> Option<usize> {
        let v = engine_id(id)?;
        (v >= 99).then_some((v - 99) as usize)
    };
    assert_eq!(record_tex(0), Some(35));
    assert_eq!(
        tex.textures[35].name(),
        "MICH2.CEL",
        "texture 35 is the Michelin board (what is seen on screen for id 0)"
    );

    let mut by_name: std::collections::BTreeMap<String, usize> = Default::default();
    for (i, t) in tex.textures.iter().enumerate() {
        let n = t.name();
        by_name.insert(n.split('.').next().unwrap_or(&n).to_string(), i);
        by_name.insert(n, i);
    }
    let (mut equal, mut differences, mut without_response) = (0usize, Vec::new(), Vec::new());
    for (id, name) in MAP_TRACK02 {
        let expected = name
            .parse::<usize>()
            .ok()
            .or_else(|| by_name.get(*name).copied());
        let Some(expected) = expected else { continue };
        match record_tex(*id as usize) {
            Some(t) if t == expected => equal += 1,
            Some(t) => differences.push(format!("{id}: engine={t} ({}) observed={expected}", tex.textures.get(t).map(|x| x.name()).unwrap_or_default())),
            None => without_response.push(*id),
        }
    }
    eprintln!(
        "NOTE: the ENGINE rule reproduces {equal} of {} observations · no answer: {without_response:?} · differences: {differences:?}",
        MAP_TRACK02.len()
    );
    assert!(equal >= 12, "reproduced only {equal} observations");
}

#[test]
fn record_second_texture_explains_differences() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game not installed; test skipped");
        return;
    };
    let folder = root.join("Data").join("track02");
    let (Ok(trk), Ok(tex)) = (
        lm24_data::trk::TrkFile::open(folder.join("track02.trk")),
        TexFile::open(folder.join("track02.tex")),
    ) else {
        eprintln!("NOTE: could not read the track02 files; test skipped");
        return;
    };
    let b = trk.bytes();
    let field = |id: usize, off: usize| -> i32 {
        let o = 0x24 + id * 28 + off;
        u16::from_le_bytes([b[o], b[o + 1]]) as i32
    };
    let name_of = |v: i32| -> String {
        if v < 99 {
            return format!("(id {v} < 99: global table)");
        }
        let i = (v - 99) as usize;
        tex.textures
            .get(i)
            .map(|t| t.name())
            .unwrap_or_else(|| format!("(outside the .tex: {i})"))
    };
    let mut by_name: std::collections::BTreeMap<String, usize> = Default::default();
    for (i, t) in tex.textures.iter().enumerate() {
        let n = t.name();
        by_name.insert(n.split('.').next().unwrap_or(&n).to_string(), i);
        by_name.insert(n, i);
    }
    let (mut only_base, mut with_second) = (0usize, 0usize);
    for (id, name) in MAP_TRACK02 {
        let Some(expected) = name
            .parse::<usize>()
            .ok()
            .or_else(|| by_name.get(*name).copied())
        else {
            continue;
        };
        let base = field(*id as usize, 8);
        let seg = field(*id as usize, 0x10);
        let tb = (base >= 99).then(|| (base - 99) as usize);
        if tb == Some(expected) {
            only_base += 1;
            continue;
        }
        let ts = (seg >= 99).then(|| (seg - 99) as usize);
        let match_second = ts == Some(expected);
        if match_second {
            with_second += 1;
        }
        eprintln!(
            "  id {id:>3} ({name}): base={base} [{}] · 2nd={seg} [{}] · observed={expected} {}",
            name_of(base),
            name_of(seg),
            if match_second { "← THE 2nd MATCHES" } else { "?" }
        );
    }
    eprintln!(
        "NOTE: {only_base} observations through `+8`, {with_second} through the **second texture** (`+0x10`)"
    );
}


#[test]
fn rule_resolves_all_14_track_ids() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game not installed; test skipped");
        return;
    };
    let data = root.join("Data");
    let mut tracks = 0usize;
    let mut without_response = 0usize;
    let mut outside_tex = 0usize;
    let mut total_ids = 0usize;
    for name in [
        "02", "03", "04", "05", "06", "07", "08", "09", "12", "13", "15", "16", "18", "19",
    ] {
        let folder = data.join(format!("track{name}"));
        let (Ok(trk), Ok(tex)) = (
            lm24_data::trk::TrkFile::open(folder.join(format!("track{name}.trk"))),
            TexFile::open(folder.join(format!("track{name}.tex"))),
        ) else {
            continue;
        };
        tracks += 1;
        let table = trk.ids_texture();
        let mut seen: std::collections::BTreeSet<i32> = Default::default();
        for m in trk.cell_meshes() {
            for f in &m.faces {
                seen.insert(f.extra[1]);
            }
        }
        for id in &seen {
            total_ids += 1;
            match tex_rule_to_id(&table, *id) {
                Some(t) if t < tex.textures.len() => {}
                Some(_) => outside_tex += 1,
                None => without_response += 1,
            }
        }
        eprintln!(
            "  track{name}: {} distinct ids · {} material records",
            seen.len(),
            table.len()
        );
    }
    assert!(tracks >= 14, "read {tracks} tracks (expected 14)");
    assert_eq!(without_response, 0, "ids without an answer in some track");
    assert_eq!(outside_tex, 0, "answers outside the track's `.tex`");
    eprintln!("NOTE: {total_ids} distinct ids in the {tracks} tracks — ALL with an answer inside the `.tex`");
}

#[test]
fn rule_plays_track02_observations() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game not installed; test skipped");
        return;
    };
    let folder = root.join("Data").join("track02");
    let (Ok(trk), Ok(tex)) = (
        lm24_data::trk::TrkFile::open(folder.join("track02.trk")),
        TexFile::open(folder.join("track02.tex")),
    ) else {
        eprintln!("NOTE: could not read the track02 files; test skipped");
        return;
    };
    let table = trk.ids_texture();
    assert_eq!(table.len(), 153, "the track02 table has 153 records");

    let mut by_name: std::collections::BTreeMap<String, usize> = Default::default();
    for (i, t) in tex.textures.iter().enumerate() {
        let n = t.name();
        by_name.insert(n.split('.').next().unwrap_or(&n).to_string(), i);
        by_name.insert(n, i);
    }

    let (mut equal, mut differences) = (0usize, Vec::new());
    for (id, name) in MAP_TRACK02 {
        let expected = name
            .parse::<usize>()
            .ok()
            .or_else(|| by_name.get(*name).copied());
        let Some(expected) = expected else { continue };
        match tex_rule_to_id(&table, *id) {
            Some(t) if t == expected => equal += 1,
            Some(t) => differences.push(format!("{id}: rule={t} observed={expected}")),
            None => differences.push(format!("{id}: rule without an answer")),
        }
    }
    eprintln!(
        "NOTE: the rule reproduces {equal} of {} observations; differences: {differences:?}",
        MAP_TRACK02.len()
    );
    assert!(
        equal >= 12,
        "the rule only reproduced {equal} observations (expected >= 12) — did something change?"
    );
}

#[test]
fn table_ids_not_if_repeat() {
    let mut seen = BTreeSet::new();
    for (id, name) in MAP_TRACK02 {
        assert!(seen.insert(*id), "id {id} appears twice in the table");
        assert!(!name.trim().is_empty(), "id {id} has no texture name");
    }
    eprintln!("NOTE: track02 table with {} pairs", MAP_TRACK02.len());
}

#[test]
fn table_is_only_from_track02() {
    assert_eq!(track_map("TRACK02").len(), MAP_TRACK02.len());
    assert_eq!(track_map("track02").len(), MAP_TRACK02.len());
    assert!(track_map("TRACK03").is_empty());
    assert!(track_map("TRACK07").is_empty());
}

#[test]
fn table_names_exist_in_track02_tex() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game not installed; test skipped");
        return;
    };
    let path = root.join("Data").join("track02").join("track02.tex");
    let tex = match TexFile::open(&path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("NOTE: could not read {}: {e} — test skipped", path.display());
            return;
        }
    };
    let complete: BTreeSet<String> = tex.textures.iter().map(|t| t.name()).collect();
    let without_extension: BTreeSet<String> = complete
        .iter()
        .map(|n| n.split('.').next().unwrap_or(n).to_string())
        .collect();

    let mut miss = Vec::new();
    for (id, name) in MAP_TRACK02 {
        let valid_index = name
            .parse::<usize>()
            .map(|i| i < tex.textures.len())
            .unwrap_or(false);
        if !valid_index && !complete.contains(*name) && !without_extension.contains(*name) {
            miss.push(format!("{id} -> {name}"));
        }
    }
    assert!(
        miss.is_empty(),
        "names of the table that do NOT exist in track02.tex (typo?): {miss:?}"
    );
    eprintln!(
        "NOTE: {} pairs of the table confirmed in track02.tex",
        MAP_TRACK02.len()
    );
}
