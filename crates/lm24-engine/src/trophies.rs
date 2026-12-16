//! The trophy screens: 29 (*Challenge / Time Attack Winner*, `FUN_100375f0` / `FUN_10037700`), 34
//! (*Champion* Sprint/Endurance or *Game Over*, `FUN_10052460` / `FUN_100526d0`) and 35 (*Champion*
//! / *Winner* of the 24 Hours or *Game Over*, `FUN_100570d0` / `FUN_10057200`).
//!
//! All three have one item that is never drawn, so the update only sees event 1 (Enter or Esc).
//! They draw no title, clock or list: only the background, text boxes (`FUN_100109c0`), the video
//! frame and the footer.

use crate::frontend::{
    Input, Menus, Request, CHAMPIONSHIP_SEASON, EMAIL, EMAIL_LIST, MAIN_MENU, REGION_LE_MANS,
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
/// The `¡` Spanish puts before the line (`0x10095988`).
const SPANISH_LANGUAGE: usize = 3;

type T6 = [&'static str; 6];

const CONGRATULATIONS: T6 = [
    "Congratulations!",
    "Félicitations !",
    "Glückwunsch!",
    "¡Enhorabuena!",
    "Congratulazioni!",
    "Parabéns!",
];
const GAME_OVER: T6 = [
    "Game Over",
    "Fin de Partie",
    "Game Over",
    "Fin de partida",
    "Fine Partita",
    "Jogo Terminado",
];
const BETTER_LUCK: T6 = [
    "Better Luck Next Time!",
    "Vous Aurez Plus de Chance la Prochaine Fois !",
    "Beim nächsten Mal klappt's bestimmt!",
    "¡Suerte para la próxima!",
    "Andrà Meglio la Prossima Volta!",
    "Boa Sorte Para a Próxima Vez!",
];
const CHAMPION: T6 = [
    "Champion", "Champion", "Champion", "Campeón", "Campione", "Campeão",
];
const LE_MANS_24: T6 = [
    "Le Mans 24 Hours",
    "Les 24 Heures du Mans",
    "Die 24 Stunden von Le Mans",
    "Las 24 horas de Le Mans",
    "La 24 ore di Le Mans",
    "As 24 Horas de Le Mans",
];
const GT1_WINNER: T6 = [
    "GT1 Winner!",
    "Vainqueur GT1 !",
    "Sieger in der GT1-Klasse!",
    "Vencedor de la clase GT1",
    "Vincitore della GT1!",
    "Vencedor do GT1!",
];
const GT2_WINNER: T6 = [
    "GT2 Winner!",
    "Vainqueur GT2 !",
    "Sieger in der GT2-Klasse!",
    "Vencedor de la clase GT2",
    "Vincitore della GT2!",
    "Vencedor do GT2!",
];
const PROTOTYPE_WINNER: T6 = [
    "Prototype Winner!",
    "Vainqueur Prototype !",
    "Sieger in der Prototyp-Klasse!",
    "Vencedor de prototipos",
    "Vincitore della Prototype!",
    "Vencedor do Prototipos!",
];
const CHALLENGE_WINNER: T6 = [
    "Challenge Winner!",
    "Vainqueur du Challenge !",
    "Sieger im Challenge!",
    "Vencedor del reto!",
    "Vincitore della Sfida!",
    "Vencedor do Challenge!",
];
const TIME_ATTACK_WINNER: T6 = [
    "Time Attack Winner!",
    "Vainqueur du Contre la Montre !",
    "Sieger im Zeitfahren!",
    "Vencedor de la prueba contrarreloj!",
    "Vincitore della Corsa a Tempo!",
    "Vencedor do Contra-Relógio!",
];
const ENTER: T6 = [
    "Enter",
    "Entrée",
    "Eingabetaste",
    "Aceptar",
    "Invio",
    "Entrar",
];
const NEXT: T6 = ["Next", "Suite", "Vor", "Siguiente", "Avanti", "Seguinte"];

// The cup classes (screen 29), `0x10085c6c…0x10085d2c`.
const GT2_AMATEUR: T6 = [
    "GT2 Amateur",
    "Amateur GT2",
    "GT2 Amateur",
    "GT2 Amateur",
    "GT2 Dilettanti",
    "Amador GT2",
];
const PROTOTYPE_AMATEUR: T6 = [
    "Prototype Amateur",
    "Amateur Prototype",
    "Prototyp Amateur",
    "Prototipo Amateur",
    "Prototipi - Dilettanti",
    "Protótipos Amador",
];
const GT1_AMATEUR: T6 = [
    "GT1 Amateur",
    "Amateur GT1",
    "GT1 Amateur",
    "GT1 Amateur",
    "GT1 Dilettanti",
    "Amador GT1",
];
const GT2_PRO: T6 = [
    "GT2 Pro",
    "Pro GT2",
    "GT2 Profi",
    "GT2 Profesional",
    "GT2 Pro",
    "Pro GT2",
];
const PROTOTYPE_PRO: T6 = [
    "Prototype Pro",
    "Pro Prototype",
    "Prototyp Profi",
    "Prototipo Profesional",
    "Prototipi - Pro",
    "Pro Protótipo",
];
const GT1_PRO: T6 = [
    "GT1 Pro",
    "Pro GT1",
    "GT1 Profi",
    "GT1 Profesional",
    "GT1 Pro",
    "Pro GT1",
];
const REVERSE_GT2: T6 = [
    "Reverse GT2",
    "Mode Inversé GT2",
    "Reverse GT2",
    "GT2 Sentido contrario",
    "GT2 - Pista Inversa",
    "Modo Marcha-atrás GT2",
];
const REVERSE_GT1: T6 = [
    "Reverse GT1",
    "Mode Inversé GT1",
    "Reverse GT1",
    "GT1 Sentido contrario",
    "GT1 - Pista Inversa",
    "Modo Marcha-atrás GT1",
];
const REVERSE_PROTOTYPE: T6 = [
    "Reverse Prototype",
    "Mode Inversé Prototype",
    "Reverse Prototyp",
    "Prototipo Sentido contrario",
    "Prototipi - Pista Inversa",
    "Modo Marcha-atrás Protótipo",
];

// The seasons (screen 34), `0x100861c4…0x1008623c`.
const GT1_SPRINT: T6 = [
    "GT1 Sprint Season",
    "Saison Sprint GT1",
    "GT1 Sprint-Saison",
    "Temporada de Sprint GT1",
    "Stagione GT1 Sprint",
    "Temporada Sprint GT1",
];
const GT2_SPRINT: T6 = [
    "GT2 Sprint Season",
    "Saison Sprint GT2",
    "GT2 Sprint-Saison",
    "Temporada de Sprint GT2",
    "Stagione GT2 Sprint",
    "Temporada Sprint GT2",
];
const PROTOTYPE_SPRINT: T6 = [
    "Prototype Sprint Season",
    "Saison Sprint Prototype",
    "Prototyp Sprint-Saison",
    "Temporada de Sprint Prototipo",
    "Stagione Prototipi Sprint",
    "Temporada Sprint Protótipos",
];
const GT1_ENDURANCE: T6 = [
    "GT1 Endurance Season",
    "Saison Endurance GT1",
    "GT1 Ausdauer-Saison",
    "Temporada de resistencia GT1",
    "Stagione GT1 Resistenza",
    "Temporada de Resistência GT1",
];
const GT2_ENDURANCE: T6 = [
    "GT2 Endurance Season",
    "Saison Endurance GT2",
    "GT2 Ausdauer-Saison",
    "Temporada de resistencia GT2",
    "Stagione GT2 Resistenza",
    "Temporada de Resistência GT2",
];
const PROTOTYPE_ENDURANCE: T6 = [
    "Prototype Endurance Season",
    "Saison Endurance Prototype",
    "Prototyp Ausdauer-Saison",
    "Temporada de resistencia Prototipo",
    "Stagione Prototipi Resistenza",
    "Temporada de Resistência Protótipos",
];

/// A text box (`FUN_100109c0`): black + [`FRAME_COLOR`] border + the text (font 2) at `(x + 5, y +
/// 4)`; the box is `width(text) + 10` × `font_height + 8`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBox {
    /// The text.
    pub text: String,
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
    /// The footer text (*Enter - Next*).
    pub footer: String,
}

/// Which trophy screen it is (so the app hides the menu frame).
pub fn is_trophy(screen: u8) -> bool {
    matches!(screen, CHALLENGE_TROPHY | SPRINT_TROPHY | TROPHY_LE_MANS)
}

/// The text of screen 29 for cup `cup` (`DAT_1021f201`, 0..17): `"<class> <winner>"`. Cups 0..5 and
/// 12..14 are *Challenge*, 6..11 and 15..17 *Time Attack*.
pub fn line_29(cup: u8, language: usize) -> Option<String> {
    let i = language.min(5);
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
    Some(with_exclamation_point(
        i,
        format!("{} {}", class[i], winner[i]),
    ))
}

/// In Spanish the line starts with `¡` (`DAT_1024f0c0 == 3`).
fn with_exclamation_point(language: usize, line: String) -> String {
    if language == SPANISH_LANGUAGE {
        format!("¡{line}")
    } else {
        line
    }
}

/// The text of screen 34: `"<Champion>, <class> <Sprint|Endurance> Season"`. The class comes from
/// the player's team: `< 0x1e` GT1, `< 0x3c` GT2, the rest Prototype.
pub fn line_34(region: u8, team: u8, language: usize) -> Option<String> {
    let i = language.min(5);
    let season = match (region, team) {
        (0, 0..=0x1d) => GT1_SPRINT,
        (0, 0x1e..=0x3b) => GT2_SPRINT,
        (0, _) => PROTOTYPE_SPRINT,
        (1, 0..=0x1d) => GT1_ENDURANCE,
        (1, 0x1e..=0x3b) => GT2_ENDURANCE,
        (1, _) => PROTOTYPE_ENDURANCE,
        _ => return None,
    };
    Some(with_exclamation_point(
        i,
        format!("{}, {}", CHAMPION[i], season[i]),
    ))
}

/// The text of screen 35 and whether there is a winner. `won` = the car in 1st is the player's;
/// `class` = `DAT_1024dcc0` (1 = GT2, 2 = Prototype, 3 = GT1). Prototype uses `%s %s` (no comma),
/// the others `%s, %s`.
pub fn line_35(won: bool, class: u8, language: usize) -> Option<String> {
    let i = language.min(5);
    let line = if won {
        format!("{}, {}", CHAMPION[i], LE_MANS_24[i])
    } else {
        match class {
            1 => format!("{}, {}", LE_MANS_24[i], GT2_WINNER[i]),
            2 => format!("{} {}", LE_MANS_24[i], PROTOTYPE_WINNER[i]),
            3 => format!("{}, {}", LE_MANS_24[i], GT1_WINNER[i]),
            _ => return None,
        }
    };
    Some(with_exclamation_point(i, line))
}

fn box_(text: &str, corner: [i32; 2]) -> TextBox {
    TextBox {
        text: text.to_string(),
        x: corner[0],
        y: corner[1],
    }
}

impl Menus {
    fn trophy_language(&self) -> usize {
        (self.options.language as usize).min(5)
    }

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

    /// The scene of the current trophy screen (`None` if it is not one).
    pub fn trophy_scene(&self) -> Option<TrophyScene> {
        let i = self.trophy_language();
        let footer = format!("{} - {}", ENTER[i], NEXT[i]);
        let defeat = |background: &'static str| TrophyScene {
            background,
            boxes: vec![
                box_(GAME_OVER[i], GAME_OVER_CORNER),
                box_(BETTER_LUCK[i], GOOD_LUCK_CORNER),
            ],
            video_board: false,
            video: None,
            footer: footer.clone(),
        };
        let victory = |background: &'static str, line: Option<String>| {
            let mut boxes = vec![box_(CONGRATULATIONS[i], CONGRATS_CORNER)];
            if let Some(l) = line {
                boxes.push(box_(&l, LINE_CORNER));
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
            CHALLENGE_TROPHY => Some(victory("winarc.f24", line_29(self.campaign.stage, i))),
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
                    line_34(self.campaign.region, k.player_team, i),
                ))
            }
            TROPHY_LE_MANS => {
                let won = self.player_won_24h();
                match line_35(won, self.n24h_winner_class(), i) {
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
            p.extend(self.go_to(EMAIL));
        } else {
            self.campaign.new_season(region, &mut self.game.attract_prng);
            p.extend(self.go_to(MAIN_MENU));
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
            line_29(0, 0).as_deref(),
            Some("GT2 Amateur Challenge Winner!")
        );
        assert_eq!(
            line_29(6, 0).as_deref(),
            Some("GT2 Amateur Time Attack Winner!")
        );
        assert_eq!(
            line_29(5, 0).as_deref(),
            Some("GT1 Pro Challenge Winner!")
        );
        assert_eq!(
            line_29(13, 0).as_deref(),
            Some("Reverse Prototype Challenge Winner!")
        );
        assert_eq!(
            line_29(17, 0).as_deref(),
            Some("Reverse GT1 Time Attack Winner!")
        );
        assert_eq!(
            line_29(18, 0),
            None,
            "outside the 18 cups the original writes nothing"
        );
        assert_eq!(
            line_29(1, 3).as_deref(),
            Some("¡Prototipo Amateur Vencedor del reto!")
        );
        assert_eq!(
            line_29(4, 1).as_deref(),
            Some("Pro Prototype Vainqueur du Challenge !")
        );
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
                box_("GT1 Amateur Time Attack Winner!", [50, 360]),
            ]
        );
        assert!(c.video_board);
        assert_eq!(c.video.as_deref(), Some("trophy04.avi"));
        assert_eq!(c.footer, "Enter - Next");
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
        assert_eq!(c.boxes[1], box_("Champion, GT1 Sprint Season", [50, 360]));
        assert_eq!(
            line_34(0, 0x1e, 0).as_deref(),
            Some("Champion, GT2 Sprint Season")
        );
        assert_eq!(
            line_34(0, 0x3b, 0).as_deref(),
            Some("Champion, GT2 Sprint Season")
        );
        assert_eq!(
            line_34(0, 0x3c, 0).as_deref(),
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
        assert_eq!(line_34(2, 5, 0), None, "region 2 has no text");
        assert_eq!(
            line_34(1, 5, 3).as_deref(),
            Some("¡Campeón, Temporada de resistencia GT1")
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
        assert_eq!(m.screen, EMAIL);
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
        use crate::frontend::{reissue_from_sav, Email, CLASS_0_CARDS};
        let mut c = crate::frontend::Championship::default();
        c.code_effect("1999cheatcars", &mut crate::attract_24h::CrtRand::default());
        assert_eq!(c.extra_offers, [true; 3]);
        let seven = Email {
            class: 7,
            team: 0x49,
            subject: "GT2 Offer".into(),
            ..Email::default()
        };
        let r = reissue_from_sav(seven);
        assert_eq!((r.class, r.subject.as_str()), (7, "Cheat Car"));
        let six = Email {
            class: 6,
            team: 0x31,
            subject: "GT2 Offer".into(),
            ..Email::default()
        };
        assert_eq!(reissue_from_sav(six.clone()), six, "other classes stay");
        assert!(CLASS_0_CARDS.iter().all(|t| (7..=20).contains(t)));
    }

    #[test]
    fn only_29_34_and_35_are_trophies() {
        assert!(is_trophy(29) && is_trophy(34) && is_trophy(35));
        assert!(!is_trophy(30) && !is_trophy(31) && !is_trophy(36));
        assert_eq!(menus().trophy_scene(), None);
    }
}
