//! The Open TDLM installer.
//!
//! - `lm24-setup` opens the wizard: install folder, where the original game comes from (an
//!   installed copy, or the disc / `.iso` image, copied with `lm24-extract`), shortcuts, then the
//!   copy. Everything is per user; no administrator rights.
//! - `lm24-setup --uninstall` (the entry in Windows Settings) removes what the install wrote.
//! - `lm24-setup --launcher` (the installed shortcuts) opens the launcher: *Play* starts the game
//!   next to it, *Check for Updates* looks for a newer release on GitHub and, if the player agrees,
//!   downloads and starts its installer ([`update`]). `--check-update` goes straight to the check.
//!   The installer and the launcher also look when they open. Nothing else goes online.
//! - `lm24-setup --pack <game.exe> <OpenTDLM-Setup.exe> [<path>=<file>]...` builds the release
//!   installer: this program with the game appended, plus each extra file (FFmpeg, the licence
//!   texts), installed at `<path>` inside the install folder ([`payload`]).
//!
//! Without a game appended (a plain `cargo build`), the wizard takes `lm24-app.exe` from its own
//! folder, so `target\release\lm24-setup.exe` works right after building both.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod detect;
mod install;
mod payload;
mod theme;
mod update;
mod wizard;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The name of the copy that runs the uninstall from `%TEMP%` (a program cannot delete itself).
const TEMP_UNINSTALLER: &str = "OpenTDLM-Uninstall.exe";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let me = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => return fail(&format!("cannot find this program: {e}")),
    };
    match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["--pack", game, out, extras @ ..] => pack(&me, Path::new(game), Path::new(out), extras),
        ["--uninstall"] => {
            let Some(folder) = me.parent().map(Path::to_path_buf) else {
                return fail("cannot find the install folder");
            };
            // Run from a copy in %TEMP%, so this file can be deleted too.
            let temp = std::env::temp_dir().join(TEMP_UNINSTALLER);
            let copied = std::fs::read(&me)
                .map(|b| payload::split(&b).setup.to_vec())
                .and_then(|b| std::fs::write(&temp, b));
            if copied.is_ok()
                && std::process::Command::new(&temp).arg("--uninstall-folder").arg(&folder).spawn().is_ok()
            {
                return ExitCode::SUCCESS;
            }
            show(wizard::Wizard::uninstaller(folder), "Uninstall Open TDLM")
        }
        ["--launcher"] => show(wizard::Wizard::launcher(), install::APP_NAME),
        ["--check-update"] => show(wizard::Wizard::updater(), "Open TDLM Updates"),
        ["--uninstall-folder", folder] => show(wizard::Wizard::uninstaller(PathBuf::from(folder)), "Uninstall Open TDLM"),
        [] => {
            let bytes = match std::fs::read(&me) {
                Ok(b) => b,
                Err(e) => return fail(&format!("{}: {e}", me.display())),
            };
            let parts = payload::split(&bytes);
            let game = parts.game().map(<[u8]>::to_vec).or_else(|| {
                let beside = me.parent()?.join("lm24-app.exe");
                std::fs::read(beside).ok()
            });
            show(wizard::Wizard::installer(game, parts.extras(), parts.setup.to_vec()), "Open TDLM Setup")
        }
        _ => fail(
            "usage: lm24-setup | lm24-setup --uninstall | lm24-setup --launcher | lm24-setup --check-update | lm24-setup --pack <game.exe> <OpenTDLM-Setup.exe> [<path>=<file>]...",
        ),
    }
}

fn show(w: wizard::Wizard, title: &str) -> ExitCode {
    match wizard::run(w, title) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => fail(&format!("cannot open the window: {e}")),
    }
}

/// `--pack`: writes this program with `game` and the `extras` (`<path>=<file>`) appended to `out`.
fn pack(me: &Path, game: &Path, out: &Path, extras: &[&str]) -> ExitCode {
    let result = (|| -> Result<u64, String> {
        let setup = std::fs::read(me).map_err(|e| format!("{}: {e}", me.display()))?;
        let game = std::fs::read(game).map_err(|e| format!("{}: {e}", game.display()))?;
        let mut files = Vec::new();
        for extra in extras {
            let (name, file) = extra.split_once('=').ok_or_else(|| format!("{extra}: expected <path>=<file>"))?;
            let bytes = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            files.push((name, bytes));
        }
        let files: Vec<(&str, &[u8])> = files.iter().map(|(n, b)| (*n, b.as_slice())).collect();
        let packed = payload::pack(&setup, &game, &files)?;
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(out, &packed).map_err(|e| format!("{}: {e}", out.display()))?;
        Ok(packed.len() as u64)
    })();
    match result {
        Ok(n) => {
            println!("{} written ({} MB)", out.display(), n / (1024 * 1024));
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

fn fail(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    ExitCode::FAILURE
}
