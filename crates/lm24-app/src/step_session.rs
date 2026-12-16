//! Session state of the human end-of-race block of `CarDynamics`, and the step environment filled
//! from it. No real audio: it only stores the requests.

/// Session state changed by the human end-of-race block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StepSession {
    /// `DAT_009fe42c == 1` (frozen game).
    pub frozen: bool,
    /// `sound_pause(0)` requested (`DAT_004b20c8`).
    pub paused_sound: bool,
    /// Radio/commentary pause(0) requested.
    pub paused_radio: bool,
    /// `DAT_00706255`.
    pub dat_706255: u8,
    /// `player+0x514 = 1`.
    pub abandonment: bool,
    /// `DAT_006eacf8`.
    pub dat_6eacf8: i32,
    /// `DAT_004bd998`.
    pub dat_4bd998: i32,
    /// `DAT_006c1aa0`: starts at 150 (`DAT_006ea9c0`).
    pub dat_6c1aa0: i32,
    /// Global lap counter `0x9fd6e8` (init 1, no clamp).
    pub lap: u32,
    /// The raw `DAT_006ea98c`, as the menu leaves it: sessions 9/10/11 run as 9/10/11 (literal
    /// `CMP`s of the original).
    pub dat_6ea98c: i32,
    /// `DAT_009fd6cc`: the Arcade time ran out (`RaceSimulateCars` `0x47b044`); the frame shows the
    /// «continue?».
    pub exhausted_time_9fd6cc: bool,
    /// The frame's `DAT_009fe42c` (`FrameState::end`), copied here before each step.
    pub frame_end: bool,
    /// Single-step request to the frame when the time runs out: `*(DAT_004bc634 + 0x26e4) = 0` (the
    /// car's camera).
    pub exhausted_time_request: bool,
    /// `DAT_009fe410`: 0 in `ResetAllVars` (`0x420bc2`) and `FUN_00427660` (`0x42786b`); set by
    /// `CarGateHit`.
    pub dat_9fe410: bool,
    /// `DAT_009fd6d4` in Time Attack: `0x60` at each `CarGateHit` bonus; the HUD (`0x407cf8..`)
    /// counts it down.
    pub dat_9fd6d4: i32,
    /// `DAT_006ea9c0[0..32]`: the times of the Time Attack clock (`+0x20a0c` of the frontend).
    pub table_6ea9c0: [i32; 32],
    /// `DAT_009fd700` in Time Attack (the gate of the strip, `FUN_00416240`, drawn by
    /// `FUN_004031c0`).
    pub dat_9fd700: i32,
    /// `DAT_006c1a94`: the fastest lap of the race (`0x7fffffff` in `FUN_0040ce60`).
    pub dat_6c1a94: i32,
    /// `DAT_006c1a9c`: the `car+0x14` (index in the car table) of that lap.
    pub dat_6c1a9c: i32,
    /// `DAT_006c1a98`: how many times `CarGateHit` set it to 1 since the last `FUN_0040ce60`. The
    /// HUD reads the change.
    pub counter_6c1a98: u32,
    /// `DAT_004bc81e` (`0x47c964..0x47c96f`): how many times the player started the last lap since
    /// the last reset.
    pub counter_4bc81e: u32,
    /// How many `FUN_0040ce60` (from `ResetAllVars`) have run: when it changes the HUD also resets
    /// its own state.
    pub season_40ce60: u32,
    /// The best lap closed by the player in this session (the `CarGateHit` branch that lowers
    /// `DAT_004bcc40`).
    pub player_best_lap: Option<i32>,
}

pub const DAT_6C1AA0_INITIAL: i32 = 150;
pub const DAT_6C1AA0_CAP: i32 = 0x708;

impl StepSession {
    pub fn new(mode: lm24_engine::modes::SessionMode) -> Self {
        Self {
            frozen: false,
            paused_sound: false,
            paused_radio: false,
            dat_706255: 1,
            abandonment: false,
            dat_6eacf8: 0,
            dat_4bd998: 0,
            dat_6c1aa0: DAT_6C1AA0_INITIAL,
            lap: 1,
            dat_6ea98c: mode.code(),
            exhausted_time_9fd6cc: false,
            frame_end: false,
            exhausted_time_request: false,
            dat_9fe410: false,
            dat_9fd6d4: 0,
            table_6ea9c0: lm24_engine::frontend::START_TARGETS,
            dat_9fd700: 1,
            dat_6c1a94: 0x7fff_ffff,
            dat_6c1a9c: 0,
            counter_6c1a98: 0,
            counter_4bc81e: 0,
            season_40ce60: 0,
            player_best_lap: None,
        }
    }

    /// What `ResetAllVars` (`0x420b70`) resets of this session at the start and restart of the
    /// race.
    pub fn reset_all_vars(&mut self) {
        self.dat_6c1aa0 = self.table_6ea9c0[0];
        self.lap = 1;
        self.dat_9fd700 = 1;
        self.exhausted_time_9fd6cc = false;
        self.exhausted_time_request = false;
        self.dat_9fe410 = false;
        // `FUN_0040ce60` (called by `0x420b70`): `6c1a94 = 0x7fffffff`, `6c1a98 = 0`.
        self.dat_6c1a94 = 0x7fff_ffff;
        self.counter_6c1a98 = 0;
        self.counter_4bc81e = 0;
        self.season_40ce60 = self.season_40ce60.wrapping_add(1);
        // `LoadTrackRecords` of `FUN_004235d0` sets `4bcc40` back to the record.
        self.player_best_lap = None;
    }

    /// `DAT_004bcc40` as the HUD reads it (`FUN_00406f00` `0x407b45`): the lower of the initial
    /// value and the session's best lap.
    pub fn dat_4bcc40(&self, from_start: i32) -> i32 {
        self.player_best_lap.map_or(from_start, |t| t.min(from_start))
    }

    /// The fastest lap of the race (`CarGateHit` `0x47c501..0x47c53f`, of any car).
    pub fn lap_more_fast(&mut self, c2078: i32, c2534: i32, c14: i32) {
        if c2078 < self.dat_6c1a94 && c2534 > 1 {
            self.dat_6c1a9c = c14;
            self.counter_6c1a98 = self.counter_6c1a98.wrapping_add(1);
            self.dat_6c1a94 = c2078;
        }
    }

    /// The bonus `DAT_006ea9c0[9fd6e8]`. Beyond the 32 the original reads the memory that follows
    /// (`0x6eaa40..`).
    pub fn lap_bonus(&self) -> i32 {
        self.table_6ea9c0.get(self.lap as usize).copied().unwrap_or(0)
    }

    /// `0x9fd6e8` += 1 (one lap; no clamp) and the `9fd700 = 9fd6e8 % 3` that follows each `INC` in
    /// `CarGateHit`.
    pub fn advance_lap(&mut self) {
        self.lap = self.lap.saturating_add(1);
        self.dat_9fd700 = rest_c(self.lap as i32, 3);
    }

    /// `CarGateHit`: `6c1aa0 += table[lap]` only if `6ea98c==1` and `car+0x25e5==0`; capped at
    /// 0x708. Returns whether it added.
    pub fn crossed_gate(&mut self, c25e5: u8) -> bool {
        if self.dat_6ea98c != 1 || c25e5 != 0 {
            return false;
        }
        self.dat_6c1aa0 = self
            .dat_6c1aa0
            .saturating_add(self.lap_bonus())
            .min(DAT_6C1AA0_CAP);
        true
    }

    /// Applies the globals of the end block (the human branch of `to_game` copies from the car).
    pub fn apply(&mut self, g: &lm24_data::car_rest_dynamics::GlobalEnd) {
        if g.abandon_player {
            self.abandonment = true;
        }
        if g.to_game {
            self.frozen = true;
            self.dat_706255 = 0;
            self.paused_sound = true;
            self.paused_radio = true;
        }
        if let Some(v) = g.dat_4bd998 {
            self.dat_4bd998 = v;
        }
        if let Some(v) = g.dat_6eacf8 {
            self.dat_6eacf8 = v;
        }
    }
}

/// C's `x % n` followed by `+ (x>>31 & 3)`: for `x >= 0` it is the remainder itself.
fn rest_c(x: i32, n: i32) -> i32 {
    if n == 0 {
        return 0;
    }
    let r = x.wrapping_rem(n);
    r.wrapping_add((r >> 31) & 3)
}

/// Car state touched by the end of the race (`+0x512/513/514/26b4`, `+0x55c`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CarInEnd {
    pub c512: u8,
    pub c513: u8,
    pub c514: u8,
    pub c26b4: i32,
    /// `car+0x55c = DAT_004bc7fc` requested (the arrival routine controller).
    pub arrival_controller: bool,
}

/// Globals read by the end of the race.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EndContext {
    pub reference: bool,
    /// `+0x253c` of the car.
    pub c253c: i32,
    /// `DAT_004bd96c`.
    pub race_laps: i32,
    /// `DAT_004bdb20` (-1 = no time limit).
    pub dat_4bdb20: i32,
    /// `DAT_004bcf64`.
    pub dat_4bcf64: i32,
    pub dat_4bc816_zero: bool,
    /// `DAT_004bdb28 != 0`.
    pub dat_4bdb28: bool,
    /// `DAT_004bdb2a != 0`.
    pub dat_4bdb2a: bool,
    pub mode: i32,
}

/// Effects of the end of the race outside the car.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EndResult {
    pub acionado: bool,
    /// `DAT_004bcf4c = 2`.
    pub dat_4bcf4c: Option<i32>,
    /// `DAT_004bdb1c = 2`.
    pub dat_4bdb1c: Option<i32>,
    /// `DAT_009fe430 = 0`.
    pub dat_9fe430_zero: bool,
}

impl StepSession {
    /// The end condition.
    pub fn race_end_holds(c: &EndContext) -> bool {
        (c.c253c == c.race_laps.wrapping_add(1) && c.dat_4bdb20 == -1)
            || (c.dat_4bdb20 >= 0 && c.dat_4bdb20 <= c.dat_4bcf64)
    }

    /// End of the race. `car` is the car at the gate; `all` = the table `DAT_004bd410` (only mode 5
    /// walks it).
    pub fn race_end(
        &mut self,
        c: &EndContext,
        car: &mut CarInEnd,
        all: &mut [CarInEnd],
    ) -> EndResult {
        let mut r = EndResult::default();
        if !Self::race_end_holds(c) {
            return r;
        }
        r.acionado = true;
        if c.reference {
            car.c26b4 = 0;
            if c.dat_4bc816_zero {
                if car.c514 == 0 {
                    car.arrival_controller = true;
                    r.dat_9fe430_zero = true;
                }
            }
            if c.dat_4bdb28 {
                r.dat_4bcf4c = Some(2);
            }
            if c.dat_4bdb2a {
                r.dat_4bdb1c = Some(2);
            }
            car.c513 = 1;
            if c.mode == 5 {
                for o in all.iter_mut() {
                    if o.c512 == 0 && o.c514 == 0 {
                        o.c513 = 1;
                    }
                }
            }
            self.frozen = true;
        } else if !matches!(c.mode, 10 | 11 | 5) {
            car.c513 = 1;
        }
        r
    }
}

#[cfg(test)]
mod tests_gatehit_records {
    use super::*;
    use lm24_engine::modes::SessionMode as M;

    fn end(c253c: i32) -> EndContext {
        EndContext {
            reference: true,
            c253c,
            race_laps: 5,
            dat_4bdb20: -1,
            dat_4bcf64: 0,
            dat_4bc816_zero: true,
            dat_4bdb28: true,
            dat_4bdb2a: true,
            mode: 5,
        }
    }

    #[test]
    fn race_end_only_holds_in_next_lap_or_with_clock() {
        assert!(!StepSession::race_end_holds(&end(5)));
        assert!(StepSession::race_end_holds(&end(6)));
        let mut c = end(2);
        c.dat_4bdb20 = 100;
        c.dat_4bcf64 = 99;
        assert!(!StepSession::race_end_holds(&c));
        c.dat_4bcf64 = 100;
        assert!(StepSession::race_end_holds(&c));
        c.dat_4bdb20 = 0;
        assert!(StepSession::race_end_holds(&c));
        c.dat_4bdb20 = 100;
        c.dat_4bcf64 = 1;
        c.c253c = 6;
        assert!(!StepSession::race_end_holds(&c));
    }

    #[test]
    fn reference_end_freezes_and_mark_other_in_mode_5() {
        let mut s = StepSession::new(M::Longa24h);
        let mut car = CarInEnd {
            c26b4: 4,
            ..Default::default()
        };
        let mut all = [
            CarInEnd::default(),
            CarInEnd {
                c512: 1,
                ..Default::default()
            },
            CarInEnd {
                c514: 1,
                ..Default::default()
            },
        ];
        let r = s.race_end(&end(6), &mut car, &mut all);
        assert!(r.acionado && r.dat_9fe430_zero);
        assert_eq!((r.dat_4bcf4c, r.dat_4bdb1c), (Some(2), Some(2)));
        assert!(s.frozen);
        assert_eq!(
            (car.c513, car.c26b4, car.arrival_controller),
            (1, 0, true)
        );
        assert_eq!((all[0].c513, all[1].c513, all[2].c513), (1, 0, 0));
    }

    #[test]
    fn end_with_4bc816_not_zero_does_not_change_controller() {
        let mut s = StepSession::new(M::Longa24h);
        let mut car = CarInEnd::default();
        let mut c = end(6);
        c.dat_4bc816_zero = false;
        c.mode = 1;
        s.race_end(&c, &mut car, &mut []);
        assert_eq!(
            (car.arrival_controller, car.c513),
            (false, 1)
        );
        assert!(s.frozen);
    }

    #[test]
    fn end_of_other_car_only_mark_c513_outside_modes_10_11_5() {
        let mut s = StepSession::new(M::Longa24h);
        for (mode, expected) in [(1, 1), (0, 1), (10, 0), (11, 0), (5, 0)] {
            let mut c = end(6);
            c.reference = false;
            c.mode = mode;
            let mut car = CarInEnd::default();
            s.race_end(&c, &mut car, &mut []);
            assert_eq!(car.c513, expected, "mode {mode}");
            assert!(!s.frozen);
        }
        let mut car = CarInEnd::default();
        let r = s.race_end(&end(3), &mut car, &mut []);
        assert!(!r.acionado && car.c513 == 0);
    }
}

#[cfg(test)]
mod lap_tests_more_fast {
    use super::*;

    #[test]
    fn lap_more_fast_only_goes_down_and_not_count_1a_lap() {
        let mut s = StepSession::new(lm24_engine::modes::SessionMode::Longa24h);
        s.lap_more_fast(2000, 1, 3);
        assert_eq!(s.counter_6c1a98, 0);
        s.lap_more_fast(2000, 2, 3);
        s.lap_more_fast(2100, 3, 4);
        assert_eq!((s.counter_6c1a98, s.dat_6c1a9c, s.dat_6c1a94), (1, 3, 2000));
        let e = s.season_40ce60;
        s.reset_all_vars();
        assert_eq!((s.counter_6c1a98, s.dat_6c1a94, s.season_40ce60), (0, 0x7fff_ffff, e + 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lm24_data::car_rest_dynamics::{threshold_real_screen1, GlobalEnd};
    use lm24_engine::modes::SessionMode as M;

    #[test]
    fn mode_stays_raw_and_threshold_and_180() {
        assert_eq!(StepSession::new(M::PreCorrida24h).dat_6ea98c, 11);
        assert_eq!(StepSession::new(M::Longa24h).dat_6ea98c, 5);
        assert_eq!(StepSession::new(M::PreRaceB).dat_6ea98c, 10);
        assert_eq!(StepSession::new(M::PreRaceA).dat_6ea98c, 9);
        assert_eq!(StepSession::new(M::Practice).dat_6ea98c, 0);
        let s = StepSession::new(M::Practice);
        assert_eq!((s.dat_6ea98c, s.dat_6c1aa0), (0, 150));
        assert!(threshold_real_screen1(179) && !threshold_real_screen1(180));
    }

    #[test]
    fn gates_add_with_cap_1800() {
        let mut s = StepSession::new(M::Longa24h);
        s.dat_6ea98c = 1;
        for _ in 0..20 {
            s.dat_6c1aa0 = 1790;
            s.crossed_gate(0);
            assert_eq!(s.dat_6c1aa0, 1800);
        }
    }

    #[test]
    fn two_effective_lap_lap_table() {
        let mut s = StepSession::new(M::Practice);
        s.dat_6ea98c = 1;
        assert_eq!(s.lap, 1);
        assert!(s.crossed_gate(0));
        assert_eq!(s.dat_6c1aa0, 300);
        s.advance_lap();
        s.crossed_gate(0);
        assert_eq!(s.dat_6c1aa0, 450);
        s.advance_lap();
        assert_eq!(s.lap_bonus(), 0);
        s.crossed_gate(0);
        assert_eq!(s.dat_6c1aa0, 450);
    }

    #[test]
    fn without_mode_1_or_with_c25e5_not_sum() {
        let mut s = StepSession::new(M::Practice);
        assert!(!s.crossed_gate(0));
        s.dat_6ea98c = 1;
        assert!(!s.crossed_gate(1));
        assert_eq!(s.dat_6c1aa0, 150);
    }

    #[test]
    fn human_end_freezes_and_copy() {
        let mut s = StepSession::new(M::Practice);
        let g = GlobalEnd {
            to_game: true,
            dat_6eacf8: Some(-1),
            dat_4bd998: Some(1),
            abandon_player: true,
        };
        s.apply(&g);
        assert!(s.frozen && s.paused_sound && s.paused_radio && s.abandonment);
        assert_eq!((s.dat_706255, s.dat_6eacf8, s.dat_4bd998), (0, -1, 1));
    }

    #[test]
    fn without_end_nothing_changes() {
        let mut s = StepSession::new(M::Practice);
        let before = s;
        s.apply(&GlobalEnd::default());
        assert_eq!(s, before);
    }
}
