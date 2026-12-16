//! Tests of the `.dat` image containers (`scars.dat`, `sky2.dat`, `sky4.dat`) against the real
//! files: only structure, counts and the walk closing at the end, nothing about the pixels. Without
//! the installation they pass with a note.

use std::path::PathBuf;

use lm24_data::f24::ChannelOrder;
use lm24_data::gfx_dat::GfxDat;
use lm24_data::tga::TgaImage;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn open(root: &PathBuf, name: &str) -> Option<GfxDat> {
    let path = root.join("Data/Gfx").join(name);
    if !path.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", path.display());
        return None;
    }
    Some(GfxDat::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())))
}

#[test]
fn three_close_exactly() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut measured = 0;
    for name in ["scars.dat", "sky2.dat", "sky4.dat"] {
        let Some(dat) = open(&root, name) else { continue };
        assert!(
            dat.closes(),
            "{name}: {} bytes left (the walk should close)",
            dat.leftover
        );
        assert!(dat.len() > 1, "{name}: expected several images");
        eprintln!(
            "NOTE: {name}: {} images, {} bytes, closes at 0.",
            dat.len(),
            dat.data().len()
        );
        measured += 1;
    }
    assert!(measured > 0, "no .dat measured");
}

#[test]
fn counts_and_sizes() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some(scars) = open(&root, "scars.dat") else { return };
    assert_eq!(scars.len(), 48);
    assert!(scars.images().iter().all(|i| (i.width, i.height, i.bits) == (128, 32, 24)));
    assert!(scars.images().iter().all(|i| i.descriptor == 0));
    assert_eq!(scars.image(0).unwrap().total_size, 12_332);
    assert_eq!(scars.image(1).unwrap().offset, 12_332);

    let Some(sky2) = open(&root, "sky2.dat") else { return };
    assert_eq!(sky2.len(), 170);
    let h2 = sky2.size_histogram();
    assert!(h2.contains(&((128, 64), 136)));
    assert!(h2.contains(&((128, 128), 34)));
    assert_eq!(sky2.size_runs().len(), 68);
    assert_eq!(sky2.size_runs()[0], ((128, 64), 4));
    assert_eq!(sky2.size_runs()[1], ((128, 128), 1));

    let Some(sky4) = open(&root, "sky4.dat") else { return };
    assert_eq!(sky4.len(), 170);
    let h4 = sky4.size_histogram();
    assert!(h4.contains(&((256, 128), 136)));
    assert!(h4.contains(&((256, 256), 34)));
    assert_eq!(sky4.image(0).unwrap().total_size, 98_348);

    assert!(scars.data().len() < sky2.data().len());
    assert!(sky2.data().len() < sky4.data().len());
}

#[test]
fn groups_match_with_dll_fseek() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for (name, this_step) in [("sky2.dat", 0x240DCusize), ("sky4.dat", 0x900DC)] {
        let Some(dat) = open(&root, name) else { continue };
        assert_eq!(dat.data().len() % this_step, 0, "{name}: not a multiple of the group");
        let groups = dat.data().len() / this_step;
        assert_eq!(groups, 34);
        for g in 0..groups {
            let start = g * this_step;
            let first = dat
                .images()
                .iter()
                .find(|i| i.offset == start)
                .unwrap_or_else(|| panic!("{name}: group {g} should start at {start}"));
            let fifth = dat.images()[first.index + 4].clone();
            assert_eq!(fifth.offset + fifth.total_size, start + this_step);
        }
    }
}

#[test]
fn same_that_module_tga() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some(dat) = open(&root, "scars.dat") else { return };
    for index in [0usize, 17] {
        let img = dat.image(index).unwrap();
        let slice = &dat.data()[img.offset..img.offset + img.total_size];
        let reference = TgaImage::parse(slice).expect("a record of scars.dat is a .tga");
        assert_eq!((reference.width, reference.height), (128, 32));
        let our = img.to_rgba8(dat.data(), ChannelOrder::Bgr);
        assert_eq!(our, reference.rgba, "image {index}: differs from the tga module");
    }
    eprintln!("NOTE: scars.dat agrees with the tga module (BGR, origin top/left).");
}

#[test]
fn lmcar02_icon_exits_from_scars_dat() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let Some(d) = open(&root, "scars.dat") else {
        return;
    };
    let r = lm24_data::gfx_dat::icon_record(2).expect("LMCAR02 has an icon");
    assert_eq!(r, 1);
    let im = d.image(r).expect("record 1 exists");
    assert_eq!((im.width, im.height), (128, 32));
    let rgba = im.rgba8_how_icon(d.data());
    assert_eq!(rgba.len(), 128 * 32 * 4);
    assert_eq!([rgba[3], rgba[127 * 4 + 3], rgba[rgba.len() - 1]], [0, 0, 0]);
    let transparent = rgba.chunks(4).filter(|c| c[3] == 0).count();
    assert!((1000..2100).contains(&transparent), "{transparent}");
    for nn in 0..lm24_data::gfx_dat::CAR_ICON_RECORD.len() {
        if let Some(r) = lm24_data::gfx_dat::icon_record(nn) {
            assert!(d.image(r).is_some(), "nn {nn} → record {r}");
        }
    }
}
