//! Tests of the less known `.dat`/`.lmf` files (`lm24_data::unknown_dats`) against the real files:
//! the reading of each one must close exactly at the end.
//!
//! * `Data\Frontend\lmcds.dat`: 68,840 B = `488 + 63,000 + 4,680 + 672`, the 4 sections that
//!   `FUN_1001c7e0` of `frontend.dll` reads in this order; * `Bin\reload.dat`: 7 `u32` (28 B), the
//!   7 globals of `FUN_100196a0` (`0x10019866`) /
//!   `FUN_1001a370` (`0x1001a47f`);
//! * the 3 `.lmf` fonts inside `lemans.pck`.

use std::path::PathBuf;

use lm24_data::unknown_dats::{
    Lmcds, LmfFont, ReloadDat, LMCDS_BYTES, RELOAD_BYTES, RELOAD_FIELDS,
};
use lm24_data::pck::PckFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn read(rel: &str) -> Option<Vec<u8>> {
    let p = game_root()?.join(rel);
    p.is_file()
        .then(|| std::fs::read(&p).expect("read the game file"))
}

// =====================================================================================
// `lmcds.dat`
// =====================================================================================

#[test]
fn lmcds_closes_exactly_in_end() {
    let Some(b) = read("Data/Frontend/lmcds.dat") else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(
        b.len(),
        LMCDS_BYTES,
        "lmcds.dat has {} bytes; expected {LMCDS_BYTES}",
        b.len()
    );

    let d = Lmcds::parse(&b).expect("lmcds.dat should close at the end");
    assert_eq!(d.blocks1.len(), 2);
    for (i, blk) in d.blocks1.iter().enumerate() {
        assert_eq!(blk.count(), 10, "block {i} of section 1");
        assert_eq!(blk.records().len(), 10);
    }

    assert_eq!(d.groups.len(), 90);
    for g in &d.groups {
        assert_eq!(g.big.len(), 160);
        assert_eq!(g.codes.len(), 8);
    }

    assert_eq!(d.blocks3.len(), 18);
    let counts: Vec<u8> = d.blocks3.iter().map(|b| b.count()).collect();
    assert!(
        counts.iter().all(|&c| c == 3 || c == 5),
        "the counts of section 3 should be 3 or 5; measured: {counts:?}"
    );
    let mut c4e0 = 0usize;
    let mut e10 = 0usize;
    for blk in &d.blocks3 {
        for r in blk.records() {
            assert!(
                matches!(r.dword(1), Some(0xC4E0 | 0xE10)),
                "the `+4` of a record of section 3: {:X?}",
                r.dword(1)
            );
            match r.dword(1) {
                Some(0xC4E0) => c4e0 += 1,
                _ => e10 += 1,
            }
        }
    }
    assert_eq!((c4e0, e10), (57, 21), "the two values of `+4` in section 3");

    assert_eq!(d.records4.len(), 24);

    eprintln!("lmcds.dat: {d}");
}

#[test]
fn lmcds_has_no_text_nor_images() {
    let Some(b) = read("Data/Frontend/lmcds.dat") else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut run = 0usize;
    let mut largest = 0usize;
    let mut largest_in = 0usize;
    for (i, &byte) in b.iter().enumerate() {
        if (0x20..0x7F).contains(&byte) {
            run += 1;
            if run > largest {
                largest = run;
                largest_in = i + 1 - run;
            }
        } else {
            run = 0;
        }
    }
    eprintln!("longest sequence of printable bytes: {largest} (at {largest_in})");
    assert!(
        largest < 20,
        "expected a file without text; found {largest} printable bytes in a row at {largest_in:#X}"
    );
    let d = Lmcds::parse(&b).unwrap();
    for blk in &d.blocks1 {
        for r in blk.records() {
            assert_eq!(r.raw[2], 0x00, "no record has a TGA `imageType`");
        }
    }
}

// =====================================================================================
// `reload.dat`
// =====================================================================================

#[test]
fn reload_has_7_u32_and_closes_in_end() {
    let Some(b) = read("Bin/reload.dat") else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(b.len(), RELOAD_BYTES, "reload.dat has {} bytes", b.len());
    let r = ReloadDat::parse(&b).expect("reload.dat should close at the end");
    assert_eq!(r.fields.len(), RELOAD_FIELDS);
    assert_eq!(r.bytes().as_slice(), b.as_slice());
    eprintln!("reload.dat: values {:?}", r.fields);
}


fn lmf_three() -> Option<Vec<(String, LmfFont)>> {
    let b = read("Data/Frontend/lemans.pck")?;
    let pck = PckFile::parse(b).expect("lemans.pck should close at the end");
    let mut out = Vec::new();
    for e in &pck.entries {
        if e.extension().as_deref() == Some("lmf") {
            let f = LmfFont::parse(pck.data_of(e))
                .unwrap_or_else(|err| panic!("{} should close at the end: {err}", e.name));
            out.push((e.name.clone(), f));
        }
    }
    Some(out)
}

#[test]
fn three_lmf_close_exactly_in_end() {
    let Some(fonts) = lmf_three() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(fonts.len(), 3, "the .pck should bring 3 fonts");
    for (name, f) in &fonts {
        eprintln!("{name}: {f}");
        assert!(f.height > 0 && f.glyphs.len() >= 90, "{name}");
        let mut codes: Vec<u32> = f.glyphs.iter().map(|g| g.code).collect();
        codes.sort_unstable();
        let before = codes.len();
        codes.dedup();
        assert_eq!(before, codes.len(), "{name}: repeated codes");
        assert!(f.glyphs.iter().all(|g| g.height == f.height), "{name}");
        assert!(f.glyphs.iter().all(|g| g.width > 0), "{name}");
        assert!(
            f.glyphs
                .iter()
                .all(|g| g.pixels.len() == (g.width * g.height) as usize),
            "{name}"
        );
        assert!(
            f.glyphs.iter().all(|g| g.left.len() == f.height as usize),
            "{name}"
        );
        assert!(
            f.glyphs.iter().all(|g| g.right.len() == f.height as usize),
            "{name}"
        );
    }
    let (_, big) = fonts
        .iter()
        .find(|(n, _)| n.starts_with("fontbig"))
        .expect("fontbig.lmf");
    let a = big.glyph(b'A' as u32).expect("glyph A");
    assert_eq!(a.code, 65);
    assert_eq!(a.height, big.height);
}

