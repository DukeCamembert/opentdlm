//! Tests of `.tex` against the real files. Without the installation they pass with a note.
//! `Data\lmcars\lmcars.tex` (car textures) has its own tests.

use std::path::PathBuf;

use lm24_data::tex::{TexFile, TexFormat};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

/// The `Data\trackNN\trackNN.tex` of the installation.
fn track_tex_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    let data = root.join("Data");
    for e in std::fs::read_dir(&data).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("track") {
            continue;
        }
        let tex = dir.join(format!("{name}.tex"));
        if tex.is_file() {
            out.push(tex);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

#[test]
fn every_track_tex_parses_exactly() {
    let Some(files) = track_tex_files() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    for p in &files {
        let tex = TexFile::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(!tex.textures.is_empty(), "{}: no textures", p.display());
        assert_eq!(tex.version, 1);
    }
    eprintln!(
        "NOTE: {} track .tex files parsed (exact end).",
        files.len()
    );
}

#[test]
fn track02_header_matches_docs() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let tex =
        TexFile::open(root.join("Data/track02/track02.tex")).expect("track02.tex should open");
    assert_eq!(tex.textures.len(), 157);
    assert_eq!(tex.textures[0].name(), "OHTREE1.CEL");
    assert_eq!(tex.textures[0].format, TexFormat::Index8);
    assert_eq!((tex.textures[0].width, tex.textures[0].height), (128, 256));
    assert_eq!(tex.textures[0].data_size, 43680);
}

#[test]
fn base_level_decodes_for_known_formats() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let tex =
        TexFile::open(root.join("Data/track02/track02.tex")).expect("track02.tex should open");
    let mut decoded = 0usize;
    for t in &tex.textures {
        if t.format.bits().is_some() {
            let rgba = tex
                .decode_base_rgba8(t)
                .unwrap_or_else(|| panic!("could not decode '{}'", t.name()));
            assert_eq!(rgba.len(), t.width as usize * t.height as usize * 4);
            decoded += 1;
        }
    }
    assert!(decoded > 0);
    eprintln!("NOTE: {decoded} textures decoded to RGBA8.");
}

#[test]
fn composite_textures_are_empty_and_real_ones_have_data() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let tex =
        TexFile::open(root.join("Data/track02/track02.tex")).expect("track02.tex should open");

    let tree = tex
        .textures
        .iter()
        .find(|t| t.name() == "OHTREE1.CEL")
        .expect("OHTREE1.CEL should exist");
    assert!(tex.base_level_has_data(tree), "OHTREE1.CEL should have data");

    assert!(
        tex.textures
            .iter()
            .any(|t| t.name() == "Composite" && t.width == 256 && !tex.base_level_has_data(t)),
        "expected at least one all-zero 256x256 Composite"
    );

    let usable = tex
        .textures
        .iter()
        .filter(|t| {
            t.format.bits().is_some()
                && tex.base_level_has_data(t)
                && !t.name().to_ascii_lowercase().contains("composite")
        })
        .count();
    assert!(usable > 0, "expected usable (non-Composite) textures");
    println!("NOTE: {usable} usable (non-Composite) textures in track02.");
}


fn crc32(d: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in d {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
        }
    }
    !c
}

fn write_png(path: &std::path::Path, w: u32, h: u32, rgba: &[u8]) {
    let mut raw = Vec::new();
    for y in 0..h as usize {
        raw.push(0);
        raw.extend_from_slice(&rgba[y * w as usize * 4..(y + 1) * w as usize * 4]);
    }
    let mut z = vec![0x78, 0x01];
    let mut chunks = raw.chunks(65535).peekable();
    while let Some(c) = chunks.next() {
        z.push(u8::from(chunks.peek().is_none()));
        z.extend_from_slice(&(c.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
        z.extend_from_slice(c);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &x in &raw {
        a = (a + u32::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut chunk = |kind: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut k = kind.to_vec();
        k.extend_from_slice(data);
        out.extend_from_slice(&k);
        out.extend_from_slice(&crc32(&k).to_be_bytes());
    };
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &ihdr);
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    std::fs::write(path, out).unwrap();
}

#[test]
fn composite_report_and_png_dump() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/composite");
    std::fs::create_dir_all(&dir).unwrap();
    for track in ["track07", "track02"] {
        let Ok(tex) = TexFile::open(root.join(format!("Data/{track}/{track}.tex"))) else {
            eprintln!("NOTE: {track}.tex missing");
            continue;
        };
        for (i, t) in tex.textures.iter().enumerate() {
            if t.name() != "Composite" {
                continue;
            }
            let d = tex.texture_data(t);
            let nz = d.iter().filter(|&&b| b != 0).count();
            eprintln!(
                "COMPOSITE {track} #{i}: {}x{} fmt={} flag={} size={} key={:#x} pal={:#x} nonzero={nz}",
                t.width, t.height, t.format_raw, t.data_flag, t.data_size, t.color_key, t.palette_index
            );
            if nz > 0 {
                if let Some(rgba) = tex.decode_base_rgba8(t) {
                    write_png(
                        &dir.join(format!("{track}_{i}.png")),
                        t.width,
                        t.height,
                        &rgba,
                    );
                }
            }
        }
    }
}
