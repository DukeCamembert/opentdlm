//! Frontend tests against the real files; without the installation they pass with a note.
//!
//! 1. the table name → id of the `.pck` sprites (`FUN_10007700`) against the 67 names and
//!    types of the real `lemans.pck`, one by one, both ways;
//! 2. the rule that the id of an `.f24` is its index in the image array.

use std::path::PathBuf;

use lm24_data::frontend_flows::{
    sprite_per_name, sprite_per_id, ResourceKind,
    INPUTS,
    SPRITES, 
};
use lm24_data::pck::PckFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lemans_pck() -> Option<PathBuf> {
    let p = game_root()?.join("Data/Frontend/lemans.pck");
    p.is_file().then_some(p)
}

#[test]
fn sprite_map_matches_with_real_pck() {
    let Some(p) = lemans_pck() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let pck = PckFile::open(&p).expect("lemans.pck should open");
    assert_eq!(pck.entries.len(), INPUTS, "the .pck must have 67 resources");

    assert_eq!(SPRITES.len(), INPUTS);

    for s in SPRITES.iter() {
        let e = pck
            .entry(s.name)
            .unwrap_or_else(|| panic!("{} does not exist in the real .pck", s.name));
        let kind = match s.kind {
            ResourceKind::F24 => "f24",
            ResourceKind::Lmf => "lmf",
            ResourceKind::Wav => "wav",
        };
        assert_eq!(e.type_code.as_str(), kind, "{}", s.name);
    }

    for e in pck.entries.iter() {
        assert!(
            sprite_per_name(&e.name).is_some(),
            "the .pck has {} and the map does not know it",
            e.name
        );
    }

    let (mut f24, mut lmf, mut wav) = (0, 0, 0);
    for e in pck.entries.iter() {
        match e.type_code.as_str() {
            "f24" => f24 += 1,
            "lmf" => lmf += 1,
            "wav" => wav += 1,
            other => panic!("unexpected type in the .pck: {other:?}"),
        }
    }
    assert_eq!((f24, lmf, wav), (59, 3, 5));

    assert_eq!(pck.entries[0].name, "24.f24");
    assert_eq!(sprite_per_name("24.f24").unwrap().id, 65);
    eprintln!("NOTE: the {INPUTS} names of the map match the real lemans.pck (59 f24, 3 lmf, 5 wav).");
}

#[test]
fn sounds_ids_and_from_images_are_separated_spaces() {
    assert_eq!(sprite_per_id(11, ResourceKind::Wav).unwrap().name, "tchoc03.wav");
    assert_eq!(sprite_per_id(12, ResourceKind::F24).unwrap().name, "britain.f24");
    assert_eq!(sprite_per_id(12, ResourceKind::Wav).unwrap().name, "lightclick02.wav");
}
