//! Screen 7, *Select Car* + *Car Setup* of the demo version (update `FUN_10038b10`, drawing
//! `FUN_10038e60`, constructor `FUN_10039de0`).
//!
//! The original game never reaches it: `7` is only written to `DAT_101f9930` by screens 6 and 32,
//! and nothing leads to those. It can be opened with `LM24_MENU_SCREEN=7`.

use crate::frontend::{
    Input, Menus, Request, Transmission, CAR_SETUP, CAR_SETUP_7, MAIN_MENU, NEXT_RACE,
    ESCAPE_SOUND, MOVE_SOUND,
};

/// A car of the demo list: its number (used for `%d.avi` and `+0x20e04`) and the 4 bars (*Speed*,
/// *Acceleration*, *Brake*, *Handling*, 0..5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemoCar {
    pub number: u32,
    /// *Speed*, *Acceleration*, *Brake*, *Handling*.
    pub bars: [u8; 4],
}

/// The cars without `demo.dat` (`FUN_10039de0`): 12 and 10, bars 3/3/3/3.
pub const DEMO_CARS: [DemoCar; 2] = [
    DemoCar {
        number: 12,
        bars: [3; 4],
    },
    DemoCar {
        number: 10,
        bars: [3; 4],
    },
];
/// The demo track without `demo.dat` (`DAT_101ee1f0 = 9`).
pub const DEMO_TRACK: u32 = 9;
/// `DAT_101ee280` without `demo.dat` (1): `< 2` ⇒ Enter goes to 40, otherwise to 32.
pub const DEMO_VALUE_EE280: u32 = 1;
/// Screen 32 (*Select Track*, demo variant), the other destination of Enter.
pub const DEMO_SELECT_TRACK: u8 = 32;
/// Lines of the *Car Setup* page (`DAT_101ee22c = 3`).
pub const CAR_SETUP_7_LINES: usize = 3;

/// Corner of the video (`FUN_1002b9d0(0, 0x1a4, 0xb4)`).
pub const VIDEO_7_CORNER: [i32; 2] = [420, 180];
/// Video frame: `(x0, y0, x1, y1, color)` (`FUN_100130f0`, in drawing order).
pub const VIDEO_7_FRAME: [(i32, i32, i32, i32, u32); 4] = [
    (417, 177, 595, 177, 0x11_11_11),
    (417, 177, 417, 306, 0x11_11_11),
    (595, 177, 595, 306, 0x44_44_44),
    (417, 306, 595, 306, 0x44_44_44),
];
/// The car model, right-aligned to this corner (`FUN_10011350(0xffff00, …, 0x26c, 0x78)`).
pub const MODEL_7_CORNER: [i32; 2] = [620, 120];
/// The ► arrow (id 6, `DAT_1024ff40 + 0x48`) and ◄ (id 5, `+0x3c`).
pub const RIGHT_ARROW_7: (u16, i32, i32) = (6, 580, 313);
pub const LEFT_ARROW_7: (u16, i32, i32) = (5, 420, 313);
/// Colour of the filled bar squares (`0xea1212`).
pub const BARS_7_COLOR: u32 = 0xea_12_12;
/// Lines of page 1: (icon y, text y) (`0xa0/0xaf`, `0xe1/0xf0`, `0x122/0x131`).
pub const PAGE_1_7_LINES: [(i32, i32); 3] = [(160, 175), (225, 240), (290, 305)];

/// The car at position `i` of the demo list (outside the list, the first).
pub fn demo_car(i: usize) -> DemoCar {
    DEMO_CARS.get(i).copied().unwrap_or(DEMO_CARS[0])
}

impl Menus {
    /// Opens screen 7 with the previous one set to 0, as the drawing `FUN_10038e60` does on entry.
    /// No path of the original game gets here.
    pub fn open_car_setup_7(&mut self) -> Vec<Request> {
        self.go_to(CAR_SETUP_7)
    }

    /// What the constructor (`FUN_10039de0`) and the first drawn frame do on entry: lines at 0, the
    /// car at position 0 (`DAT_101ee23c = 0`), `+0x20e04` = the first car and `+0x20c7c` = the demo
    /// track.
    pub(crate) fn enter_in_car_setup_7(&mut self) {
        self.car_position = 0;
        self.car_setup_line = 0;
        self.game.player_car = DEMO_CARS[0].number;
        self.game.track_number = DEMO_TRACK;
        self.previous = MAIN_MENU;
    }

    /// The car shown on screen 7 (`(&DAT_101ee2c0)[DAT_101ee23c × 5]`).
    pub fn car_setup_7_car(&self) -> DemoCar {
        demo_car(self.car_position)
    }

    /// The update of screen 7 (`FUN_10038b10`).
    pub(crate) fn car_setup_7_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        let page = self.page();
        match (page, e) {
            (0, Input::Left | Input::Right) => {
                let new = if e == Input::Left {
                    self.car_position.checked_sub(1)
                } else {
                    Some(self.car_position + 1).filter(|&i| i < DEMO_CARS.len())
                };
                if let Some(i) = new {
                    self.car_position = i;
                    p.push(Request::Video(format!(
                        "{}.avi",
                        self.car_setup_7_car().number
                    )));
                }
            }
            (0, Input::Confirm) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 1;
            }
            (0, Input::Return) => {
                let destination = self.previous;
                p.extend(self.go_to(destination));
                self.previous = CAR_SETUP;
            }
            (0, _) => {}
            (_, Input::Left | Input::Right) => {
                let a = &mut self.game.adjustments;
                match self.car_setup_line {
                    0 => {
                        a.box_ = match a.box_ {
                            Transmission::Automatic => Transmission::Manual,
                            Transmission::Manual => Transmission::Automatic,
                        }
                    }
                    1 => a.traction_control = !a.traction_control,
                    _ => a.brake_assist = !a.brake_assist,
                }
            }
            (_, Input::Top) => {
                if self.car_setup_line > 0 {
                    self.car_setup_line -= 1;
                    p.push(Request::Sound(MOVE_SOUND));
                }
            }
            (_, Input::Low) => {
                if self.car_setup_line + 1 < CAR_SETUP_7_LINES {
                    self.car_setup_line += 1;
                    p.push(Request::Sound(MOVE_SOUND));
                }
            }
            (_, Input::Confirm) => {
                self.game.player_car = self.car_setup_7_car().number;
                self.game.track_number = DEMO_TRACK;
                let destination = if DEMO_VALUE_EE280 < 2 {
                    NEXT_RACE
                } else {
                    DEMO_SELECT_TRACK
                };
                // `DAT_101e29a0` is not written: it keeps the 0 from entry.
                let previous = self.previous;
                p.extend(self.go_to(destination));
                self.previous = previous;
            }
            (_, Input::Return) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 0;
            }
            (_, Input::Nothing) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::{screen_background, MENU_ATRATIVO};

    fn no_7() -> Menus {
        let mut m = Menus::new();
        m.open_car_setup_7();
        m
    }

    #[test]
    fn screen_7_enters_with_demo_fixed_cars() {
        let mut m = Menus::new();
        m.game.player_car = 50;
        m.car_position = 5;
        m.car_setup_line = 3;
        let p = m.open_car_setup_7();
        assert_eq!(
            (m.screen, m.previous, m.page()),
            (CAR_SETUP_7, MAIN_MENU, 0)
        );
        assert_eq!((m.car_position, m.car_setup_line), (0, 0));
        assert_eq!((m.game.player_car, m.game.track_number), (12, 9));
        assert_eq!(m.shown_car(), 12);
        assert!(p.contains(&Request::Video("12.avi".into())));
        assert_eq!(screen_background(CAR_SETUP_7), Some("no4.f24"));
    }

    #[test]
    fn screen_7_changes_from_car_and_brakes_in_tips() {
        let mut m = no_7();
        assert!(m
            .run_step(Input::Left)
            .iter()
            .all(|p| !matches!(p, Request::Video(_))));
        let p = m.run_step(Input::Right);
        assert!(p.contains(&Request::Video("10.avi".into())));
        assert_eq!(m.car_setup_7_car(), DEMO_CARS[1]);
        assert!(m.run_step(Input::Right).is_empty());
        assert_eq!(m.car_position, 1);
        assert!(m.run_step(Input::Low).is_empty());
    }

    #[test]
    fn page_0_screen_7_esc_goes_to_0_with_previous_4() {
        let mut m = no_7();
        let p = m.run_step(Input::Return);
        assert_eq!(
            p.iter().filter(|x| **x == Request::Sound(ESCAPE_SOUND)).count(),
            1
        );
        assert_eq!((m.screen, m.previous), (MAIN_MENU, CAR_SETUP));
    }

    #[test]
    fn screen_7_car_setup_has_3_lines_without_speedometer() {
        let mut m = no_7();
        assert!(m
            .run_step(Input::Confirm)
            .contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(m.page(), 1);
        let before = m.game.adjustments;
        m.run_step(Input::Right);
        assert_ne!(m.game.adjustments.box_, before.box_);
        m.run_step(Input::Low);
        m.run_step(Input::Left);
        assert_ne!(m.game.adjustments.traction_control, before.traction_control);
        m.run_step(Input::Low);
        m.run_step(Input::Right);
        assert_ne!(
            m.game.adjustments.brake_assist,
            before.brake_assist
        );
        assert!(m.run_step(Input::Low).is_empty(), "stops at line 2");
        assert_eq!(m.car_setup_line, 2);
        assert_eq!(m.game.adjustments.speedometer, before.speedometer);
        assert!(m.run_step(Input::Return).contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!(
            (m.screen, m.page(), m.car_setup_line),
            (CAR_SETUP_7, 0, 2)
        );
    }

    #[test]
    fn car_setup_screen_7_enter_chooses_car_and_goes_to_40() {
        let mut m = no_7();
        m.run_step(Input::Right);
        m.run_step(Input::Confirm);
        let p = m.run_step(Input::Confirm);
        assert_eq!(
            p.iter().filter(|x| **x == Request::Sound(ESCAPE_SOUND)).count(),
            1
        );
        assert_eq!((m.screen, m.previous), (NEXT_RACE, MAIN_MENU));
        assert_eq!((m.game.player_car, m.game.track_number), (10, 9));
    }

    #[test]
    fn screen_7_comes_from_item_0_6() {
        let mut m = Menus::new();
        m.go_to(MENU_ATRATIVO);
        m.mut_block().selected = 0;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (CAR_SETUP_7, MAIN_MENU));
    }
}
