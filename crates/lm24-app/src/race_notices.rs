//! The notices in the middle of the HUD (`FUN_0041b240` and `FUN_0041b160`), by priority: «ROLLING
//! START», «FINAL LAP», «NEW LAP RECORD» and «WRONG WAY!».
//!
//! `FUN_00406f00` calls it after the HUD of every type (`0x408562`). All are
//! `FUN_0048f340(0x6fb738, 0x4b, 1, text, color)`: centred, `y = 0x4b`, font of table 1. The first
//! three last 120 frames and blink.

use crate::race_hud::{Align, HudController, HudFont};

/// `0x70dc10` (literal `0x4a1470`).
pub const TEXT_THROWN_START: &str = "#ROLLING START|DEPART LANCE|ROLLSTART|COMIENZO EN MARCHA|\
PARTENZA LANCIATA|IN\u{cd}CIO M\u{d3}VEL";
/// `0x70ac10` (literal `0x4a1424`).
pub const LAST_LAP_TEXT: &str =
    "#FINAL LAP|DERNIER TOUR|LETZTE RUNDE|\u{da}LTIMA VUELTA|ULTIMO GIRO|\u{da}LTIMA VOLTA";
/// `0x70f410` (literal `0x4a1e0c`).
pub const WRONG_WAY_TEXT: &str = "#WRONG WAY!|MAUVAIS SENS|FALSCHE RICHTUNG|\u{a1}SENTIDO OPUESTO!|\
DIREZIONE SBAGLIATA!|SENTIDO CONTR\u{c1}RIO!";

/// The colour of the blinking notices (`0x41b1d0..0x41b1d4`).
pub const NOTICE_COLOR: (u8, u8, u8) = (0xff, 0x32, 0);
/// The colour of «WRONG WAY!» (`0x41b310..0x41b314`).
pub const WRONG_WAY_COLOR: (u8, u8, u8) = (0xff, 0, 0);

/// The flags read by `FUN_0041b240`.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoticeInput {
    /// None of the gates of `0x41b240..0x41b280` is closed: `4bc80c`, `4bc816`, `4bc81c` and
    /// `4a92c5` at 0.
    pub open: bool,
    pub kind_6ea98c: i32,
    pub thrown_start_6c15c4: bool,
    /// `DAT_004bd98c`, only set when there is a node list (`6c1ab4`).
    pub wrong_way_4bd98c: bool,
    /// `DAT_00706255`.
    pub pause: bool,
}

#[derive(Debug, Default)]
pub struct NoticeState {
    /// `DAT_004a9698` e `DAT_004a969c`.
    counter: i32,
    counting: bool,
    /// `DAT_004bc81e` e `DAT_004bcc44`.
    pub last_lap: bool,
    pub record: bool,
    /// `DAT_009fd704`.
    matched_records: i32,
    /// The last [`crate::step_session::StepSession::player_best_lap`] seen. Only a lower value is a
    /// record.
    best_seen: Option<i32>,
    /// The [`crate::step_session::StepSession::counter_4bc81e`] already read.
    read_4bc81e: u32,
    season: Option<u32>,
    last_step: u64,
    shown: Option<(&'static str, (u8, u8, u8))>,
}

impl NoticeState {
    /// What `CarGateHit` changed since the last frame. Returns the line spoken for the record.
    pub fn observe(
        &mut self,
        s: &crate::step_session::StepSession,
        from_start: i32,
    ) -> Option<u32> {
        // `FUN_0040ce60`/`FUN_004235d0` (loading and restart).
        if self.season != Some(s.season_40ce60) {
            *self = Self {
                season: Some(s.season_40ce60),
                ..Self::default()
            };
        }
        if s.counter_4bc81e != self.read_4bc81e {
            self.read_4bc81e = s.counter_4bc81e;
            self.last_lap = true;
        }
        let before = self.best_seen.map_or(from_start, |t| t.min(from_start));
        let now = s.dat_4bcc40(from_start);
        self.best_seen = s.player_best_lap;
        if now >= before {
            return None;
        }
        self.record = true;
        if matches!(s.dat_6ea98c, 9..=11) {
            return None;
        }
        self.matched_records += 1;
        Some(if self.matched_records < 2 { 0x66 } else { 0x67 })
    }

    /// The notices of the frame; `steps` is the simulation counter (the original runs
    /// `FUN_0041b240` once per frame).
    pub fn controls(
        &mut self,
        e: &NoticeInput,
        steps: u64,
        language: u8,
        cx: i32,
    ) -> Option<HudController> {
        let n = steps.saturating_sub(self.last_step).min(120);
        self.last_step = steps;
        if !e.open {
            self.shown = None;
            return None;
        }
        for _ in 0..n {
            self.shown = self.frame(e);
        }
        self.shown.map(|(text, color)| HudController::Text {
            x: cx,
            y: 0x4b,
            text: crate::race_hud::in_hud_language(text, language),
            font: HudFont::Stopwatch,
            alignment: Align::Center,
            color,
            alpha: 0xff,
        })
    }

    /// `FUN_0041b240` with the gates open.
    fn frame(&mut self, e: &NoticeInput) -> Option<(&'static str, (u8, u8, u8))> {
        if e.thrown_start_6c15c4 {
            self.blink(TEXT_THROWN_START, e.pause)
        } else if self.last_lap {
            self.blink(LAST_LAP_TEXT, e.pause)
        } else if self.record && matches!(e.kind_6ea98c, 0 | 2 | 3 | 4 | 5) {
            self.blink(crate::branch_binding::NEW_RECORD_TEXT, e.pause)
        } else {
            (e.kind_6ea98c != 8 && e.wrong_way_4bd98c)
                .then_some((WRONG_WAY_TEXT, WRONG_WAY_COLOR))
        }
    }

    /// `FUN_0041b160`: the 1st frame only arms the counter; at 0 it clears both flags.
    fn blink(&mut self, text: &'static str, pause: bool) -> Option<(&'static str, (u8, u8, u8))> {
        if !self.counting {
            self.counter = 0x78;
            self.counting = true;
            return None;
        }
        // `DAT_0049a638` = 15.
        let ve_se = self.counter % 15 < 10;
        if !pause {
            self.counter -= 1;
        }
        if self.counter == 0 {
            self.record = false;
            self.last_lap = false;
            self.counting = false;
        }
        ve_se.then_some((text, NOTICE_COLOR))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> NoticeInput {
        NoticeInput {
            open: true,
            kind_6ea98c: 2,
            ..Default::default()
        }
    }

    fn text(c: Option<HudController>) -> Option<String> {
        match c {
            Some(HudController::Text { text, .. }) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn last_lap_blinks_120_frames_and_covers_wrong_way() {
        let mut a = NoticeState {
            last_lap: true,
            ..Default::default()
        };
        let e = NoticeInput {
            wrong_way_4bd98c: true,
            ..open()
        };
        let v: Vec<_> = (1..=122).map(|p| text(a.controls(&e, p, 0, 320))).collect();
        assert_eq!(v[0], None);
        assert_eq!(v[1..121].iter().filter(|t| t.as_deref() == Some("FINAL LAP")).count(), 80);
        assert_eq!(v[1..121].iter().flatten().count(), 80);
        assert_eq!(v[121].as_deref(), Some("WRONG WAY!"));
        assert!(!a.last_lap);
    }

    #[test]
    fn wrong_way_is_fixed_red_and_translated() {
        let mut a = NoticeState::default();
        let e = NoticeInput {
            wrong_way_4bd98c: true,
            ..open()
        };
        let Some(HudController::Text { x, y, text: t, color, .. }) = a.controls(&e, 1, 5, 320) else {
            panic!("no warning");
        };
        assert_eq!((x, y, t.as_str(), color), (320, 0x4b, "SENTIDO CONTR\u{c1}RIO!", (255, 0, 0)));
        assert!(a.controls(&e, 1, 5, 320).is_some());
        assert!(a.controls(&NoticeInput { open: false, ..e }, 2, 5, 320).is_none());
        assert!(a.controls(&NoticeInput { kind_6ea98c: 8, ..e }, 3, 5, 320).is_none());
    }

    #[test]
    fn record_only_with_one_start_time_below() {
        use lm24_engine::modes::SessionMode;
        let mut s = crate::step_session::StepSession::new(SessionMode::Practice);
        s.dat_6ea98c = 2;
        let mut a = NoticeState::default();
        assert_eq!(a.observe(&s, 5000), None);
        s.player_best_lap = Some(5000);
        assert_eq!(a.observe(&s, 5000), None);
        s.player_best_lap = Some(4000);
        assert_eq!(a.observe(&s, 5000), Some(0x66));
        assert_eq!(a.observe(&s, 5000), None);
        s.player_best_lap = Some(3900);
        assert_eq!(a.observe(&s, 5000), Some(0x67));
        assert!(a.record);
        let e = NoticeInput { kind_6ea98c: 1, ..open() };
        assert!(a.controls(&e, 5, 0, 320).is_none());
        s.season_40ce60 += 1;
        s.player_best_lap = None;
        assert_eq!(a.observe(&s, 5000), None);
        assert_eq!(a.observe(&s, 4500), None);
        assert!(!a.record);
    }

    #[test]
    fn texts_are_from_original() {
        let Ok(exe) = std::fs::read(lm24_core::game_dir::root().join("Bin").join("lemans.exe")) else {
            return;
        };
        for t in [TEXT_THROWN_START, LAST_LAP_TEXT, WRONG_WAY_TEXT] {
            let mut b: Vec<u8> = t.chars().map(|c| u32::from(c) as u8).collect();
            b.push(0);
            assert!(exe.windows(b.len()).any(|w| w == b), "{t}");
        }
    }
}
