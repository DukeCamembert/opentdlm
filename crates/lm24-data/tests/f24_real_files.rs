//! Tests against the real files of the game installation, read at runtime.
//!
//! The game folder comes from `LM24_GAME_DIR` or the usual path. Without the installation the tests
//! pass with a note.

use std::path::{Path, PathBuf};

use lm24_data::f24::F24Image;

/// The `Data\Frontend` folder of the installation, or `None`.
fn frontend_dir() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let dir = root.join("Data").join("Frontend");
    dir.is_dir().then_some(dir)
}

fn is_f24(p: &Path) -> bool {
    p.extension()
        .and_then(|s| s.to_str())
        .map(|s| s.eq_ignore_ascii_case("f24"))
        .unwrap_or(false)
}

fn collect_f24(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_f24(&p, out);
        } else if is_f24(&p) {
            out.push(p);
        }
    }
}

#[test]
fn intro_image_is_640x480() {
    let Some(dir) = frontend_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let img = F24Image::open(dir.join("int0.f24")).expect("int0.f24 should open");
    assert_eq!((img.width(), img.height()), (640, 480));
    assert_eq!(img.pixels().len(), 640 * 480 * 3);
}

#[test]
fn side_icons_are_64x16() {
    let Some(dir) = frontend_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let side = dir.join("Side");
    let mut n = 0usize;
    for e in std::fs::read_dir(&side).expect("Side should exist").flatten() {
        let p = e.path();
        if !is_f24(&p) {
            continue;
        }
        let img = F24Image::open(&p).unwrap_or_else(|err| panic!("{}: {err}", p.display()));
        assert_eq!(
            (img.width(), img.height()),
            (64, 16),
            "unexpected size in {}",
            p.display()
        );
        n += 1;
    }
    assert!(n > 0, "no .f24 found in {}", side.display());
    eprintln!("NOTE: {n} icons of the Side folder checked at 64x16.");
}

#[test]
fn every_frontend_f24_parses_and_matches_size() {
    let Some(dir) = frontend_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut files = Vec::new();
    collect_f24(&dir, &mut files);
    assert!(
        files.len() >= 50,
        "expected to find >=50 .f24, found {}",
        files.len()
    );
    for p in &files {
        F24Image::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    }
    eprintln!("NOTE: {} .f24 files of the frontend validated.", files.len());
}
