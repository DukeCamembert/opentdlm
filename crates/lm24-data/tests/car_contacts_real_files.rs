//! Tests of the contacts between the car and the track objects ([`lm24_data::car_contacts`])
//! against the real files. They assert structure and limits, never content; without the
//! installation they pass with a note.
//!
//! In the 28-byte record the engine reads as a tile, the byte `+0x3` is the material, used as index
//! into the surface table, and the word `+0x8` is the texture id.

use std::path::PathBuf;

use lm24_data::trk::TrkFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_trk_files() -> Option<Vec<PathBuf>> {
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
        let trk = dir.join(format!("{name}.trk"));
        if trk.is_file() {
            out.push(trk);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

#[test]
fn record_three_words_match_with_texture_id() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut total = 0usize;
    for p in &files {
        let t = TrkFile::open(p).expect("should open");
        for m in &t.materials() {
            let third = i16::from_le_bytes([m.raw[0x8], m.raw[0x9]]);
            assert_eq!(
                i32::from(third),
                m.texture_id(),
                "{}: the word +0x8 must be the texture id",
                p.display()
            );
            total += 1;
        }
    }
    eprintln!("NOTE: {total} records with +0x8 = texture id.");
}
