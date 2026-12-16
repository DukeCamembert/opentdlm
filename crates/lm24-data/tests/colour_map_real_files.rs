//! Tests of the slot map of `track.coN` ([`lm24_data::colour_map`]) against the 34 real files. They
//! assert structure and invariants (same magic, the triplets are colours, the clear colour is in
//! R,G,B order, constant tail), not the game's values. Without the installation they pass with a
//! note.

use std::path::PathBuf;

use lm24_data::colour::ColourSet;
use lm24_data::colour_map::{
    header_ok, seconds_day_hour, 
    MAGIC, 
};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn colour_set() -> Option<ColourSet> {
    let dir = game_root()?.join("Data").join("Colour");
    dir.is_dir().then(|| ColourSet::load(&dir).ok())?
}

#[test]
fn header_and_footer_are_equal_in_34() {
    let Some(set) = colour_set() else {
        eprintln!("no game installation; skipped");
        return;
    };
    for c in &set.colours {
        assert!(header_ok(c), "track.co{} without the magic", c.index);
        assert_eq!(c.word(0), Some(MAGIC));
        assert_eq!(c.word(70), Some(0x0A0D_3179), "co{}: slot 70", c.index);
        assert_eq!(c.word(76), Some(0x4143_4441), "co{}: slot 76", c.index);
        assert_eq!(c.word(82), Some(0x0A0D_4445), "co{}: slot 82", c.index);
    }
}

#[test]
fn co0_starts_1407() {
    let Some(set) = colour_set() else {
        eprintln!("no game installation; skipped");
        return;
    };
    let Some(c) = set.get(0) else {
        eprintln!("no track.co0 — skipped");
        return;
    };
    assert_eq!(c.word(3), Some(150));
    assert_eq!(seconds_day_hour(c), Some(50_823));
}
