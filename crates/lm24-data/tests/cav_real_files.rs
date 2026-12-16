//! Tests of the commentary audio (`.cav` + `Comment.dat`) against the real files. Without the
//! installation they pass with a note.

use std::path::PathBuf;

use lm24_data::cav::CommentaryIndex;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn commentary_dir() -> Option<PathBuf> {
    let root = game_root()?;
    let p = root.join("Data/Commentary");
    p.is_dir().then_some(p)
}

fn cav_files() -> Option<Vec<PathBuf>> {
    let dir = commentary_dir()?.join("English");
    let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("cav"))
        .collect();
    v.sort();
    (!v.is_empty()).then_some(v)
}

#[test]
fn cav_files_have_no_common_header() {
    let Some(files) = cav_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let mut non_zero_first = 0;
    let mut zero_prefix_64 = 0;
    for p in &files {
        let d = std::fs::read(p).unwrap();
        assert_ne!(&d[0..4], b"RIFF", "{}: does it start with RIFF?", p.display());
        if d[0] != 0 {
            non_zero_first += 1;
        }
        if d.iter().take(64).all(|&v| v == 0) {
            zero_prefix_64 += 1;
        }
    }
    eprintln!("NOTE: {non_zero_first} .cav start with sound; {zero_prefix_64} with 64 zero bytes");
    assert!(non_zero_first >= 20, "too few files start with sound");
    assert!(zero_prefix_64 >= 200, "too few files start with silence");
}

#[test]
fn comment_dat_is_the_index_of_the_installed_files() {
    let Some(dir) = commentary_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let dat = dir.join("Comment.dat");
    assert!(dat.is_file(), "Comment.dat does not exist");
    let index = CommentaryIndex::open(&dat).expect("Comment.dat should open");

    assert_eq!(index.entries().len(), 712, "different number of name fields");

    let installed: Vec<String> = std::fs::read_dir(dir.join("English"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".cav"))
        .collect();
    assert_eq!(installed.len(), 274);

    let mut missing_from_index = 0;
    for n in &installed {
        if index.find(n).is_none() {
            missing_from_index += 1;
            eprintln!("  {n} exists on disk and is NOT in the index");
        }
    }
    assert_eq!(missing_from_index, 0, "there are .cav files on disk outside the index");


    let pairs: Vec<&[lm24_data::cav::CommentaryEntry]> = index.entries().chunks(2).collect();
    let two_different = pairs
        .iter()
        .filter(|p| p.len() == 2 && !p[0].name.eq_ignore_ascii_case(&p[1].name))
        .count();
    eprintln!("NOTE: {} pairs of names, {two_different} with different names", pairs.len());
}

#[test]
fn comment_dat_size_fields_match_the_real_files() {
    let Some(dir) = commentary_dir() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let index = CommentaryIndex::open(dir.join("Comment.dat")).unwrap();
    let files: Vec<(String, u64)> = std::fs::read_dir(dir.join("English"))
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.metadata().unwrap().len()))
        .filter(|(n, _)| n.ends_with(".cav"))
        .collect();

    let mut matching = 0;
    let mut distinct = 0;
    for e in index.entries() {
        if let Some((_, len)) = files.iter().find(|(n, _)| n.eq_ignore_ascii_case(&e.name)) {
            if *len as u32 == e.size {
                matching += 1;
                distinct += 1;
            } else {
                distinct += 1;
            }
        }
    }
    eprintln!("NOTE: {matching} fields with the exact size of the file (of {distinct} that point to installed files)");
    assert_eq!(matching, 279, "the number of fields with the right size is not the measured one");

    let a01 = index.find("a01.cav").expect("a01.cav should be in the index");
    assert_eq!(a01.size, 98524, "a01.cav: the first field is not the real size");
}
