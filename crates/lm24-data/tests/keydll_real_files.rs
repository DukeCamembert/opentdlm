//! Tests of the player input (`lm24_data::keydll`) against the real files:
//!
//! * `Bin\lemans.ini`, the options file that `frontend.dll` writes (`FUN_10018cf0`,
//!   `0x10018cf6`): per controller, the 5 values + the 15 codes (the key → action table; the
//!   defaults at offset `0x98` are those of `FUN_004016c0`);
//! * the import names of `key.dll`.

use std::path::PathBuf;

use lm24_data::keydll::{
    Profile, ACTIONS, CAR_STEER_ONE, INI_BLOCK_SIZE, JOYSTICK_DEFAULTS,
    KEYBOARD_DEFAULTS, REC_FFB_ON,
};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn read(rel: &str) -> Option<Vec<u8>> {
    let p = game_root()?.join(rel);
    p.is_file().then(|| std::fs::read(&p).expect("read the game file"))
}

/// O `Bin\lemans.ini` real.
fn lemans_ini() -> Option<Vec<u8>> {
    read("Bin/lemans.ini")
}

#[test]
fn lemans_ini_has_15_codes_per_code_default() {
    let Some(b) = lemans_ini() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert!(
        b.len() >= 0xca,
        "lemans.ini has {} bytes; expected at least the 2 controllers",
        b.len()
    );

    let u32_at = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let n_controls = u32_at(0x7c);
    assert!(
        (1..=8).contains(&n_controls),
        "lemans.ini says {n_controls} controllers (expected 1..=8)"
    );
    let in_use = u32_at(0x80);
    assert!(
        (0..n_controls).contains(&in_use),
        "the controller in use ({in_use}) should be in 0..{n_controls}"
    );
    eprintln!("NOTE: lemans.ini has {n_controls} controllers, {in_use} in use");

    let rec0 = &b[0x84..0x84 + INI_BLOCK_SIZE];
    let c0 = Profile::from_ini_block(rec0).expect("the block of controller 0");
    for (i, k) in c0.keys.iter().enumerate() {
        assert!(
            lm24_data::keydll::valid_keyboard_code(*k),
            "code {i} of command 0 ({k:#04x}) is not a valid key code"
        );
    }
    if c0.keys != KEYBOARD_DEFAULTS {
        eprintln!(
            "NOTE: this lemans.ini has remapped keys ({:#04x?}) instead of the defaults ({:#04x?})",
            c0.keys, KEYBOARD_DEFAULTS
        );
    }
    eprintln!(
        "NOTE: controller 0: dead zones {}/{}, sensitivity {}/{}, ffb {}",
        c0.deadzone_x, c0.deadzone_y, c0.sens_x, c0.sens_y, c0.ffb_on
    );

    for c in 1..n_controls as usize {
        let o = 0x84 + c * INI_BLOCK_SIZE;
        assert!(
            b.len() >= o + INI_BLOCK_SIZE,
            "the file is too short for controller {c} (needs {} bytes, has {})",
            o + INI_BLOCK_SIZE,
            b.len()
        );
        let p = Profile::from_ini_block(&b[o..o + INI_BLOCK_SIZE]).expect("the controller block");
        eprintln!(
            "NOTE: controller {c}: dead zones {}/{}, sensitivity {}/{}, ffb {}",
            p.deadzone_x, p.deadzone_y, p.sens_x, p.sens_y, p.ffb_on
        );
    }

    assert_eq!(JOYSTICK_DEFAULTS[4..11].len(), 7);
    assert_eq!(ACTIONS, 15);
}

#[test]
fn lemans_ini_has_driver_name_and_from_car() {
    let Some(b) = lemans_ini() else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    let u32_at = |o: usize| i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
    let n = u32_at(0x7c).max(1) as usize;
    let off_name = 0x84 + n * INI_BLOCK_SIZE;
    let off_tuning = off_name + 0x24;
    assert!(
        b.len() > off_name,
        "the file ({} B) does not reach the driver name ({off_name:#x})",
        b.len()
    );
    let txt = |o: usize| {
        if o >= b.len() {
            return String::new();
        }
        let end = (o..b.len().min(o + 32)).find(|&i| b[i] == 0).unwrap_or(o);
        String::from_utf8_lossy(&b[o..end]).to_string()
    };
    let driver = txt(off_name);
    let tuning = txt(off_tuning);
    eprintln!(
        "NOTE: driver = {driver:?} (offset {off_name:#x}), setup = {tuning:?} (offset {off_tuning:#x}) — with {n} controllers"
    );
    assert!(!driver.is_empty(), "the driver name is empty");
    assert!(
        driver.bytes().all(|c| c.is_ascii_graphic() || c == b' '),
        "the driver name ({driver:?}) has non-printable bytes"
    );
    assert!(!tuning.is_empty(), "the setup name is empty");
    let _ = REC_FFB_ON;
}

#[test]
fn keydll_exports_11_names_that_game_requests() {
    let Some(dll) = read("Bin/keydll.dll") else {
        eprintln!("NOTE: game installation not found; test skipped.");
        return;
    };
    assert_eq!(dll.len(), 65_610, "o tamanho do Bin\\keydll.dll");
    let names = [
        "_key_initDI",
        "_key_exitDI",
        "_key_checkAll",
        "_key_ToUpper",
        "_key_InitRandy",
        "getKeyPress",
        "gettime",
        "ff_AutoCentreGain",
        "ff_RoadGrip",
        "ff_RoughGround",
        "ff_DoEffects",
    ];
    for n in names {
        let pat = n.as_bytes();
        let found = dll.windows(pat.len()).any(|w| w == pat);
        assert!(found, "name {n} is not in Bin\\keydll.dll");
    }
    for n in ["DirectInputCreateA", "timeGetTime"] {
        let pat = n.as_bytes();
        assert!(
            dll.windows(pat.len()).any(|w| w == pat),
            "name {n} is not in Bin\\keydll.dll"
        );
    }
}

#[test]
fn axis_scale_and_from_code() {
    assert_eq!(lm24_data::keydll::AXIS_HALF, 0x800);
    assert_eq!(CAR_STEER_ONE, 0x1000);
    assert_eq!(KEYBOARD_DEFAULTS.len(), ACTIONS);
}
