//! Tests of the `.pck` against the real file. Without the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::pck::PckFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lemans_pck() -> Option<PathBuf> {
    let root = game_root()?;
    let p = root.join("Data/Frontend/lemans.pck");
    p.is_file().then_some(p)
}

#[test]
fn lemans_pck_matches_the_decoded_layout() {
    let Some(p) = lemans_pck() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let pck = PckFile::open(&p).expect("lemans.pck should open");

    assert_eq!(pck.entries.len(), 67);
    let mut f24 = 0;
    let mut lmf = 0;
    let mut wav = 0;
    for e in &pck.entries {
        match e.type_code.as_str() {
            "f24" => f24 += 1,
            "lmf" => lmf += 1,
            "wav" => wav += 1,
            other => panic!("unexpected type: {other:?}"),
        }
    }
    assert_eq!((f24, lmf, wav), (59, 3, 5));

    let first = &pck.entries[0];
    assert_eq!(first.type_code, "f24");
    assert_eq!(first.name, "24.f24");
    assert_eq!(first.size, 21162);

    let car = pck.entry("car.f24").expect("car.f24 should exist");
    assert_eq!(car.size, 921612);
    let d = pck.data_of(car);
    assert_eq!(&d[0..4], b"F24\0");
    let w = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
    let h = u32::from_le_bytes([d[8], d[9], d[10], d[11]]);
    assert_eq!((w, h), (640, 480));
}

#[test]
fn every_f24_resource_has_the_expected_size() {
    let Some(p) = lemans_pck() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let pck = PckFile::open(&p).expect("lemans.pck should open");
    let mut n = 0;
    for e in &pck.entries {
        if !e.type_code.eq_ignore_ascii_case("f24") {
            continue;
        }
        let d = pck.data_of(e);
        assert!(d.len() >= 12, "{}: data too short", e.name);
        assert_eq!(&d[0..4], b"F24\0", "{}: no F24 signature", e.name);
        let w = u32::from_le_bytes([d[4], d[5], d[6], d[7]]);
        let h = u32::from_le_bytes([d[8], d[9], d[10], d[11]]);
        assert_eq!(
            e.size as usize,
            12 + w as usize * h as usize * 3,
            "{}: the size does not match {w}×{h}",
            e.name
        );
        n += 1;
    }
    assert_eq!(n, 59);
    eprintln!("NOTE: {n} .f24 resources with the exact size (12 + w×h×3).");
}

#[test]
fn pck_f24_entries_decode_with_the_f24_reader() {
    let Some(p) = lemans_pck() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let pck = PckFile::open(&p).expect("lemans.pck should open");
    let car = pck.entry("car.f24").expect("car.f24 should exist");
    let img = lm24_data::f24::F24Image::parse(pck.data_of(car))
        .expect("car.f24 should be a valid .f24 image");
    assert_eq!((img.width(), img.height()), (640, 480));
}

#[test]
fn car_f24_hash_pins_the_channel_order() {
    let Some(p) = lemans_pck() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let pck = PckFile::open(&p).expect("lemans.pck should open");
    let car = pck.entry("car.f24").expect("car.f24 should exist");
    let img = lm24_data::f24::F24Image::parse(pck.data_of(car)).expect("car.f24 should open");
    let rgba = img.to_rgba8(lm24_data::f24::ChannelOrder::Rgb);
    assert_eq!(rgba.len(), 640 * 480 * 4);
    assert_eq!(
        lm24_data::pck::fnv1a(&rgba),
        0xA0E8_FC0D_4319_85E1,
        "the image of car.f24 changed (channel order or reading)"
    );
}
