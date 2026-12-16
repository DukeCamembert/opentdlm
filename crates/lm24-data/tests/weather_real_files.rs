//! Tests of the weather (`.ws` + `.coN` + `colours.txt`) against the real files. They assert
//! structure and invariants (counts, sizes, sums, square table, shared base); the measured numbers
//! are only printed. Without the installation they pass with a note.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::colour::{ColourNames, ColourSet, FILE_BYTES, WORDS_PER_FILE};
use lm24_data::ls::LevelScript;
use lm24_data::obfuscation;
use lm24_data::ws::WeatherScript;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn weather_ws() -> Option<PathBuf> {
    let p = game_root()?.join("Data").join("Weather").join("june.ws");
    p.is_file().then_some(p)
}

fn colour_dir() -> Option<PathBuf> {
    let p = game_root()?.join("Data").join("Colour");
    p.is_dir().then_some(p)
}

fn track_ls_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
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

fn obfuscated_text_files() -> Option<Vec<PathBuf>> {
    let mut out = track_ls_files()?;
    let lmcars = game_root()?.join("Data").join("lmcars").join("lmcars.ls");
    if lmcars.is_file() {
        out.push(lmcars);
    }
    if let Some(ws) = weather_ws() {
        out.push(ws);
    }
    Some(out)
}


#[test]
fn weather_script_declares_a_square_table() {
    let Some(path) = weather_ws() else {
        eprintln!("NOTE: june.ws not found; test skipped.");
        return;
    };
    let ws = WeatherScript::open(&path).expect("june.ws should open");
    let n = ws.declared_conditions;

    assert!(n > 0, "WCONDNUM should declare at least one condition");
    assert_eq!(
        ws.conditions.len(),
        n,
        "the number of WCOND lines should equal WCONDNUM"
    );
    assert_eq!(ws.transition.len(), n, "the table should have n rows");
    assert!(
        ws.transition.iter().all(|r| r.len() == n),
        "the table should be square (n × n)"
    );
    assert!(
        ws.warnings.is_empty(),
        "no warnings expected: {:?}",
        ws.warnings
    );

    eprintln!(
        "NOTE: {} conditions declared and table {n}×{n}.",
        ws.conditions.len()
    );
}

#[test]
fn weather_script_start_chances_are_percentages() {
    let Some(path) = weather_ws() else {
        eprintln!("NOTE: june.ws not found; test skipped.");
        return;
    };
    let ws = WeatherScript::open(&path).expect("june.ws should open");
    assert_eq!(
        ws.start_chance_sum(),
        100,
        "the start chances should add up to 100"
    );
}

#[test]
fn weather_script_transition_rows_are_percentages() {
    let Some(path) = weather_ws() else {
        eprintln!("NOTE: june.ws not found; test skipped.");
        return;
    };
    let ws = WeatherScript::open(&path).expect("june.ws should open");
    let bad = ws.rows_not_summing_to_100();
    eprintln!(
        "NOTE: row sums = {:?}; rows ≠ 100 = {:?}",
        ws.row_sums(),
        bad
    );
    assert!(
        bad.len() <= 1,
        "expected at most one row not adding up to 100: {bad:?}"
    );
}

#[test]
fn weather_script_columns_are_in_range() {
    let Some(path) = weather_ws() else {
        eprintln!("NOTE: june.ws not found; test skipped.");
        return;
    };
    let ws = WeatherScript::open(&path).expect("june.ws should open");
    for c in &ws.conditions {
        assert!(c.rain <= 1 && c.fog <= 1 && c.lightning <= 1);
        assert!(c.fog_distance > 0.0, "condition {}: FogDist", c.index);
        assert!(c.start_chance <= 100, "condition {}: StartChance", c.index);
    }
}

#[test]
fn obfuscated_text_files_have_a_plain_tail_byte() {
    let Some(files) = obfuscated_text_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for path in &files {
        let bytes = std::fs::read(path).expect("should read");
        let plain: Vec<usize> = (0..bytes.len())
            .filter(|&i| bytes[i] & 0x80 == 0)
            .collect();
        assert!(
            !plain.is_empty() && plain.len() <= 2,
            "{}: expected 1 or 2 bytes without bit 0x80, found {}",
            path.display(),
            plain.len()
        );
        assert!(
            bytes.last().map(|b| b & 0x80 == 0).unwrap_or(false),
            "{}: the last byte should be one of the non-obfuscated ones",
            path.display()
        );
    }
    eprintln!(
        "NOTE: {} obfuscated text files checked (the last byte is never obfuscated).",
        files.len()
    );
}

#[test]
fn only_one_track_script_includes_a_weather_script() {
    let Some(files) = track_ls_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let root = game_root().unwrap();
    let mut with_ws = Vec::new();
    for path in &files {
        let ls = LevelScript::open(path).expect("should open");
        for inc in ls.includes() {
            if inc.to_ascii_lowercase().ends_with(".ws") {
                with_ws.push((path.clone(), inc.clone()));
                let target = root.join("Data").join(inc.replace('\\', "/"));
                assert!(
                    target.is_file(),
                    "{}: includes {inc} but {} does not exist",
                    path.display(),
                    target.display()
                );
            }
        }
    }
    eprintln!(
        "NOTE: {} of {} track .ls include a .ws: {:?}",
        with_ws.len(),
        files.len(),
        with_ws
    );
    assert_eq!(with_ws.len(), 1, "expected exactly one .ls including a .ws");
}


#[test]
fn all_colour_files_have_the_same_size() {
    let Some(dir) = colour_dir() else {
        eprintln!("NOTE: Data\\Colour not found; test skipped.");
        return;
    };
    let set = ColourSet::load(&dir).expect("should read Data\\Colour");
    let indices = set.indices();

    assert_eq!(indices.len(), 34, "expected 34 track.coN files");
    assert_eq!(indices, (0..34).collect::<Vec<u32>>(), "contiguous indices 0..33");
    for c in &set.colours {
        assert_eq!(
            c.words.len(),
            WORDS_PER_FILE,
            "track.co{}: number of u32",
            c.index
        );
    }
    assert_eq!(FILE_BYTES, 352);
    eprintln!(
        "NOTE: {} files, all with {FILE_BYTES} bytes = {WORDS_PER_FILE} u32.",
        indices.len()
    );
}

#[test]
fn colour_files_share_a_common_base() {
    let Some(dir) = colour_dir() else {
        eprintln!("NOTE: Data\\Colour not found; test skipped.");
        return;
    };
    let set = ColourSet::load(&dir).expect("should read Data\\Colour");
    let first = set.colours.first().expect("there should be files");
    let first_one = first.word(0).unwrap();

    for c in &set.colours {
        assert_eq!(
            c.word(0).unwrap(),
            first_one,
            "track.co{}: the 1st u32 should be the same in all",
            c.index
        );
    }

    let mut max_diff = 0usize;
    let mut change: BTreeSet<usize> = BTreeSet::new();
    for a in &set.colours {
        for b in &set.colours {
            let mut d = 0usize;
            for slot in 0..WORDS_PER_FILE {
                if a.word(slot) != b.word(slot) {
                    d += 1;
                    change.insert(slot);
                }
            }
            max_diff = max_diff.max(d);
        }
    }
    eprintln!(
        "NOTE: 1st u32 = 0x{first_one:08x}; maximum number of different positions between two files = {max_diff}; positions that change in some file = {} ({:?})",
        change.len(),
        change
    );
    assert!(
        max_diff <= 32,
        "expected few differences between files, but the maximum was {max_diff}"
    );
    assert!(
        change.len() <= 24,
        "expected few varying positions, but there are {}",
        change.len()
    );
}

#[test]
fn colour_triples_are_8_bit_colours_and_change_with_weather() {
    let Some(dir) = colour_dir() else {
        eprintln!("NOTE: Data\\Colour not found; test skipped.");
        return;
    };
    let set = ColourSet::load(&dir).expect("should read Data\\Colour");
    let mut equal = 0usize;
    let mut different = 0usize;
    for c in &set.colours {
        assert!(
            !c.known_colours().is_empty(),
            "track.co{}: expected at least one colour triplet",
            c.index
        );
    }
    let base = set.colours.first().unwrap();
    for c in &set.colours {
        let same = base.known_colours() == c.known_colours();
        if same {
            equal += 1;
        } else {
            different += 1;
        }
    }
    eprintln!(
        "NOTE: triplet colours equal to co{}: {equal}; different: {different}",
        base.index
    );
    assert!(different > 0, "expected the colour to change with the weather");
}

#[test]
fn colour_names_cover_every_colour_file() {
    let Some(dir) = colour_dir() else {
        eprintln!("NOTE: Data\\Colour not found; test skipped.");
        return;
    };
    let names_path = dir.join("colours.txt");
    let bytes = std::fs::read(&names_path).expect("colours.txt should be readable");
    assert!(
        bytes.iter().all(|b| b & 0x80 == 0),
        "colours.txt should be plain text (not obfuscated)"
    );
    let text = String::from_utf8_lossy(&bytes);
    let names = ColourNames::parse(&text);
    assert!(!names.is_empty());

    let set = ColourSet::load(&dir).expect("should read Data\\Colour");
    for c in &set.colours {
        assert!(
            names.name(c.index).is_some(),
            "track.co{}: no name in colours.txt",
            c.index
        );
    }
    assert_eq!(names.max_index(), set.indices().last().copied());
    eprintln!(
        "NOTE: colours.txt = {} bytes, {} named indices (0..{}).",
        bytes.len(),
        names.len(),
        names.max_index().unwrap_or(0)
    );
}

#[test]
fn weather_script_obfuscation_round_trips() {
    let Some(path) = weather_ws() else {
        eprintln!("NOTE: june.ws not found; test skipped.");
        return;
    };
    let bytes = std::fs::read(&path).expect("should read");
    let decoded = obfuscation::toggle_high_bit(&bytes);
    let again = obfuscation::toggle_high_bit(&decoded);
    assert_eq!(again, bytes);
    let strangers = decoded
        .iter()
        .filter(|&&b| !(b.is_ascii_graphic() || b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'))
        .count();
    eprintln!("NOTE: bytes outside ASCII in the decoded text = {strangers}");
    assert!(strangers <= 2, "expected at most 2 strange bytes");
}
