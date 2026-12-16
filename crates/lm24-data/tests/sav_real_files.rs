//! Tests of the `.sav` against the real files, cross-checked with `frontend.dll` (`LoadCareerSave`
//! `0x100443f0`, `UnpackCareerSave` `0x100466b0`, `DrawChampionshipStandings` `0x10050990`).
//! Without the installation or the saves folder they pass with a note.
//!
//! The game rewrites these files, so the tests assert structure, not values.

use std::path::PathBuf;

use lm24_data::sav::{Region, SavFile, FILE_SIZE, TR_STANDINGS_COUNT};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn sav_files() -> Option<Vec<PathBuf>> {
    let dir = game_root()?.join("Data/Save");
    if !dir.is_dir() {
        return None;
    }
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.eq_ignore_ascii_case("sav"))
        })
        .collect();
    out.sort();
    (!out.is_empty()).then_some(out)
}

fn duke() -> Option<SavFile> {
    let p = game_root()?.join("Data/Save/DUKE.sav");
    p.is_file().then(|| SavFile::open(&p).expect("DUKE.sav should open"))
}

#[test]
fn every_sav_has_the_fixed_size_and_parses() {
    let Some(files) = sav_files() else {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    };
    let mut sizes = Vec::new();
    for p in &files {
        let bytes = std::fs::read(p).expect("should read");
        sizes.push(bytes.len());
        assert_eq!(
            bytes.len(),
            FILE_SIZE,
            "{}: size of the .sav",
            p.display()
        );
        let sav = SavFile::from_bytes(bytes).expect("should parse");
        assert_eq!(sav.state().len(), 192_496);
    }
    eprintln!(
        "NOTE: {} .sav file(s), sizes {sizes:?} (expected {FILE_SIZE}).",
        files.len()
    );
}

#[test]
fn duke_header_name_and_player_are_readable() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let h = sav.header_line();
    assert!(h.starts_with("Save: "), "unexpected header: {h:?}");
    assert!(h.len() > "Save: ".len() + 4, "header too short: {h:?}");
    assert_eq!(sav.name(), "DUKE");
    assert_eq!(sav.player_name(), "Duke");
    assert!(sav.region_index() <= 2, "region outside 0..=2");
    assert!(sav.stage() <= 0x11, "stage outside the known range");
    eprintln!(
        "NOTE: header={:?} name={:?} player={:?} region={} stage={}",
        h,
        sav.name(),
        sav.player_name(),
        sav.region_index(),
        sav.stage()
    );
}

#[test]
fn duke_region0_has_offer_emails() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let r = sav.region(0).expect("region 0");
    let recs = r.records();
    assert!(
        !recs.is_empty(),
        "region 0 should have at least one e-mail"
    );
    assert!(recs.len() <= 50, "more records than the table holds");
    for rec in &recs {
        assert!(
            matches!(rec.class(), 0 | 1 | 2 | 3 | 4 | 6 | 8 | 9),
            "unexpected class: {}",
            rec.class()
        );
        assert!(rec.line_count() >= 1 && rec.line_count() <= 8);
        assert!(!rec.subject().is_empty(), "empty subject");
    }
    eprintln!(
        "NOTE: region 0: {} e-mail(s) (count in the trailer = {}), round = {}, player's team = {}",
        recs.len(),
        r.record_count(),
        r.round(),
        r.player_team()
    );
    for rec in &recs {
        eprintln!(
            "       class={} team={:#x} read={} lines={} subject={:?}",
            rec.class(),
            rec.team_id(),
            rec.is_read(),
            rec.line_count(),
            rec.subject()
        );
    }
}

#[test]
fn duke_region1_also_has_offer_emails() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let r = sav.region(1).expect("region 1");
    let recs = r.records();
    assert!(!recs.is_empty(), "region 1 should have at least one e-mail");
    for rec in &recs {
        assert!(!rec.subject().is_empty());
        assert!(rec.line_count() >= 1 && rec.line_count() <= 8);
    }
    eprintln!(
        "NOTE: region 1: {} e-mail(s), round = {}, subject(s) = {:?}",
        recs.len(),
        r.round(),
        recs.iter().map(|x| x.subject()).collect::<Vec<_>>()
    );
}

#[test]
fn record_line_count_matches_the_non_empty_body_lines() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let mut n = 0usize;
    for r in 0..3 {
        let Some(reg) = sav.region(r) else { continue };
        for rec in reg.records() {
            n += 1;
            let not_empty = rec.body_lines().iter().filter(|l| !l.is_empty()).count();
            assert_eq!(
                not_empty,
                rec.line_count() as usize,
                "record of team {:#x} (region {r})",
                rec.team_id()
            );
            assert!(rec.line_count() >= 1 && rec.line_count() as usize <= 8);
        }
    }
    eprintln!("NOTE: {n} record(s) checked in the 3 regions.");
}

#[test]
fn duke_standings_have_the_right_shape() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    for r in 0..2 {
        let reg: Region<'_> = sav.region(r).expect("region");
        let st = reg.standings();
        assert_eq!(st.len(), TR_STANDINGS_COUNT);
        let with_id = st.iter().filter(|s| s.team_id != 0).count();
        let with_points = st.iter().filter(|s| s.points != 0).count();
        assert!(
            with_points == 0 || with_id > 0,
            "region {r}: there are points but no team id — the two arrays do not match"
        );
        assert!(st.iter().all(|s| s.points < 100_000), "absurd points");
        eprintln!(
            "NOTE: region {r}: {with_id} entries with a team, {with_points} with points."
        );
    }
}

#[test]
fn duke_tail_has_the_expected_size() {
    let Some(sav) = duke() else {
        eprintln!("NOTE: DUKE.sav not found; test skipped.");
        return;
    };
    let tail = sav.tail();
    assert_eq!(tail.len(), 0x358);
    let nz = tail.iter().filter(|&&b| b != 0).count();
    eprintln!("NOTE: tail with {} bytes, {nz} non-zero.", tail.len());
    assert!(nz > 0, "expected some non-zero bytes in the tail");
    assert!(nz < tail.len() / 10, "the tail should be almost all zeros");
}

#[test]
fn all_savs_parse_or_fail_cleanly() {
    let Some(files) = sav_files() else {
        eprintln!("NOTE: installation or saves folder not found; test skipped.");
        return;
    };
    let mut ok = 0usize;
    for p in &files {
        match SavFile::open(p) {
            Ok(sav) => {
                ok += 1;
                assert_eq!(sav.state().len(), 192_496);
                assert!(sav
                    .player_name()
                    .bytes()
                    .all(|c| c.is_ascii_graphic() || c == b' '));
            }
            Err(e) => eprintln!("NOTE: {} not parsed: {e}", p.display()),
        }
    }
    assert!(ok > 0);
}
