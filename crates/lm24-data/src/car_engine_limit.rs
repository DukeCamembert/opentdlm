//! `car+0x209c`: the engine limit (cut/shift rpm).
//!
//! * player init (`FUN_00420fa0`): `20e0`, or, for the active player, `20e8 + (20e0 − 20e8)/2`;
//! * parser (`FUN_00486360`): `209c = 20e0` if outside `[20e8, 20e0]`;
//! * per frame (`PlayerDrive`, `0x439668..`): `∓25`, clamped to `[20e8, 20e0]`.

/// Step per frame of `+0x209c`.
pub const STEP_209C: i32 = 25;

/// Initial value of `+0x209c` for the player.
pub fn init_209c(c20e0: i32, c20e8: i32, active_player: bool) -> i32 {
    if active_player {
        c20e8 + (c20e0 - c20e8) / 2
    } else {
        c20e0
    }
}

/// Step per frame: `−25` if `brake_low`, otherwise `+25` if `brake_high`; clamp `[20e8, 20e0]`.
pub fn step_209c(
    c209c: i32,
    brake_low: bool,
    brake_high: bool,
    c20e0: i32,
    c20e8: i32,
) -> i32 {
    let v = if brake_low {
        c209c - STEP_209C
    } else if brake_high {
        c209c + STEP_209C
    } else {
        c209c
    };
    if v < c20e8 {
        c20e8
    } else if v > c20e0 {
        c20e0
    } else {
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn init() {
        assert_eq!(init_209c(8000, 2000, false), 8000);
        assert_eq!(init_209c(8000, 2000, true), 5000);
        assert_eq!(init_209c(8001, 2000, true), 5000);
    }

    #[test]
    fn run_step() {
        assert_eq!(step_209c(5000, true, false, 8000, 2000), 4975);
        assert_eq!(step_209c(5000, false, true, 8000, 2000), 5025);
        assert_eq!(step_209c(5000, true, true, 8000, 2000), 4975);
        assert_eq!(step_209c(5000, false, false, 8000, 2000), 5000);
        assert_eq!(step_209c(2010, true, false, 8000, 2000), 2000);
        assert_eq!(step_209c(7990, false, true, 8000, 2000), 8000);
    }
}
