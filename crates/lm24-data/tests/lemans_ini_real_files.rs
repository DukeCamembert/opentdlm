//! `Bin\lemans.ini` against the real file: the size `192 + 35×n`, the offsets, the record size and
//! the renderer field.
//!
//! It does not compare bytes: `frontend.dll` rewrites the file on `gameExit`, so the values change
//! when the game is played. The driver name and the keys depend on the player and may make this
//! test fail.

use std::path::PathBuf;

use lm24_data::keydll::{valid_keyboard_code, KEYBOARD_DEFAULTS};
use lm24_data::lemans_ini::{
    file_size, tail_offset, LemansIni, Renderer, BLOCK_SIZE, HEADER_SIZE, NAME_LEN, OFF_ADAPTER,
    OFF_COMMANDS, OFF_MODE, PROFILE_NAME_LEN, TAIL_NAME, TAIL_PROFILE_NAME, TAIL_WORD14, VERSION,
};

fn game_root() -> Option<PathBuf> {
    let root = std::env::var_os("LM24_GAME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Infogrames Games\Le Mans 24 Hours"));
    root.is_dir().then_some(root)
}

fn lemans_ini() -> Option<Vec<u8>> {
    let p = game_root()?.join("Bin").join("lemans.ini");
    if !p.is_file() {
        eprintln!("NOTE: {} does not exist; test skipped.", p.display());
        return None;
    }
    Some(std::fs::read(&p).expect("read Bin\\lemans.ini"))
}

fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

#[test]
fn real_file_structure_is_192_more_35_per_controller() {
    let Some(b) = lemans_ini() else { return };

    let ini = LemansIni::parse(&b).expect("the real lemans.ini must be readable");
    let n = ini.commands.len();

    assert_eq!(
        file_size(n),
        b.len(),
        "the size {} is not 192 + 35×n (n = {n} in the field at 0x7c)",
        b.len()
    );
    assert_eq!(ini.command_count as usize, n);
    assert!(n >= 1, "the file must have at least the keyboard controller");

    assert_eq!(ini.version, VERSION, "the version stamp at 0x00");
    assert!(ini.version_ok());

    assert_eq!(OFF_COMMANDS, HEADER_SIZE);
    assert_eq!(BLOCK_SIZE, 35);
    assert_eq!(tail_offset(n), OFF_COMMANDS + BLOCK_SIZE * n);

    assert_eq!(ini.player_name_raw.len(), NAME_LEN);
    assert_eq!(ini.profile_name_raw.len(), PROFILE_NAME_LEN);
    assert_eq!(TAIL_PROFILE_NAME, TAIL_NAME + NAME_LEN + 4);
    assert_eq!(TAIL_PROFILE_NAME - TAIL_WORD14, 4);
    if n == 2 {
        assert_eq!(tail_offset(n), 0xca);
    }
}

#[test]
fn keys_in_0x98_are_per_code_default() {
    let Some(b) = lemans_ini() else { return };
    let ini = LemansIni::parse(&b).expect("o lemans.ini real");

    let block0 = &b[OFF_COMMANDS..OFF_COMMANDS + BLOCK_SIZE];
    let keys = &block0[20..20 + KEYBOARD_DEFAULTS.len()];
    assert_eq!(keys, ini.commands[0].keys.as_slice());
    for (i, k) in ini.commands[0].keys.iter().enumerate() {
        assert!(
            valid_keyboard_code(*k),
            "code {i} of command 0 ({k:#04x}) is not a valid key code"
        );
    }
    if ini.commands[0].keys != KEYBOARD_DEFAULTS {
        eprintln!(
            "NOTE: this lemans.ini has remapped keys ({:#04x?}) instead of the defaults ({:#04x?})",
            ini.commands[0].keys, KEYBOARD_DEFAULTS
        );
    }
    for (i, v) in [
        ini.commands[0].deadzone_x,
        ini.commands[0].deadzone_y,
        ini.commands[0].sens_x,
        ini.commands[0].sens_y,
        ini.commands[0].ffb_on,
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(*v, 0, "value {i} of controller 0 should be 0");
    }

    assert_eq!(ini.commands[0].keys.len(), 15);
    for (k, c) in ini.commands.iter().enumerate() {
        assert_eq!(c.keys.len(), 15, "controller {k} must have 15 codes");
    }
}

#[test]
fn driver_name_and_from_profile_are_in_tail() {
    let Some(b) = lemans_ini() else { return };
    let ini = LemansIni::parse(&b).expect("o lemans.ini real");

    assert!(!ini.player_name().is_empty(), "the driver name (field at 0xca)");
    assert_eq!(
        ini.profile_name(),
        "default",
        "the profile name (field at 0xee)"
    );

    assert!(ini.player_name_raw.contains(&0));
    let end = ini.player_name_raw.iter().position(|&c| c == 0).unwrap();
    assert!(end + 1 <= NAME_LEN);
    let _ = &ini.player_name_raw[end + 1..];
}

#[test]
fn renderer_field_and_offset_0x04_u32() {
    let Some(b) = lemans_ini() else { return };
    let ini = LemansIni::parse(&b).expect("o lemans.ini real");

    assert_eq!(ini.adapter, u32_at(&b, OFF_ADAPTER));
    assert_eq!(ini.mode, u32_at(&b, OFF_MODE));

    let expected = if ini.adapter == 0 {
        Renderer::Glide
    } else {
        Renderer::D3d
    };
    assert_eq!(ini.renderer(), expected);

    let header = &b[..tail_offset(ini.commands.len())];
    for name in [&b"glide"[..], &b"d3d"[..], &b"GlideDLL"[..], &b"d3dDLL"[..]] {
        assert!(
            !header.windows(name.len()).any(|w| w == name),
            "{:?} should not appear in the header of lemans.ini",
            String::from_utf8_lossy(name)
        );
    }

    eprintln!(
        "NOTE (seen in this installation): adapter = {} (0 = Glide), mode = {}",
        ini.adapter, ini.mode
    );
}

#[test]
fn current_adapter_in_this_install() {
    let Some(b) = lemans_ini() else { return };
    let ini = LemansIni::parse(&b).expect("o lemans.ini real");
    let name = match ini.renderer() {
        Renderer::Glide => "Glide",
        Renderer::D3d => "d3d",
    };
    eprintln!(
        "NOTE: 0x04 holds {} → LoadGraphicsDll would load {name}",
        ini.adapter
    );
    assert_eq!(ini.adapter, u32_at(&b, OFF_ADAPTER));
}
