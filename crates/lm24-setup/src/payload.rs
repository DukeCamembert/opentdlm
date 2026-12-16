//! The files carried inside the installer.
//!
//! The release installer is one file: the setup program, then a block of files, then 16 bytes that
//! say where the block starts (its length as a little-endian `u64`, then [`MAGIC`]). Windows
//! ignores the bytes after the end of the setup program, so the file still runs. `--pack` builds it
//! ([`pack`]); at run time [`split`] finds the files again.
//!
//! Each file in the block is: the length of its name (`u16`), its name (UTF-8, a relative path with
//! `/`), the length of its bytes (`u64`), its bytes. The game is the file named
//! [`crate::install::GAME_EXE`]; the others (FFmpeg, the licence texts) go to the same relative
//! path in the install folder.

use crate::install::GAME_EXE;

/// The last 8 bytes of an installer that carries files.
pub const MAGIC: &[u8; 8] = b"OTDLMPK2";

/// The parts of an installer file.
#[derive(Debug, PartialEq, Eq)]
pub struct Split<'a> {
    /// The setup program alone (what is copied to the install folder to uninstall later).
    pub setup: &'a [u8],
    /// The files it carries, in order: relative path and bytes.
    pub files: Vec<(&'a str, &'a [u8])>,
}

impl<'a> Split<'a> {
    /// The game's `.exe`, if the file carries one.
    #[must_use]
    pub fn game(&self) -> Option<&'a [u8]> {
        self.files.iter().find(|(name, _)| *name == GAME_EXE).map(|&(_, bytes)| bytes)
    }

    /// The files other than the game.
    #[must_use]
    pub fn extras(&self) -> Vec<(String, Vec<u8>)> {
        self.files.iter().filter(|(name, _)| *name != GAME_EXE).map(|&(n, b)| (n.to_string(), b.to_vec())).collect()
    }
}

/// `true` if `name` is a safe relative path: not empty, `/` between parts, no `.` or `..` parts,
/// no drive or root, no `\`.
#[must_use]
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('\\')
        && !name.contains(':')
        && name.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
}

fn read_files(mut block: &[u8]) -> Option<Vec<(&str, &[u8])>> {
    let mut files = Vec::new();
    while !block.is_empty() {
        let name_len = usize::from(u16::from_le_bytes(block.get(..2)?.try_into().ok()?));
        let name = std::str::from_utf8(block.get(2..2 + name_len)?).ok()?;
        let rest = &block[2 + name_len..];
        let len = usize::try_from(u64::from_le_bytes(rest.get(..8)?.try_into().ok()?)).ok()?;
        let bytes = rest.get(8..8usize.checked_add(len)?)?;
        if !is_safe_name(name) {
            return None;
        }
        files.push((name, bytes));
        block = &rest[8 + len..];
    }
    Some(files)
}

/// Splits an installer file into the setup program and the files it carries. A damaged block counts
/// as no files.
#[must_use]
pub fn split(bytes: &[u8]) -> Split<'_> {
    let n = bytes.len();
    if n >= 16 && &bytes[n - 8..] == MAGIC {
        let mut len = [0u8; 8];
        len.copy_from_slice(&bytes[n - 16..n - 8]);
        if let Ok(len) = usize::try_from(u64::from_le_bytes(len)) {
            if len <= n - 16 {
                let start = n - 16 - len;
                if let Some(files) = read_files(&bytes[start..n - 16]) {
                    return Split { setup: &bytes[..start], files };
                }
            }
        }
    }
    Split { setup: bytes, files: Vec::new() }
}

/// The installer file: `setup` (without any files it already carries) followed by `game` (named
/// [`GAME_EXE`]) and `extras` (relative path and bytes).
pub fn pack(setup: &[u8], game: &[u8], extras: &[(&str, &[u8])]) -> Result<Vec<u8>, String> {
    if !game.starts_with(b"MZ") {
        return Err("the game file is not a Windows program (no MZ header)".into());
    }
    let mut block = Vec::new();
    for (i, &(name, bytes)) in std::iter::once(&(GAME_EXE, game)).chain(extras).enumerate() {
        if !is_safe_name(name) || name.len() > usize::from(u16::MAX) {
            return Err(format!("{name}: not a relative path inside the install folder"));
        }
        if i > 0 && name == GAME_EXE {
            return Err(format!("{name} is the game; it cannot be added twice"));
        }
        block.extend_from_slice(&(name.len() as u16).to_le_bytes());
        block.extend_from_slice(name.as_bytes());
        block.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        block.extend_from_slice(bytes);
    }
    let setup = split(setup).setup;
    let mut out = Vec::with_capacity(setup.len() + block.len() + 16);
    out.extend_from_slice(setup);
    out.extend_from_slice(&block);
    out.extend_from_slice(&(block.len() as u64).to_le_bytes());
    out.extend_from_slice(MAGIC);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_files_come_back_out() {
        let setup = b"MZsetup-program".to_vec();
        let game = b"MZgame-program".to_vec();
        let packed = pack(&setup, &game, &[("tools/ffmpeg/ffmpeg.exe", b"MZff"), ("LICENSE.txt", b"GPL")]).unwrap();
        let parts = split(&packed);
        assert_eq!(parts.setup, &setup[..]);
        assert_eq!(parts.game(), Some(&game[..]));
        assert_eq!(
            parts.extras(),
            vec![("tools/ffmpeg/ffmpeg.exe".to_string(), b"MZff".to_vec()), ("LICENSE.txt".to_string(), b"GPL".to_vec())]
        );
        // Packing again replaces the files instead of stacking a second set.
        let repacked = pack(&packed, b"MZother", &[]).unwrap();
        let parts = split(&repacked);
        assert_eq!(parts.setup, &setup[..]);
        assert_eq!(parts.game(), Some(&b"MZother"[..]));
        assert!(parts.extras().is_empty());
    }

    #[test]
    fn a_plain_program_carries_no_game() {
        let plain = b"MZjust-a-program".to_vec();
        assert_eq!(split(&plain), Split { setup: &plain, files: Vec::new() });
        assert_eq!(split(b"").game(), None);
    }

    #[test]
    fn a_length_longer_than_the_file_is_ignored() {
        let mut bad = b"MZsetup".to_vec();
        bad.extend_from_slice(&1000u64.to_le_bytes());
        bad.extend_from_slice(MAGIC);
        assert_eq!(split(&bad).game(), None);
    }

    #[test]
    fn only_a_windows_program_is_packed() {
        assert!(pack(b"MZsetup", b"not a program", &[]).is_err());
    }

    #[test]
    fn names_must_stay_inside_the_install_folder() {
        for bad in ["", "../x", "a/../b", "/x", "C:/x", r"tools\x", "a//b", "./x"] {
            assert!(!is_safe_name(bad), "{bad}");
            assert!(pack(b"MZsetup", b"MZgame", &[(bad, b"x")]).is_err(), "{bad}");
        }
        assert!(is_safe_name("tools/ffmpeg/ffmpeg.exe"));
        assert!(pack(b"MZsetup", b"MZgame", &[(GAME_EXE, b"MZ")]).is_err(), "the game only once");
    }
}
