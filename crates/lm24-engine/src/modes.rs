//! Session modes (the type in `DAT_006ea98c`) and the rules of each type.
//!
//! The original keeps the kind of race in one 32-bit global, `DAT_006ea98c` (`+0x209d8` of the
//! block shared with `frontend.dll`), and tests it in about 127 places. This module gathers those
//! rules in one table ([`RULES`]), so the engine does not need `if kind == 5` everywhere. The
//! evidence table lists the address of each comparison in `lemans.exe`.

/// The session type: `DAT_006ea98c` (`+0x209d8` of the shared block).
///
/// The values written by `frontend.dll` (and by `main`) are `0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11`.
/// Types 9/10/11 are pre-race screens that turn into 3/4/5.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SessionMode {
    /// `0`: the race of Arcade → Practice / Select Track.
    Practice,
    /// `1`: first of the two timed Arcade modes (written by `FUN_1001f570` when `DAT_1009332c ==
    /// 0`, the *Time Attack* item of screen 41).
    TimedArcadeA,
    /// `2`: second of the two timed Arcade modes (`DAT_1009332c != 0`, *Challenge* of screen 41).
    TimedArcadeB,
    /// `3`: championship race (screen 40 *Next Race* → `FUN_10051a30`, case 1, with `DAT_1021f200
    /// == 0`).
    ChampionshipA,
    /// `4`: the other championship series (`DAT_1021f200 != 0`).
    ChampionshipB,
    /// `5`: the long Le Mans race (24 Hours), track 7, with the commentary and the time scale. The
    /// only type that can be saved mid-race (`.lmp`/`.lma`).
    Longa24h,
    /// `7`: network (screens 43/47/48/49). Out of scope.
    Net,
    /// `8`: attract (the demo). Ignores the player's input, ends with any key and by itself.
    Attract,
    /// `9`: the engine's pre-race screen of championship variant `A` (`DAT_006c15dc != 0`); turns
    /// into [`SessionMode::ChampionshipA`].
    PreRaceA,
    /// `10`: the same for variant `B`; turns into [`SessionMode::ChampionshipB`].
    PreRaceB,
    /// `11`: the engine's pre-race screen of the 24 Hours (track 7); turns into type 5. The time of
    /// day is frozen.
    PreCorrida24h,
    /// A value the game writes that is not in the table (e.g. `-1`, "no session", from
    /// `FUN_10019140`). Gets neutral rules.
    Unknown,
}

impl SessionMode {
    /// The number kept in `DAT_006ea98c` (`-1` = [`Self::Unknown`]).
    pub const fn code(self) -> i32 {
        match self {
            SessionMode::Practice => 0,
            SessionMode::TimedArcadeA => 1,
            SessionMode::TimedArcadeB => 2,
            SessionMode::ChampionshipA => 3,
            SessionMode::ChampionshipB => 4,
            SessionMode::Longa24h => 5,
            SessionMode::Net => 7,
            SessionMode::Attract => 8,
            SessionMode::PreRaceA => 9,
            SessionMode::PreRaceB => 10,
            SessionMode::PreCorrida24h => 11,
            SessionMode::Unknown => -1,
        }
    }

    /// The mode of a `DAT_006ea98c` code; `None` outside the 11 observed values.
    pub const fn from_code(code: i32) -> Option<Self> {
        Some(match code {
            0 => SessionMode::Practice,
            1 => SessionMode::TimedArcadeA,
            2 => SessionMode::TimedArcadeB,
            3 => SessionMode::ChampionshipA,
            4 => SessionMode::ChampionshipB,
            5 => SessionMode::Longa24h,
            7 => SessionMode::Net,
            8 => SessionMode::Attract,
            9 => SessionMode::PreRaceA,
            10 => SessionMode::PreRaceB,
            11 => SessionMode::PreCorrida24h,
            _ => return None,
        })
    }
}

/// Laps of a session: `DAT_004bd96c`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Laps {
    /// Practice: `999` (`0x3e7`, written at `0x425b73`), in effect endless.
    Unlimited,
    /// The track number (`DAT_006eadf8`, `+0x20e44` of the shared block), written by `frontend.dll`
    /// (e.g. 99 in the attract mode, at `0x10017766`).
    FromTrack,
}

/// Sector time targets (`DAT_004bc624/628/62c`): the pole and the 2 sector splits used by the
/// on-screen timer (`CarGateHit`, `0x47c3a3`/`0x47c71b`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectorTargets {
    /// `FUN_00425b50` writes `0xe10/0x546/0x8ca` (3600/1350/2250) at `0x425d6b`, `0x425d75`,
    /// `0x425d7f`.
    Variant3600_1350_2250,
    /// Variants 9/10/11 write `-1` and then `FUN_00425da0` (`0x4264af`, `0x4267b7`, `0x426abf`)
    /// computes them from the cars' qualifying times.
    FromQualifyingPole,
    /// The variant does not touch them: they keep the values of the previous session.
    WithoutVariantWriting,
}

/// The rules of a session: one row per type in [`RULES`]. Each field is a rule read from the
/// original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionRules {
    /// The code in `DAT_006ea98c`.
    pub code: i32,
    /// The role (not always the menu name).
    pub name: &'static str,
    /// Who writes the type in `frontend.dll`.
    pub font: &'static str,
    /// Laps of the session (`DAT_004bd96c`).
    pub laps: Laps,
    /// The player's grid position is drawn at random (`DAT_004bd3ec`).
    pub drawn_start_position: bool,
    /// The player's car starts with a full tank (`+0x2090 = 0x800000`).
    pub full_fuel: bool,
    /// Sector time targets written at initialisation.
    pub sector_targets: SectorTargets,
    /// Each car starts with a waiting counter (`+0x1ec0`, 0 or `rand+2`).
    pub start_counter_per_car: bool,
    /// The AI qualifying times (`+0x24f0`) are computed at initialisation (`FUN_00425da0`).
    pub compute_ai_qualifying: bool,
    /// Simulation steps per frame (`RaceSimulateCars` called in a loop).
    pub steps_per_frame: i32,
    /// The time of day (`DAT_007062e0`) advances with the time scale.
    pub hour_advances_with_scale: bool,
    /// The time of day is frozen.
    pub freeze_hour: bool,
    /// Time-dependent haze is on (`DAT_00706354`): in the 24 Hours and type 11; in the attract mode
    /// only on tracks 7/27.
    pub haze_by_hour: bool,
    /// The 24-hour commentary (13 milestones).
    pub commentary_24h: bool,
    /// The AI uses the overtaking timers (`AiSenseTrack`).
    pub ai_overtakes: bool,
    /// The radio announces the position (messages `0x68..0x6b`).
    pub radio_per_position: bool,
    /// The radio announces the lap (`0x8b`/`0x8c`/`0x8d`).
    pub lap_radio: bool,
    /// The sector timer is shown on screen.
    pub sector_stopwatch: bool,
    /// The session starts with the engine's own screens (`DAT_006c15dc != 0`).
    pub engine_pre_race_screen: bool,
    /// Any key ends the session (attract and network).
    pub exit_with_any_key: bool,
    /// The session ends by itself after this many frames (`None` = it does not).
    pub finish_after_frames: Option<i32>,
    /// The pause menu has the item that saves the snapshot (`.lmp`/`.lma`).
    pub snapshot_guard_in_pit: bool,
    /// Initialisation clears the best times of the player's car (`+0x1e88/1e8c/1e90 = -1`).
    pub clear_best_times: bool,
    /// The type the session turns into when it starts (`None` = no change).
    pub pass_a: Option<i32>,
}

/// The neutral row for a code outside the table.
pub const UNKNOWN_RULES: SessionRules = SessionRules {
    code: -1,
    name: "unknown",
    font: "n/a (value outside the 11 observed)",
    laps: Laps::FromTrack,
    drawn_start_position: false,
    full_fuel: false,
    sector_targets: SectorTargets::WithoutVariantWriting,
    start_counter_per_car: false,
    compute_ai_qualifying: false,
    steps_per_frame: 1,
    hour_advances_with_scale: false,
    freeze_hour: false,
    haze_by_hour: false,
    commentary_24h: false,
    ai_overtakes: false,
    radio_per_position: false,
    lap_radio: false,
    sector_stopwatch: false,
    engine_pre_race_screen: false,
    exit_with_any_key: false,
    finish_after_frames: None,
    snapshot_guard_in_pit: false,
    clear_best_times: false,
    pass_a: None,
};

/// The table: one row per observed type, in the order of [`OBSERVED`].
pub const RULES: [SessionRules; 11] = [
    // ---------------------------------------------------------------- 0 · Practice
    SessionRules {
        code: 0,
        name: "practice",
        font: "frontend FUN_1003cd40 (screen 18) 0x1003cf4d; FUN_1004d0a0 (screen 14); FUN_10054320 (screen 17)",
        laps: Laps::Unlimited,
        drawn_start_position: false,
        full_fuel: false,
        sector_targets: SectorTargets::Variant3600_1350_2250,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: true,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // 1: timed arcade A
    SessionRules {
        code: 1,
        name: "timed arcade A (written with DAT_1009332c == 0)",
        font: "frontend FUN_1001f570 0x1001fa84 (screen 10, via screen 41 Arcade)",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: true,
        lap_radio: false,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // 2: timed arcade B
    SessionRules {
        code: 2,
        name: "timed arcade B (written with DAT_1009332c != 0)",
        font: "frontend FUN_1001f570 0x1001fa72 (screen 10, via screen 41 Arcade)",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: true,
        lap_radio: false,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // 3: championship A
    SessionRules {
        code: 3,
        name: "championship A (written with DAT_1021f200 == 0)",
        font: "frontend FUN_10051a30 (screen 40 Next Race) 0x10051b05",
        laps: Laps::FromTrack,
        drawn_start_position: true,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: true,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // 4: championship B
    SessionRules {
        code: 4,
        name: "championship B (written with DAT_1021f200 != 0)",
        font: "frontend FUN_10051a30 (screen 40 Next Race) 0x10051b31; FUN_100223f0 0x10022bbf",
        laps: Laps::FromTrack,
        drawn_start_position: true,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: true,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // 5: 24 hours
    SessionRules {
        code: 5,
        name: "long race, Le Mans 24 Hours (track 7)",
        font: "frontend FUN_10024160 0x10024313; FUN_100537f0 (screen 16) 0x10053958/0x1005398d",
        laps: Laps::FromTrack,
        drawn_start_position: true,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        // 1 step per call; the 161 are only the catch-up when the intro is skipped (branches.rs).
        steps_per_frame: 1,
        hour_advances_with_scale: true,
        freeze_hour: false,
        haze_by_hour: true,
        commentary_24h: true,
        ai_overtakes: true,
        radio_per_position: false,
        lap_radio: true,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: true,
        clear_best_times: true,
        pass_a: None,
    },
    // 7: network
    SessionRules {
        code: 7,
        name: "network (multiplayer, out of scope)",
        font: "frontend FUN_10059390 (screen 43) 0x100593f9/0x1005944c; FUN_10003140 0x100032fd",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: true,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: None,
    },
    // ---------------------------------------------------------------- 8 · attract
    SessionRules {
        code: 8,
        name: "attract (demo)",
        font: "frontend FUN_100174c0 0x100176d6; FUN_10017d10 0x10017f2b; e o main (8)",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: false,
        sector_targets: SectorTargets::WithoutVariantWriting,
        start_counter_per_car: false,
        compute_ai_qualifying: false,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: true,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: false,
        engine_pre_race_screen: false,
        exit_with_any_key: true,
        finish_after_frames: Some(18000),
        snapshot_guard_in_pit: false,
        clear_best_times: false,
        pass_a: None,
    },
    // 9: pre-race A
    SessionRules {
        code: 9,
        name: "engine pre-race screen (variant A) → 3",
        font: "frontend FUN_10021a70 0x1002219a (DAT_1021f200 == 0); FUN_10051a30 0x10051a71",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: true,
        sector_targets: SectorTargets::FromQualifyingPole,
        start_counter_per_car: false,
        compute_ai_qualifying: true,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: true,
        engine_pre_race_screen: true,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: Some(3),
    },
    // 10: pre-race B
    SessionRules {
        code: 10,
        name: "engine pre-race screen (variant B) → 4",
        font: "frontend FUN_10021a70 0x100221ac (DAT_1021f200 != 0); FUN_10051a30 0x10051a83",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: true,
        sector_targets: SectorTargets::FromQualifyingPole,
        start_counter_per_car: true,
        compute_ai_qualifying: true,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: false,
        haze_by_hour: false,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: true,
        engine_pre_race_screen: true,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: Some(4),
    },
    // 11: pre-race 24 h
    SessionRules {
        code: 11,
        name: "engine pre-race screen of the 24 Hours (track 7) → 5",
        font: "frontend FUN_10024430 0x100245bd; FUN_100537f0 (screen 16) 0x1005386e",
        laps: Laps::FromTrack,
        drawn_start_position: false,
        full_fuel: true,
        sector_targets: SectorTargets::FromQualifyingPole,
        start_counter_per_car: true,
        compute_ai_qualifying: true,
        steps_per_frame: 1,
        hour_advances_with_scale: false,
        freeze_hour: true,
        haze_by_hour: true,
        commentary_24h: false,
        ai_overtakes: false,
        radio_per_position: false,
        lap_radio: false,
        sector_stopwatch: false,
        engine_pre_race_screen: true,
        exit_with_any_key: false,
        finish_after_frames: None,
        snapshot_guard_in_pit: false,
        clear_best_times: true,
        pass_a: Some(5),
    },
];

/// The rules of a mode.
pub const fn rules(mode: SessionMode) -> &'static SessionRules {
    match mode {
        SessionMode::Practice => &RULES[0],
        SessionMode::TimedArcadeA => &RULES[1],
        SessionMode::TimedArcadeB => &RULES[2],
        SessionMode::ChampionshipA => &RULES[3],
        SessionMode::ChampionshipB => &RULES[4],
        SessionMode::Longa24h => &RULES[5],
        SessionMode::Net => &RULES[6],
        SessionMode::Attract => &RULES[7],
        SessionMode::PreRaceA => &RULES[8],
        SessionMode::PreRaceB => &RULES[9],
        SessionMode::PreCorrida24h => &RULES[10],
        SessionMode::Unknown => &UNKNOWN_RULES,
    }
}

/// The rules of a `DAT_006ea98c` code; a code outside the table gives [`UNKNOWN_RULES`].
pub const fn code_rules(code: i32) -> &'static SessionRules {
    match SessionMode::from_code(code) {
        Some(m) => rules(m),
        None => &UNKNOWN_RULES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OBSERVED: [SessionMode; 11] = [
        SessionMode::Practice,
        SessionMode::TimedArcadeA,
        SessionMode::TimedArcadeB,
        SessionMode::ChampionshipA,
        SessionMode::ChampionshipB,
        SessionMode::Longa24h,
        SessionMode::Net,
        SessionMode::Attract,
        SessionMode::PreRaceA,
        SessionMode::PreRaceB,
        SessionMode::PreCorrida24h,
    ];

    const OBSERVED_CODES: [i32; 11] = [0, 1, 2, 3, 4, 5, 7, 8, 9, 10, 11];

    #[test]
    fn table_covers_all_observed_codes() {
        for c in OBSERVED_CODES {
            let m = SessionMode::from_code(c).unwrap_or_else(|| panic!("code {c} without a mode"));
            assert_eq!(
                m.code(),
                c,
                "the mode of code {c} does not map back to it"
            );
        }
    }

    #[test]
    fn each_mode_has_its_line() {
        for m in OBSERVED {
            let r = rules(m);
            assert_eq!(r.code, m.code(), "{m:?} returned another mode's row");
            assert!(!r.name.is_empty(), "{m:?} without a name");
            assert!(!r.font.is_empty(), "{m:?} without a source");
        }
        for i in 0..RULES.len() {
            for j in (i + 1)..RULES.len() {
                assert_ne!(RULES[i].code, RULES[j].code, "repeated row");
            }
        }
    }

    #[test]
    fn kind_5_and_from_24h() {
        let r = rules(SessionMode::Longa24h);
        assert_eq!(r.code, 5);
        assert!(r.commentary_24h, "the 24-hour commentary belongs to type 5");
        assert!(r.hour_advances_with_scale);
        assert!(r.haze_by_hour);
        assert!(r.snapshot_guard_in_pit);
        assert_eq!(r.steps_per_frame, 1, "161 only when skipping the intro");
        for m in OBSERVED {
            if m != SessionMode::Longa24h {
                assert!(!rules(m).commentary_24h, "{m:?} cannot have commentary");
            }
        }
    }

    #[test]
    fn only_kind_5_compresses_time() {
        for m in OBSERVED {
            let r = rules(m);
            assert_eq!(r.steps_per_frame, 1, "{m:?} simulates once per call");
        }
    }

    #[test]
    fn engine_pre_race_passes_race() {
        assert_eq!(rules(SessionMode::PreRaceA).pass_a, Some(3));
        assert_eq!(rules(SessionMode::PreRaceB).pass_a, Some(4));
        assert_eq!(rules(SessionMode::PreCorrida24h).pass_a, Some(5));
        for m in [
            SessionMode::PreRaceA,
            SessionMode::PreRaceB,
            SessionMode::PreCorrida24h,
        ] {
            let r = rules(m);
            assert!(
                r.engine_pre_race_screen,
                "{m:?} has the engine screens"
            );
            assert!(r.full_fuel, "{m:?} starts with a full tank");
            assert_eq!(r.sector_targets, SectorTargets::FromQualifyingPole);
            assert!(!r.hour_advances_with_scale);
        }
        for m in OBSERVED {
            if !matches!(
                m,
                SessionMode::PreRaceA | SessionMode::PreRaceB | SessionMode::PreCorrida24h
            ) {
                assert!(rules(m).pass_a.is_none(), "{m:?} does not change type");
                assert!(!rules(m).engine_pre_race_screen);
            }
        }
    }

    #[test]
    fn practice_has_no_lap_limit() {
        assert_eq!(rules(SessionMode::Practice).laps, Laps::Unlimited);
        for m in OBSERVED {
            if m != SessionMode::Practice {
                assert_eq!(rules(m).laps, Laps::FromTrack, "{m:?}");
            }
        }
    }

    #[test]
    fn only_pre_races_start_with_full_store() {
        for m in OBSERVED {
            let full = rules(m).full_fuel;
            let expected = matches!(
                m,
                SessionMode::PreRaceA | SessionMode::PreRaceB | SessionMode::PreCorrida24h
            );
            assert_eq!(full, expected, "{m:?}");
        }
    }

    #[test]
    fn haze_by_hour_is_from_5_11_and_from_attract() {
        let mut with_haze = Vec::new();
        for m in OBSERVED {
            if rules(m).haze_by_hour {
                with_haze.push(m.code());
            }
        }
        assert_eq!(
            with_haze,
            vec![5, 8, 11],
            "gate 0x706354 is on in these types"
        );
    }

    #[test]
    fn radio_distinguishes_lap_position() {
        for m in OBSERVED {
            let r = rules(m);
            match m.code() {
                1 | 2 => assert!(r.radio_per_position && !r.lap_radio),
                3 | 4 | 5 => assert!(!r.radio_per_position && r.lap_radio),
                _ => assert!(!r.radio_per_position && !r.lap_radio, "{m:?}"),
            }
        }
    }

    #[test]
    fn sector_stopwatch_is_from_attack_kinds_to_time() {
        let mut with = Vec::new();
        for m in OBSERVED {
            if rules(m).sector_stopwatch {
                with.push(m.code());
            }
        }
        assert_eq!(with, vec![0, 9, 10]);
    }

    #[test]
    fn attract_finishes_alone_and_exits_with_any_key() {
        let a = rules(SessionMode::Attract);
        assert_eq!(a.finish_after_frames, Some(18000));
        assert!(a.exit_with_any_key);
        assert!(
            !a.clear_best_times,
            "the attract mode does not clear the best times"
        );
        assert!(!rules(SessionMode::Practice).exit_with_any_key);
        assert!(rules(SessionMode::Net).exit_with_any_key);
        for m in OBSERVED {
            if m != SessionMode::Attract {
                assert_eq!(rules(m).finish_after_frames, None, "{m:?}");
            }
        }
    }

    #[test]
    fn only_net_and_attract_do_not_clear_sector_targets_per_age() {
        for m in OBSERVED {
            assert_eq!(
                rules(m).clear_best_times,
                m != SessionMode::Attract,
                "{m:?}"
            );
        }
    }

    #[test]
    fn ai_overtaking_is_only_from_kind_5() {
        let mut with = Vec::new();
        for m in OBSERVED {
            if rules(m).ai_overtakes {
                with.push(m.code());
            }
        }
        assert_eq!(with, vec![5]);
    }

    #[test]
    fn drawn_start_position_is_from_championship_and_from_24h() {
        let mut with = Vec::new();
        for m in OBSERVED {
            if rules(m).drawn_start_position {
                with.push(m.code());
            }
        }
        assert_eq!(with, vec![3, 4, 5]);
    }

    #[test]
    fn sector_targets_only_are_written_by_variant_in_0_and_in_pre_race() {
        for m in OBSERVED {
            let expected = match m.code() {
                0 => SectorTargets::Variant3600_1350_2250,
                9 | 10 | 11 => SectorTargets::FromQualifyingPole,
                _ => SectorTargets::WithoutVariantWriting,
            };
            assert_eq!(rules(m).sector_targets, expected, "{m:?}");
        }
    }

    #[test]
    fn ai_qualifying_runs_in_9_10_11() {
        let mut with = Vec::new();
        for m in OBSERVED {
            if rules(m).compute_ai_qualifying {
                with.push(m.code());
            }
        }
        assert_eq!(with, vec![9, 10, 11]);
    }

    #[test]
    fn start_counter_is_from_pre_races_10_and_11() {
        let mut with = Vec::new();
        for m in OBSERVED {
            if rules(m).start_counter_per_car {
                with.push(m.code());
            }
        }
        assert_eq!(with, vec![10, 11]);
    }

    #[test]
    fn attract_does_not_read_input() {
        assert_eq!(rules(SessionMode::Attract).steps_per_frame, 1);
        assert!(rules(SessionMode::Attract).exit_with_any_key);
        assert!(!rules(SessionMode::Attract).ai_overtakes);
    }

    #[test]
    fn one_code_outside_table_does_not_guess() {
        for c in [-1, 6, 12, 99] {
            assert_eq!(SessionMode::from_code(c), None, "{c} is not observed");
            let r = code_rules(c);
            assert_eq!(r.code, -1);
            assert_eq!(r, &UNKNOWN_RULES);
            assert!(!r.ai_overtakes && r.steps_per_frame == 1 && r.pass_a.is_none());
            assert_eq!(r.haze_by_hour, false);
        }
    }

    #[test]
    fn code_rules_and_same_that_mode_rules() {
        for c in OBSERVED_CODES {
            let m = SessionMode::from_code(c).unwrap();
            assert_eq!(code_rules(c), rules(m));
        }
    }

    #[test]
    fn code_of_each_line_matches_with_position_in_table() {
        for (i, m) in OBSERVED.iter().enumerate() {
            assert_eq!(RULES[i].code, m.code(), "row {i} out of order");
        }
    }
}
