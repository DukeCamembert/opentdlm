//! The path from the frontend to the race: two checks against the real `Data\Frontend\lmcds.dat`
//! (68,840 B), read raw.
//!
//! Section 3 of the file (offset `0xF800`): 18 cups of `0x104` B (the block `FUN_1001c7e0` reads
//! into `0x10208740`):
//! - `+0x00` = number of races; race `i` at `+0x04 + i*0x18` (byte `+0` = track);
//! - `+0xF4` (byte) = number of cars; `+0xF5..` = the car numbers.
//!
//! The initial list of *Select Car* (screen 11) comes from cups 0..11 (`FUN_1001f460`).

use std::path::PathBuf;

const SECTION_3: usize = 0xF800;
const CUP: usize = 0x104;
const CUPS: usize = 18;

fn lmcds_bytes() -> Option<Vec<u8>> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    let p = root.join("Data").join("Frontend").join("lmcds.dat");
    std::fs::read(p).ok()
}

fn cup(b: &[u8], k: usize) -> &[u8] {
    &b[SECTION_3 + k * CUP..SECTION_3 + (k + 1) * CUP]
}

#[test]
fn select_car_initial_list_has_12_cars() {
    let Some(b) = lmcds_bytes() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    assert_eq!(b.len(), 68_840, "tamanho do lmcds.dat");
    assert!(SECTION_3 + CUPS * CUP <= b.len());
    let mut cars: Vec<u8> = Vec::new();
    for k in 0..12 {
        let t = cup(&b, k);
        let n = t[0xF4] as usize;
        assert!(n >= 2, "cup {k}: only {n} cars");
        for &c in &t[0xF5..0xF5 + 2] {
            if !cars.contains(&c) {
                cars.push(c);
            }
        }
    }
    cars.sort_unstable();
    eprintln!("NOTE: initial cars = {cars:?}");
    assert_eq!(cars, vec![2, 12, 18, 19, 32, 45, 49, 50, 67, 68, 69, 74]);
}

#[test]
fn cup_tracks_exist_in_frontend_table() {
    let Some(b) = lmcds_bytes() else {
        eprintln!("NOTE: lmcds.dat not found; test skipped.");
        return;
    };
    for k in 0..CUPS {
        let t = cup(&b, k);
        let n = u32::from_le_bytes(t[0..4].try_into().unwrap()) as usize;
        assert!((1..=10).contains(&n), "cup {k}: {n} races");
        let tracks: Vec<u8> = (0..n).map(|i| t[4 + i * 0x18]).collect();
        eprintln!("NOTE: cup {k:2}: {n} races, tracks {tracks:?}");
        for p in tracks {
            assert!((1..=19).contains(&p), "cup {k}: track {p} outside the table 1..19");
        }
    }
}
