//! The frontend's car table (team, model, *Speed/Acceleration/Handling/Brake*), read from the
//! installed `Bin\frontend.dll` at run time.
//!
//! The original does not read it from a file: `FUN_1001c7e0` writes it by hand at `0x10209c20 + car
//! × 0x10a`:
//!
//! | field | what |
//! |---|---|
//! | `+0x000` byte | the car exists |
//! | `+0x002` 128 B | the team (text) |
//! | `+0x082` 128 B | the model (text) |
//! | `+0x106..+0x109` bytes | Speed, Acceleration, Handling, Brake |
//!
//! So this module runs that stretch of code in a minimal interpreter.

use std::path::Path;

/// The image base of `frontend.dll`.
const BASE: u32 = 0x1000_0000;
/// The start of the table (`0x10209c20`).
pub const TABLE: u32 = 0x1020_9c20;
/// The step between cars.
pub const STEP: u32 = 0x10a;
/// How many records the 1st loop initialises (`0x10209d26` to `< 0x1021050e`, step `0x10a`).
pub const RECORDS: usize = 100;
/// The list of the numbers that exist (`u32`, from `0x10093244` to `< 0x100932f4`).
const LIST: (u32, u32) = (0x1009_3244, 0x1009_32f4);
/// The stretch without jumps that writes the texts and the numbers.
const CHANGE: (u32, u32) = (0x1001_c832, 0x1001_df71);
/// The default of the four statistics (the `EBX = 4` of the 1st loop).
const DEFAULT: u8 = 4;

/// A car of the table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontendCar {
    /// The car number (the same as `%d.avi` and `+0x20e04`).
    pub number: u32,
    /// The team (`+0x002`).
    pub team: String,
    /// The model (`+0x082`).
    pub model: String,
    /// *Speed* (`+0x106`).
    pub speed: u8,
    /// *Acceleration* (`+0x107`).
    pub acceleration: u8,
    /// *Handling* (`+0x108`).
    pub stability: u8,
    /// *Brake* (`+0x109`).
    pub braking: u8,
}

/// The cars that exist, by increasing number.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CarTable {
    pub cars: Vec<FrontendCar>,
}

/// Why the table could not be read.
#[derive(Debug)]
pub enum TableError {
    Io(std::io::Error),
    /// The file is not a 32-bit PE with base `0x10000000`.
    IsNotPe,
    /// An instruction the interpreter does not know (address, 1st byte).
    Instruction(u32, u8),
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            TableError::Io(e) => write!(f, "{e}"),
            TableError::IsNotPe => write!(f, "frontend.dll is not the expected PE"),
            TableError::Instruction(a, b) => {
                write!(f, "unknown instruction at {a:#x} (byte {b:#04x})")
            }
        }
    }
}

impl CarTable {
    /// Reads `Bin\frontend.dll` (read only) and runs the stretch of `FUN_1001c7e0`.
    pub fn open(dll: impl AsRef<Path>) -> Result<Self, TableError> {
        Self::from_dll(&std::fs::read(dll).map_err(TableError::Io)?)
    }

    /// The same, from the bytes of the `.dll`.
    pub fn from_dll(dll: &[u8]) -> Result<Self, TableError> {
        let mut m = Interpreter::new(dll).ok_or(TableError::IsNotPe)?;
        // The 1st loop: all "does not exist" and 4/4/4/4.
        for c in 0..RECORDS as u32 {
            let r = TABLE + c * STEP;
            m.write(r, 0, 1);
            for i in 0..4 {
                m.write(r + 0x106 + i, DEFAULT as u32, 1);
            }
        }
        // The 2nd loop: the numbers in the list exist.
        let mut last = 0;
        let mut p = LIST.0;
        while p < LIST.1 {
            last = m.read(p, 4);
            m.write(TABLE + last * STEP, 1, 1);
            p += 4;
        }
        m.regs = [
            last * 0x85,
            LIST.1,
            last * 0x21,
            DEFAULT as u32,
            0,
            0,
            0,
            0,
        ];
        m.run(CHANGE.0, CHANGE.1)?;
        let mut cars = Vec::new();
        for c in 0..RECORDS as u32 {
            let r = TABLE + c * STEP;
            if m.read(r, 1) == 0 {
                continue;
            }
            cars.push(FrontendCar {
                number: c,
                team: m.text(r + 0x002, 128),
                model: m.text(r + 0x082, 128),
                speed: m.read(r + 0x106, 1) as u8,
                acceleration: m.read(r + 0x107, 1) as u8,
                stability: m.read(r + 0x108, 1) as u8,
                braking: m.read(r + 0x109, 1) as u8,
            });
        }
        Ok(CarTable { cars })
    }

    /// The car `number`, if it exists.
    pub fn car(&self, number: u32) -> Option<&FrontendCar> {
        self.cars.iter().find(|c| c.number == number)
    }
}

/// A minimal 32-bit x86: only the forms of `MOV` this stretch uses, over the image of the `.dll`
/// with a write layer on top.
struct Interpreter<'a> {
    dll: &'a [u8],
    /// (relative virtual address, virtual size, file offset, file size)
    sections: Vec<(u32, u32, u32, u32)>,
    written: std::collections::HashMap<u32, u8>,
    /// EAX, ECX, EDX, EBX, ESP, EBP, ESI, EDI (the encoding order).
    regs: [u32; 8],
}

impl<'a> Interpreter<'a> {
    fn new(dll: &'a [u8]) -> Option<Self> {
        let u16_ =
            |o: usize| Some(u16::from_le_bytes(dll.get(o..o + 2)?.try_into().ok()?) as usize);
        let u32_ = |o: usize| Some(u32::from_le_bytes(dll.get(o..o + 4)?.try_into().ok()?));
        let pe = u32_(0x3c)? as usize;
        if dll.get(pe..pe + 4)? != b"PE\0\0" || u32_(pe + 24 + 28)? != BASE {
            return None;
        }
        let (n, opt) = (u16_(pe + 6)?, u16_(pe + 20)?);
        let ini = pe + 24 + opt;
        let sections = (0..n)
            .map(|i| {
                let o = ini + i * 40;
                Some((u32_(o + 12)?, u32_(o + 8)?, u32_(o + 20)?, u32_(o + 16)?))
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            dll,
            sections,
            written: Default::default(),
            regs: [0; 8],
        })
    }

    fn byte(&self, va: u32) -> u8 {
        if let Some(b) = self.written.get(&va) {
            return *b;
        }
        let r = va.wrapping_sub(BASE);
        for &(v, vs, o, rs) in &self.sections {
            if r >= v && r < v + vs.max(rs) {
                let d = r - v;
                return if d < rs {
                    self.dll.get((o + d) as usize).copied().unwrap_or(0)
                } else {
                    0
                };
            }
        }
        0
    }

    fn read(&self, va: u32, n: u32) -> u32 {
        (0..n).fold(0, |acc, i| acc | (self.byte(va + i) as u32) << (8 * i))
    }

    fn write(&mut self, va: u32, v: u32, n: u32) {
        for i in 0..n {
            self.written.insert(va + i, (v >> (8 * i)) as u8);
        }
    }

    fn text(&self, va: u32, max: u32) -> String {
        (0..max)
            .map(|i| self.byte(va + i))
            .take_while(|&b| b != 0)
            .map(char::from)
            .collect()
    }

    /// Register `r` with `n` bytes (`n = 1`: `AL..BL` for 0..3, `AH..BH` for 4..7).
    fn reg(&self, r: usize, n: u32) -> u32 {
        match n {
            4 => self.regs[r],
            2 => self.regs[r] & 0xffff,
            _ if r >= 4 => (self.regs[r & 3] >> 8) & 0xff,
            _ => self.regs[r] & 0xff,
        }
    }

    fn put_reg(&mut self, r: usize, v: u32, n: u32) {
        match n {
            4 => self.regs[r] = v,
            2 => self.regs[r] = (self.regs[r] & 0xffff_0000) | (v & 0xffff),
            _ if r >= 4 => self.regs[r & 3] = (self.regs[r & 3] & !0xff00) | ((v & 0xff) << 8),
            _ => self.regs[r] = (self.regs[r] & !0xff) | (v & 0xff),
        }
    }

    /// Runs from `ini` to `end` (exclusive).
    fn run(&mut self, ini: u32, end: u32) -> Result<(), TableError> {
        let mut pc = ini;
        while pc < end {
            let start = pc;
            let (mut de16, mut rep) = (false, false);
            loop {
                match self.byte(pc) {
                    0x66 => de16 = true,
                    0xf3 => rep = true,
                    _ => break,
                }
                pc += 1;
            }
            let op = self.byte(pc);
            let n = if de16 { 2 } else { 4 };
            match op {
                // MOV r32/r16, imm
                0xb8..=0xbf => {
                    let v = self.read(pc + 1, n);
                    self.put_reg((op - 0xb8) as usize, v, n);
                    pc += 1 + n;
                }
                // MOV r8, imm8
                0xb0..=0xb7 => {
                    let v = self.read(pc + 1, 1);
                    self.put_reg((op - 0xb0) as usize, v, 1);
                    pc += 2;
                }
                // MOV r, [abs] / MOV [abs], r (only `mod = 00, rm = 101`: absolute address)
                0x88..=0x8b => {
                    let modrm = self.byte(pc + 1);
                    if modrm & 0xc7 != 0x05 {
                        return Err(TableError::Instruction(start, op));
                    }
                    let r = ((modrm >> 3) & 7) as usize;
                    let a = self.read(pc + 2, 4);
                    let t = if op & 1 == 0 { 1 } else { n };
                    if op >= 0x8a {
                        let v = self.read(a, t);
                        self.put_reg(r, v, t);
                    } else {
                        let v = self.reg(r, t);
                        self.write(a, v, t);
                    }
                    pc += 6;
                }
                // MOV AL/EAX, [abs] / MOV [abs], AL/EAX
                0xa0..=0xa3 => {
                    let a = self.read(pc + 1, 4);
                    let t = if op & 1 == 0 { 1 } else { n };
                    if op < 0xa2 {
                        let v = self.read(a, t);
                        self.put_reg(0, v, t);
                    } else {
                        let v = self.reg(0, t);
                        self.write(a, v, t);
                    }
                    pc += 5;
                }
                // MOV [abs], imm
                0xc6 | 0xc7 => {
                    if self.byte(pc + 1) != 0x05 {
                        return Err(TableError::Instruction(start, op));
                    }
                    let a = self.read(pc + 2, 4);
                    let t = if op == 0xc6 { 1 } else { n };
                    let v = self.read(pc + 6, t);
                    self.write(a, v, t);
                    pc += 6 + t;
                }
                // [REP] MOVSB / MOVSW / MOVSD (forwards)
                0xa4 | 0xa5 => {
                    let t = if op == 0xa4 { 1 } else { n };
                    let times = if rep {
                        std::mem::take(&mut self.regs[1])
                    } else {
                        1
                    };
                    for _ in 0..times {
                        let v = self.read(self.regs[6], t);
                        self.write(self.regs[7], v, t);
                        self.regs[6] = self.regs[6].wrapping_add(t);
                        self.regs[7] = self.regs[7].wrapping_add(t);
                    }
                    pc += 1;
                }
                _ => return Err(TableError::Instruction(start, op)),
            }
        }
        Ok(())
    }
}
