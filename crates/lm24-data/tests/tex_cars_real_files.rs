//! Tests of the car `.tex` (`Data\lmcars\lmcars.tex`) against the real file. Without the
//! installation they pass with a note.
//!
//! The criterion is the exact end: walking the records with the track layout, the cursor lands at
//! the end of the file (6,662,112 bytes). `CarTexFile::parse` refuses leftovers.

use std::path::PathBuf;

use lm24_data::tex::TexFormat;
use lm24_data::tex_cars::CarTexFile;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lmcars_tex() -> Option<PathBuf> {
    let p = game_root()?.join("Data/lmcars/lmcars.tex");
    p.is_file().then_some(p)
}

#[test]
fn lmcars_parses_exactly_to_the_end() {
    let Some(path) = lmcars_tex() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let len = std::fs::metadata(&path).expect("metadata").len();
    assert_eq!(len, 6_662_112, "tamanho do lmcars.tex");

    let tex = CarTexFile::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));

    assert_eq!(tex.palette_count, 99);
    assert_eq!(tex.palettes.len(), 99);
    assert_eq!(tex.texture_count, 99);
    assert_eq!(tex.textures.len(), 99);

    let header = 4 + 99 * 0x400 + 4;
    let data: u64 = tex.textures.iter().map(|t| t.data_size as u64).sum();
    let headers: u64 = 99 * 0x48;
    assert_eq!(header as u64 + data + headers, len, "size sum");

    eprintln!(
        "NOTE: lmcars.tex closed exactly: {} textures, {} palettes, 0 left.",
        tex.textures.len(),
        tex.palettes.len()
    );
}

#[test]
fn car_groups_have_expected_names_and_sizes() {
    let Some(path) = lmcars_tex() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let tex = CarTexFile::open(&path).expect("lmcars.tex should open");

    assert_eq!(tex.textures[0].name(), "CarGroup99");
    assert_eq!(tex.textures[98].name(), "CarGroup1");

    let mut index8 = 0usize;
    let mut rgb565 = 0usize;
    for (i, t) in tex.textures.iter().enumerate() {
        assert_eq!(t.name(), format!("CarGroup{}", 99 - i), "name of record {i}");
        assert_eq!((t.width, t.height), (256, 256), "dimensions of record {i}");
        match t.format {
            TexFormat::Index8 => {
                index8 += 1;
                assert_eq!(t.palette_index, (99 - i) as u32, "palette index of record {i}");
                assert_eq!(t.data_size, 256 * 256, "8-bit size of record {i}");
                assert!(
                    tex.palette_for(t).is_some(),
                    "8-bit texture {i} should have a palette"
                );
            }
            TexFormat::Rgb565 => {
                rgb565 += 1;
                assert_eq!(t.data_size, 256 * 256 * 2, "16-bit size of record {i}");
                assert_eq!(t.palette_index, 0xFFFF_FFFF, "16-bit without palette in record {i}");
                assert!(
                    tex.palette_for(t).is_none(),
                    "16-bit texture {i} should not have a palette"
                );
            }
            other => panic!("record {i}: unexpected format {other:?}"),
        }
    }
    assert_eq!(index8, 98);
    assert_eq!(rgb565, 1);
}

#[test]
fn base_level_decodes_for_every_texture() {
    let Some(path) = lmcars_tex() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let tex = CarTexFile::open(&path).expect("lmcars.tex should open");
    for t in &tex.textures {
        let rgba = tex
            .decode_base_rgba8(t)
            .unwrap_or_else(|| panic!("could not decode '{}'", t.name()));
        assert_eq!(rgba.len(), t.width as usize * t.height as usize * 4);
    }
    eprintln!("NOTE: {} car textures decoded to RGBA8.", tex.textures.len());
}
