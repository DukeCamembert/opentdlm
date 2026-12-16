//! Race sound tests against the real `Comment.dat` of the installation. They assert structure and
//! counts, never audio content; without the installation they pass with a note.
//!
//! The framing:
//!
//! ```text u32 number of blocks;  per block: u32 id;
//!   6 languages: u32 number of lines; per line: u32 size + 32 bytes of name ```
//!
//! The walk closes exactly at the end of the file.

use std::collections::BTreeSet;
use std::path::PathBuf;

use lm24_data::audio_race::{CommentIndex, LANGUAGES};

fn commentary() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let f = root.join("Data").join("Commentary").join("Comment.dat");
    f.is_file().then_some(f)
}

fn english_folder() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let d = root.join("Data").join("Commentary").join("English");
    d.is_dir().then_some(d)
}

#[test]
fn the_real_comment_dat_walks_to_the_exact_end_of_the_file() {
    let Some(path) = commentary() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let data = std::fs::read(&path).expect("read Comment.dat");
    let index = CommentIndex::parse(&data).expect("the real Comment.dat must close");

    assert_eq!(data.len(), 31_068, "tamanho do Comment.dat");
    assert_eq!(index.blocks().len(), 194, "number of blocks");
    let by_language: Vec<usize> = (0..LANGUAGES).map(|l| index.language_lines(l)).collect();
    assert_eq!(by_language, vec![279, 169, 66, 66, 66, 66], "lines per language");

    let ids: BTreeSet<u32> = index.blocks().iter().map(|b| b.id).collect();
    assert_eq!(ids, BTreeSet::from([96, 97, 98, 99, 100]), "block ids");
    let hundred = index.blocks().iter().filter(|b| b.id == 100).count();
    assert_eq!(hundred, 189, "blocks with id 100");

    let mut total = 0usize;
    for b in index.blocks() {
        for lines in &b.by_language {
            for f in lines {
                assert!(f.name.ends_with(".cav"), "name without .cav: {}", f.name);
                assert!(f.size > 0, "size 0 in {}", f.name);
                total += 1;
            }
        }
    }
    assert_eq!(total, 712);
}

#[test]
fn the_279_english_entries_are_installed_files_with_the_exact_size() {
    let (Some(path), Some(folder)) = (commentary(), english_folder()) else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let index = CommentIndex::parse(&std::fs::read(&path).expect("read"))
        .expect("the real Comment.dat must close");

    let mut in_disc = 0usize;
    for b in index.blocks() {
        for f in &b.by_language[0] {
            let p = folder.join(&f.name);
            let meta = std::fs::metadata(&p)
                .unwrap_or_else(|e| panic!("{} of the index is missing: {e}", f.name));
            assert_eq!(
                meta.len(),
                f.size as u64,
                "size of {} in the index vs on disk",
                f.name
            );
            in_disc += 1;
        }
    }
    assert_eq!(in_disc, 279, "lines of language 0");

    let mut installed: BTreeSet<String> = BTreeSet::new();
    for e in std::fs::read_dir(&folder).expect("read the folder").flatten() {
        let n = e.file_name().to_string_lossy().to_ascii_lowercase();
        if n.ends_with(".cav") {
            installed.insert(n);
        }
    }
    assert_eq!(installed.len(), 274, "installed `.cav`");
    let distinct: BTreeSet<&str> = index
        .blocks()
        .iter()
        .flat_map(|b| b.by_language[0].iter().map(|f| f.name.as_str()))
        .collect();
    assert_eq!(distinct.len(), 274, "distinct names in language 0");
    for name in &installed {
        assert!(
            distinct.iter().any(|n| n.eq_ignore_ascii_case(name)),
            "the installed {name} is not in the index"
        );
    }
}
