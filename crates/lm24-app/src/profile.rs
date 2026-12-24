//! The saved options and the first start.
//!
//! The original keeps its options in `Bin\lemans.ini`: it reads the file at start-up after the
//! defaults (`FUN_10019140` → `FUN_100186d0`), goes to screen 36 when there is none
//! (`FUN_10025e80`) and writes it on exit (`FUN_10018cf0`).
//!
//! The rewrite does the same with its own file, in the same format, at `%LOCALAPPDATA%\Le Mans 24
//! Hours\profile\lemans.ini`; it never writes to the game installation. The options that the
//! original does not have go to `improvements.ini`, next to it.
//!
//! The block of 11 `u32` (`0x50`, `+0x20e64`): the first 8 are `Game::adjustments`
//! (`Game::tuning_block`; always the player's, an improvement: the original wrote the one the race
//! imposes). The fields the rewrite does not use yet (the last 3 `u32` of the block, the other
//! controllers, the profile name, …) pass through unchanged from the file read to the one written.

use std::path::{Path, PathBuf};

use bevy::prelude::Resource;
use lm24_data::keydll::{Profile, INI_BLOCK_SIZE};
use lm24_data::lemans_ini::{
    file_size, tail_offset, LemansIni, BLOCK_DWORDS, NAME_LEN, OFF_ADAPTER, OFF_BLOCK,
    OFF_COMMANDS, OFF_COMMAND_COUNT, OFF_COMMAND_CURRENT, OFF_ENTRY0, OFF_ENTRY1, OFF_KIND,
    OFF_MODE, OFF_OPTIONS, OFF_PROFILE_INDEX, OFF_TUNING, OFF_VERSION, OPTIONS, PROFILE_NAME_LEN,
    TAIL_FLAG, TAIL_NAME, TAIL_PROFILE_NAME, TAIL_STAMP, TAIL_WORD14, VERSION,
};
use lm24_engine::input::Mapping;
use lm24_engine::frontend::{self, Menus};

/// The variable that chooses another file (used by the tests).
pub const VARIABLE: &str = "LM24_INI";

/// The field of the file (`0x0c + 4×i`) of each of the 8 detail options of screen 8 (`+0x20e1c`,
/// `e20`, …).
const DETAIL_FIELD: [usize; 8] = [0, 1, 2, 4, 5, 6, 7, 8];

/// The size of the name on screen 36 (`DAT_101e2dc0`, 16 B ⇒ 15 characters).
const MAXIMUM_NAME: usize = 15;

/// The options file of the rewrite and what was read from it at start-up.
#[derive(Resource, Debug, Clone)]
pub struct PlayerProfile {
    /// Where it is read and written (`LM24_INI` or `%LOCALAPPDATA%\Le Mans 24
    /// Hours\profile\lemans.ini`).
    pub path: PathBuf,
    /// The file read (`None` = missing or invalid, the case of screen 36).
    pub read: Option<LemansIni>,
    /// Why it was not read (for the log).
    pub reason: Option<String>,
}

impl PlayerProfile {
    /// Opens (only reads) the file at `path`.
    pub fn open(path: PathBuf) -> PlayerProfile {
        match read(&path) {
            Ok(ini) => PlayerProfile {
                path,
                read: Some(ini),
                reason: None,
            },
            Err(e) => PlayerProfile {
                path,
                read: None,
                reason: Some(e),
            },
        }
    }
}

/// The path of the file: `LM24_INI` if set and not empty, else `%LOCALAPPDATA%\Le Mans 24
/// Hours\profile\lemans.ini`.
pub fn profile_path(variable: Option<&str>) -> PathBuf {
    match variable.map(str::trim) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => lm24_core::game_dir::profile_dir()
            .unwrap_or_else(|| PathBuf::from("profile"))
            .join("lemans.ini"),
    }
}

/// Reads and validates the file. A wrong version is refused (the original deletes it, `0x1001874b`;
/// the rewrite only ignores it).
pub fn read(path: &Path) -> Result<LemansIni, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let ini = LemansIni::parse(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if !ini.version_ok() {
        return Err(format!(
            "{}: version {} (expected {VERSION}) — ignored",
            path.display(),
            ini.version
        ));
    }
    Ok(ini)
}

/// The defaults (`FUN_10019140`): the video detail, *Force 2MB*, the adapter and the volumes.
pub fn apply_defaults(menus: &mut Menus) {
    let o = &mut menus.options;
    o.detail = frontend::VideoDetail::default();
    o.adapter = 0;
    o.mode = crate::menu_video::initial_mode(&o.mode_list(), None);
    o.video.resolution = o.resolution();
    // Improvement: the game opens borderless, at the monitor's resolution.
    o.display_mode = frontend::DisplayMode::Borderless;
    o.sound.sound_volume = 1.0;
    o.sound.music_volume = 1.0;
    o.sound.commentary_volume = 1.0;
    // The channels: the exe's 40 (`0x6eac1c`) only stay without devices; each device enumerated
    // (`FUN_1002c4a0`) sets 32 if it has ≤ 32 free hardware mixing buffers, else 64. The `cpal`
    // outputs have no hardware mixing: 32.
    o.sound.channels = if o.sound.devices.is_empty() { 40 } else { 32 };
}

/// A volume of the file, clamped to `0.0..=1.0` (a `NaN` becomes the default `1.0`).
fn volume(v: f32) -> f32 {
    if v.is_nan() {
        1.0
    } else {
        v.clamp(0.0, 1.0)
    }
}

/// Puts the file in the options (`FUN_100186d0`, which runs after the defaults).
pub fn apply_ini(menus: &mut Menus, ini: &LemansIni) {
    let o = &mut menus.options;
    o.adapter = ini.adapter as usize;
    if !o.adapters.is_empty() && o.adapter >= o.adapters.len() {
        o.adapter = 0;
    }
    o.mode = (ini.mode as usize).min(frontend::MODE_MAXIMUM - 1);
    for (i, &field) in DETAIL_FIELD.iter().enumerate() {
        let maximum = u32::from(frontend::VideoDetail::max_in_file(i));
        o.detail.values[i] = ini.options[field].min(maximum) as u8;
    }
    o.detail.force_2mb = ini.flag != 0;
    // The saved device only counts if it still exists (the outputs of the machine change).
    let device = ini.profile_index as usize;
    if o.sound.devices.is_empty() || device < o.sound.devices.len() {
        o.sound.device = device;
    }
    o.sound.sound_volume = volume(ini.tuning[0]);
    o.sound.music_volume = volume(ini.tuning[1]);
    o.sound.commentary_volume = volume(ini.tuning[2]);
    o.sound.channels = ini.kind;
    let device = o.sound.device;
    if let Some(d) = o.sound.devices.get_mut(device) {
        d.som3d = ini.entry0 != 0;
        d.speakers = ini.entry1.clamp(1, 5) as u8;
    }
    if let Some(keyboard) = ini.command(0) {
        o.control_list = Mapping::from_record(keyboard);
    }
    o.language = (ini.word_14 as usize).min(frontend::LANGUAGES.len() - 1) as u8;
    menus.player_name = field_name(&ini.player_name_raw);
    // The `0x50` block (`+0x20e64`, 11 `u32`): the car tuning.
    menus.game.apply_tuning_block(&ini.block);
}

/// The name of the 32 B field: up to the NUL, in Latin-1, cut to 15 characters.
fn field_name(raw: &[u8]) -> String {
    raw.iter()
        .take_while(|&&c| c != 0)
        .take(MAXIMUM_NAME)
        .map(|&c| c as char)
        .collect()
}

/// The language of `lang.dat` (`..\data\commentary\lang.dat`, read only). It is text
/// (`FUN_10046a80`).
pub fn lang_dat_language(root: &Path) -> Option<u8> {
    let path = root.join("Data").join("commentary").join("lang.dat");
    let text = std::fs::read(path).ok()?;
    let n: i64 = String::from_utf8_lossy(&text).trim().parse().ok()?;
    (0..frontend::LANGUAGES.len() as i64)
        .contains(&n)
        .then_some(n as u8)
}

/// The first start (`FUN_10025e80`): screen 36. With `lang.dat` (`language = Some`) it goes
/// straight to the name.
pub fn enter_in_36(menus: &mut Menus, language: Option<u8>) {
    menus.go_to(frontend::PLAYER_NAME);
    if let Some(i) = language {
        menus.pending_language = i;
        menus.options.language = i;
        menus.writing_name = true;
    }
}

/// The whole start: defaults → file (if any) → else screen 36. Returns the log line.
pub fn start(menus: &mut Menus, profile: &PlayerProfile, root: &Path) -> String {
    apply_defaults(menus);
    let line = match &profile.read {
        Some(ini) => {
            apply_ini(menus, ini);
            format!(
                "profile: read {} — language {}, name {:?}, volumes {:.2}/{:.2}/{:.2}, keys {}; starting on screen {}",
                profile.path.display(),
                menus.options.language,
                menus.player_name,
                menus.options.sound.sound_volume,
                menus.options.sound.music_volume,
                menus.options.sound.commentary_volume,
                crate::menus::map_text(&menus.options.control_list),
                menus.screen
            )
        }
        None => {
            let language = lang_dat_language(root);
            enter_in_36(menus, language);
            format!(
                "profile: no valid file ({}) — first start: screen {} (lang.dat: {:?}, {})",
                profile.reason.as_deref().unwrap_or("?"),
                menus.screen,
                language,
                if menus.writing_name {
                    "straight to the name"
                } else {
                    "flags"
                }
            )
        }
    };
    let install = apply_install_dat(menus, root);
    let improvements = improvement_path(&profile.path);
    if let Ok(t) = std::fs::read_to_string(&improvements) {
        apply_improvements(menus, &t);
    }
    format!(
        "{line}; install.dat: {install}, force 2MB {}; music {:?}",
        menus.options.detail.force_2mb, menus.options.sound.music_origin
    )
}

/// The options that the original does not have (the menu improvements), in a text file next to
/// `lemans.ini`.
pub fn improvement_path(profile: &Path) -> PathBuf {
    profile.with_file_name("improvements.ini")
}

/// The text of that file: one `key=value` per line (`music` = `cd`/`folder`/`app`, `cd_drive` =
/// `auto` or a drive letter, `pause_music` = `yes`/`no`, `display` =
/// `windowed`/`borderless`/`fullscreen`, `hd_sky` = `yes`/`no`, `car_detail_max` = `yes`/`no`,
/// `vsync` = `yes`/`no`, `fps_limit` = `0` for no limit or one of `frontend::FPS_LIMITS`,
/// `interpolation` = `yes`/`no`, `max_draw_distance` = `yes`/`no`), then the saved control maps.
pub fn improvement_text(menus: &Menus) -> String {
    let music = match menus.options.sound.music_origin {
        frontend::MusicOrigin::AudioCd => "cd",
        frontend::MusicOrigin::Folder => "folder",
        frontend::MusicOrigin::MultimediaApp => "app",
    };
    let reader = menus.options.sound.cd_reader.as_deref().unwrap_or("auto");
    let pause = if menus.options.sound.music_pause {
        "yes"
    } else {
        "no"
    };
    let maps = crate::saved_controls::text(&menus.options).replace('\n', "\r\n");
    let display = display_mode_text(menus.options.display_mode);
    let hd_sky = if menus.options.detail.hd_sky { "yes" } else { "no" };
    let car_detail_max = if menus.options.detail.car_maximum { "yes" } else { "no" };
    let vsync = if menus.options.detail.vsync { "yes" } else { "no" };
    let limit = menus.options.detail.fps_limit().unwrap_or(0);
    let interpolation = if menus.options.detail.interpolation { "yes" } else { "no" };
    let max_draw_distance = if menus.options.detail.max_draw_distance { "yes" } else { "no" };
    format!(
        "music={music}\r\ncd_drive={reader}\r\npause_music={pause}\r\ndisplay={display}\r\nhd_sky={hd_sky}\r\ncar_detail_max={car_detail_max}\r\nvsync={vsync}\r\nfps_limit={limit}\r\ninterpolation={interpolation}\r\nmax_draw_distance={max_draw_distance}\r\n{maps}"
    )
}

/// The value of the `display` key.
fn display_mode_text(m: frontend::DisplayMode) -> &'static str {
    match m {
        frontend::DisplayMode::Windowed => "windowed",
        frontend::DisplayMode::Borderless => "borderless",
        frontend::DisplayMode::Fullscreen => "fullscreen",
    }
}

/// The *Display Mode* saved in the text of `improvements.ini` (the last valid `display=` line).
pub fn display_mode_from_text(text: &str) -> Option<frontend::DisplayMode> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("display="))
        .filter_map(|v| frontend::DisplayMode::ALL.into_iter().find(|m| display_mode_text(*m) == v))
        .last()
}

/// The *Display Mode* the window starts in: the one in `improvements.ini` next to `profile`;
/// without it, borderless (the default). With `LM24_RES` (development), windowed at that size.
pub fn start_display_mode(profile: &Path) -> frontend::DisplayMode {
    if crate::menu_video::requested_resolution().is_some() {
        return frontend::DisplayMode::Windowed;
    }
    std::fs::read_to_string(improvement_path(profile))
        .ok()
        .and_then(|t| display_mode_from_text(&t))
        .unwrap_or(frontend::DisplayMode::Borderless)
}

/// Reads the file; unknown keys and wrong values change nothing.
pub fn apply_improvements(menus: &mut Menus, text: &str) {
    if let Some(m) = display_mode_from_text(text) {
        menus.options.display_mode = m;
    }
    for line in text.lines() {
        crate::saved_controls::apply_line(line, &mut menus.options);
        match line.trim().split_once('=') {
            Some(("music", "cd")) => {
                menus.options.sound.music_origin = frontend::MusicOrigin::AudioCd
            }
            Some(("music", "folder")) => {
                menus.options.sound.music_origin = frontend::MusicOrigin::Folder
            }
            Some(("music", "app")) => {
                menus.options.sound.music_origin = frontend::MusicOrigin::MultimediaApp
            }
            Some(("cd_drive", "auto")) => menus.options.sound.cd_reader = None,
            Some(("pause_music", "yes")) => menus.options.sound.music_pause = true,
            Some(("pause_music", "no")) => menus.options.sound.music_pause = false,
            Some(("hd_sky", "yes")) => menus.options.detail.hd_sky = true,
            Some(("hd_sky", "no")) => menus.options.detail.hd_sky = false,
            // Car Detail Max (improvement): the original field stays High.
            Some(("car_detail_max", "yes")) => {
                menus.options.detail.car_maximum = true;
                menus.options.detail.values[frontend::CAR_DETAIL] = frontend::CAR_MAXIMUM - 1;
            }
            Some(("car_detail_max", "no")) => menus.options.detail.car_maximum = false,
            Some(("vsync", "yes")) => menus.options.detail.vsync = true,
            Some(("vsync", "no")) => menus.options.detail.vsync = false,
            Some(("interpolation", "yes")) => menus.options.detail.interpolation = true,
            Some(("interpolation", "no")) => menus.options.detail.interpolation = false,
            Some(("max_draw_distance", "yes")) => menus.options.detail.max_draw_distance = true,
            Some(("max_draw_distance", "no")) => menus.options.detail.max_draw_distance = false,
            Some(("fps_limit", v)) => {
                let wanted = v.parse::<u32>().ok().filter(|n| *n > 0);
                if let Some(i) = frontend::FPS_LIMITS.iter().position(|l| *l == wanted) {
                    menus.options.detail.frame_limit = i as u8;
                }
            }
            Some(("cd_drive", l)) if is_one_drive_letter(l) => {
                menus.options.sound.cd_reader = Some(l.to_ascii_uppercase())
            }
            _ => {}
        }
    }
}

/// `A:`..`Z:` (the value of `cd_drive`).
fn is_one_drive_letter(l: &str) -> bool {
    let b = l.as_bytes();
    b.len() == 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
}

/// `install.dat` (`..\data\install.dat`), read in `FUN_100196a0` after the defaults.
pub fn apply_install_dat(menus: &mut Menus, root: &Path) -> bool {
    let exists = root.join("Data").join("install.dat").is_file();
    if exists {
        menus.options.detail.force_2mb = !menus.options.install;
    }
    exists
}

/// The default file (to save when none was read): the header with the defaults and one controller,
/// the keyboard. The defaults are those of `FUN_10019140` (the 10 options, device 0, the volumes
/// 1.0, the `0x50` block = `1, 1.0, 1, 0, 0, 1, 1, 0, 0, 142, 630`) and, where it does not write,
/// those of the exe's `Globals_BEGIN` (`+0x20e70`/`+0x20e84` = 0; the 3D `0x6e9718 = 0` and the
/// speakers `0x6e972c = 4` of device 0). The stamp `DAT_10095584` starts at 1 (`.data`). The
/// channels are rewritten by [`options_ini`] from the options.
fn ini_per_default() -> LemansIni {
    LemansIni {
        version: VERSION,
        adapter: 0,
        mode: 0,
        options: [1, 1, 1, 1, 1, 1, 2, 1, 1, 0],
        profile_index: 0,
        tuning: [1.0; 3],
        kind: 32,
        entry0: 0,
        entry1: 4,
        block: [1, 1.0f32.to_bits(), 1, 0, 0, 1, 1, 0, 0, 142, 630],
        command_count: 1,
        command_current: 0,
        commands: vec![Profile::keyboard()],
        player_name_raw: [0; NAME_LEN],
        word_14: 0,
        profile_name_raw: {
            let mut p = [0u8; PROFILE_NAME_LEN];
            p[..7].copy_from_slice(b"default");
            p
        },
        stamp: 1,
        flag: 1,
    }
}

/// The options → the file. Starts from the one read (`base`) so that the fields the rewrite does
/// not use pass through.
pub fn options_ini(menus: &Menus, base: Option<&LemansIni>) -> LemansIni {
    let mut ini = base.cloned().unwrap_or_else(ini_per_default);
    let o = &menus.options;
    ini.version = VERSION;
    ini.adapter = o.adapter as u32;
    ini.mode = o.mode as u32;
    for (i, &field) in DETAIL_FIELD.iter().enumerate() {
        ini.options[field] = o.detail.values[i] as u32;
    }
    ini.flag = o.detail.force_2mb as u32;
    ini.profile_index = o.sound.device as u32;
    ini.tuning = [
        o.sound.sound_volume,
        o.sound.music_volume,
        o.sound.commentary_volume,
    ];
    ini.kind = o.sound.channels;
    if let Some(d) = o.sound.device() {
        ini.entry0 = d.som3d as u32;
        ini.entry1 = d.speakers as u32;
    }
    // The keyboard is controller 0: the 5 values of the block (dead zones, …) and the 15 keys.
    let keyboard = o.control_list.to_record();
    match ini.commands.first_mut() {
        Some(c) => {
            c.deadzone_x = keyboard.deadzone_x;
            c.deadzone_y = keyboard.deadzone_y;
            c.sens_x = keyboard.sens_x;
            c.sens_y = keyboard.sens_y;
            c.ffb_on = keyboard.ffb_on;
            c.keys = keyboard.keys;
        }
        None => ini.commands.push(keyboard),
    }
    ini.command_count = ini.commands.len() as u32;
    ini.stamp = o.sound.commentary_on() as u32;
    ini.word_14 = o.language as u32;
    // The `0x50` block: the 8 tuning fields the rewrite has (`+0x20e84/88/8c` stay as read).
    ini.block[..8].copy_from_slice(&menus.game.tuning_block());
    // The name: like the original's `strcpy` (`FUN_10046a80`), the name + NUL are written and the
    // rest of the field stays.
    let name: Vec<u8> = menus
        .player_name
        .chars()
        .take(MAXIMUM_NAME)
        .map(|c| if (c as u32) < 0x100 { c as u8 } else { b'?' })
        .collect();
    ini.player_name_raw[..name.len()].copy_from_slice(&name);
    ini.player_name_raw[name.len()] = 0;
    ini
}

fn put_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn put_f32(b: &mut [u8], off: usize, v: f32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

/// The writer (the mirror of `LemansIni::parse`; the order of `FUN_10018cf0`).
pub fn ini_bytes(ini: &LemansIni) -> Vec<u8> {
    let n = ini.commands.len();
    let mut b = vec![0u8; file_size(n)];
    put_f32(&mut b, OFF_VERSION, ini.version);
    put_u32(&mut b, OFF_ADAPTER, ini.adapter);
    put_u32(&mut b, OFF_MODE, ini.mode);
    for i in 0..OPTIONS {
        put_u32(&mut b, OFF_OPTIONS + 4 * i, ini.options[i]);
    }
    put_u32(&mut b, OFF_PROFILE_INDEX, ini.profile_index);
    for (i, &t) in ini.tuning.iter().enumerate() {
        put_f32(&mut b, OFF_TUNING + 4 * i, t);
    }
    put_u32(&mut b, OFF_KIND, ini.kind);
    put_u32(&mut b, OFF_ENTRY0, ini.entry0);
    put_u32(&mut b, OFF_ENTRY1, ini.entry1);
    for i in 0..BLOCK_DWORDS {
        put_u32(&mut b, OFF_BLOCK + 4 * i, ini.block[i]);
    }
    put_u32(&mut b, OFF_COMMAND_COUNT, n as u32);
    put_u32(&mut b, OFF_COMMAND_CURRENT, ini.command_current);
    for (k, c) in ini.commands.iter().enumerate() {
        let mut block = [0u8; INI_BLOCK_SIZE];
        c.write_ini_block(&mut block);
        let off = OFF_COMMANDS + INI_BLOCK_SIZE * k;
        b[off..off + INI_BLOCK_SIZE].copy_from_slice(&block);
    }
    let tail = tail_offset(n);
    b[tail + TAIL_NAME..tail + TAIL_NAME + NAME_LEN].copy_from_slice(&ini.player_name_raw);
    put_u32(&mut b, tail + TAIL_WORD14, ini.word_14);
    b[tail + TAIL_PROFILE_NAME..tail + TAIL_PROFILE_NAME + PROFILE_NAME_LEN]
        .copy_from_slice(&ini.profile_name_raw);
    put_u32(&mut b, tail + TAIL_STAMP, ini.stamp);
    put_u32(&mut b, tail + TAIL_FLAG, ini.flag);
    b
}

/// Saves the options to the profile path (creates the folder if missing). Refuses to write inside a
/// game installation.
pub fn save(profile: &PlayerProfile, menus: &Menus) -> Result<usize, String> {
    let path = &profile.path;
    if let Some(folder) = path.parent() {
        if folder.join("lemans.exe").exists() {
            return Err(format!(
                "{}: this is the game folder, not written",
                path.display()
            ));
        }
        if !folder.as_os_str().is_empty() {
            std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        }
    }
    let bytes = ini_bytes(&options_ini(menus, profile.read.as_ref()));
    std::fs::write(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let improvements = improvement_path(path);
    std::fs::write(&improvements, improvement_text(menus))
        .map_err(|e| format!("{}: {e}", improvements.display()))?;
    Ok(bytes.len())
}

/// Saves and logs it (`when` = entering the race / on exit).
pub fn save_and_say(profile: &PlayerProfile, menus: &Menus, when: &str) {
    match save(profile, menus) {
        Ok(n) => println!(
            "profile: saved {} ({n} B) at {when} — language {}, name {:?}",
            profile.path.display(),
            menus.options.language,
            menus.player_name
        ),
        Err(e) => println!("profile: NOT saved at {when} — {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_engine::input::Binding;

    #[test]
    fn display_mode_is_saved_and_read() {
        let mut m = Menus::new();
        apply_defaults(&mut m);
        assert_eq!(m.options.display_mode, frontend::DisplayMode::Borderless, "the default");
        for mode in frontend::DisplayMode::ALL {
            m.options.display_mode = mode;
            let text = improvement_text(&m);
            assert_eq!(display_mode_from_text(&text), Some(mode), "{text}");
            let mut read = Menus::new();
            apply_improvements(&mut read, &text);
            assert_eq!(read.options.display_mode, mode);
        }
        assert_eq!(display_mode_from_text("display=junk\r\n"), None);
    }

    #[test]
    fn cd_reader_reads_if_from_improvements_ini() {
        let mut m = Menus::new();
        apply_improvements(&mut m, "cd_drive=j:\r\n");
        assert_eq!(m.options.sound.cd_reader.as_deref(), Some("J:"));
        assert!(improvement_text(&m).contains("cd_drive=J:"));
        apply_improvements(&mut m, "cd_drive=junk\r\n");
        assert_eq!(m.options.sound.cd_reader.as_deref(), Some("J:"), "a wrong value changes nothing");
        apply_improvements(&mut m, "cd_drive=auto\r\n");
        assert_eq!(m.options.sound.cd_reader, None);
        assert!(improvement_text(&m).contains("cd_drive=auto"));
    }

    #[test]
    fn car_detail_max_is_read_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(m.options.detail.car_maximum, "on by default");
        // Without the key (an older improvements ini) Max stays, even with lemans.ini at Low.
        m.options.detail.values[frontend::CAR_DETAIL] = 0;
        apply_improvements(&mut m, "hd_sky=no\r\n");
        assert_eq!(m.options.detail.text(frontend::CAR_DETAIL), "Max");
        apply_improvements(&mut m, "car_detail_max=no\r\n");
        assert_eq!(m.options.detail.text(frontend::CAR_DETAIL), "Low");
        apply_improvements(&mut m, "car_detail_max=yes\r\n");
        assert_eq!(m.options.detail.text(frontend::CAR_DETAIL), "Max");
        assert_eq!(m.options.detail.values[frontend::CAR_DETAIL], 2, "lemans.ini stays High");
        assert!(improvement_text(&m).contains("car_detail_max=yes"));
        apply_improvements(&mut m, "car_detail_max=no\r\n");
        assert_eq!(m.options.detail.text(frontend::CAR_DETAIL), "High");
    }

    #[test]
    fn vsync_and_the_limit_are_read_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(!m.options.detail.vsync, "off by default (the original)");
        assert_eq!(m.options.detail.fps_limit(), None, "no limit by default (the original)");
        assert!(improvement_text(&m).contains("vsync=no\r\nfps_limit=0\r\n"));
        apply_improvements(&mut m, "vsync=yes\r\nfps_limit=144\r\n");
        assert!(m.options.detail.vsync);
        assert_eq!(m.options.detail.fps_limit(), Some(144));
        assert!(improvement_text(&m).contains("vsync=yes\r\nfps_limit=144\r\n"));
        apply_improvements(&mut m, "fps_limit=97\r\n");
        assert_eq!(m.options.detail.fps_limit(), Some(144), "a value not in the list is ignored");
        apply_improvements(&mut m, "vsync=no\r\nfps_limit=0\r\n");
        assert!(!m.options.detail.vsync);
        assert_eq!(m.options.detail.fps_limit(), None);
    }

    #[test]
    fn interpolation_is_read_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(m.options.detail.interpolation, "on by default");
        assert!(improvement_text(&m).contains("fps_limit=0\r\ninterpolation=yes\r\n"));
        apply_improvements(&mut m, "interpolation=no\r\n");
        assert!(!m.options.detail.interpolation);
        assert!(improvement_text(&m).contains("interpolation=no\r\n"));
        apply_improvements(&mut m, "interpolation=maybe\r\n");
        assert!(!m.options.detail.interpolation, "an unknown value leaves it as it is");
        apply_improvements(&mut m, "interpolation=yes\r\n");
        assert!(m.options.detail.interpolation);
    }

    #[test]
    fn max_draw_distance_is_read_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(m.options.detail.max_draw_distance, "on by default");
        assert!(improvement_text(&m).contains("interpolation=yes\r\nmax_draw_distance=yes\r\n"));
        apply_improvements(&mut m, "max_draw_distance=no\r\n");
        assert!(!m.options.detail.max_draw_distance);
        assert!(improvement_text(&m).contains("max_draw_distance=no\r\n"));
        apply_improvements(&mut m, "max_draw_distance=maybe\r\n");
        assert!(!m.options.detail.max_draw_distance, "an unknown value leaves it as it is");
        apply_improvements(&mut m, "max_draw_distance=yes\r\n");
        assert!(m.options.detail.max_draw_distance);
    }

    #[test]
    fn hd_sky_is_read_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(!m.options.detail.hd_sky, "off by default (the original)");
        apply_improvements(&mut m, "hd_sky=yes\r\n");
        assert!(m.options.detail.hd_sky);
        assert!(improvement_text(&m).contains("hd_sky=yes"));
        apply_improvements(&mut m, "hd_sky=no\r\n");
        assert!(!m.options.detail.hd_sky);
    }

    #[test]
    fn music_pause_reads_if_from_improvements_ini() {
        let mut m = Menus::new();
        assert!(m.options.sound.music_pause, "on by default");
        apply_improvements(&mut m, "pause_music=no\r\n");
        assert!(!m.options.sound.music_pause);
        assert!(improvement_text(&m).contains("pause_music=no"));
        apply_improvements(&mut m, "pause_music=yes\r\n");
        assert!(m.options.sound.music_pause);
    }

    fn temporary(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("lm24-r18-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder.join("sub").join("lemans.ini")
    }

    fn changed_menus() -> Menus {
        let mut m = Menus::new();
        apply_defaults(&mut m);
        m.options.language = 5;
        m.player_name = "Joao".into();
        m.options.sound.sound_volume = 0.25;
        m.options.sound.music_volume = 0.5;
        m.options.sound.commentary_volume = 0.0;
        m.options.sound.channels = 16;
        m.options.sound.music_origin = frontend::MusicOrigin::Folder;
        m.options.sound.cd_reader = Some("J:".into());
        m.options.sound.music_pause = false;
        m.options.detail.values[5] = 0; // Car Detail Low
        m.options.detail.car_maximum = false; // (Max starts on)
        m.options.detail.values[7] = 0; // Track Light Single
        m.options.detail.force_2mb = false;
        m.options.mode = 3;
        m.options.control_list.bindings[0] = Binding::Key(0x10);
        m.options.control_list.bindings[14] = Binding::Nothing;
        m
    }

    #[test]
    fn path_and_variable_or_user_folder() {
        assert_eq!(
            profile_path(Some("C:\\x\\y.ini")),
            PathBuf::from("C:\\x\\y.ini")
        );
        let p = profile_path(None);
        assert!(
            p.ends_with("profile/lemans.ini") || p.ends_with("profile\\lemans.ini"),
            "{p:?}"
        );
        if let Some(base) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            assert_eq!(p, PathBuf::from(base).join("Le Mans 24 Hours").join("profile").join("lemans.ini"));
        }
        assert!(
            !p.starts_with(Path::new(env!("CARGO_MANIFEST_DIR"))),
            "the executable must not depend on the folder where it was built"
        );
        assert_eq!(profile_path(Some("  ")), p, "empty = no variable");
    }

    #[test]
    fn writer_and_reader_mirror() {
        let ini = options_ini(&changed_menus(), None);
        let bytes = ini_bytes(&ini);
        assert_eq!(bytes.len(), file_size(1));
        let read = LemansIni::parse(&bytes).expect("the reader accepts what the writer makes");
        assert_eq!(read, ini);
        assert!(read.version_ok());
        assert_eq!(read.player_name(), "Joao");
        assert_eq!(read.word_14, 5);
        assert_eq!(read.stamp, 0, "commentary at 0 => off");
        assert_eq!(read.flag, 0);
        assert_eq!(read.options, [1, 1, 1, 1, 1, 1, 0, 1, 0, 0]);
        assert_eq!(read.command(0).unwrap().keys[0], 0x10);
        assert_eq!(read.command(0).unwrap().keys[14], 0xFF);
    }

    #[test]
    fn save_and_read_from_same_options() {
        let path = temporary("round trip");
        let before = changed_menus();
        let profile = PlayerProfile {
            path: path.clone(),
            read: None,
            reason: None,
        };
        let n = save(&profile, &before).expect("saves (and creates the folder)");
        assert_eq!(n, file_size(1));

        let open = PlayerProfile::open(path.clone());
        assert!(open.read.is_some(), "{:?}", open.reason);
        let mut after = Menus::new();
        let line = start(&mut after, &open, Path::new("no-installation"));
        assert!(line.contains("read"), "{line}");
        assert_eq!(
            after.screen,
            frontend::MAIN_MENU,
            "with a valid file, screen 0"
        );
        assert_eq!(after.options, before.options);
        assert_eq!(after.player_name, "Joao");
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn unknown_fields_pass_intact() {
        let mut base = ini_per_default();
        base.block[9] = 777;
        base.commands.push(Profile::keyboard());
        base.commands[1].keys[0] = 0x42;
        base.command_count = 2;
        base.player_name_raw[..10].copy_from_slice(b"Duke\0HNYX\0");
        let mut m = Menus::new();
        apply_ini(&mut m, &base);
        assert_eq!(m.player_name, "Duke", "the garbage after the NUL does not come in");
        m.player_name = "Al".into();
        let new = options_ini(&m, Some(&base));
        assert_eq!(new.block[9], 777);
        assert_eq!(new.commands.len(), 2);
        assert_eq!(new.commands[1].keys[0], 0x42);
        assert_eq!(&new.player_name_raw[..10], b"Al\0e\0HNYX\0");
        assert_eq!(LemansIni::parse(&ini_bytes(&new)).unwrap(), new);
    }

    /// The `0x50` block: `FUN_100186d0` puts it into the tuning and `FUN_10018cf0` writes it back.
    #[test]
    fn tuning_comes_from_block_and_goes_back() {
        let mut base = ini_per_default();
        base.block = [3, 0.9f32.to_bits(), 2, 1, 1, 0, 0, 1, 0, 142, 630];
        let mut m = Menus::new();
        apply_ini(&mut m, &base);
        assert_eq!(m.game.adjustments.tires, frontend::Tires::Rain);
        assert_eq!(m.game.adjustments.box_, frontend::Transmission::Manual);
        assert_eq!(options_ini(&m, Some(&base)).block, base.block);
        m.game.adjustments.downforce = frontend::Downforce::Low;
        assert_eq!(options_ini(&m, Some(&base)).block[2], 0);
    }

    #[test]
    fn without_file_or_with_wrong_version_goes_to_36() {
        let path = temporary("version");
        let has_no = PlayerProfile::open(path.clone());
        assert!(has_no.read.is_none());
        let mut m = Menus::new();
        start(&mut m, &has_no, Path::new("no-installation"));
        assert_eq!(m.screen, frontend::PLAYER_NAME);
        assert!(!m.writing_name, "no lang.dat: the flags");
        assert_eq!(m.options.sound.sound_volume, 1.0, "the defaults of FUN_10019140");

        let mut ini = ini_per_default();
        ini.version = 1.4;
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, ini_bytes(&ini)).unwrap();
        let wrong = PlayerProfile::open(path.clone());
        assert!(wrong.read.is_none());
        assert!(wrong.reason.as_deref().unwrap().contains("version"));
        assert!(path.exists(), "nothing is deleted");
        let _ = std::fs::remove_dir_all(path.parent().unwrap().parent().unwrap());
    }

    #[test]
    fn lang_dat_and_text_and_skips_flags() {
        let root = std::env::temp_dir().join(format!("lm24-r18-{}-lang", std::process::id()));
        let folder = root.join("Data").join("commentary");
        std::fs::create_dir_all(&folder).unwrap();
        for (text, expected) in [("0", Some(0)), ("3\r\n", Some(3)), ("9", None), ("x", None)] {
            std::fs::write(folder.join("lang.dat"), text).unwrap();
            assert_eq!(lang_dat_language(&root), expected, "{text:?}");
        }
        std::fs::write(folder.join("lang.dat"), "4").unwrap();
        let mut m = Menus::new();
        let without = PlayerProfile {
            path: PathBuf::new(),
            read: None,
            reason: None,
        };
        start(&mut m, &without, &root);
        assert_eq!(m.screen, frontend::PLAYER_NAME);
        assert!(m.writing_name, "with lang.dat: straight to the name");
        assert_eq!((m.options.language, m.pending_language), (4, 4));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn install_dat_turns_on_force_2mb_after_file() {
        let root = std::env::temp_dir().join(format!("lm24-r18-{}-install", std::process::id()));
        std::fs::create_dir_all(root.join("Data")).unwrap();
        let mut ini = ini_per_default();
        ini.flag = 0;
        let profile = PlayerProfile {
            path: PathBuf::new(),
            read: Some(ini),
            reason: None,
        };
        let mut m = Menus::new();
        let line = start(&mut m, &profile, &root);
        assert!(!m.options.detail.force_2mb, "without install.dat the file's value stays: {line}");
        std::fs::write(root.join("Data").join("install.dat"), "0").unwrap();
        let mut m = Menus::new();
        let line = start(&mut m, &profile, &root);
        assert!(m.options.detail.force_2mb, "the number does not matter, only that it exists: {line}");
        assert!(line.contains("install.dat: true"), "{line}");
        let mut m = Menus::new();
        m.options.install = true;
        assert!(apply_install_dat(&mut m, &root));
        assert!(!m.options.detail.force_2mb, "= (DAT_101e28f8 == 0)");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn never_saves_in_game_folder() {
        let root = std::env::temp_dir().join(format!("lm24-r18-{}-bin", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("lemans.exe"), b"").unwrap();
        let profile = PlayerProfile {
            path: root.join("lemans.ini"),
            read: None,
            reason: None,
        };
        assert!(save(&profile, &Menus::new()).is_err());
        assert!(!root.join("lemans.ini").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    #[ignore = "reads the game installation (read only)"]
    fn format_matches_with_game_lemans_ini() {
        let root = lm24_core::game_dir::root();
        let path = lm24_core::game_dir::bin_dir(&root).join("lemans.ini");
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("no {} — nothing to check", path.display());
            return;
        };
        let ini = LemansIni::parse(&bytes).expect("the reader accepts the game's file");
        assert_eq!(
            ini_bytes(&ini),
            bytes,
            "the writer reproduces the game's file byte by byte"
        );
        let mut m = Menus::new();
        apply_ini(&mut m, &ini);
        eprintln!(
            "{}: {} B, {} controllers, language {}, name {:?}, keys {}",
            path.display(),
            bytes.len(),
            ini.commands.len(),
            m.options.language,
            m.player_name,
            crate::menus::map_text(&m.options.control_list)
        );
    }
}
