//! The surface table that `ls.rs` gets from `track02.ls` against the memory of the original game
//! (`0x4bcf6c + kind·0x60`, 12 types, `track02` loaded).
//!
//! `RaceLoadTrackAndCars` zeroes the 12 rows and sets `+0x28 = 0xbb8`; `RunLevelScript`
//! (`SETMATERIAL`) writes the rest. Types 3, 4 and 7 have no `SETMATERIAL` in `track02` and keep
//! that default. Without the installation the test passes with a note.

use std::path::PathBuf;

use lm24_data::ls::LevelScript;

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

/// Game memory, `track02`, per type 0..11.
const WF_00: [i32; 12] = [0, 2867, 3800, 0, 0, 3200, 2867, 0, 3276, 2867, 0, 2457];
const RES_04: [i32; 12] = [613, 1023, 0, 0, 0, 0, 0, 0, 0, 1432, 0, 0];
const SLIP_08: [i32; 12] = [0, 128, 0, 0, 0, 0, 32, 0, 0, 0, 0, 256];
const R_14: [i32; 12] = [64, 256, 64, 0, 0, 128, 96, 0, 196, 196, 64, 196];
const SAF_18: [i32; 12] = [6144, 8192, 4440, 0, 0, 4800, 8192, 0, 20480, 12288, 4096, 4096];
const MAXBF_1C: [i32; 12] = [3930, 3930, 3930, 0, 0, 3930, 3930, 0, 3930, 3930, 3930, 3930];
const NT_28: [i32; 12] = [2867, 819, 409, 3000, 3000, 409, 409, 3000, 2867, 2867, 1638, 409];
const SET: [bool; 12] = [
    true, true, true, false, false, true, true, false, true, true, true, true,
];

#[test]
fn track02_surface_table_matches_with_game_memory() {
    let Some(root) = game_root() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let ls = LevelScript::open(root.join("Data/track02/track02.ls")).expect("track02.ls");
    let sup = ls.surface_tables();
    let mat = ls.material_fields();
    let res = ls.resistances_q12();
    let cont = ls.contact_materials();
    for t in 0..12 {
        if !SET[t] {
            assert_eq!(NT_28[t], 0xbb8);
            assert_eq!(mat[t].threshold, NT_28[t], "type {t}: default 0xbb8");
            assert_eq!(mat[t].wf, 0, "type {t}: WF without SETMATERIAL");
            continue;
        }
        assert_eq!(sup[t].grip, WF_00[t], "WF +0x00, type {t}");
        assert_eq!(mat[t].wf, WF_00[t], "WF +0x00 (material fields), type {t}");
        assert_eq!(cont[t].sum_a18b88 as i32, WF_00[t], "WF +0x00 (contact), type {t}");
        assert_eq!(sup[t].gap, SAF_18[t], "SAF +0x18, type {t}");
        assert_eq!(res[t], RES_04[t], "Res +0x04, type {t}");
        assert_eq!(sup[t].effort, SLIP_08[t], "Slip +0x08, type {t}");
        assert_eq!(mat[t].roughness, R_14[t], "R +0x14, type {t}");
        assert_eq!(cont[t].max_friction as i32, MAXBF_1C[t], "MaxBF +0x1c, type {t}");
        assert_eq!(mat[t].threshold, NT_28[t], "NT +0x28, type {t}");
    }
}
