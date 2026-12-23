//! Finds and uses the installed game at run time.
//!
//! No game asset ships with this project: everything the engine draws or plays comes from the
//! player's installed copy.
//!
//! ## How the install is found
//!
//! 1. The environment variable `LM24_GAME_DIR` (the root folder, the one holding `Bin\` and
//!    `Data\`), if set.
//! 2. Otherwise the folder chosen in the installer ([`saved_root`], a line of text in
//!    [`saved_root_file`]), if the game is there.
//! 3. Otherwise the folder extracted from the disc ([`extracted_root`], the default target of
//!    `lm24-extract` and of the installer), if the game is there.
//! 4. Otherwise the default install path ([`DEFAULT_ROOT`]).
//!
//! Tests that need the install are skipped when it is missing.
//!
//! Values read by address inside `lemans.exe` are only valid for the executable that was
//! studied; [`exe_is_known`] checks that by MD5 ([`LEMANS_EXE_MD5`]).

use std::path::{Path, PathBuf};

/// Default install path.
pub const DEFAULT_ROOT: &str = r"C:\Infogrames Games\Le Mans 24 Hours";

/// MD5 of the `lemans.exe` that was studied (the file on the disc and the installed one are
/// identical).
pub const LEMANS_EXE_MD5: &str = "85304bf137a44f46243d31e6fb116e74";

/// Name of the rewrite's folder inside `%LOCALAPPDATA%`.
pub const USER_DIR_NAME: &str = "Le Mans 24 Hours";

/// The rewrite's folder in the player's Windows profile, `%LOCALAPPDATA%\Le Mans 24 Hours`. It
/// holds `profile`, `music`, `commentary` and `game`.
/// `None` without the `LOCALAPPDATA` variable.
fn user_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join(USER_DIR_NAME))
}

/// Where `lm24-extract` puts the files of the disc when no target is given:
/// `%LOCALAPPDATA%\Le Mans 24 Hours\game`. `None` without the `LOCALAPPDATA` variable.
pub fn extracted_root() -> Option<PathBuf> {
    user_dir().map(|d| d.join("game"))
}

/// Improvement over the original: the commentary of all six languages,
/// `%LOCALAPPDATA%\Le Mans 24 Hours\commentary\<language>\`, filled by
/// `lm24-extract --commentary`. The commentator looks here for a language missing from the
/// install (the original installer copies only one). `None` without `LOCALAPPDATA`.
pub fn commentary_store() -> Option<PathBuf> {
    user_dir().map(|d| d.join("commentary"))
}

/// Improvement over the original: the race music folder,
/// `%LOCALAPPDATA%\Le Mans 24 Hours\music\`, used when *Music Source* is *Folder* in the sound
/// options. Files play in name order, following the original CD TRACK / CD MODE rules. `None`
/// without `LOCALAPPDATA`.
pub fn music_dir() -> Option<PathBuf> {
    user_dir().map(|d| d.join("music"))
}

/// The player's profile folder, `%LOCALAPPDATA%\Le Mans 24 Hours\profile\`: the options
/// (`lemans.ini` and `improvements.ini`), `Save\`, `Records\` and `Replays\`. The original writes
/// into the game folder; the rewrite never does. `None` without `LOCALAPPDATA`.
pub fn profile_dir() -> Option<PathBuf> {
    user_dir().map(|d| d.join("profile"))
}

/// The file where the installer keeps the game folder the player chose:
/// `%LOCALAPPDATA%\Le Mans 24 Hours\game_folder.txt`. `None` without `LOCALAPPDATA`.
pub fn saved_root_file() -> Option<PathBuf> {
    user_dir().map(|d| d.join("game_folder.txt"))
}

/// The game folder written by the installer ([`save_root`]), or `None` if there is none.
/// Does not check that the game is there.
pub fn saved_root() -> Option<PathBuf> {
    parse_saved_root(&std::fs::read_to_string(saved_root_file()?).ok()?)
}

/// The first non-empty line of the file, trimmed.
fn parse_saved_root(text: &str) -> Option<PathBuf> {
    text.lines().map(str::trim).find(|l| !l.is_empty()).map(PathBuf::from)
}

/// Writes `root` as the game folder ([`saved_root_file`]); `None` clears it.
pub fn save_root(root: Option<&Path>) -> std::io::Result<()> {
    let file = saved_root_file()
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA is not set"))?;
    match root {
        Some(r) => {
            if let Some(parent) = file.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&file, format!("{}\r\n", r.display()))
        }
        None => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        },
    }
}

/// Returns the install root (the folder with `Bin\` and `Data\`).
///
/// Does not check that it exists; use [`exists`] for that. The order is `LM24_GAME_DIR`, the
/// folder chosen in the installer and the extracted folder (each only if it holds the game) and
/// finally the default path.
pub fn root() -> PathBuf {
    match std::env::var_os("LM24_GAME_DIR") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => saved_root()
            .filter(|r| exists(r))
            .or_else(|| extracted_root().filter(|r| exists(r)))
            .unwrap_or_else(|| PathBuf::from(DEFAULT_ROOT)),
    }
}

/// `Ok(true)` if the `lemans.exe` under `root` is the one studied ([`LEMANS_EXE_MD5`]); `Err` if
/// it cannot be read.
pub fn exe_is_known(root: &Path) -> std::io::Result<bool> {
    let bytes = std::fs::read(game_exe(root))?;
    let hex: String = crate::md5::md5(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    Ok(hex == LEMANS_EXE_MD5)
}

/// `true` if `root` looks like an install of the game (it has `Bin\lemans.exe`).
pub fn exists(root: &Path) -> bool {
    bin_dir(root).join("lemans.exe").is_file()
}

/// The `Data\` folder (the game data).
pub fn data_dir(root: &Path) -> PathBuf {
    root.join("Data")
}

/// The `Bin\` folder (`lemans.exe` and the DLLs).
pub fn bin_dir(root: &Path) -> PathBuf {
    root.join("Bin")
}

/// The original engine executable. Read only: never write to it.
pub fn game_exe(root: &Path) -> PathBuf {
    bin_dir(root).join("lemans.exe")
}

/// The `.trk` of the cars (`Data\lmcars\lmcars.trk`).
pub fn cars_trk(root: &Path) -> PathBuf {
    data_dir(root).join("lmcars").join("lmcars.trk")
}

/// The `.tex` of the car textures (`Data\lmcars\lmcars.tex`).
pub fn cars_tex(root: &Path) -> PathBuf {
    data_dir(root).join("lmcars").join("lmcars.tex")
}

/// A track found in the install: its number (`07`) and the path of its `.trk`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    /// Track number as in the folder name (`01`..`40`), without leading zeros.
    pub number: u32,
    /// Folder name (`track07`).
    pub dir_name: String,
    /// Path of the `.trk`.
    pub trk: PathBuf,
}

/// Lists the installed tracks (`Data\trackNN\trackNN.trk`), ordered by number.
///
/// A missing folder is not an error: the list is empty. The debug tools build their track list
/// from this (the track list in the viewer's panel).
pub fn tracks(root: &Path) -> Vec<Track> {
    let data = data_dir(root);
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&data) else {
        return out;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(num) = name.strip_prefix("track").and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let trk = data.join(&name).join(format!("{name}.trk"));
        if trk.is_file() {
            out.push(Track { number: num, dir_name: name, trk });
        }
    }
    out.sort_by_key(|t| t.number);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_and_bin_folders_come_from_the_root() {
        let r = Path::new(r"C:\game");
        assert_eq!(data_dir(r), Path::new(r"C:\game").join("Data"));
        assert_eq!(bin_dir(r), Path::new(r"C:\game").join("Bin"));
        assert!(game_exe(r).ends_with("Bin/lemans.exe") || game_exe(r).ends_with(r"Bin\lemans.exe"));
    }

    #[test]
    fn default_root_applies_without_the_environment_variable() {
        // The environment is left alone (changing it could break other tests), so only the
        // default is checked, and only when the variable is not set.
        let extracted = extracted_root().filter(|r| exists(r));
        let saved = saved_root().filter(|r| exists(r));
        if std::env::var_os("LM24_GAME_DIR").is_none() && extracted.is_none() && saved.is_none() {
            assert_eq!(root(), PathBuf::from(DEFAULT_ROOT));
        }
    }

    #[test]
    fn extracted_folder_is_under_localappdata() {
        if let Some(v) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            assert_eq!(extracted_root(), Some(PathBuf::from(v).join("Le Mans 24 Hours").join("game")));
        }
    }

    #[test]
    fn saved_folder_is_the_first_non_empty_line() {
        assert_eq!(parse_saved_root("\r\n  D:\\Games\\LM24  \r\nx\r\n"), Some(PathBuf::from(r"D:\Games\LM24")));
        assert_eq!(parse_saved_root(" \n\n"), None);
    }

    #[test]
    fn installed_exe_is_the_one_studied() {
        let r = root();
        if !exists(&r) {
            eprintln!("[skip] no install at {r:?}");
            return;
        }
        assert!(exe_is_known(&r).unwrap(), "the lemans.exe in {r:?} is not the one studied");
        assert!(!exe_is_known(Path::new(r"C:\does-not-exist-24h")).is_ok_and(|k| k));
    }

    #[test]
    fn without_an_install_the_track_list_is_empty() {
        let missing = Path::new(r"C:\does-not-exist-24h");
        assert!(tracks(missing).is_empty());
        assert!(!exists(missing));
    }

    #[test]
    fn track_list_of_the_real_install() {
        let r = root();
        if !exists(&r) {
            eprintln!("[skip] no install at {r:?}");
            return;
        }
        let t = tracks(&r);
        assert!(!t.is_empty(), "the install exists but no track was found");
        // The list must be ordered by number.
        assert!(t.windows(2).all(|w| w[0].number <= w[1].number));
        // Le Mans is track 07 and the folder name must match the file.
        if let Some(lm) = t.iter().find(|x| x.number == 7) {
            assert_eq!(lm.dir_name, "track07");
            assert!(lm.trk.is_file());
        }
    }
}
