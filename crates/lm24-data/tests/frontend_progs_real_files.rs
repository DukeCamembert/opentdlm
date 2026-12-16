//! The progress images of the frontend (`data\frontend\progs\PROG_*.F24`), read raw.
//!
//! Screen 21 (2nd page of *Driver History*, `FUN_10042150`) loads one image per language,
//! `prog_e|f|g|s|i|p.f24` for `DAT_1024f0c0` = 0..5 (EN, FR, DE, ES, IT, PT), shown at 1280×960.
//!
//! An `.f24` starts with a 12-byte header (`F24\0` and two `u32`, width and height) followed by
//! `width × height × 3` bytes of pixels.

use std::path::PathBuf;

const LANGUAGES: [&str; 6] = ["PROG_E.F24", "PROG_F.F24", "PROG_G.F24", "PROG_S.F24", "PROG_I.F24", "PROG_P.F24"];

fn game() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let p = root.join("data").join("frontend").join("progs");
    if p.is_dir() {
        Some(p)
    } else {
        None
    }
}

fn u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[test]
fn progress_six_images_are_1280x960() {
    let Some(dir) = game() else {
        eprintln!("NOTE: data\\frontend\\progs not found; test skipped.");
        return;
    };
    for (i, name) in LANGUAGES.iter().enumerate() {
        let p = dir.join(name);
        let Ok(b) = std::fs::read(&p) else {
            panic!("language {i}: {name} not found in {}", dir.display());
        };
        assert!(b.len() >= 12, "language {i}: {name} has only {} B", b.len());
        assert_eq!(&b[0..4], b"F24\0", "language {i}: signature of {name}");
        let (w, h) = (u32_le(&b, 4), u32_le(&b, 8));
        assert_eq!((w, h), (1280, 960), "language {i}: dimensions of {name}");
        assert_eq!(
            b.len(),
            12 + (w as usize) * (h as usize) * 3,
            "language {i}: {name} is not 12 + w*h*3 ({} B)",
            b.len()
        );
    }
    eprintln!(
        "NOTE: {}/{} progress images with 1280x960x3 B and the F24 signature.",
        LANGUAGES.len(),
        LANGUAGES.len()
    );
}

#[test]
fn six_images_are_in_language_index_order() {
    let Some(dir) = game() else {
        eprintln!("NOTE: data\\frontend\\progs not found; test skipped.");
        return;
    };
    for (i, name) in LANGUAGES.iter().enumerate() {
        assert!(dir.join(name).is_file(), "language {i}: {name} is missing");
    }
    eprintln!("NOTE: the 6 languages have their own progress image.");
}
