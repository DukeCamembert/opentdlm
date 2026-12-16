//! The replays of screen 22 (*Replays*, `FUN_1003fb60` / `FUN_1003fe50` / `FUN_1003f8f0`): what the
//! host does when the engine ([`lm24_engine::frontend::Menus`]) asks for files.
//!
//! In the original: `..\data\replays\lap\*.lap` and `..\data\replays\race\*.rac`
//! (`FindFirstFileA`), `..\data\replays\replay.rac` when saving (`MoveFileA` to `race\<name>.rac`),
//! and the header read when a replay starts. Here the files are written to the profile folder,
//! never to the game installation.

use std::path::{Path, PathBuf};

use lm24_core::game_dir;
use lm24_data::saves_and_replays::ReplaySession;
use lm24_engine::frontend::ReplayMode;

/// The replays folder of the rewrite: `Replays/` next to the profile's `lemans.ini`.
pub fn profile_folder(profile: Option<&crate::profile::PlayerProfile>) -> PathBuf {
    crate::save_game::save_folder(profile).with_file_name("Replays")
}

/// The `Data\replays` folder of the installation (read only).
pub fn install_folder() -> PathBuf {
    game_dir::data_dir(&game_dir::root()).join("replays")
}

/// The subfolder and extension of a mode: `lap`/`.lap` (mode 0) or `race`/`.rac` (modes 1 and 2).
fn folder_and_extension(mode: ReplayMode) -> (&'static str, &'static str) {
    match mode {
        ReplayMode::Lap => ("lap", "lap"),
        ReplayMode::Race | ReplayMode::Keep => ("race", "rac"),
    }
}

/// The files with extension `ext` in a folder, in alphabetical order, added to `names` without
/// repeats.
fn join(names: &mut Vec<String>, folder: &Path, ext: &str) {
    let Ok(inputs) = std::fs::read_dir(folder) else {
        return;
    };
    for p in inputs.filter_map(|e| e.ok().map(|e| e.path())) {
        if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
            if let Some(n) = p.file_name().map(|s| s.to_string_lossy().into_owned()) {
                if !names.iter().any(|j| j.eq_ignore_ascii_case(&n)) {
                    names.push(n);
                }
            }
        }
    }
}

/// The replays of `mode`: those of the profile folder and those of the installation.
pub fn list(profile: Option<&crate::profile::PlayerProfile>, mode: ReplayMode) -> Vec<String> {
    let (sub, ext) = folder_and_extension(mode);
    let mut names = Vec::new();
    join(&mut names, &profile_folder(profile).join(sub), ext);
    join(&mut names, &install_folder().join(sub), ext);
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names
}

/// Is there a `replay.rac` to save (`FUN_1005dcf1("..\data\replays\replay.rac")` opens)?
pub fn has_to_keep(profile: Option<&crate::profile::PlayerProfile>) -> bool {
    profile_folder(profile).join("replay.rac").is_file()
        || install_folder().join("replay.rac").is_file()
}

/// Saves `replay.rac`: deletes `race\<replaced>.rac` (if any) and moves `replay.rac` to
/// `race\<name>.rac`.
pub fn keep(
    profile: Option<&crate::profile::PlayerProfile>,
    name: &str,
    replace: Option<&str>,
) -> Result<PathBuf, String> {
    let base = profile_folder(profile);
    let origin = base.join("replay.rac");
    if !origin.is_file() {
        return Err(format!("{}: does not exist in the profile", origin.display()));
    }
    let folder = base.join("race");
    std::fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    if let Some(old) = replace {
        let _ = std::fs::remove_file(folder.join(format!("{old}.rac")));
    }
    let destination = folder.join(format!("{name}.rac"));
    std::fs::rename(&origin, &destination).map_err(|e| format!("{}: {e}", destination.display()))?;
    Ok(destination)
}

/// Reads the session header of the replay `file` (with extension), which `FUN_1003f8f0` copies to
/// the session structure.
pub fn header(
    profile: Option<&crate::profile::PlayerProfile>,
    race: bool,
    file: &str,
) -> Result<ReplaySession, String> {
    let sub = if race { "race" } else { "lap" };
    let our = profile_folder(profile).join(sub).join(file);
    let path = if our.is_file() {
        our
    } else {
        install_folder().join(sub).join(file)
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    ReplaySession::from_bytes(&bytes).ok_or_else(|| format!("{}: too short", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_folder(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("lm24_replays_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn join_only_extension_files_without_repeat_and_per_order() {
        let p = new_folder("join");
        for f in ["b.rac", "A.RAC", "c.lap", "d.txt"] {
            std::fs::write(p.join(f), b"x").unwrap();
        }
        let mut v = vec!["a.rac".to_string()];
        join(&mut v, &p, "rac");
        v.sort_by_key(|n| n.to_ascii_lowercase());
        assert_eq!(v, ["a.rac", "b.rac"], "A.RAC was already there (ignoring case)");
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn keep_moves_replay_to_race_and_replaces_that_already_exists() {
        let p = new_folder("save");
        let profile = crate::profile::PlayerProfile::open(p.join("lemans.ini"));
        let base = profile_folder(Some(&profile));
        assert_eq!(base, p.join("Replays"));
        assert!(keep(Some(&profile), "x", None).is_err(), "without replay.rac");
        std::fs::create_dir_all(base.join("race")).unwrap();
        std::fs::write(base.join("replay.rac"), b"novo").unwrap();
        std::fs::write(base.join("race").join("Velho.rac"), b"velho").unwrap();
        let destination = keep(Some(&profile), "Novo", Some("Velho")).unwrap();
        assert_eq!(destination, base.join("race").join("Novo.rac"));
        assert_eq!(std::fs::read(&destination).unwrap(), b"novo");
        assert!(!base.join("replay.rac").exists());
        assert!(!base.join("race").join("Velho.rac").exists());
        assert!(
            !has_to_keep(Some(&profile)) || install_folder().join("replay.rac").is_file()
        );
        assert_eq!(list(Some(&profile), ReplayMode::Race)[0], "Novo.rac");
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn header_reads_file_start_session() {
        let p = new_folder("header");
        let profile = crate::profile::PlayerProfile::open(p.join("lemans.ini"));
        let lap = profile_folder(Some(&profile)).join("lap");
        std::fs::create_dir_all(&lap).unwrap();
        let mut b = vec![0u8; 500];
        b[4 + 8..4 + 12].copy_from_slice(&7i32.to_le_bytes());
        std::fs::write(lap.join("v.lap"), &b).unwrap();
        let s = header(Some(&profile), false, "v.lap").unwrap();
        assert_eq!(s.track, 7);
        assert!(header(Some(&profile), true, "v.rac").is_err());
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn modes_choose_folder_and_extension() {
        assert_eq!(folder_and_extension(ReplayMode::Lap), ("lap", "lap"));
        assert_eq!(folder_and_extension(ReplayMode::Race), ("race", "rac"));
        assert_eq!(folder_and_extension(ReplayMode::Keep), ("race", "rac"));
    }
}
