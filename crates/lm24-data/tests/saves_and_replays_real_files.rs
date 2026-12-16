//! Tests of records, saves and snapshots (`saves_and_replays.rs`) against the real files. Files
//! that do not exist are skipped with a note (`.lmp`/`.lma` and `.rac`, which this build of the
//! game never writes). Nothing here depends on values the game rewrites.

use std::path::PathBuf;

use lm24_data::saves_and_replays::{
    Snapshot, LMP_HEADER_SIZE, 
};
use lm24_data::{obfuscation, rec, sav};

/// The root of the installation, or `None` (`LM24_GAME_DIR` is accepted).
fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn records_dir() -> Option<PathBuf> {
    let dir = game_root()?.join("Data").join("Records");
    dir.is_dir().then_some(dir)
}

fn duke() -> Option<sav::SavFile> {
    let p = game_root()?.join("Data").join("Save").join("DUKE.sav");
    p.is_file()
        .then(|| sav::SavFile::open(&p).expect("DUKE.sav should open"))
}

#[test]
fn hi_dat_says_which_files_game_rewritten() {
    let Some(dir) = records_dir() else {
        eprintln!("NOTE: installation/Records not found; test skipped.");
        return;
    };
    let hi = std::fs::read(dir.join("hi.dat")).expect("hi.dat should exist");
    let decoded = obfuscation::toggle_high_bit(&hi);
    const ORDER: [u32; 14] = [2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 15, 16, 18, 19];

    let mut equal = 0usize;
    let mut rewrites: Vec<(u32, usize, bool)> = Vec::new();
    for (i, track) in ORDER.iter().enumerate() {
        let bytes = std::fs::read(dir.join(format!("track{track:02}.rec")))
            .unwrap_or_else(|e| panic!("track{track:02}.rec: {e}"));
        let blocks = rec::parse_track(&bytes).expect("should parse");
        for b in 0..rec::BLOCKS_PER_FILE {
            let off = i * rec::TRACK_FILE_SIZE + b * rec::BLOCK_SIZE;
            let factory = &decoded[off..off + rec::BLOCK_SIZE];
            let now = &bytes[b * rec::BLOCK_SIZE..(b + 1) * rec::BLOCK_SIZE];
            if factory == now {
                equal += 1;
            } else {
                let extra_off = off + 0x78;
                let ex = [
                    u32::from_le_bytes(decoded[extra_off..extra_off + 4].try_into().unwrap()),
                    u32::from_le_bytes(decoded[extra_off + 4..extra_off + 8].try_into().unwrap()),
                ];
                rewrites.push((*track, b, blocks[b].extra == ex));
            }
        }
    }
    eprintln!(
        "NOTE: hi.dat matches byte by byte in {equal} of 84 blocks; blocks rewritten by the game: {rewrites:?}"
    );
    assert!(
        equal > 0,
        "NO block of hi.dat matches the .rec files — did the reader or the obfuscation change?"
    );
}

#[test]
fn record_field_0x03_and_body_line_number() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let mut seen = 0usize;
    for r in 0..sav::REGION_COUNT {
        for record in sav.region(r).expect("valid region").records() {
            let not_empty = record
                .body_lines()
                .iter()
                .filter(|l| !l.trim().is_empty())
                .count() as u8;
            assert_eq!(
                record.line_count(),
                not_empty,
                "region {r}: +0x03={} but there are {not_empty} non-empty lines",
                record.line_count()
            );
            seen += 1;
        }
    }
    eprintln!("NOTE: {seen} e-mails with +0x03 equal to the number of non-empty lines.");
}

#[test]
fn game_save_continues_readable() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    eprintln!(
        "NOTE: header = {:?}; name = {:?}; player = {:?}; region = {}; stage = {}; e-mails per region = {:?}",
        sav.header_line(),
        sav.name(),
        sav.player_name(),
        sav.region_index(),
        sav.stage(),
        (0..sav::REGION_COUNT)
            .map(|r| sav.region(r).unwrap().record_count())
            .collect::<Vec<_>>(),
    );
    assert!(!sav.name().is_empty(), "the .sav must have a name");
    assert!(!sav.player_name().is_empty(), "the .sav must have a player");
}

#[test]
fn game_snapshot_if_exist_and_readable() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join("Data").join("Save"))
        .map(|d| {
            d.flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| {
                            let s = s.to_ascii_lowercase();
                            s == "lmp" || s == "lma"
                        })
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    if files.is_empty() {
        eprintln!(
            "NOTE: there is no `.lmp`/`.lma` in Data\\Save (expected: this build of the game does not load them); their reader is tested with synthetic data only."
        );
        return;
    }
    for p in &files {
        let snap = Snapshot::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(
            snap.header().raw().len() == LMP_HEADER_SIZE,
            "0x1B8 header"
        );
        eprintln!(
            "NOTE: {} = {} bytes; session {}; track {}; cars {}; indices {:?}; {} bytes left",
            p.file_name().unwrap().to_string_lossy(),
            std::fs::metadata(p).unwrap().len(),
            snap.header().session_type(),
            snap.header().track(),
            snap.header().car_count(),
            snap.car_indices(),
            snap.rest().len(),
        );
    }
}

