//! Finding the original game: installs already on this PC, and checking a disc or `.iso` image.

use lm24_core::game_dir;
use std::path::{Path, PathBuf};

/// An install of the original game found on this PC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The folder with `Bin\` and `Data\`.
    pub root: PathBuf,
    /// Where it was found, for the wizard.
    pub how: &'static str,
    /// `Some(true)` if its `lemans.exe` is the version the rewrite was made from.
    pub known_exe: Option<bool>,
}

/// The installs found, without repeats, each holding `Bin\lemans.exe`. In this order: the folder
/// chosen in an earlier install, the copy made from the disc, the folders the original setup wrote
/// in the registry, and the original setup's default folder.
#[must_use]
pub fn installs() -> Vec<Found> {
    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Some(p) = game_dir::saved_root() {
        candidates.push((p, "chosen in an earlier install"));
    }
    if let Some(p) = game_dir::extracted_root() {
        candidates.push((p, "copied from the disc"));
    }
    for p in registry_paths() {
        candidates.push((p, "installed by the original setup"));
    }
    candidates.push((PathBuf::from(game_dir::DEFAULT_ROOT), "the original setup's default folder"));

    let mut out: Vec<Found> = Vec::new();
    for (root, how) in candidates {
        if !game_dir::exists(&root) || out.iter().any(|f| same_path(&f.root, &root)) {
            continue;
        }
        let known_exe = game_dir::exe_is_known(&root).ok();
        out.push(Found { root, how, known_exe });
    }
    out
}

fn same_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    norm(a) == norm(b)
}

/// The `Path` values under `Software\Infogrames\Le Mans 24 Hours\<version>` (current user, then
/// the 32-bit view of the machine). The original setup writes the install folder there (seen on
/// this project's test PC under `HKCU\...\1.00.000`).
#[cfg(windows)]
fn registry_paths() -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY};
    use winreg::RegKey;
    const KEY: &str = r"Software\Infogrames\Le Mans 24 Hours";
    let mut out = Vec::new();
    for hive in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Ok(game) = RegKey::predef(hive).open_subkey_with_flags(KEY, KEY_READ | KEY_WOW64_32KEY) else {
            continue;
        };
        for version in game.enum_keys().flatten() {
            if let Ok(path) = game.open_subkey(&version).and_then(|k| k.get_value::<String, _>("Path")) {
                if !path.trim().is_empty() {
                    out.push(PathBuf::from(path.trim()));
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn registry_paths() -> Vec<PathBuf> {
    Vec::new()
}

/// `Ok` if `path` (the folder of the mounted disc, or an `.iso` image) holds the game's
/// installer archive (`data1.hdr` and `data1.cab`).
pub fn check_disc(path: &Path) -> Result<(), String> {
    let mut origin = lm24_extract::Origin::from(path)?;
    let hdr = origin
        .read("data1.hdr")
        .map_err(|_| "no data1.hdr here: this is not the Le Mans 24 Hours disc".to_string())?;
    lm24_extract::is5::Index::read(&hdr)?;
    origin
        .open("data1.cab")
        .map_err(|_| "no data1.cab here: this is not the Le Mans 24 Hours disc".to_string())?;
    Ok(())
}

/// `Ok` if `root` is an install of the game (it has `Bin\lemans.exe`).
pub fn check_install(root: &Path) -> Result<(), String> {
    if game_dir::exists(root) {
        Ok(())
    } else {
        Err(format!("{} has no Bin\\lemans.exe: choose the folder that holds Bin and Data", root.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_match_without_case_or_last_slash() {
        assert!(same_path(Path::new(r"C:\Games\LM\"), Path::new(r"c:\games\lm")));
        assert!(!same_path(Path::new(r"C:\Games\LM"), Path::new(r"C:\Games\LM2")));
    }

    #[test]
    fn found_installs_hold_the_game_and_do_not_repeat() {
        let found = installs();
        for (i, f) in found.iter().enumerate() {
            assert!(game_dir::exists(&f.root), "{f:?}");
            assert!(!found[..i].iter().any(|g| same_path(&g.root, &f.root)), "{f:?} repeated");
        }
        eprintln!("{found:#?}");
    }

    #[test]
    fn an_empty_folder_is_neither_disc_nor_install() {
        let dir = std::env::temp_dir().join(format!("lm24-setup-detect-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(check_disc(&dir).is_err());
        assert!(check_install(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
