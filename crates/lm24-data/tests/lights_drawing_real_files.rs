//! The 8 "light records" of the `.trk` are glyph tables (fonts):
//!
//! - each block has `0x1800` bytes = `224 × 24` (glyphs for characters `0x20..0xFF`) +
//!   `0x300` zero bytes;
//! - the record's flag is the glyph height (the same in all glyphs);
//! - the 4 floats of each glyph are a rectangle `(u0,v0,u1,v1)` in a 256×256 atlas:
//!   `(u1−u0)·256 == width` and `(v1−v0)·256 == height` (±1 px).

use std::path::PathBuf;

use lm24_data::tex::TexFile;
use lm24_data::trk::{TrkFile, LIGHT_COUNT};

const BLOCK: usize = 0x1800;
const GLYPH: usize = 24;
const FIRST: u8 = 0x20;
const LAST: u8 = 0xFF;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn folder_track02() -> Option<PathBuf> {
    let p = game_root()?.join("Data/track02");
    p.is_dir().then_some(p)
}

fn f32_in(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[derive(Debug, Clone, Copy)]
struct Glyph {
    char: u8,
    width: i32,
    height: i32,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    texture: u16,
}

fn glyphs(block: &[u8]) -> Vec<Glyph> {
    let mut out = Vec::new();
    for c in FIRST..=LAST {
        let o = (c - FIRST) as usize * GLYPH;
        if o + GLYPH > block.len() {
            break;
        }
        let width = block[o + 4] as i8 as i32;
        let height = block[o + 5] as i8 as i32;
        if width == 0 && height == 0 {
            continue;
        }
        out.push(Glyph {
            char: c,
            width,
            height,
            u0: f32_in(block, o + 8),
            v0: f32_in(block, o + 12),
            u1: f32_in(block, o + 16),
            v1: f32_in(block, o + 20),
            texture: u16::from_le_bytes([block[o], block[o + 1]]),
        });
    }
    out
}

#[test]
fn light_record_is_one_glyph_table_and_not_one_image_64x96() {
    let Some(folder) = folder_track02() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let trk = TrkFile::open(folder.join("track02.trk")).expect("track02.trk should open");
    assert_eq!(
        trk.light_flags,
        [42, 33, 17, 14, 37, 34, 38, 0],
        "the flags measured in the 14 tracks"
    );

    let mut seen = 0usize;
    for i in 0..LIGHT_COUNT {
        let Some(block) = trk.light_block(i) else {
            continue;
        };
        seen += 1;
        assert_eq!(block.len(), BLOCK, "record {i}");
        let end = 224 * GLYPH;
        assert_eq!(end, 0x1500);
        assert!(
            block[end..].iter().all(|&b| b == 0),
            "record {i}: the final 0x300 bytes should be zero"
        );

        let flag = trk.light_flags[i] as i32;
        let gs = glyphs(block);
        assert!(!gs.is_empty(), "record {i} without glyphs");
        for g in &gs {
            assert_eq!(
                g.height, flag,
                "record {i}: character {:?} has height {} and the flag is {flag}",
                g.char as char, g.height
            );
            assert!(g.width > 0, "width of {:?}", g.char as char);
            assert!(g.u1 > g.u0 && g.v1 > g.v0);
            let w = (g.u1 - g.u0) * 256.0;
            let h = (g.v1 - g.v0) * 256.0;
            assert!(
                (w - g.width as f32).abs() <= 1.5 && (h - g.height as f32).abs() <= 1.5,
                "record {i}: {:?} — UV×256 = {w:.2}×{h:.2}, w/h = {}×{}",
                g.char as char,
                g.width,
                g.height
            );
            assert!(
                (219..=222).contains(&g.texture),
                "record {i}: texture {} outside the set 219..222",
                g.texture
            );
        }
        eprintln!(
            "NOTE: record {i}: flag={flag}, {} glyphs, heights={:?}, textures={:?}",
            gs.len(),
            {
                let mut v: Vec<i32> = gs.iter().map(|g| g.height).collect();
                v.sort_unstable();
                v.dedup();
                v
            },
            {
                let mut v: Vec<u16> = gs.iter().map(|g| g.texture).collect();
                v.sort_unstable();
                v.dedup();
                v
            }
        );
    }
    assert_eq!(seen, 7, "track02 has 7 records present and the 8th missing");

    let block1 = trk.light_block(1).expect("record 1");
    let gs1 = glyphs(block1);
    assert_eq!(gs1.len(), 75, "glyphs of record 1 (flag 33)");
    for c in ['0', '9', 'A', 'Z'] {
        assert!(
            gs1.iter().any(|g| g.char == c as u8),
            "record 1 should have the character {c}"
        );
    }
    let gs0 = glyphs(trk.light_block(0).expect("record 0"));
    assert_eq!(gs0.len(), 14);
    assert!(gs0.iter().all(|g| g.height == 42));

    let tex = TexFile::open(folder.join("track02.tex")).expect("devia abrir o track02.tex");
    for idx in 120..=123 {
        let t = &tex.textures[idx];
        assert_eq!(t.name(), "Composite", "index {idx}");
        assert_eq!((t.width, t.height), (256, 256), "index {idx}");
    }
    eprintln!(
        "NOTE: 0x1800 = 224×24 + 0x300 (zeros); the flag is the height; the UVs point to the 256×256 Composites (indices 120..123)."
    );
}
