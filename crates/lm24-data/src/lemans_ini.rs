//! `Bin\lemans.ini`: the game configuration (typed reading of the file).
//!
//! It is binary despite its name: a fixed header (`0x84` bytes), one 35-byte block per controller
//! and a fixed tail (60 bytes). Only `frontend.dll` reads and writes it, dumping blocks of the
//! structure it shares with the `.exe` (base `0x6c9fb4`).

use crate::keydll::{Profile, INI_BLOCK_SIZE};

/// Size of the fixed header (`0x00..0x83`).
pub const HEADER_SIZE: usize = 0x84;
/// Size of a controller in the file (5 `u32` + the 15 codes).
pub const BLOCK_SIZE: usize = INI_BLOCK_SIZE;
/// Size of the fixed tail (60 B), right after the controllers, so its offset depends on `n` (see
/// [`tail_offset`]).
pub const TAIL_SIZE: usize = NAME_LEN + 4 + PROFILE_NAME_LEN + 4 + 4;
/// Size of the driver name field (32 B).
pub const NAME_LEN: usize = 0x20;
/// Size of the profile name field (16 B, at the start of the shared block).
pub const PROFILE_NAME_LEN: usize = 0x10;

/// The offset of the version stamp (`1.5f`; the reader deletes the file if it does not match).
pub const OFF_VERSION: usize = 0x00;
/// The offset of the video adapter = `DAT_006eac00` (`0` = Glide).
pub const OFF_ADAPTER: usize = 0x04;
/// The offset of the mode within the adapter = `DAT_006eac04`.
pub const OFF_MODE: usize = 0x08;
/// The offset of the 10 game options (`u32` each).
pub const OFF_OPTIONS: usize = 0x0c;
/// How many options there are from [`OFF_OPTIONS`].
pub const OPTIONS: usize = 10;
/// The offset of the index that addresses the two entries of `+0x48`.
pub const OFF_PROFILE_INDEX: usize = 0x34;
/// The offset of the 3 `float` (not identified).
pub const OFF_TUNING: usize = 0x38;
/// How many `float` there are from [`OFF_TUNING`].
pub const TUNING: usize = 3;
/// The offset of the `u32` at `+0x20c68` (not identified).
pub const OFF_KIND: usize = 0x44;
/// The offset of the 1st entry of the list of `300` B.
pub const OFF_ENTRY0: usize = 0x48;
/// The offset of the 2nd entry of the list of `300` B.
pub const OFF_ENTRY1: usize = 0x4c;
/// The offset of the block of 11 `u32`.
pub const OFF_BLOCK: usize = 0x50;
/// How many `u32` there are from [`OFF_BLOCK`].
pub const BLOCK_DWORDS: usize = 11;
/// The offset of the number of controllers (`n`).
pub const OFF_COMMAND_COUNT: usize = 0x7c;
/// The offset of the controller in use (the slot) = `DAT_006eac24`.
pub const OFF_COMMAND_CURRENT: usize = 0x80;
/// The offset of the 1st controller (35 B each). The tail comes right after them.
pub const OFF_COMMANDS: usize = 0x84;

// --- The tail (`TAIL_SIZE` = 60 B), relative to the end of the controllers

/// Inside the tail: the driver name (32 B, `base+0x20c1c`).
pub const TAIL_NAME: usize = 0;
/// Inside the tail: the `u32` that mirrors `base+0x14` (not identified).
pub const TAIL_WORD14: usize = TAIL_NAME + NAME_LEN;
/// Inside the tail: the profile name (16 B, `base+0x00`).
pub const TAIL_PROFILE_NAME: usize = TAIL_WORD14 + 4;
/// Inside the tail: the stamp of `frontend.dll` (`DAT_10095584`).
pub const TAIL_STAMP: usize = TAIL_PROFILE_NAME + PROFILE_NAME_LEN;
/// Inside the tail: the flag of `frontend.dll` (`DAT_1024f028`).
pub const TAIL_FLAG: usize = TAIL_STAMP + 4;

/// The size the file must have for `n` controllers: `192 + 35×n`.
pub const fn file_size(command_count: usize) -> usize {
    HEADER_SIZE + BLOCK_SIZE * command_count + TAIL_SIZE
}

/// Where the tail starts for `n` controllers: `0x84 + 35×n`.
pub const fn tail_offset(command_count: usize) -> usize {
    HEADER_SIZE + BLOCK_SIZE * command_count
}

/// The version stamp `frontend.dll` writes at offset `0x00`.
pub const VERSION: f32 = 1.5;

/// Which of the two renderers `LoadGraphicsDll` will load, from the adapter (`0x04`): `0 ⇒ Glide`,
/// anything else ⇒ `d3d`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Renderer {
    /// `GlideDLL`.
    Glide,
    /// `d3dDLL`.
    D3d,
}

/// What can go wrong when reading a `lemans.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IniError {
    /// The file is too short to have even 1 controller.
    TooShort {
        /// The size read.
        len: usize,
        /// The minimum (`192 + 35`).
        min: usize,
    },
    /// The size is not `192 + 35×n`, or the `n` stored at `0x7c` does not match it.
    BadCount {
        /// The `n` stored at `OFF_COMMAND_COUNT`.
        stored: u32,
        /// The `n` the file size implies.
        derived: usize,
        /// The size read.
        len: usize,
    },
}

impl core::fmt::Display for IniError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            IniError::TooShort { len, min } => {
                write!(f, "lemans.ini with {len} bytes; the minimum is {min}")
            }
            IniError::BadCount {
                stored,
                derived,
                len,
            } => write!(
                f,
                "lemans.ini with {len} bytes: {derived} controllers by size but {stored} in the field at 0x7c"
            ),
        }
    }
}

impl std::error::Error for IniError {}

/// The `Bin\lemans.ini` read: the header fields, the controllers and the two strings.
#[derive(Debug, Clone, PartialEq)]
pub struct LemansIni {
    /// `0x00`: version stamp (must be [`VERSION`]).
    pub version: f32,
    /// `0x04`: the video adapter (= `DAT_006eac00`).
    pub adapter: u32,
    /// `0x08`: the mode within the adapter (= `DAT_006eac04`).
    pub mode: u32,
    /// `0x0c`: the 10 game options.
    pub options: [u32; OPTIONS],
    /// `0x34`: the index that addresses the entries of `+0x1f764/778`.
    pub profile_index: u32,
    /// `0x38`: 3 `float` (not identified).
    pub tuning: [f32; TUNING],
    /// `0x44`: the `u32` of `+0x20c68` (not identified).
    pub kind: u32,
    /// `0x48`: the 1st entry of the list of `300` B.
    pub entry0: u32,
    /// `0x4c`: the 2nd entry of the list of `300` B.
    pub entry1: u32,
    /// `0x50`: the block of 11 `u32`.
    pub block: [u32; BLOCK_DWORDS],
    /// `0x7c`: the number of controllers (`n`).
    pub command_count: u32,
    /// `0x80`: the controller in use (= `DAT_006eac24`, the slot).
    pub command_current: u32,
    /// `0x84`: the `n` controllers, with the 5 values + the 15 codes each.
    pub commands: Vec<Profile>,
    /// `0xca`: the driver name field, 32 raw B.
    pub player_name_raw: [u8; NAME_LEN],
    /// `0xea`: the `u32` that mirrors `base+0x14` (not identified).
    pub word_14: u32,
    /// `0xee`: the profile name field, 16 raw B.
    pub profile_name_raw: [u8; PROFILE_NAME_LEN],
    /// `0xfe`: the stamp of `frontend.dll` (`DAT_10095584`).
    pub stamp: u32,
    /// `0x102`: the flag of `frontend.dll` (`DAT_1024f028`).
    pub flag: u32,
}

fn u32_at(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn f32_at(b: &[u8], off: usize) -> f32 {
    f32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Reads a NUL-terminated string inside `buf` (drops invalid bytes).
fn cstr(buf: &[u8]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}

impl LemansIni {
    /// Reads the whole file. Fails if the size is not `192 + 35×n` or if the `n` stored at `0x7c`
    /// does not match the size.
    pub fn parse(b: &[u8]) -> Result<LemansIni, IniError> {
        let min = file_size(1);
        if b.len() < min {
            return Err(IniError::TooShort { len: b.len(), min });
        }
        let remain = b.len() - HEADER_SIZE - TAIL_SIZE;
        let derived = remain / BLOCK_SIZE;
        let stored = u32_at(b, OFF_COMMAND_COUNT);
        if remain % BLOCK_SIZE != 0 || stored as usize != derived {
            return Err(IniError::BadCount {
                stored,
                derived,
                len: b.len(),
            });
        }

        let mut options = [0u32; OPTIONS];
        for (i, o) in options.iter_mut().enumerate() {
            *o = u32_at(b, OFF_OPTIONS + 4 * i);
        }
        let mut tuning = [0f32; TUNING];
        for (i, t) in tuning.iter_mut().enumerate() {
            *t = f32_at(b, OFF_TUNING + 4 * i);
        }
        let mut block = [0u32; BLOCK_DWORDS];
        for (i, d) in block.iter_mut().enumerate() {
            *d = u32_at(b, OFF_BLOCK + 4 * i);
        }

        let mut commands = Vec::with_capacity(derived);
        for k in 0..derived {
            let off = OFF_COMMANDS + BLOCK_SIZE * k;
            let chunk = &b[off..off + BLOCK_SIZE];
            match Profile::from_ini_block(chunk) {
                Some(p) => commands.push(p),
                // `derived` already guarantees the bytes; this only avoids a panic.
                None => {
                    return Err(IniError::TooShort {
                        len: b.len(),
                        min: off + BLOCK_SIZE,
                    })
                }
            }
        }

        let mut player_name_raw = [0u8; NAME_LEN];
        let tail = tail_offset(derived);
        player_name_raw.copy_from_slice(&b[tail + TAIL_NAME..tail + TAIL_NAME + NAME_LEN]);
        let mut profile_name_raw = [0u8; PROFILE_NAME_LEN];
        profile_name_raw.copy_from_slice(
            &b[tail + TAIL_PROFILE_NAME..tail + TAIL_PROFILE_NAME + PROFILE_NAME_LEN],
        );

        Ok(LemansIni {
            version: f32_at(b, OFF_VERSION),
            adapter: u32_at(b, OFF_ADAPTER),
            mode: u32_at(b, OFF_MODE),
            options,
            profile_index: u32_at(b, OFF_PROFILE_INDEX),
            tuning,
            kind: u32_at(b, OFF_KIND),
            entry0: u32_at(b, OFF_ENTRY0),
            entry1: u32_at(b, OFF_ENTRY1),
            block,
            command_count: stored,
            command_current: u32_at(b, OFF_COMMAND_CURRENT),
            commands,
            player_name_raw,
            word_14: u32_at(b, tail + TAIL_WORD14),
            profile_name_raw,
            stamp: u32_at(b, tail + TAIL_STAMP),
            flag: u32_at(b, tail + TAIL_FLAG),
        })
    }

    /// Is the version stamp the one the DLL expects? (If not, the game deletes the file.)
    pub fn version_ok(&self) -> bool {
        self.version == VERSION
    }

    /// The renderer (see [`Renderer`]).
    pub fn renderer(&self) -> Renderer {
        if self.adapter == 0 {
            Renderer::Glide
        } else {
            Renderer::D3d
        }
    }

    /// The driver name (up to the NUL, within the 32 B of the field at `0xca`).
    pub fn player_name(&self) -> String {
        cstr(&self.player_name_raw)
    }

    /// The profile name (up to the NUL, within the 16 B of the field at `0xee`).
    pub fn profile_name(&self) -> String {
        cstr(&self.profile_name_raw)
    }

    /// Controller `k` (0 = the first block, the keyboard).
    pub fn command(&self, k: usize) -> Option<&Profile> {
        self.commands.get(k)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic(n: usize, adapter: u32) -> Vec<u8> {
        let mut b = vec![0u8; file_size(n)];
        b[OFF_VERSION..OFF_VERSION + 4].copy_from_slice(&VERSION.to_le_bytes());
        b[OFF_ADAPTER..OFF_ADAPTER + 4].copy_from_slice(&adapter.to_le_bytes());
        b[OFF_MODE..OFF_MODE + 4].copy_from_slice(&7u32.to_le_bytes());
        b[OFF_COMMAND_COUNT..OFF_COMMAND_COUNT + 4].copy_from_slice(&(n as u32).to_le_bytes());
        let keyboard = crate::keydll::KEYBOARD_DEFAULTS;
        for k in 0..n {
            let off = OFF_COMMANDS + BLOCK_SIZE * k;
            if k == 0 {
                b[off + 20..off + 20 + keyboard.len()].copy_from_slice(&keyboard);
            }
        }
        let tail = tail_offset(n);
        b[tail + TAIL_NAME..tail + TAIL_NAME + 5].copy_from_slice(b"Anon\0");
        b[tail + TAIL_PROFILE_NAME..tail + TAIL_PROFILE_NAME + 8].copy_from_slice(b"default\0");
        b[tail + TAIL_STAMP..tail + TAIL_STAMP + 4].copy_from_slice(&1u32.to_le_bytes());
        b[tail + TAIL_FLAG..tail + TAIL_FLAG + 4].copy_from_slice(&1u32.to_le_bytes());
        b
    }

    #[test]
    fn file_size_is_192_more_35_per_controller() {
        assert_eq!(file_size(0), 192);
        assert_eq!(file_size(1), 227);
        assert_eq!(file_size(2), 262);
        assert_eq!(file_size(3), 297);
        assert_eq!(tail_offset(1), 0xa7);
        assert_eq!(tail_offset(2), 0xca);
        assert_eq!(TAIL_SIZE, 0x106 - 0xca);
    }

    #[test]
    fn read_one_synthetic_file() {
        let b = synthetic(2, 0);
        let ini = LemansIni::parse(&b).expect("the synthetic file");
        assert_eq!(ini.commands.len(), 2);
        assert_eq!(ini.command_count, 2);
        assert_eq!(ini.adapter, 0);
        assert_eq!(ini.mode, 7);
        assert_eq!(ini.player_name(), "Anon");
        assert_eq!(ini.profile_name(), "default");
        assert!(ini.version_ok());
        assert_eq!(file_size(ini.commands.len()), b.len());
        assert_eq!(ini.commands[0].keys, crate::keydll::KEYBOARD_DEFAULTS);
    }

    #[test]
    fn renderer_and_adapter_zero() {
        assert_eq!(
            LemansIni::parse(&synthetic(1, 0)).unwrap().renderer(),
            Renderer::Glide
        );
        assert_eq!(
            LemansIni::parse(&synthetic(1, 1)).unwrap().renderer(),
            Renderer::D3d
        );
        assert_eq!(
            LemansIni::parse(&synthetic(1, 9)).unwrap().renderer(),
            Renderer::D3d
        );
    }

    #[test]
    fn refuse_one_short_file_or_with_count_do_not_match() {
        assert!(matches!(
            LemansIni::parse(&[0u8; 10]),
            Err(IniError::TooShort { .. })
        ));
        let mut b = synthetic(2, 0);
        b[OFF_COMMAND_COUNT..OFF_COMMAND_COUNT + 4].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(
            LemansIni::parse(&b),
            Err(IniError::BadCount { stored: 3, .. })
        ));
        let b = synthetic(2, 0);
        assert!(LemansIni::parse(&b[..261]).is_err());
    }

    #[test]
    fn name_is_cut_in_first_nul() {
        let mut b = synthetic(1, 0);
        let name = tail_offset(1) + TAIL_NAME;
        b[name..name + 10].copy_from_slice(b"Ab\0CDEFG\0\0");
        let ini = LemansIni::parse(&b).unwrap();
        assert_eq!(ini.player_name(), "Ab");
        assert_eq!(ini.player_name_raw.len(), NAME_LEN);
        assert_eq!(&ini.player_name_raw[3..7], b"CDEF");
    }
}
