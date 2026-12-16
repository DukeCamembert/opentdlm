//! Tests of `.tga` against the real files. Without the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::tga::TgaImage;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

#[test]
fn loading_tga_is_640x480() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let path = root.join("Data/Gfx/Loading/2.tga");
    if !path.is_file() {
        eprintln!("NOTE: Loading/2.tga not found; test skipped.");
        return;
    }
    let img = TgaImage::open(&path).expect("Loading/2.tga should open");
    assert_eq!((img.width, img.height), (640, 480));
    assert_eq!(img.rgba.len(), 640 * 480 * 4);
}

#[test]
fn all_loading_screens_parse() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let dir = root.join("Data/Gfx/Loading");
    if !dir.is_dir() {
        eprintln!("NOTE: Data/Gfx/Loading not found; test skipped.");
        return;
    }
    let mut n = 0usize;
    for e in std::fs::read_dir(&dir).expect("Loading should exist").flatten() {
        let p = e.path();
        if p.extension().and_then(|s| s.to_str()).map(|s| s.eq_ignore_ascii_case("tga")) != Some(true) {
            continue;
        }
        let img = TgaImage::open(&p).unwrap_or_else(|err| panic!("{}: {err}", p.display()));
        assert_eq!(img.rgba.len(), (img.width * img.height * 4) as usize);
        n += 1;
    }
    assert!(n > 0, "no .tga in {}", dir.display());
    eprintln!("NOTE: {n} loading screens (.tga) parsed.");
}
