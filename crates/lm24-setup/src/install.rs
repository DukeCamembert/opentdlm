//! Installing and removing Open TDLM for the current user (no administrator rights).
//!
//! An install writes:
//! - `<folder>\OpenTDLM.exe` (the game) and `<folder>\OpenTDLM-Setup.exe` (this program, to
//!   uninstall later);
//! - the other files the installer carries, at their own path in `<folder>`: FFmpeg in
//!   `tools\ffmpeg\` (the decoder of the game's videos) and the licence texts;
//! - the chosen game folder in `%LOCALAPPDATA%\Le Mans 24 Hours\game_folder.txt`, which the game
//!   reads (`lm24_core::game_dir::saved_root`);
//! - when the game comes from the disc, its files in `%LOCALAPPDATA%\Le Mans 24 Hours\game`;
//! - the shortcuts that were asked for, which open the launcher (`OpenTDLM-Setup.exe --launcher`:
//!   *Play* and *Check for Updates*), and the uninstall entry in Windows Settings
//!   (`HKCU\...\Uninstall\OpenTDLM`);
//! - [`LIST_FILE`], the list of all of the above. Uninstalling removes only what is on that list.
//!
//! The player's saves and options (`%LOCALAPPDATA%\Le Mans 24 Hours\profile`) and the original game
//! are never touched.

use lm24_core::game_dir;
use std::path::{Path, PathBuf};

/// The name shown in shortcuts and Windows Settings.
pub const APP_NAME: &str = "Open TDLM";
/// The game, in the install folder.
pub const GAME_EXE: &str = "OpenTDLM.exe";
/// The uninstaller (a copy of this program without the game), in the install folder.
pub const SETUP_EXE: &str = "OpenTDLM-Setup.exe";
/// What the install wrote, one `kind<TAB>path` per line.
pub const LIST_FILE: &str = "installed.txt";
/// The argument of [`SETUP_EXE`] that opens the launcher.
pub const LAUNCHER_ARG: &str = "--launcher";
/// The uninstall entry, under `HKEY_CURRENT_USER`.
pub const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenTDLM";

/// `%LOCALAPPDATA%\Programs\Open TDLM`, where per-user programs usually go.
#[must_use]
pub fn default_folder() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(|v| PathBuf::from(v).join("Programs").join(APP_NAME))
}

/// The folder of the current install (`InstallLocation` of the uninstall entry), so that an update
/// goes to the same place.
#[must_use]
pub fn installed_folder() -> Option<PathBuf> {
    shell::install_location().filter(|p| p.join(GAME_EXE).is_file())
}

/// Where the game files come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GameSource {
    /// An install of the original game: only read, never written.
    Installed(PathBuf),
    /// The mounted disc or an `.iso` image: copied to `lm24_core::game_dir::extracted_root`.
    Disc(PathBuf),
}

/// What the wizard asks for.
#[derive(Debug, Clone)]
pub struct Plan {
    pub folder: PathBuf,
    pub source: GameSource,
    pub start_menu: bool,
    pub desktop: bool,
}

/// What an install did, for the last page of the wizard.
#[derive(Debug, Clone)]
pub struct Done {
    pub game_exe: PathBuf,
    pub game_root: PathBuf,
    /// `Some(false)` if the game's `lemans.exe` is not the version the rewrite was made from.
    pub known_exe: Option<bool>,
}

/// One line of [`LIST_FILE`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A file this install wrote.
    File(PathBuf),
    /// The game files copied from the disc (a folder).
    GameCopy(PathBuf),
    /// The game folder written to `game_folder.txt`.
    SavedRoot(PathBuf),
    /// The uninstall entry in the registry.
    Registry,
}

impl Entry {
    fn line(&self) -> String {
        match self {
            Self::File(p) => format!("file\t{}", p.display()),
            Self::GameCopy(p) => format!("game-copy\t{}", p.display()),
            Self::SavedRoot(p) => format!("game-folder\t{}", p.display()),
            Self::Registry => "registry\tHKCU\\".to_string() + UNINSTALL_KEY,
        }
    }

    fn parse(line: &str) -> Option<Self> {
        let (kind, path) = line.split_once('\t')?;
        let path = PathBuf::from(path.trim());
        match kind.trim() {
            "file" => Some(Self::File(path)),
            "game-copy" => Some(Self::GameCopy(path)),
            "game-folder" => Some(Self::SavedRoot(path)),
            "registry" => Some(Self::Registry),
            _ => None,
        }
    }
}

/// The entries of the [`LIST_FILE`] in `folder` (empty if there is none).
#[must_use]
pub fn read_list(folder: &Path) -> Vec<Entry> {
    std::fs::read_to_string(folder.join(LIST_FILE))
        .map(|t| t.lines().filter_map(Entry::parse).collect())
        .unwrap_or_default()
}

fn write_list(folder: &Path, entries: &[Entry]) -> Result<(), String> {
    let text: String = entries.iter().map(|e| e.line() + "\r\n").collect();
    let path = folder.join(LIST_FILE);
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|e| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!("{}: access denied. If Open TDLM is running, close it and try again.", path.display())
        } else {
            format!("{}: {e}", path.display())
        }
    })
}

/// Installs following `plan`. `game` is the game's `.exe`, `extras` the other files the installer
/// carries (relative path with `/` and bytes) and `setup` this program without them.
/// `report(step, fraction)` is called as the work goes on.
pub fn install(
    plan: &Plan,
    game: &[u8],
    extras: &[(String, Vec<u8>)],
    setup: &[u8],
    report: &mut dyn FnMut(&str, f32),
) -> Result<Done, String> {
    let folder = &plan.folder;
    // Entries of an earlier install in the same folder that this one keeps: the game copy, so a
    // later uninstall can still remove it.
    let mut entries: Vec<Entry> =
        read_list(folder).into_iter().filter(|e| matches!(e, Entry::GameCopy(p) if p.is_dir())).collect();

    report("Copying the program", 0.0);
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    let game_exe = folder.join(GAME_EXE);
    write_file(&game_exe, game)?;
    entries.push(Entry::File(game_exe.clone()));
    let setup_exe = folder.join(SETUP_EXE);
    // Running the installed uninstaller to install again: it cannot overwrite itself, and it is
    // already the right program.
    let same_program = std::env::current_exe().is_ok_and(|me| same_file(&me, &setup_exe));
    if !same_program {
        write_file(&setup_exe, setup)?;
    }
    entries.push(Entry::File(setup_exe.clone()));
    for (name, bytes) in extras {
        if !crate::payload::is_safe_name(name) {
            return Err(format!("{name}: not a relative path inside the install folder"));
        }
        let path = name.split('/').fold(folder.clone(), |p, part| p.join(part));
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        write_file(&path, bytes)?;
        entries.push(Entry::File(path));
    }
    write_list(folder, &entries)?;

    let game_root = match &plan.source {
        GameSource::Installed(root) => {
            crate::detect::check_install(root)?;
            root.clone()
        }
        GameSource::Disc(origin) => {
            let target = game_dir::extracted_root().ok_or("LOCALAPPDATA is not set")?;
            report("Copying the game files from the disc", 0.05);
            lm24_extract::extract_disc_with_progress(origin, &target, None, &mut |done, total| {
                let f = if total == 0 { 1.0 } else { done as f32 / total as f32 };
                report("Copying the game files from the disc", 0.05 + 0.85 * f);
            })?;
            if !entries.contains(&Entry::GameCopy(target.clone())) {
                entries.push(Entry::GameCopy(target.clone()));
            }
            write_list(folder, &entries)?;
            target
        }
    };

    report("Saving the game folder", 0.92);
    game_dir::save_root(Some(&game_root)).map_err(|e| format!("game_folder.txt: {e}"))?;
    entries.push(Entry::SavedRoot(game_root.clone()));

    report("Creating the shortcuts", 0.95);
    let mut links = Vec::new();
    if plan.start_menu {
        links.push(shell::start_menu_folder()?);
    }
    if plan.desktop {
        links.push(shell::desktop_folder()?);
    }
    for dir in &links {
        let link = dir.join(format!("{APP_NAME}.lnk"));
        // The launcher, with the game's icon.
        shell::shortcut(&link, &setup_exe, LAUNCHER_ARG, &game_exe, folder)?;
        entries.push(Entry::File(link));
    }

    report("Adding Open TDLM to the installed apps", 0.98);
    let bytes = game.len() + setup.len() + extras.iter().map(|(_, b)| b.len()).sum::<usize>();
    shell::write_uninstall_entry(folder, &game_exe, &setup_exe, bytes as u64)?;
    entries.push(Entry::Registry);
    write_list(folder, &entries)?;

    report("Done", 1.0);
    Ok(Done { game_exe, known_exe: game_dir::exe_is_known(&game_root).ok(), game_root })
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Removes what the install in `folder` wrote ([`LIST_FILE`]). The game files copied from the
/// disc go only if `remove_game_copy`, and only from their own folder
/// (`lm24_core::game_dir::extracted_root`). Returns what could not be removed.
pub fn uninstall(folder: &Path, remove_game_copy: bool, report: &mut dyn FnMut(&str, f32)) -> Vec<String> {
    let entries = read_list(folder);
    let mut failed = Vec::new();
    let me = std::env::current_exe().ok();
    for (i, entry) in entries.iter().enumerate() {
        report("Removing", i as f32 / entries.len().max(1) as f32);
        match entry {
            Entry::File(p) => {
                // The running program cannot delete itself; the wizard runs a copy from %TEMP%.
                if me.as_deref().is_some_and(|m| same_file(m, p)) {
                    failed.push(format!("{} (in use)", p.display()));
                    continue;
                }
                if let Err(e) = std::fs::remove_file(p) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        failed.push(format!("{}: {e}", p.display()));
                    }
                }
                // The folders of the extra files (`tools\ffmpeg`), only if empty and inside `folder`.
                let mut dir = p.parent();
                while let Some(d) = dir.filter(|d| d.starts_with(folder) && *d != folder) {
                    if std::fs::remove_dir(d).is_err() {
                        break;
                    }
                    dir = d.parent();
                }
            }
            Entry::GameCopy(p) => {
                let own_folder = game_dir::extracted_root().is_some_and(|r| same_file(&r, p) || r == *p);
                if remove_game_copy && own_folder && p.is_dir() {
                    report("Removing the game files copied from the disc", i as f32 / entries.len() as f32);
                    if let Err(e) = std::fs::remove_dir_all(p) {
                        failed.push(format!("{}: {e}", p.display()));
                    }
                }
            }
            Entry::SavedRoot(p) => {
                // Only if it still names the folder this install chose.
                if game_dir::saved_root().as_deref() == Some(p.as_path()) {
                    if let Err(e) = game_dir::save_root(None) {
                        failed.push(format!("game_folder.txt: {e}"));
                    }
                }
            }
            Entry::Registry => {
                if let Err(e) = shell::remove_uninstall_entry() {
                    failed.push(e);
                }
            }
        }
    }
    report("Removing", 1.0);
    let _ = std::fs::remove_file(folder.join(LIST_FILE));
    // Only if empty: anything the player put there stays.
    let _ = std::fs::remove_dir(folder);
    failed
}

/// `true` if `entries` include game files copied from the disc that still exist.
#[must_use]
pub fn has_game_copy(entries: &[Entry]) -> bool {
    entries.iter().any(|e| matches!(e, Entry::GameCopy(p) if p.is_dir()))
}

/// Shortcuts, known folders and the registry.
#[cfg(windows)]
mod shell {
    use std::path::{Path, PathBuf};
    use windows::core::{Interface, GUID, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Programs, IShellLinkW, SHGetKnownFolderPath, ShellLink, KF_FLAG_DEFAULT,
    };

    fn known_folder(id: &GUID) -> Result<PathBuf, String> {
        unsafe {
            let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).map_err(|e| e.to_string())?;
            let path = p.to_string().map_err(|e| e.to_string());
            CoTaskMemFree(Some(p.0 as *const _));
            path.map(PathBuf::from)
        }
    }

    pub fn desktop_folder() -> Result<PathBuf, String> {
        known_folder(&FOLDERID_Desktop)
    }

    pub fn start_menu_folder() -> Result<PathBuf, String> {
        known_folder(&FOLDERID_Programs)
    }

    /// A shortcut at `link` that starts `target` with `args` in `work_dir`, with the icon of `icon`.
    pub fn shortcut(link: &Path, target: &Path, args: &str, icon: &Path, work_dir: &Path) -> Result<(), String> {
        let err = |e: windows::core::Error| format!("{}: {e}", link.display());
        unsafe {
            // Already initialised on this thread is fine (S_FALSE / RPC_E_CHANGED_MODE).
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(err)?;
            sl.SetPath(&HSTRING::from(target.as_os_str())).map_err(err)?;
            if !args.is_empty() {
                sl.SetArguments(&HSTRING::from(args)).map_err(err)?;
            }
            sl.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).map_err(err)?;
            sl.SetWorkingDirectory(&HSTRING::from(work_dir.as_os_str())).map_err(err)?;
            sl.SetDescription(&HSTRING::from(super::APP_NAME)).map_err(err)?;
            let file: IPersistFile = sl.cast().map_err(err)?;
            file.Save(&HSTRING::from(link.as_os_str()), true).map_err(err)?;
        }
        Ok(())
    }

    pub fn write_uninstall_entry(folder: &Path, game_exe: &Path, setup_exe: &Path, bytes: u64) -> Result<(), String> {
        use winreg::enums::HKEY_CURRENT_USER;
        let err = |e: std::io::Error| format!("HKCU\\{}: {e}", super::UNINSTALL_KEY);
        let (key, _) = winreg::RegKey::predef(HKEY_CURRENT_USER).create_subkey(super::UNINSTALL_KEY).map_err(err)?;
        key.set_value("DisplayName", &super::APP_NAME).map_err(err)?;
        key.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION")).map_err(err)?;
        key.set_value("Publisher", &super::APP_NAME).map_err(err)?;
        key.set_value("DisplayIcon", &game_exe.display().to_string()).map_err(err)?;
        key.set_value("InstallLocation", &folder.display().to_string()).map_err(err)?;
        key.set_value("UninstallString", &format!("\"{}\" --uninstall", setup_exe.display())).map_err(err)?;
        key.set_value("NoModify", &1u32).map_err(err)?;
        key.set_value("NoRepair", &1u32).map_err(err)?;
        key.set_value("EstimatedSize", &u32::try_from(bytes / 1024).unwrap_or(u32::MAX)).map_err(err)?;
        Ok(())
    }

    pub fn install_location() -> Option<PathBuf> {
        use winreg::enums::HKEY_CURRENT_USER;
        let key = winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(super::UNINSTALL_KEY).ok()?;
        let path: String = key.get_value("InstallLocation").ok()?;
        (!path.trim().is_empty()).then(|| PathBuf::from(path.trim()))
    }

    pub fn remove_uninstall_entry() -> Result<(), String> {
        use winreg::enums::HKEY_CURRENT_USER;
        match winreg::RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(super::UNINSTALL_KEY) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("HKCU\\{}: {e}", super::UNINSTALL_KEY))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(not(windows))]
mod shell {
    use std::path::{Path, PathBuf};
    const NO: &str = "only available on Windows";
    pub fn desktop_folder() -> Result<PathBuf, String> {
        Err(NO.into())
    }
    pub fn start_menu_folder() -> Result<PathBuf, String> {
        Err(NO.into())
    }
    pub fn shortcut(_: &Path, _: &Path, _: &str, _: &Path, _: &Path) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn install_location() -> Option<PathBuf> {
        None
    }
    pub fn write_uninstall_entry(_: &Path, _: &Path, _: &Path, _: u64) -> Result<(), String> {
        Err(NO.into())
    }
    pub fn remove_uninstall_entry() -> Result<(), String> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_lines_read_back() {
        let entries = vec![
            Entry::File(PathBuf::from(r"C:\x\OpenTDLM.exe")),
            Entry::GameCopy(PathBuf::from(r"C:\y\game")),
            Entry::SavedRoot(PathBuf::from(r"D:\Le Mans 24 Hours")),
            Entry::Registry,
        ];
        let back: Vec<Entry> = entries.iter().filter_map(|e| Entry::parse(&e.line())).collect();
        assert_eq!(back, entries);
        assert_eq!(Entry::parse("something else"), None);
        assert_eq!(Entry::parse("unknown\tC:\\x"), None);
    }

    #[test]
    fn default_folder_is_under_localappdata_programs() {
        if let Some(v) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            assert_eq!(default_folder(), Some(PathBuf::from(v).join("Programs").join("Open TDLM")));
        }
    }

    #[test]
    fn uninstall_removes_only_listed_files() {
        let dir = std::env::temp_dir().join(format!("lm24-setup-uninstall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listed = dir.join(GAME_EXE);
        let player_file = dir.join("my-notes.txt");
        std::fs::write(&listed, b"MZ").unwrap();
        std::fs::write(&player_file, b"keep").unwrap();
        write_list(&dir, &[Entry::File(listed.clone())]).unwrap();
        let failed = uninstall(&dir, false, &mut |_, _| {});
        assert!(failed.is_empty(), "{failed:?}");
        assert!(!listed.exists());
        assert!(player_file.exists(), "a file not on the list stays");
        assert!(dir.is_dir(), "the folder stays while it is not empty");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn uninstall_removes_the_emptied_folders_of_extra_files() {
        let dir = std::env::temp_dir().join(format!("lm24-setup-extras-{}", std::process::id()));
        let ffmpeg = dir.join("tools").join("ffmpeg").join("ffmpeg.exe");
        std::fs::create_dir_all(ffmpeg.parent().unwrap()).unwrap();
        std::fs::write(&ffmpeg, b"MZ").unwrap();
        write_list(&dir, &[Entry::File(ffmpeg.clone())]).unwrap();
        let failed = uninstall(&dir, false, &mut |_, _| {});
        assert!(failed.is_empty(), "{failed:?}");
        assert!(!dir.join("tools").exists(), "tools\\ffmpeg and tools go once empty");
        assert!(!dir.exists(), "and the install folder too");
    }

    #[test]
    fn a_game_copy_outside_its_own_folder_is_never_removed() {
        let dir = std::env::temp_dir().join(format!("lm24-setup-copy-{}", std::process::id()));
        let elsewhere = dir.join("not-the-copy");
        std::fs::create_dir_all(&elsewhere).unwrap();
        write_list(&dir, &[Entry::GameCopy(elsewhere.clone())]).unwrap();
        uninstall(&dir, true, &mut |_, _| {});
        assert!(elsewhere.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
