//! Pure port of `FUN_00455320` (0x455320): constants that depend on the race length
//! (`DAT_004bdb20`, -1 = no limit). Not wired yet.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RaceConstants {
    pub d_6f57f4: i32,
    pub d_6fb764: i32,
    pub d_6fb77c: i32,
    pub d_6fba18: i32,
    pub d_6fba1c: i32,
    pub d_6fba20: i32,
}

/// `n = (arg == -1) ? 8 : |arg|/4500`, clamped to [8,24]; `pits_off` (`DAT_006eac28 == 0`) zeroes
/// the pit value.
pub fn race_constants(length: i32, pits_off: bool) -> RaceConstants {
    let n: i32 = if length == -1 {
        8
    } else {
        (length.unsigned_abs() / 4500).clamp(8, 24) as i32
    };
    RaceConstants {
        d_6f57f4: 0x4000 / n,
        d_6fb764: if pits_off { 0 } else { 0x100 / n },
        d_6fb77c: 0x6000 / n,
        d_6fba18: (n << 12) >> 3,
        d_6fba1c: (n * 0x9c4) >> 3,
        d_6fba20: (n * 0xfa) >> 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base8() -> RaceConstants {
        RaceConstants {
            d_6f57f4: 0x800,
            d_6fb764: 0x20,
            d_6fb77c: 0xc00,
            d_6fba18: 0x1000,
            d_6fba1c: 0x9c4,
            d_6fba20: 0xfa,
        }
    }

    #[test]
    fn race_constants_without_limit_is_eight() {
        assert_eq!(race_constants(-1, false), base8());
        assert_eq!(race_constants(8 * 4500, false), base8());
        assert_eq!(race_constants(4499, false), base8());
    }

    #[test]
    fn twelve_race_constants() {
        let c = race_constants(12 * 4500, false);
        assert_eq!(c.d_6fba20, 12 * 0xfa >> 3);
        assert_eq!(c.d_6fba1c, 12 * 0x9c4 >> 3);
        assert_eq!(c.d_6fba18, 0x1800);
        assert_eq!(c.d_6fb77c, 0x6000 / 12);
        assert_eq!(c.d_6fb764, 0x100 / 12);
        assert_eq!(c.d_6f57f4, 0x4000 / 12);
    }

    #[test]
    fn race_constants_saturates_24() {
        let a = race_constants(24 * 4500, false);
        assert_eq!(a, race_constants(100 * 4500, false));
        assert_eq!(a.d_6fba18, 0x3000);
        assert_eq!(a.d_6fb77c, 0x400);
        assert_eq!(a.d_6fb764, 10);
        assert_eq!(a.d_6f57f4, 0x4000 / 24);
    }

    #[test]
    fn race_pits_off_constants() {
        let c = race_constants(12 * 4500, true);
        assert_eq!(c.d_6fb764, 0);
        assert_eq!(c.d_6f57f4, 0x4000 / 12);
        assert_eq!(race_constants(-1, true).d_6fb764, 0);
    }
}
