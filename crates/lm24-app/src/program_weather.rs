//! **The weather that stays from one race to the next.**
//!
//! `FUN_00465710(code)` only writes the weather globals for codes `1..=0x21` of the `.coN`. With the
//! time scale at 0 and another code (0: *Practice* with fog or storm at *Sunrise*/*Sunset*, where
//! `FUN_10024860` has no branch) it goes to the final `else`, which only writes `0x6c9f84 = 0` and
//! `0x706354 = 0`, and then `0x706260` from `0x6eae14` (`0, 1, 2 → 200, 250, 500`; with 3 it does
//! not write). The rest stays as the last race left it: its `FUN_00465710` or, in the 24 Hours,
//! `FUN_0048f890` (`0x706268`, `0x706260`, `0x6fd856`, the fog colour `0x6fd974..976`, the distance
//! and `0x6fe1de`) with the `0x6fe218 = 0xff` and `0x6fd7d4 = 1` of the code 0 branch with a non-zero
//! scale. `0x706268` is only cleared once per program start (`FUN_00462cd0`, guard
//! `DAT_00708448`); the others are start-up zeros.
//!
//! `0x6eae00` and `0x6eae14` are not here: they are the frontend's shared memory
//! (`+0x20e4c`/`+0x20e60`), which the menu writes before each race (`FrameConfig::weather_6eae00`
//! and `rain_6eae14`).
//!
//! In the rewrite: the drawing keeps in [`PROGRAM_WEATHER`] the weather of each frame
//! ([`written_weather`]) and the next race copies it to `FrameBinding::previous_weather`.

use crate::frame_link::FrameBinding;

/// The weather globals that a code outside `1..=0x21` leaves as they were.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ProgramWeather {
    /// `DAT_00706268` (the rain).
    pub v706268: i32,
    /// `DAT_00706260` (the rain density).
    pub v706260: i32,
    /// `DAT_006fd856` (the fog).
    pub v6fd856: bool,
    /// The fog colour (`0x6fd976/975/974`) and distance put in the `Gfx`.
    pub fog: ([u8; 3], f32),
    /// `DAT_006fe1de` (the lightning).
    pub v6fe1de: bool,
    /// `DAT_006fe218` (the glare cap).
    pub v6fe218: i32,
    /// `DAT_006fd7d4` (there is a sun).
    pub v6fd7d4: bool,
    /// `DAT_006fd854` (clean sky: the fireworks).
    pub v6fd854: bool,
}

/// The weather the last race left (the program starts with zeros).
pub static PROGRAM_WEATHER: std::sync::Mutex<ProgramWeather> =
    std::sync::Mutex::new(ProgramWeather {
        v706268: 0,
        v706260: 0,
        v6fd856: false,
        fog: ([0; 3], 0.0),
        v6fe1de: false,
        v6fe218: 0,
        v6fd7d4: false,
        v6fd854: false,
    });

/// The kept weather.
pub fn kept() -> ProgramWeather {
    *PROGRAM_WEATHER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Keeps the weather of this frame.
pub fn keep(c: ProgramWeather) {
    *PROGRAM_WEATHER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = c;
}

/// This frame's `FUN_00465710` does not write the weather: scale 0 and a code outside `1..=0x21`.
/// Without a code (`None`, no palette) it does not apply.
pub fn not_written(f: &FrameBinding) -> bool {
    f.cfg.scale == 0
        && f
            .code_co
            .is_some_and(|c| crate::branch_binding::code_weather(c).is_none())
}

/// The `0x706260` that the end of `FUN_00465710` writes from `0x6eae14` (`None` with 3).
pub fn density_from_6eae14(e14: i32) -> Option<i32> {
    match e14 {
        0 => Some(200),
        1 => Some(0xfa),
        2 => Some(500),
        _ => None,
    }
}

/// The weather as the globals have it in this frame.
pub fn written_weather(f: &FrameBinding) -> ProgramWeather {
    use crate::branch_binding as bb;
    let e = bb::frame_inputs(f);
    let fog = bb::frame_fog(f, 1.0);
    let (v6fe218, v6fd7d4) = sun_time(f);
    let a = &f.previous_weather;
    let v6fe1de = if f.cfg.scale != 0 {
        f.weather.conditions.get(f.weather.current).is_some_and(|c| c.lightning)
    } else if not_written(f) {
        a.v6fe1de
    } else {
        f.code_co
            .and_then(bb::code_weather)
            .is_some_and(|k| k.v6eae00 == 3)
    };
    ProgramWeather {
        v706268: e.v706268,
        v706260: e.v706260,
        v6fd856: bb::has_fog(f),
        fog: fog.unwrap_or(a.fog),
        v6fe1de,
        v6fe218,
        v6fd7d4,
        v6fd854: crate::fireworks::clean_sky(f),
    }
}

/// The glare cap (`0x6fe218`) and whether there is a sun (`0x6fd7d4`).
pub fn sun_time(f: &FrameBinding) -> (i32, bool) {
    if not_written(f) {
        return (f.previous_weather.v6fe218, f.previous_weather.v6fd7d4);
    }
    crate::sun::code_time(f.code_co.filter(|_| f.cfg.scale == 0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame_link::FrameConfig;

    fn frame(code: i32, previous: ProgramWeather) -> FrameBinding {
        let mut f = FrameBinding::new(FrameConfig::default(), Default::default());
        f.code_co = Some(code);
        f.previous_weather = previous;
        f
    }

    /// With code 0 and scale 0 everything the previous race left stays; `0x6c9f84` is 0.
    #[test]
    fn code_0_keeps_the_previous_race_weather() {
        let storm = written_weather(&frame(0x1b, ProgramWeather::default()));
        assert_eq!(storm.v706268, 1);
        assert_eq!(storm.v706260, 200);
        assert!(storm.v6fe1de);
        assert_eq!((storm.v6fe218, storm.v6fd7d4), (0, false));
        let f = frame(0, storm);
        assert!(not_written(&f));
        let e = crate::branch_binding::frame_inputs(&f);
        assert_eq!((e.v706268, e.v706260, e.v6c9f84), (1, 200, 0));
        assert_eq!(written_weather(&f), storm);
        // The fog of code 0x21 stays too.
        let fog = written_weather(&frame(0x21, ProgramWeather::default()));
        let f = frame(0, fog);
        assert!(crate::branch_binding::has_fog(&f));
        assert_eq!(crate::branch_binding::frame_fog(&f, 1.0), Some(([0x10; 3], 0.15)));
        assert!(!crate::fireworks::clean_sky(&f));
    }

    /// The `0x706260` of code 0 follows the frontend's `0x6eae14` when it is 0..2.
    #[test]
    fn code_0_density_follows_6eae14() {
        let previous = ProgramWeather { v706268: 1, v706260: 500, ..Default::default() };
        let mut f = frame(0, previous);
        f.cfg.rain_6eae14 = Some(1);
        assert_eq!(crate::branch_binding::frame_inputs(&f).v706260, 0xfa);
        f.cfg.rain_6eae14 = Some(3);
        assert_eq!(crate::branch_binding::frame_inputs(&f).v706260, 500);
    }

    /// The storm (`0x6eae00 == 3`) of code 0 is the frontend option.
    #[test]
    fn code_0_storm_is_the_frontend_one() {
        let mut f = frame(0, ProgramWeather::default());
        assert!(!crate::branch_binding::has_storm(&f));
        f.cfg.weather_6eae00 = 3;
        assert!(crate::branch_binding::has_storm(&f));
    }
}
