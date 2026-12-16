//! The names of each car model (the engine's table `0xa22970 + nn × 0x8c`), taken from the
//! installed `lemans.exe`, so that they are not stored in this repository.
//!
//! `FUN_0048ca80` fills the table once, at start-up. The compiler copied each name in two mixed
//! ways (`LEA` + `REP MOVSD` and direct `MOV`s), so this module runs that straight stretch of code
//! over the bytes of the executable in a tiny interpreter.

use std::collections::HashMap;
use std::path::Path;

use crate::translations::{sections, Section};

/// `0xa22970`: record 0 of the table.
pub const TABLE: u32 = 0xa2_2970;
/// The size of a record.
pub const RECORD: u32 = 0x8c;
/// The records `0..=0x63` (the loop `0x48dfc3..0x48e078` goes up to `0x63`; the table ends at
/// `0xa26020`).
pub const RECORDS: usize = 0x64;
/// The size of each name (`0x40`, what `FUN_00489240` copies).
pub const NAME: u32 = 0x40;
/// The straight code that writes the names: from `MOV byte [0xa22970], 0` to the `MOV EAX, 0x63` of
/// the loop.
pub const START: u32 = 0x48_caf0;
pub const END: u32 = 0x48_dfc3;

/// Both names of a model: `[name 1 (+0x00), name 2 (+0x40)]`.
pub type ModelNames = [String; 2];

/// The stack on entry: the argument of `PUSH 0x4a6718; CALL 0x48fbfd` (`0x48cae6`), which the
/// caller has not popped yet.
pub const INPUT_STACK: [u32; 1] = [0x4a_6718];

pub(crate) struct Machine<'a> {
    exe: &'a [u8],
    s: &'a [Section],
    r: [u32; 8],
    stack: Vec<u32>,
    written: HashMap<u32, u8>,
}

impl<'a> Machine<'a> {
    fn displacement(&self, va: u32) -> Option<usize> {
        self.s.iter().find_map(|(_, base, start, size)| {
            let d = va.checked_sub(*base)? as usize;
            (d < *size).then_some(start + d)
        })
    }

    /// The byte at `va`: what the code already wrote, else the file's, else 0 (the `.bss`).
    fn read(&self, va: u32) -> u8 {
        if let Some(&b) = self.written.get(&va) {
            return b;
        }
        self.displacement(va).and_then(|o| self.exe.get(o)).copied().unwrap_or(0)
    }

    fn write(&mut self, va: u32, bytes: &[u8]) {
        for (i, &b) in bytes.iter().enumerate() {
            self.written.insert(va.wrapping_add(i as u32), b);
        }
    }

    fn u32_in(&self, va: u32) -> u32 {
        u32::from_le_bytes([self.read(va), self.read(va + 1), self.read(va + 2), self.read(va + 3)])
    }

    /// `MOVS` of `n` bytes: `[EDI] ← [ESI]`, both advance (`DF = 0`).
    fn movs(&mut self, n: u32) {
        for _ in 0..n {
            let b = self.read(self.r[6]);
            self.written.insert(self.r[7], b);
            self.r[6] = self.r[6].wrapping_add(1);
            self.r[7] = self.r[7].wrapping_add(1);
        }
    }

    /// A machine over the bytes of the `exe` (sections `s`), with the registers at 0 and the
    /// `stack`.
    pub(crate) fn new(exe: &'a [u8], s: &'a [Section], stack: &[u32]) -> Self {
        Machine { exe, s, r: [0; 8], stack: stack.to_vec(), written: HashMap::new() }
    }

    /// The 8-bit register `i` (`AL, CL, DL, BL, AH, CH, DH, BH`).
    fn r8(&self, i: u8) -> u8 {
        let i = usize::from(i);
        if i < 4 {
            self.r[i] as u8
        } else {
            (self.r[i - 4] >> 8) as u8
        }
    }

    /// Runs `[start, end)`.
    pub(crate) fn run(&mut self, start: u32, end: u32) -> Result<(), String> {
        let mut pc = start;
        while pc < end {
            let c = |k: u32| self.read(pc + k);
            let op = c(0);
            let error = || {
                let b: Vec<String> = (0..8).map(|k| format!("{:02x}", c(k))).collect();
                format!("unknown instruction at {pc:#x}: {}", b.join(" "))
            };
            let tam = match op {
                // MOV byte [disp32], imm8
                0xc6 if c(1) == 0x05 => {
                    let a = self.u32_in(pc + 2);
                    let v = c(6);
                    self.write(a, &[v]);
                    7
                }
                // MOV dword [disp32], imm32
                0xc7 if c(1) == 0x05 => {
                    let a = self.u32_in(pc + 2);
                    let v = self.u32_in(pc + 6);
                    self.write(a, &v.to_le_bytes());
                    10
                }
                // MOV r32, imm32 (`C7 /0`, mod 11)
                0xc7 if c(1) & 0xf8 == 0xc0 => {
                    self.r[usize::from(c(1) & 7)] = self.u32_in(pc + 2);
                    6
                }
                // MOV r32, imm32 (`B8+r`)
                0xb8..=0xbf => {
                    self.r[usize::from(op - 0xb8)] = self.u32_in(pc + 1);
                    5
                }
                // LEA r32, [disp32]
                0x8d if c(1) & 0xc7 == 0x05 => {
                    self.r[usize::from((c(1) >> 3) & 7)] = self.u32_in(pc + 2);
                    6
                }
                // MOV r32, r32 (`8B`, mod 11: reg ← rm)
                0x8b if c(1) & 0xc0 == 0xc0 => {
                    self.r[usize::from((c(1) >> 3) & 7)] = self.r[usize::from(c(1) & 7)];
                    2
                }
                // MOV r32, r32 (`89`, mod 11: rm ← reg)
                0x89 if c(1) & 0xc0 == 0xc0 => {
                    self.r[usize::from(c(1) & 7)] = self.r[usize::from((c(1) >> 3) & 7)];
                    2
                }
                // MOV [disp32], r32
                0x89 if c(1) & 0xc7 == 0x05 => {
                    let a = self.u32_in(pc + 2);
                    let v = self.r[usize::from((c(1) >> 3) & 7)].to_le_bytes();
                    self.write(a, &v);
                    6
                }
                // MOV [disp32], r8 (`AH..BH` are the high bytes of `EAX..EBX`)
                0x88 if c(1) & 0xc7 == 0x05 => {
                    let a = self.u32_in(pc + 2);
                    let v = self.r8((c(1) >> 3) & 7);
                    self.write(a, &[v]);
                    6
                }
                // MOV [moffs32], EAX / AL
                0xa3 => {
                    let a = self.u32_in(pc + 1);
                    let v = self.r[0].to_le_bytes();
                    self.write(a, &v);
                    5
                }
                0xa2 => {
                    let a = self.u32_in(pc + 1);
                    let v = self.r[0] as u8;
                    self.write(a, &[v]);
                    5
                }
                // XOR r32, r32 (`33`, mod 11)
                0x33 if c(1) & 0xc0 == 0xc0 => {
                    let v = self.r[usize::from(c(1) & 7)];
                    self.r[usize::from((c(1) >> 3) & 7)] ^= v;
                    2
                }
                // PUSH imm32 / PUSH r32 / POP r32 (the stack only holds values; `ESP` does not
                // count).
                0x68 => {
                    let v = self.u32_in(pc + 1);
                    self.stack.push(v);
                    5
                }
                0x50..=0x57 => {
                    let v = self.r[usize::from(op - 0x50)];
                    self.stack.push(v);
                    1
                }
                0x58..=0x5f => {
                    let v = self.stack.pop().ok_or_else(|| format!("POP with an empty stack at {pc:#x}"))?;
                    self.r[usize::from(op - 0x58)] = v;
                    1
                }
                0xa4 => {
                    self.movs(1);
                    1
                }
                0xa5 => {
                    self.movs(4);
                    1
                }
                0x66 => match c(1) {
                    // MOV word [disp32], imm16
                    0xc7 if c(2) == 0x05 => {
                        let a = self.u32_in(pc + 3);
                        self.write(a, &[c(7), c(8)]);
                        9
                    }
                    // MOV word [disp32], r16
                    0x89 if c(2) & 0xc7 == 0x05 => {
                        let a = self.u32_in(pc + 3);
                        let v = self.r[usize::from((c(2) >> 3) & 7)].to_le_bytes();
                        self.write(a, &v[..2]);
                        7
                    }
                    // MOV word [moffs32], AX
                    0xa3 => {
                        let a = self.u32_in(pc + 2);
                        let v = self.r[0].to_le_bytes();
                        self.write(a, &v[..2]);
                        6
                    }
                    // MOVSW
                    0xa5 => {
                        self.movs(2);
                        2
                    }
                    _ => return Err(error()),
                },
                // REP MOVSD
                0xf3 if c(1) == 0xa5 => {
                    let n = self.r[1];
                    self.movs(n.wrapping_mul(4));
                    self.r[1] = 0;
                    2
                }
                _ => return Err(error()),
            };
            pc += tam;
        }
        Ok(())
    }

    /// The text of `n` bytes at `va`, up to the 1st zero (Latin-1).
    pub(crate) fn text(&self, va: u32, n: u32) -> String {
        (0..n)
            .map(|k| self.read(va + k))
            .take_while(|&b| b != 0)
            .map(char::from)
            .collect()
    }
}

/// Runs the code of `FUN_0048ca80` over the bytes of `lemans.exe` and returns the [`RECORDS`] pairs
/// of names.
pub fn from_bytes(exe: &[u8]) -> Result<Vec<ModelNames>, String> {
    let s = sections(exe).ok_or("lemans.exe is not a PE")?;
    let mut m = Machine::new(exe, &s, &INPUT_STACK);
    m.run(START, END)?;
    Ok((0..RECORDS as u32)
        .map(|nn| {
            let base = TABLE + nn * RECORD;
            [m.text(base, NAME), m.text(base + NAME, NAME)]
        })
        .collect())
}

/// The names of the installed `lemans.exe`, only if it is the supported version.
pub fn from_install(root: &Path) -> Result<Vec<ModelNames>, String> {
    match lm24_core::game_dir::exe_is_known(root) {
        Ok(true) => {}
        Ok(false) => {
            return Err(format!(
                "lemans.exe is not the supported version (MD5 ≠ {})",
                lm24_core::game_dir::LEMANS_EXE_MD5
            ))
        }
        Err(e) => return Err(format!("lemans.exe: {e}")),
    }
    let exe = std::fs::read(lm24_core::game_dir::game_exe(root)).map_err(|e| e.to_string())?;
    from_bytes(&exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_exit_from_lemans_exe() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("[skip] no installation at {root:?}");
            return;
        }
        let n = from_install(&root).expect("the whole code runs");
        assert_eq!(n.len(), RECORDS);
        assert_eq!(n[0], [String::new(), String::new()]);
        assert_eq!(n[1][0], "PANOZ ESPERANTE GTR1");
        assert_eq!(n[1][1], "PANOZ MOTORSPORTS");
        assert_eq!(n[2], ["PANOZ HYBRID".to_string(), "PANOZ HYBRID".to_string()]);
        let full = n.iter().filter(|r| !r[1].is_empty()).count();
        eprintln!("{full} models with a team name");
    }

    #[test]
    fn one_unknown_instruction_is_error() {
        assert!(from_bytes(b"MZ").is_err(), "no PE");
    }
}
