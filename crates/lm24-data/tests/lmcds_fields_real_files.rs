//! The fields of `Data\Frontend\lmcds.dat` (68,840 B), checked against the real file and the code
//! that reads them (`FUN_1001c7e0` of `frontend.dll`).
//!
//! - Section 1: the Championship calendar, 2 blocks of 244 B (one per season), read into
//!   `0x10209a20`: number of rounds, then per round the track, the start time and the weather.
//! - Section 2: 90 groups of team ids and integers.
//! - Section 3: the 18 stages of the Challenge: tracks (capacity 10) and teams (`+0xF4`).
//! - Section 4: 24 records of floats and integers.

use std::path::PathBuf;

use lm24_data::unknown_dats::{Lmcds, LMCDS_SECTION3_BLOCKS};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lmcds() -> Option<Lmcds> {
    let p = game_root()?.join("Data").join("Frontend").join("lmcds.dat");
    p.is_file()
        .then(|| Lmcds::open(&p).expect("lmcds.dat should open"))
}

#[test]
fn section_1_and_championship_calendar() {
    let Some(d) = lmcds() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    assert_eq!(d.blocks1.len(), 2, "2 seasons (Sprint and Endurance)");
    const SEASON0: [u32; 10] = [8, 3, 5, 16, 2, 13, 9, 15, 12, 19];
    const SEASON1: [u32; 10] = [2, 13, 9, 15, 12, 19, 18, 3, 5, 6];
    for (season, expected) in [SEASON0, SEASON1].iter().enumerate() {
        let block = &d.blocks1[season];
        assert_eq!(
            block.count(),
            10,
            "season {season}: +0x00 is the number of rounds (10)"
        );
        let rounds = block.records();
        assert_eq!(rounds.len(), 10);
        let tracks: Vec<u32> = rounds.iter().map(|r| r.dword(0).unwrap()).collect();
        assert_eq!(&tracks, expected, "season {season}: tracks");
        for (r, round) in rounds.iter().enumerate() {
            assert_eq!(
                round.dword(1).unwrap(),
                50_400,
                "season {season} round {r}: +0x04 should be 50400 s (14:00)"
            );
            let weather = round.raw[0x10];
            assert!(weather <= 3, "season {season} round {r}: weather {weather}");
        }
        eprintln!("NOTE: season {season}: tracks = {tracks:?}; time = 14:00; weather = 0");
    }
    for (season, block) in d.blocks1.iter().enumerate() {
        assert_eq!(
            &block.raw[1..4],
            &[0, 0, 0],
            "season {season}: +0x01..+0x03 in the file (the loader writes 16/13/15)"
        );
    }
}

#[test]
fn section_3_and_challenge_calendar_with_teams() {
    let Some(d) = lmcds() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    assert_eq!(d.blocks3.len(), LMCDS_SECTION3_BLOCKS);
    let mut total_tracks = 0usize;
    for (stage, block) in d.blocks3.iter().enumerate() {
        let n_tracks = block.count() as usize;
        assert!(
            (1..=10).contains(&n_tracks),
            "stage {stage}: +0x00 = {n_tracks} tracks (capacity 10)"
        );
        total_tracks += n_tracks;
        let records = block.records();
        assert_eq!(records.len(), n_tracks);
        for (i, p) in records.iter().enumerate() {
            let track = p.dword(0).unwrap();
            assert!(
                (2..=19).contains(&track),
                "stage {stage} track {i}: id {track} outside 2..=19"
            );
        }
        for i in n_tracks..10 {
            let off = 4 + i * 24;
            assert!(
                block.raw[off..off + 24].iter().all(|&b| b == 0),
                "stage {stage}: track {i} (beyond the {n_tracks}) should be zero"
            );
        }
        let tail = block.tail();
        let n_teams = tail[0] as usize;
        assert!(
            (1..=8).contains(&n_teams),
            "stage {stage}: +0xF4 = {n_teams} teams"
        );
        for &id in &tail[1..=n_teams] {
            assert!(
                (1..=0x60).contains(&id),
                "stage {stage}: team id {id:#x} outside 1..=0x60"
            );
        }
        assert!(
            tail[1 + n_teams..].iter().all(|&b| b == 0),
            "stage {stage}: the tail beyond the {n_teams} teams should be zero"
        );
        eprintln!(
            "NOTE: stage {stage}: {n_tracks} track(s) {:?}; {n_teams} team(s) {:?}",
            records.iter().map(|r| r.dword(0).unwrap()).collect::<Vec<_>>(),
            &tail[1..=n_teams]
        );
    }
    assert_eq!(total_tracks, 78, "total tracks of the 18 Challenge stages");


}

#[test]
fn section_2_has_90_groups_with_team_8_ids() {
    let Some(d) = lmcds() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    assert_eq!(d.groups.len(), 90);
    let mut groups_with_data = 0usize;
    let mut all_ids: Vec<i32> = Vec::new();
    for (g, group) in d.groups.iter().enumerate() {
        assert_eq!(group.big.len(), 160);
        assert_eq!(group.codes.len(), 8);
        assert_eq!(group.floats.len(), 4);
        assert_eq!(group.ints.len(), 3);
        for (i, &id) in group.codes.iter().enumerate() {
            assert!(
                (0..=0x60).contains(&id),
                "group {g} id {i}: {id} outside 0..=0x60"
            );
            if id != 0 {
                all_ids.push(id);
            }
        }
        for (i, f) in group.floats.iter().enumerate() {
            assert!(f.is_finite(), "group {g} float {i}: {f}");
            assert!((0.0..=4.0).contains(f), "group {g} float {i}: {f}");
        }
        for (i, &v) in group.ints.iter().enumerate() {
            assert!((0..=31).contains(&v), "group {g} int {i}: {v}");
        }
        if group.big.iter().any(|&v| v != 0) {
            groups_with_data += 1;
        }
    }
    all_ids.sort_unstable();
    all_ids.dedup();
    eprintln!(
        "NOTE: 90 groups; {groups_with_data}/90 have some of the 160 ints != 0; distinct team ids = {} (range {:?}..{:?})",
        all_ids.len(),
        all_ids.first(),
        all_ids.last()
    );
}

#[test]
fn section_4_are_24_small_records() {
    let Some(d) = lmcds() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    assert_eq!(d.records4.len(), 24);
    for (i, r) in d.records4.iter().enumerate() {
        for (j, f) in r.floats.iter().enumerate() {
            assert!(f.is_finite(), "record {i} float {j}");
            assert!((0.0..=4.0).contains(f), "record {i} float {j} = {f}");
        }
        for (j, &v) in r.ints.iter().enumerate() {
            assert!((0..=3).contains(&v), "record {i} int {j} = {v}");
        }
    }
    eprintln!(
        "NOTE: 24 records; example [0] = floats {:?} ints {:?}",
        d.records4[0].floats, d.records4[0].ints
    );
}

