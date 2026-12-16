//! What `ReadTrackMeshRecords` does with the material table and what `FUN_0047b620` animates,
//! against the real `.trk` files.
//!
//! The loader multiplies the material colour by 4 and saturates, so the field is not a 6-bit
//! colour; and a material is only animated when its region code (`+0x1b`) passes the gate `< 0x20`
//! and its bit is set in the animation table.

use std::path::PathBuf;


pub const READ_TRACK_MESH_RECORDS: u32 = 0x0045_5fa0;
pub const SITE_ANIMATION_LIST: u32 = 0x0045_61b2;
pub const FUN_0047B620: u32 = 0x0047_b620;
pub const LIST_ANIMATED_MATERIALS: u32 = 0x006f_b990;
pub const ANIMATION_SPEEDS: u32 = 0x006f_b790;
pub const BIT_TABLE: u32 = 0x004a_7900;

pub const VEL_V_DEFAULT_BITS: u32 = 0xbca0_0000;
pub const VEL_V_DEFAULT: f32 = -0.019_531_25;
pub const REGION_MASK_ANIMATION: u32 = 0x6_0000;
pub const ANIMATION_REGION_17: usize = 17;
pub const ANIMATION_REGION_18: usize = 18;
pub const OFF_REGION_CODE: usize = 0x1b;
pub const REGION_CODE_MAX: u8 = 0x20;
pub const COLOR_6_BITS_MAX: u8 = 0x3f;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn track_trk_files() -> Option<Vec<PathBuf>> {
    let root = game_root()?;
    let mut out = Vec::new();
    for e in std::fs::read_dir(root.join("Data")).ok()?.flatten() {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
        if !name.starts_with("track") {
            continue;
        }
        let trk = dir.join(format!("{name}.trk"));
        if trk.is_file() {
            out.push(trk);
        }
    }
    out.sort();
    (!out.is_empty()).then_some(out)
}

fn region_codes(trk: &lm24_data::trk::TrkFile) -> Vec<u8> {
    trk.materials()
        .iter()
        .map(|m| m.raw[OFF_REGION_CODE])
        .collect()
}

#[test]
fn region_code_in_0x1b_lives_in_bit_table() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: no game installation; test skipped.");
        return;
    };
    let mut total = 0usize;
    let mut min = u8::MAX;
    let mut max = 0u8;
    for path in &files {
        let trk = lm24_data::trk::TrkFile::open(path).expect("opens the .trk");
        let codes = region_codes(&trk);
        let name = path.file_name().unwrap().to_string_lossy();
        for &c in &codes {
            assert!(
                c < REGION_CODE_MAX,
                "{name}: the region code +0x1b = {c:#04x} does not fit the gate `< 0x20` (the bit table `{BIT_TABLE:#010x}` has only 32 entries)"
            );
            min = min.min(c);
            max = max.max(c);
        }
        total += codes.len();
    }
    assert!(total > 0, "no material read");
    eprintln!(
        "NOTE: {total} materials in the {} .trk; +0x1b ∈ [{min}..={max}] (the gate is < {REGION_CODE_MAX}).",
        files.len()
    );
}

#[test]
fn animation_17_regions_and_18_are_rare() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: no game installation; test skipped.");
        return;
    };
    let mut r17 = 0usize;
    let mut r18 = 0usize;
    let mut by_track = Vec::new();
    for path in &files {
        let trk = lm24_data::trk::TrkFile::open(path).expect("opens the .trk");
        let mut a = 0usize;
        let mut b = 0usize;
        for c in region_codes(&trk) {
            let bit = 1u32 << c;
            if bit & REGION_MASK_ANIMATION == 0 {
                continue;
            }
            if c as usize == ANIMATION_REGION_17 {
                a += 1;
            } else if c as usize == ANIMATION_REGION_18 {
                b += 1;
            }
        }
        r17 += a;
        r18 += b;
        by_track.push(format!(
            "{}:{a}+{b}",
            path.file_name().unwrap().to_string_lossy()
        ));
    }
    assert_eq!(
        (r17, r18),
        (0, 4),
        "measured: region 17 = {r17}, region 18 = {r18} (per track: {})",
        by_track.join(" ")
    );
    eprintln!(
        "NOTE: materials in the animation gate (`{LIST_ANIMATED_MATERIALS:#010x}`, appended at {SITE_ANIMATION_LIST:#010x}): region 17 = {r17}, 18 = {r18}."
    );
}

#[test]
fn material_color_is_not_always_from_six_bits() {
    let Some(files) = track_trk_files() else {
        eprintln!("NOTE: no game installation; test skipped.");
        return;
    };
    let mut total = 0usize;
    let mut above = 0usize;
    let mut white = 0usize;
    for path in &files {
        let trk = lm24_data::trk::TrkFile::open(path).expect("opens the .trk");
        for m in trk.materials() {
            total += 1;
            let c = m.color();
            if c.iter().any(|&b| b > COLOR_6_BITS_MAX) {
                above += 1;
                if c == [0xff, 0xff, 0xff] {
                    white += 1;
                }
            }
        }
    }
    assert_eq!(
        (total, above, white),
        (1993, 105, 64),
        "measured: {above} of {total} materials with colour > {COLOR_6_BITS_MAX:#04x} ({white} white)"
    );
    eprintln!(
        "NOTE: {above}/{total} materials have colour > {COLOR_6_BITS_MAX:#04x} ({white} are 255,255,255) ⇒ the field is not 6 bits; the loader's ×4 saturates."
    );
}

#[test]
fn uvs_scroll_constants() {
    assert_eq!(
        f32::from_bits(VEL_V_DEFAULT_BITS),
        VEL_V_DEFAULT,
        "0x{VEL_V_DEFAULT_BITS:08x} must be −0.01953125 (= −1.25 / 64)"
    );
    assert_eq!(VEL_V_DEFAULT_BITS >> 31, 1, "negative");
    assert_eq!((VEL_V_DEFAULT_BITS >> 23) & 0xff, 121, "exponent");
    assert_eq!(VEL_V_DEFAULT_BITS & 0x7f_ffff, 0x20_0000, "mantissa 1.25");
    assert_eq!(
        REGION_MASK_ANIMATION,
        (1u32 << ANIMATION_REGION_17) | (1u32 << ANIMATION_REGION_18)
    );
    assert_eq!(FUN_0047B620, 0x0047_b620);
    assert_eq!(READ_TRACK_MESH_RECORDS, 0x0045_5fa0);
    assert_eq!(ANIMATION_SPEEDS, 0x006f_b790);
}
