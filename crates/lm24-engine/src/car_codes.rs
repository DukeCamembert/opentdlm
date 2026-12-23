//! Data of the cheat codes of screen 45 (`FUN_10040750`, `frontend.dll`).
//!
//! - `easy` (`DAT_101e28f0`, third `u32` of `reload.dat`): when set, `FUN_1001a370`
//!   (`frontend_exit`) multiplies `+0x20e14/+0x20e0c/+0x20e10` by 0.5 and sets `+0x20e44 = 1`
//!   ([`apply_easy`]).
//! - `speedo2`/`speedo3`: the only writers of `+0x20e40` ([`code_speedo`]).
//! - 4 car codes (`Toyota1999` 0x14, `1999Audi` 0x50, `19BMW99` 0x51, `Deboracing` 0x49) with a
//!   common block of 22 fields ([`TestBlock`]). The branch ends with `+0x209d8 = 0` and
//!   `+0x1c = 3` (`0x100411e0`/`0x100411eb`, the race gate): it is the original's only path to
//!   cars 20/80/81/73. In the rewrite: `RaceOrigin::CarCode` (`frontend.rs`).

/// `+0x20e40` by code: `speedo2` (`0x10095bc0`) = 1 (written at `0x100414d5`), `speedo3`
/// (`0x10095bb4`) = 2 (`0x10041503`).
pub fn code_speedo(code: &str) -> Option<u8> {
    match code.to_ascii_lowercase().as_str() {
        "speedo2" => Some(1),
        "speedo3" => Some(2),
        _ => None,
    }
}

/// Car of each of the 4 codes (`+0x20e04`).
pub fn code_car(code: &str) -> Option<u8> {
    match code.to_ascii_lowercase().as_str() {
        "toyota1999" => Some(0x14),
        "1999audi" => Some(0x50),
        "19bmw99" => Some(0x51),
        "deboracing" => Some(0x49),
        _ => None,
    }
}

/// The 22 common fields written by the 4 car branches (name = offset in the player block).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TestBlock {
    pub e20c80: u32,
    pub e20c84: u32,
    pub e20d44: u32,
    pub e20e04: u32,
    pub e20e50: u32,
    pub e20e58: u32,
    pub e20e54: u32,
    pub e20c78: u32,
    pub e20c44: u32,
    pub e20c7c: u32,
    pub e20e4c: u32,
    pub e20e64: u32,
    pub e20e78: u32,
    pub e20e6c: u32,
    pub e20e68: f32,
    pub e20e5c: u32,
    pub e20c74: u32,
    pub e20e0c: f32,
    pub e20e18: f32,
    pub e20e14: f32,
    pub e20e10: f32,
    pub e209d8: u32,
    /// `+0x1c` = 3.
    pub e1c: u32,
}

impl TestBlock {
    /// The block of a car; `None` if it is not one of the 4 codes.
    pub fn from_code(code: &str) -> Option<Self> {
        Some(Self::from_car(u32::from(code_car(code)?)))
    }

    /// The block the 4 branches write for car `c` (`0x100410c3..0x100411eb` in `Deboracing`).
    pub fn from_car(c: u32) -> Self {
        Self {
            e20c80: 1,
            e20c84: c,
            e20d44: c,
            e20e04: c,
            e20e50: 0xc4e0,
            e20e58: 0,
            e20e54: 0,
            e20c78: 0,
            e20c44: 1,
            e20c7c: 7,
            e20e4c: 0,
            e20e64: 1,
            e20e78: 1,
            e20e6c: 1,
            e20e68: 0.5,
            e20e5c: 0,
            e20c74: 0,
            e20e0c: 0.5,
            e20e18: 0.5,
            e20e14: 0.5,
            e20e10: 0.5,
            e209d8: 0,
            e1c: 3,
        }
    }
}

/// `FUN_1001a370`: with `easy`, multiplies `[+0x20e0c, +0x20e10, +0x20e14]` by 0.5 and returns
/// `Some(1)` for `+0x20e44`; otherwise does nothing (`None`).
pub fn apply_easy(easy: bool, factors: &mut [f32; 3]) -> Option<i32> {
    if !easy {
        return None;
    }
    for f in factors.iter_mut() {
        *f *= 0.5;
    }
    Some(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easy_multiplies_per_middle_and_puts_e44() {
        let mut f = [1.0, 0.8, 0.5];
        assert_eq!(apply_easy(true, &mut f), Some(1));
        assert_eq!(f, [0.5, 0.4, 0.25]);
        let mut g = [1.0; 3];
        assert_eq!(apply_easy(false, &mut g), None);
        assert_eq!(g, [1.0; 3]);
    }

    #[test]
    fn speedo2_e_1_e_speedo3_e_2() {
        assert_eq!(code_speedo("speedo2"), Some(1));
        assert_eq!(code_speedo("SPEEDO3"), Some(2));
        assert_eq!(code_speedo("prevoff"), None);
    }

    #[test]
    fn n4_cars_share_block() {
        for (c, car) in [
            ("Toyota1999", 0x14),
            ("1999Audi", 0x50),
            ("19BMW99", 0x51),
            ("Deboracing", 0x49),
        ] {
            let b = TestBlock::from_code(c).unwrap();
            assert_eq!((b.e20e04, b.e20c84, b.e20d44), (car, car, car));
            assert_eq!((b.e20c7c, b.e1c, b.e20e50), (7, 3, 0xc4e0));
            assert_eq!(b.e20e68, 0.5);
        }
        assert!(TestBlock::from_code("prevoff").is_none());
    }
}
