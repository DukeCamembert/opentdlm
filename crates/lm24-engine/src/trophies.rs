//! The trophy screens: 29 (*Challenge / Time Attack Winner*, `FUN_100375f0` / `FUN_10037700`), 34
//! (*Champion* Sprint/Endurance or *Game Over*, `FUN_10052460` / `FUN_100526d0`) and 35 (*Champion*
//! / *Winner* of the 24 Hours or *Game Over*, `FUN_100570d0` / `FUN_10057200`).
//!
//! All three have one item that is never drawn, so the update only sees event 1 (Enter or Esc).
//! They draw no title, clock or list: only the background, text boxes (`FUN_100109c0`), the video
//! frame and the footer.

use crate::frontend::{
    Input, Menus, Request, CHAMPIONSHIP_SEASON, EMAIL_LIST, MAIN_MENU, REGION_LE_MANS,
    ESCAPE_SOUND, TIME_ATTACK_CHALLENGE, CHALLENGE_TROPHY, TROPHY_LE_MANS, SPRINT_TROPHY,
};

/// Colour of the box borders and of the video frame lines (`0x777777`).
pub const FRAME_COLOR: u32 = 0x77_77_77;
/// The video frame: the black rectangle `(x, y, width, height)` (`FUN_10013900(0, 0x32, 0xb4, 0xa5,
/// 0xa0)`).
pub const VIDEO_BOARD: [i32; 4] = [50, 180, 165, 160];
/// Corner of the video (`FUN_1002b9d0(0, 0x37, 0xd2)`).
pub const VIDEO_CORNER: [i32; 2] = [55, 210];
/// *Congratulations!* (`0x32, 0x87`).
pub const CONGRATS_CORNER: [i32; 2] = [50, 135];
/// The trophy line (`0x32, 0x168`).
pub const LINE_CORNER: [i32; 2] = [50, 360];
/// *Game Over* (`0x37, 0x145`).
pub const GAME_OVER_CORNER: [i32; 2] = [55, 325];
/// *Better Luck Next Time!* (`0x37, 0x16d`).
pub const GOOD_LUCK_CORNER: [i32; 2] = [55, 365];
/// The footer text, right-aligned to this corner (`0x262, 0x1ce`).
pub const FOOTER_CORNER: [i32; 2] = [610, 462];
/// Strength of the footer band (`0xa0`).
pub const STRIP_FORCE: u8 = 0xa0;
/// The Spanish language (`DAT_1024f0c0 == 3`): the trophy line starts with `¡` (`0x10095988` =
/// `¡%s`).
pub const SPANISH_LANGUAGE: u8 = 3;

// The texts are **English only**: the other 5 languages are the `frontend.dll` tables, which the app
// reads at startup and uses to translate each part, as in the rest of the menus.
const CONGRATULATIONS: &str = "Congratulations!";
const GAME_OVER: &str = "Game Over";
const BETTER_LUCK: &str = "Better Luck Next Time!";
const CHAMPION: &str = "Champion";
const LE_MANS_24: &str = "Le Mans 24 Hours";
const GT1_WINNER: &str = "GT1 Winner!";
const GT2_WINNER: &str = "GT2 Winner!";
const PROTOTYPE_WINNER: &str = "Prototype Winner!";
const CHALLENGE_WINNER: &str = "Challenge Winner!";
const TIME_ATTACK_WINNER: &str = "Time Attack Winner!";
/// The footer *Enter - Next* (the app translates each side of the ` - `).
const FOOTER: &str = "Enter - Next";

// The cup classes (screen 29), `0x10085c6c…0x10085d2c`.
const GT2_AMATEUR: &str = "GT2 Amateur";
const PROTOTYPE_AMATEUR: &str = "Prototype Amateur";
const GT1_AMATEUR: &str = "GT1 Amateur";
const GT2_PRO: &str = "GT2 Pro";
const PROTOTYPE_PRO: &str = "Prototype Pro";
const GT1_PRO: &str = "GT1 Pro";
const REVERSE_GT2: &str = "Reverse GT2";
const REVERSE_GT1: &str = "Reverse GT1";
const REVERSE_PROTOTYPE: &str = "Reverse Prototype";

// The seasons (screen 34), `0x100861c4…0x1008623c`.
const GT1_SPRINT: &str = "GT1 Sprint Season";
const GT2_SPRINT: &str = "GT2 Sprint Season";
const PROTOTYPE_SPRINT: &str = "Prototype Sprint Season";
const GT1_ENDURANCE: &str = "GT1 Endurance Season";
const GT2_ENDURANCE: &str = "GT2 Endurance Season";
const PROTOTYPE_ENDURANCE: &str = "Prototype Endurance Season";

/// A **trophy line** (29/34/35): two parts, each with its own 6-language table in `frontend.dll`,
/// joined by `%s %s` (`0x100955c4`) or `%s, %s` (`0x101e02e0`); in Spanish it starts with `¡`
/// ([`SPANISH_LANGUAGE`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrophyLine {
    /// The two parts, in English.
    pub parts: [&'static str; 2],
    /// `" "` or `", "`.
    pub separator: &'static str,
}

impl TrophyLine {
    /// The line in English.
    pub fn in_english(&self) -> String {
        self.join(0, str::to_string)
    }

    /// The line in `language`, with each part passed through `translate` (the app gives it the
    /// `frontend.dll` tables) and the Spanish `¡`.
    pub fn join(&self, language: u8, translate: impl Fn(&str) -> String) -> String {
        let line = format!(
            "{}{}{}",
            translate(self.parts[0]),
            self.separator,
            translate(self.parts[1])
        );
        if language == SPANISH_LANGUAGE {
            format!("¡{line}")
        } else {
            line
        }
    }
}

/// A text box (`FUN_100109c0`): black + [`FRAME_COLOR`] border + the text (font 2) at `(x + 5, y +
/// 4)`; the box is `width(text) + 10` × `font_height + 8`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBox {
    /// The text, in English (the app translates it).
    pub text: String,
    /// If the box is the trophy line, its parts (the app translates each one); `None` = a single
    /// text.
    pub line: Option<TrophyLine>,
    /// Corner of the box, x.
    pub x: i32,
    /// Corner of the box, y.
    pub y: i32,
}

/// What a trophy screen draws (in original pixels, 640×480).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrophyScene {
    /// The background (`.f24` of `lemans.pck`).
    pub background: &'static str,
    /// The text boxes, in drawing order.
    pub boxes: Vec<TextBox>,
    /// The video frame (black + 4 lines), drawn after *Congratulations*.
    pub video_board: bool,
    /// The `.avi` played at [`VIDEO_CORNER`] (`None` = none).
    pub video: Option<String>,
    /// The footer text (*Enter - Next*, in English) with its band; `None` = no footer (the *End of
    /// Season* notice).
    pub footer: Option<String>,
}

/// Which trophy screen it is (so the app hides the menu frame).
pub fn is_trophy(screen: u8) -> bool {
    matches!(screen, CHALLENGE_TROPHY | SPRINT_TROPHY | TROPHY_LE_MANS)
}

/// The line of screen **29** for cup `cup` (`DAT_1021f201`, 0..17): `"<class> <winner>"`
/// (`0x100955c4` = `%s %s`). Cups 0..5 and 12..14 are *Challenge*, 6..11 and 15..17 *Time Attack*
/// (by the **cup**, not by `DAT_1009332c`, which only chooses the video). Outside 0..17 the original
/// does not write the buffer: here `None`.
pub fn line_29(cup: u8) -> Option<TrophyLine> {
    let (time_attack, class) = match cup {
        0 => (false, GT2_AMATEUR),
        1 => (false, PROTOTYPE_AMATEUR),
        2 => (false, GT1_AMATEUR),
        3 => (false, GT2_PRO),
        4 => (false, PROTOTYPE_PRO),
        5 => (false, GT1_PRO),
        6 => (true, GT2_AMATEUR),
        7 => (true, PROTOTYPE_AMATEUR),
        8 => (true, GT1_AMATEUR),
        9 => (true, GT2_PRO),
        10 => (true, PROTOTYPE_PRO),
        11 => (true, GT1_PRO),
        12 => (false, REVERSE_GT2),
        13 => (false, REVERSE_PROTOTYPE),
        14 => (false, REVERSE_GT1),
        15 => (true, REVERSE_GT2),
        16 => (true, REVERSE_PROTOTYPE),
        17 => (true, REVERSE_GT1),
        _ => return None,
    };
    let winner = if time_attack {
        TIME_ATTACK_WINNER
    } else {
        CHALLENGE_WINNER
    };
    Some(TrophyLine {
        parts: [class, winner],
        separator: " ",
    })
}

/// The line of screen **34**: `"<Champion>, <class> <Sprint|Endurance> Season"` (`0x101e02e0` =
/// `%s, %s`). The class comes from the player's team: `< 0x1e` GT1, `< 0x3c` GT2, the rest
/// Prototype. `region` 0 = Sprint, 1 = Endurance; another region writes no text (`None`).
pub fn line_34(region: u8, team: u8) -> Option<TrophyLine> {
    let season = match (region, team) {
        (0, 0..=0x1d) => GT1_SPRINT,
        (0, 0x1e..=0x3b) => GT2_SPRINT,
        (0, _) => PROTOTYPE_SPRINT,
        (1, 0..=0x1d) => GT1_ENDURANCE,
        (1, 0x1e..=0x3b) => GT2_ENDURANCE,
        (1, _) => PROTOTYPE_ENDURANCE,
        _ => return None,
    };
    Some(TrophyLine {
        parts: [CHAMPION, season],
        separator: ", ",
    })
}

/// The line of screen **35**. `won` = the car in 1st is the player's; `class` = `DAT_1024dcc0`
/// (1 = GT2, 2 = Prototype, 3 = GT1). Prototype uses `%s %s` (no comma), the others `%s, %s`.
/// `None` = *Game Over*.
pub fn line_35(won: bool, class: u8) -> Option<TrophyLine> {
    let (parts, separator) = if won {
        ([CHAMPION, LE_MANS_24], ", ")
    } else {
        match class {
            1 => ([LE_MANS_24, GT2_WINNER], ", "),
            2 => ([LE_MANS_24, PROTOTYPE_WINNER], " "),
            3 => ([LE_MANS_24, GT1_WINNER], ", "),
            _ => return None,
        }
    };
    Some(TrophyLine { parts, separator })
}

fn box_(text: &str, corner: [i32; 2]) -> TextBox {
    TextBox {
        text: text.to_string(),
        line: None,
        x: corner[0],
        y: corner[1],
    }
}

fn line_box(line: TrophyLine, corner: [i32; 2]) -> TextBox {
    TextBox {
        text: line.in_english(),
        line: Some(line),
        x: corner[0],
        y: corner[1],
    }
}

impl Menus {
    /// Whether the car in 1st place (`+0x20d44`) is the player's (`+0x20e04`): the condition of
    /// screen 35 and of the video `trophy06`.
    pub fn player_won_24h(&self) -> bool {
        let first = self
            .n24h_result
            .first()
            .map(|&b| u32::from(b))
            .unwrap_or(self.game.grid.start_order[0]);
        first == self.game.player_car
    }

    /// Class of the 24 Hours winner (`DAT_1024dcc0`).
    pub fn n24h_winner_class(&self) -> u8 {
        self.campaign.careers[REGION_LE_MANS as usize].round
    }

    /// The `.avi` that trophy screen `screen` plays (`FUN_10037700` / `FUN_100526d0` /
    /// `FUN_10057200`).
    pub fn trophy_video(&self, screen: u8) -> Option<String> {
        let name = match screen {
            CHALLENGE_TROPHY => {
                if self.campaign.stage >= 12 {
                    "trophy05.avi"
                } else if self.game.time_attack {
                    "trophy04.avi"
                } else {
                    "trophy02.avi"
                }
            }
            SPRINT_TROPHY => {
                if self.campaign.career().player_team == 0 {
                    return None;
                }
                if self.campaign.region == 0 {
                    "trophy03.avi"
                } else {
                    "trophy01.avi"
                }
            }
            TROPHY_LE_MANS => {
                let won = self.player_won_24h();
                if !won && self.n24h_winner_class() == 0 {
                    return None;
                }
                if won {
                    "trophy06.avi"
                } else {
                    "trophy04.avi"
                }
            }
            _ => return None,
        };
        Some(name.to_string())
    }

    /// The **scene of the *End of Season* notice** while it lasts
    /// ([`Menus::open_end_of_season_notice`]): the `lose` background (id 79,
    /// `DAT_1024ff40 + 0x3b4`) and one text box (`FUN_100109c0`) at **(50, 360)**, with no frame,
    /// video or footer. The text is in English: the app translates it (the `frontend.dll` table
    /// `0x100862fc`).
    pub fn end_of_season_notice_scene(&self) -> Option<TrophyScene> {
        self.end_of_season_notice?;
        Some(TrophyScene {
            background: "lose.f24",
            boxes: vec![box_("End of Season", LINE_CORNER)],
            video_board: false,
            video: None,
            footer: None,
        })
    }

    /// The **scene** of the current trophy screen (`None` if it is not one). The texts are in
    /// English: the app translates them (the lines part by part, [`TrophyLine::join`]).
    pub fn trophy_scene(&self) -> Option<TrophyScene> {
        let footer = Some(FOOTER.to_string());
        let defeat = |background: &'static str| TrophyScene {
            background,
            boxes: vec![
                box_(GAME_OVER, GAME_OVER_CORNER),
                box_(BETTER_LUCK, GOOD_LUCK_CORNER),
            ],
            video_board: false,
            video: None,
            footer: footer.clone(),
        };
        let victory = |background: &'static str, line: Option<TrophyLine>| {
            let mut boxes = vec![box_(CONGRATULATIONS, CONGRATS_CORNER)];
            if let Some(l) = line {
                boxes.push(line_box(l, LINE_CORNER));
            }
            TrophyScene {
                background,
                boxes,
                video_board: true,
                video: self.trophy_video(self.screen),
                footer: footer.clone(),
            }
        };
        match self.screen {
            CHALLENGE_TROPHY => Some(victory("winarc.f24", line_29(self.campaign.stage))),
            SPRINT_TROPHY => {
                let k = self.campaign.career();
                if k.player_team == 0 {
                    return Some(defeat("lose.f24"));
                }
                let background = if self.campaign.region == 0 {
                    "winspr.f24"
                } else {
                    "winend.f24"
                };
                Some(victory(
                    background,
                    line_34(self.campaign.region, k.player_team),
                ))
            }
            TROPHY_LE_MANS => {
                let won = self.player_won_24h();
                match line_35(won, self.n24h_winner_class()) {
                    Some(l) => Some(victory("winlemans.f24", Some(l))),
                    None => Some(defeat("lose.f24")),
                }
            }
            _ => None,
        }
    }

    /// The update of screens 29 / 34 / 35. `FUN_1001aa00` runs first: Enter and Esc give event 1
    /// (Esc plays `0xb`); other keys do nothing. Each screen has its own destination.
    pub(crate) fn trophy_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Confirm => {}
            Input::Return => p.push(Request::Sound(ESCAPE_SOUND)),
            _ => return,
        }
        match self.screen {
            CHALLENGE_TROPHY => {
                // `FUN_100375f0`: with `DAT_1024e1c8` (all 18 cups done) it turns on
                // `DAT_101e2e10`, the code flash, before clearing the cup races.
                if self.campaign.extra_offers[1] {
                    self.accepted_code = true;
                }
                self.clear_cup_done_races();
                p.extend(self.go_to(TIME_ATTACK_CHALLENGE));
                self.previous = MAIN_MENU;
            }
            SPRINT_TROPHY => self.exit_from_trophy_34(p),
            TROPHY_LE_MANS => self.exit_from_trophy_35(p),
            _ => {}
        }
    }

    fn exit_from_trophy_34(&mut self, p: &mut Vec<Request>) {
        let region = self.campaign.region;
        let k = self.campaign.mut_career();
        k.round = 0;
        k.player_team = 0;
        if let Some(new) = k.promised_team.take() {
            k.player_team = new;
            let exist = self.teams_that_exist.clone();
            self.campaign.draw_grid(&exist, &mut self.game.attract_prng);
            p.extend(self.go_to(CHAMPIONSHIP_SEASON));
        } else if k.emails.iter().any(|m| m.class == 0 || m.class == 6) {
            // `DAT_101f9930 = 0xc` with `DAT_101ef624 = 0`: 12 opens on the list.
            p.extend(self.go_to(EMAIL_LIST));
        } else {
            self.campaign.new_season(region, &mut self.game.attract_prng);
            p.extend(self.go_to(MAIN_MENU));
        }
        // `0x10052618`: with `DAT_1024e1cc`, `FUN_10020640(DAT_10071d40 = 11, 0x14)` and
        // `DAT_101e2e10 = 1`, in all three branches (after the new season, which already added it:
        // repeated, it does not enter nor spend a draw).
        if self.campaign.extra_offers[2] {
            self.campaign
                .put_career_email(11, 0x14, &mut self.game.attract_prng);
            self.accepted_code = true;
        }
    }

    fn exit_from_trophy_35(&mut self, p: &mut Vec<Request>) {
        {
            let k = &mut self.campaign.careers[REGION_LE_MANS as usize];
            k.emails.clear();
            k.first_visible = 0;
            k.player_team = 0;
        }
        self.campaign.stage = 0x19;
        let [e1c4, e1c8, e1cc] = self.campaign.extra_offers;
        if !e1c4 {
            p.extend(self.go_to(MAIN_MENU));
            return;
        }
        // `0x100570d0`: `DAT_101e2e10 = 1` before screen 9 (the global flash, `FUN_10048220`).
        self.accepted_code = true;
        p.extend(self.go_to(EMAIL_LIST));
        let active = self.campaign.region;
        self.campaign.region = REGION_LE_MANS;
        let [(c4, t4), (c8, t8), (cc, tc)] = crate::frontend::EXTRA_OFFERS;
        self.campaign.put_email(c4, t4, &mut self.game.attract_prng);
        if e1c8 {
            self.campaign.put_email(c8, t8, &mut self.game.attract_prng);
        }
        if e1cc {
            self.campaign.put_email(cc, tc, &mut self.game.attract_prng);
        }
        self.campaign.region = active;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::Email;

    fn menus() -> Menus {
        Menus::default()
    }

    #[test]
    fn the_29_writes_class_and_winner_by_cup() {
        assert_eq!(
            line_29(0).map(|l| l.in_english()).as_deref(),
            Some("GT2 Amateur Challenge Winner!")
        );
        assert_eq!(
            line_29(6).map(|l| l.in_english()).as_deref(),
            Some("GT2 Amateur Time Attack Winner!")
        );
        assert_eq!(
            line_29(5).map(|l| l.in_english()).as_deref(),
            Some("GT1 Pro Challenge Winner!")
        );
        assert_eq!(
            line_29(13).map(|l| l.in_english()).as_deref(),
            Some("Reverse Prototype Challenge Winner!")
        );
        assert_eq!(
            line_29(17).map(|l| l.in_english()).as_deref(),
            Some("Reverse GT1 Time Attack Winner!")
        );
        assert_eq!(
            line_29(18),
            None,
            "outside the 18 cups the original writes nothing"
        );
        // The app translates each part; in Spanish the line starts with «¡».
        let l = line_29(1).unwrap();
        assert_eq!(l.parts, ["Prototype Amateur", "Challenge Winner!"]);
        let upper = |t: &str| t.to_uppercase();
        assert_eq!(l.join(3, upper), "¡PROTOTYPE AMATEUR CHALLENGE WINNER!");
        assert_eq!(l.join(1, upper), "PROTOTYPE AMATEUR CHALLENGE WINNER!");
    }

    #[test]
    fn the_29_draws_board_video_and_footer() {
        let mut m = menus();
        m.campaign.stage = 8;
        m.game.time_attack = true;
        m.go_to(CHALLENGE_TROPHY);
        let c = m.trophy_scene().expect("is a trophy");
        assert_eq!(c.background, "winarc.f24");
        assert_eq!(
            c.boxes,
            [
                box_("Congratulations!", [50, 135]),
                line_box(line_29(8).unwrap(), [50, 360]),
            ]
        );
        assert!(c.video_board);
        assert_eq!(c.video.as_deref(), Some("trophy04.avi"));
        assert_eq!(c.footer.as_deref(), Some("Enter - Next"));
    }

    #[test]
    fn the_34_chooses_background_video_and_season() {
        let mut m = menus();
        m.campaign.region = 0;
        m.campaign.careers[0].player_team = 0x1d;
        m.go_to(SPRINT_TROPHY);
        let c = m.trophy_scene().unwrap();
        assert_eq!(c.background, "winspr.f24");
        assert_eq!(c.video.as_deref(), Some("trophy03.avi"));
        assert_eq!(c.boxes[1], line_box(line_34(0, 0x1d).unwrap(), [50, 360]));
        assert_eq!(c.boxes[1].text, "Champion, GT1 Sprint Season");
        assert_eq!(
            line_34(0, 0x1e).map(|l| l.in_english()).as_deref(),
            Some("Champion, GT2 Sprint Season")
        );
        assert_eq!(
            line_34(0, 0x3b).map(|l| l.in_english()).as_deref(),
            Some("Champion, GT2 Sprint Season")
        );
        assert_eq!(
            line_34(0, 0x3c).map(|l| l.in_english()).as_deref(),
            Some("Champion, Prototype Sprint Season")
        );
        m.campaign.region = 1;
        m.campaign.careers[1].player_team = 0x40;
        let c = m.trophy_scene().unwrap();
        assert_eq!(c.background, "winend.f24");
        assert_eq!(c.video.as_deref(), Some("trophy01.avi"));
        assert_eq!(
            c.boxes[1].text,
            "Champion, Prototype Endurance Season".to_string()
        );
        assert_eq!(line_34(2, 5), None, "region 2 has no text");
        assert_eq!(
            line_34(1, 5).map(|l| l.join(3, str::to_string)).as_deref(),
            Some("¡Champion, GT1 Endurance Season")
        );
    }

    #[test]
    fn the_34_without_team_and_game_over_without_video() {
        let mut m = menus();
        m.go_to(SPRINT_TROPHY);
        let c = m.trophy_scene().unwrap();
        assert_eq!(c.background, "lose.f24");
        assert_eq!(c.video, None, "the video only starts with a team");
        assert!(!c.video_board);
        assert_eq!(
            c.boxes,
            [
                box_("Game Over", [55, 325]),
                box_("Better Luck Next Time!", [55, 365]),
            ]
        );
        assert_eq!(m.screen_video(SPRINT_TROPHY), None);
    }

    #[test]
    fn the_35_distinguishes_champion_class_winner_and_game_over() {
        let mut m = menus();
        m.game.player_car = 5;
        m.game.grid.start_order[0] = 5;
        m.go_to(TROPHY_LE_MANS);
        let c = m.trophy_scene().unwrap();
        assert_eq!(c.background, "winlemans.f24");
        assert_eq!(c.video.as_deref(), Some("trophy06.avi"));
        assert_eq!(c.boxes[1].text, "Champion, Le Mans 24 Hours");
        m.n24h_result = vec![9, 5];
        assert!(!m.player_won_24h());
        for (class, expected) in [
            (3, "Le Mans 24 Hours, GT1 Winner!"),
            (1, "Le Mans 24 Hours, GT2 Winner!"),
            (2, "Le Mans 24 Hours Prototype Winner!"),
        ] {
            m.campaign.careers[2].round = class;
            let c = m.trophy_scene().unwrap();
            assert_eq!(c.background, "winlemans.f24");
            assert_eq!(c.video.as_deref(), Some("trophy04.avi"));
            assert_eq!(c.boxes[1].text, expected);
        }
        m.campaign.careers[2].round = 0;
        let c = m.trophy_scene().unwrap();
        assert_eq!(c.background, "lose.f24");
        assert_eq!(c.video, None);
        assert_eq!(c.boxes[0].text, "Game Over");
    }

    #[test]
    fn enter_and_29_gap_esc_to_10_with_main_menu_how_previous() {
        for key in [Input::Confirm, Input::Return] {
            let mut m = menus();
            m.go_to(CHALLENGE_TROPHY);
            let p = m.run_step(key);
            assert_eq!(m.screen, TIME_ATTACK_CHALLENGE);
            assert_eq!(m.previous, MAIN_MENU, "DAT_101e29a0 = 0");
            assert!(
                p.contains(&Request::Sound(ESCAPE_SOUND)),
                "the screen change sound is the same 0xb"
            );
        }
        let mut m = menus();
        m.go_to(CHALLENGE_TROPHY);
        m.run_step(Input::Low);
        m.run_step(Input::Left);
        assert_eq!(m.screen, CHALLENGE_TROPHY);
    }

    #[test]
    fn the_34_with_promised_team_draws_grid_and_goes_to_13() {
        let mut m = menus();
        m.teams_that_exist = (1..=74).collect();
        m.campaign.careers[0].player_team = 0x22;
        m.campaign.careers[0].round = 9;
        m.campaign.careers[0].promised_team = Some(0x45);
        m.go_to(SPRINT_TROPHY);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHAMPIONSHIP_SEASON);
        assert_eq!(m.campaign.careers[0].player_team, 0x45);
        assert_eq!(m.campaign.careers[0].round, 0);
        assert_eq!(m.campaign.careers[0].promised_team, None);
        assert_eq!(m.campaign.stage, 1, "team ≥ 0x3d → Prototype (stage 1)");
        assert_eq!(m.campaign.careers[0].standings.len(), 13);
    }

    #[test]
    fn the_34_without_promise_goes_to_12_with_offers_or_restarts_season() {
        let offer = Email {
            class: 6,
            team: 0x31,
            ..Email::default()
        };
        let mut m = menus();
        m.campaign.careers[0].player_team = 0x22;
        m.campaign.careers[0].emails = vec![offer];
        m.go_to(SPRINT_TROPHY);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST, "the original's 12 opens on the list");
        assert_eq!(m.campaign.careers[0].player_team, 0);
        let mut m = menus();
        m.campaign.careers[0].player_team = 0x22;
        m.campaign.careers[0].round = 7;
        m.go_to(SPRINT_TROPHY);
        m.run_step(Input::Return);
        assert_eq!(m.screen, MAIN_MENU);
        assert_eq!(m.campaign.careers[0].round, 0);
        assert_eq!(m.campaign.careers[0].emails.len(), 2);
    }

    /// `0x10052618`: with `DAT_1024e1cc` screen 34 adds the *Cheat Car* offer (class 11, team 0x14,
    /// card 105) to the career inbox and sets `DAT_101e2e10`; the new season already added it, and
    /// repeated it does not enter nor spend a draw.
    #[test]
    fn the_34_with_flag_e1cc_adds_the_cheat_car_offer() {
        let offer = Email {
            class: 6,
            team: 0x31,
            ..Email::default()
        };
        let mut m = menus();
        m.campaign.region = 1;
        m.campaign.extra_offers = [false, false, true];
        m.campaign.careers[1].player_team = 0x12;
        m.campaign.careers[1].emails = vec![offer];
        m.go_to(SPRINT_TROPHY);
        let before = m.game.attract_prng.clone();
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST);
        assert!(m.accepted_code);
        let inbox = &m.campaign.careers[1].emails;
        assert_eq!(inbox.len(), 2);
        assert_eq!((inbox[1].class, inbox[1].team, inbox[1].model), (11, 0x14, Some(105)));
        assert!(!inbox[1].read);
        let mut r = before;
        r.rand();
        assert_eq!(m.game.attract_prng, r, "one rand() for the offer");

        // No offers: the new season adds it; the one from 34 is repeated and does not enter.
        let mut m = menus();
        m.campaign.region = 1;
        m.campaign.extra_offers = [false, false, true];
        m.campaign.careers[1].player_team = 0x12;
        m.go_to(SPRINT_TROPHY);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, MAIN_MENU);
        let n = m.campaign.careers[1]
            .emails
            .iter()
            .filter(|e| e.class == 11 && e.team == 0x14)
            .count();
        assert_eq!(n, 1);
        assert!(m.accepted_code);
    }

    #[test]
    fn the_35_zeros_24_h_box_and_goes_to_menu_or_input_box() {
        let mut m = menus();
        m.campaign.stage = 7;
        m.campaign.careers[2].player_team = 0x42;
        m.campaign.careers[2].first_visible = 3;
        m.campaign.careers[2].emails = vec![Email::default()];
        m.go_to(TROPHY_LE_MANS);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, MAIN_MENU);
        assert!(m.campaign.careers[2].emails.is_empty());
        assert_eq!(m.campaign.careers[2].player_team, 0);
        assert_eq!(m.campaign.careers[2].first_visible, 0);
        assert_eq!(m.campaign.stage, 0x19);
        let mut m = menus();
        m.campaign.extra_offers = [true, true, true];
        m.campaign.region = 1;
        m.go_to(TROPHY_LE_MANS);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, EMAIL_LIST);
        let teams: Vec<u8> = m.campaign.careers[2]
            .emails
            .iter()
            .map(|e| e.team)
            .collect();
        assert_eq!(teams, [0x51, 0x50, 0x14]);
        assert_eq!(m.campaign.region, 1, "the active region does not change");
    }

    #[test]
    fn the_35_puts_extra_offers_in_classes_14_12_10() {
        let mut m = menus();
        m.campaign.extra_offers = [true, true, true];
        m.go_to(TROPHY_LE_MANS);
        m.run_step(Input::Confirm);
        let cs: Vec<(u8, u8)> = m.campaign.careers[2]
            .emails
            .iter()
            .map(|e| (e.class, e.team))
            .collect();
        assert_eq!(cs, [(14, 0x51), (12, 0x50), (10, 0x14)]);
        let am: Vec<(&str, Option<u8>)> = m.campaign.careers[2]
            .emails
            .iter()
            .map(|e| (e.subject.as_str(), e.model))
            .collect();
        assert_eq!(
            am,
            [
                ("Prototype Cheat Car", Some(100)),
                ("Prototype Cheat Car", Some(102)),
                ("GT1 Cheat Car", Some(104))
            ]
        );
        assert!(m.accepted_code, "screen 35 sets DAT_101e2e10");
    }

    #[test]
    fn the_1999cheatcars_turns_on_three_flags_and_class_7_reloaded_and_cheat_car() {
        use crate::frontend::{Email, CLASS_0_CARDS};
        let mut c = crate::frontend::Championship::default();
        c.code_effect("1999cheatcars", &mut crate::attract_24h::CrtRand::default());
        assert_eq!(c.extra_offers, [true; 3]);
        // Reloaded from the `.sav`, class 7 falls into the "Cheat Car" branch of `FUN_10020640`
        // (letter 0) and keeps the saved team.
        c.region = 0;
        c.careers[0].emails = vec![Email {
            class: 7,
            team: 0x49,
            subject: "GT2 Offer".into(),
            ..Email::default()
        }];
        c.rebuild_emails_from_sav(&mut crate::attract_24h::CrtRand::default());
        let r = &c.careers[0].emails[0];
        assert_eq!((r.class, r.team, r.model), (7, 0x49, Some(0)));
        assert!(r.subject.ends_with("Cheat Car"), "{}", r.subject);
        assert!(CLASS_0_CARDS.iter().all(|t| (7..=20).contains(t)));
    }

    #[test]
    fn only_29_34_and_35_are_trophies() {
        assert!(is_trophy(29) && is_trophy(34) && is_trophy(35));
        assert!(!is_trophy(30) && !is_trophy(31) && !is_trophy(36));
        assert_eq!(menus().trophy_scene(), None);
    }
}
