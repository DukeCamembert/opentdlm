//! Tests of the records against the real files. Without the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::obfuscation;
use lm24_data::rec::{self, BLOCKS_PER_FILE, TRACK_FILE_SIZE};

/// The `Data\Records` folder of the installation, or `None`.
fn records_dir() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let dir = root.join("Data").join("Records");
    dir.is_dir().then_some(dir)
}

/// Order of the tracks in `hi.dat`, inferred by comparing it byte by byte with the `trackNN.rec`
/// files (14 tracks).
const HI_TRACK_ORDER: [u32; 14] = [2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 15, 16, 18, 19];

#[test]
fn every_track_rec_is_768_and_parses() {
    let Some(dir) = records_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut n = 0usize;
    for e in std::fs::read_dir(&dir).expect("Records should exist").flatten() {
        let p = e.path();
        if !p
            .extension()
            .and_then(|s| s.to_str())
            .map(|s| s.eq_ignore_ascii_case("rec"))
            .unwrap_or(false)
        {
            continue;
        }
        let meta = std::fs::metadata(&p).unwrap();
        assert_eq!(meta.len() as usize, TRACK_FILE_SIZE, "{}", p.display());
        let blocks = rec::open_track(&p).unwrap_or_else(|err| panic!("{}: {err}", p.display()));
        assert_eq!(blocks.len(), BLOCKS_PER_FILE, "{}", p.display());
        n += 1;
    }
    assert!(n > 0, "no .rec found in {}", dir.display());
    eprintln!("NOTE: {n} .rec files validated (768 bytes = 6 blocks).");
}

#[test]
fn format_time_example_from_docs() {
    assert_eq!(rec::format_time(2164), "1:12.13");
}

#[test]
fn hi_dat_matches_the_rec_files() {
    let Some(dir) = records_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let hi = std::fs::read(dir.join("hi.dat")).expect("hi.dat should exist");
    assert_eq!(hi.len(), 14 * TRACK_FILE_SIZE);

    let decoded = obfuscation::toggle_high_bit(&hi);
    let mut equal = 0usize;
    let mut moves: Vec<u32> = Vec::new();
    for (i, &track) in HI_TRACK_ORDER.iter().enumerate() {
        let path = dir.join(format!("track{track:02}.rec"));
        let expected = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{} is missing: {e}", path.display()));
        let current = &decoded[i * TRACK_FILE_SIZE..(i + 1) * TRACK_FILE_SIZE];
        if current == &expected[..] {
            equal += 1;
        } else {
            moves.push(track);
        }
    }
    assert!(
        equal > 0,
        "NONE of the 14 blocks of hi.dat matches its .rec — did the reader or the obfuscation change?"
    );

    let tracks = rec::open_hi_scores(dir.join("hi.dat")).expect("hi.dat should open");
    assert_eq!(tracks.len(), 14);
    assert_eq!(tracks[0].len(), BLOCKS_PER_FILE);
    eprintln!(
        "NOTE: hi.dat matches {equal} of 14 .rec files byte by byte; not matching (the game rewrote them when saving a record): {moves:?}"
    );
}
