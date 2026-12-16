//! Screen 32, *Select Track* of the demo version (update `FUN_1003a480`, drawing `FUN_1003a700`,
//! constructor `FUN_1003ae00`, page turn `FUN_1003a190`).
//!
//! The installed game never reaches it: its only entry is screen 7 (the demo's *Car Setup*), which
//! needs `..\data\demo.dat` with 2 or more tracks.

use crate::frontend::{
    Action, TrackAnimation, DoorFields, Input, Item, Menus, Request, Door, Label,
    MAIN_MENU, ESCAPE_SOUND, MOVE_SOUND, VALUE_SOUND,
};

/// Screen 32, the demo's *Select Track*.
pub const SELECT_TRACK_DEMO: u8 = 32;
/// Screen 7, the demo's *Car Setup* (*Back* of 32).
pub const DEMO_CAR_SETUP: u8 = 7;
/// The track list without `demo.dat` (`FUN_10039de0`: `DAT_101ee280 = 1`, track 9).
pub const TRACKS_WITHOUT_DEMO_DAT: [u32; 1] = [9];
/// How much the page turn angle grows per second (`0x1006e09c` = 2π, divided by `fps`).
pub const TURN_32_SPEED: f32 = std::f32::consts::TAU;

/// The 3 items of constructor `FUN_1003ae00`. Their actions do not run: the update handles
/// everything.
pub const SELECT_ITEMS_TRACK_DEMO: &[Item] = &[
    Item {
        label: Label::Fixed("Select"),
        action: Action::WithoutAction,
    },
    Item {
        label: Label::Fixed("Weather"),
        action: Action::WithoutAction,
    },
    Item {
        label: Label::Fixed("Back"),
        action: Action::WithoutAction,
    },
];

/// State of screen 32 (globals in brackets).
#[derive(Debug, Clone, PartialEq)]
pub struct DemoSelectTrack {
    /// The tracks of the list (`DAT_101edf20 + k×0x24`, `DAT_101ee280` = how many).
    pub tracks: Vec<u32>,
    /// The page turn counter (`DAT_101e2c68`), never reset (a quirk of the original).
    pub counter: i32,
    /// The list lock (`DAT_101f63ec`): 0 = ← blocked, 2 = → blocked, 1 = free.
    pub brake: u8,
    /// The value of the *Weather* list (`DAT_101f63fc + 4`), 0..3.
    pub list_weather: u32,
    /// The page turn, the name and the masks (the same maths as screen 18, with another speed).
    pub animation: TrackAnimation,
}

impl Default for DemoSelectTrack {
    fn default() -> Self {
        DemoSelectTrack {
            tracks: TRACKS_WITHOUT_DEMO_DAT.to_vec(),
            counter: 0,
            brake: 0,
            list_weather: 0,
            animation: input_animation(),
        }
    }
}

/// The first drawn frame (`FUN_1003a700`, `DAT_101ef624 == 0`).
fn input_animation() -> TrackAnimation {
    TrackAnimation {
        angle: 0.0,
        direction: 0,
        pending_swap: false,
        name_sign: -1,
        name_force: 0xfa,
        mask: 0xff,
    }
}

/// The lock `FUN_1003a190` computes at the end: 0 with the counter at 0, 2 with `n − 1`, otherwise
/// 1.
pub fn brake_from_list(counter: i32, n: usize) -> u8 {
    if counter == 0 {
        0
    } else if counter == n as i32 - 1 {
        2
    } else {
        1
    }
}

impl Menus {
    /// Opens screen 32 with the list `tracks` (from `demo.dat`; empty = the fallback list, only
    /// track 9).
    pub fn open_demo_select_track(&mut self, tracks: &[u32]) -> Vec<Request> {
        let p = self.go_to(SELECT_TRACK_DEMO);
        let s = &mut self.select_track_demo;
        s.tracks = if tracks.is_empty() {
            TRACKS_WITHOUT_DEMO_DAT.to_vec()
        } else {
            tracks.to_vec()
        };
        // The constructor (selection 0, *Weather* list at 0) and the first drawn frame.
        s.brake = 0;
        s.list_weather = 0;
        s.animation = input_animation();
        self.game.track_number = s.tracks[0];
        self.previous = DEMO_CAR_SETUP;
        self.mut_block().selected = 0;
        p
    }

    /// The update of screen 32 (`FUN_1003a480`).
    pub(crate) fn demo_select_track_screen(&mut self, e: Input, p: &mut Vec<Request>) {
        // Navigation does not run during a page turn (`DAT_101ee708 != 0`).
        if self.select_track_demo.animation.direction != 0 {
            return;
        }
        let line = self.block().selected;
        let n = SELECT_ITEMS_TRACK_DEMO.len();
        match e {
            Input::Top if line > 0 => {
                self.mut_block().selected -= 1;
                p.push(Request::Sound(MOVE_SOUND));
            }
            Input::Low if line + 1 < n => {
                self.mut_block().selected += 1;
                p.push(Request::Sound(MOVE_SOUND));
            }
            Input::Left | Input::Right if line == 0 => {
                let right = e == Input::Right;
                let a = &mut self.select_track_demo;
                let can = if right { a.brake != 2 } else { a.brake != 0 };
                if can {
                    a.animation.direction = if right { 1 } else { -1 };
                    a.animation.name_sign = -1;
                    a.animation.pending_swap = true;
                }
            }
            Input::Left | Input::Right if line == 1 => {
                let s = &mut self.select_track_demo;
                let v = s.list_weather as i32 + if e == Input::Right { 1 } else { -1 };
                s.list_weather = v.clamp(0, 3) as u32;
                // Assumed: sound 0xe of the generic navigation.
                p.push(Request::Sound(VALUE_SOUND));
            }
            Input::Confirm if line == 0 => self.run_demo(p),
            Input::Confirm if line == 2 => self.exit_from_demo_select_track(p),
            Input::Return => {
                // Generic navigation: Esc chooses the last item (*Back*) and plays `0xb`.
                self.mut_block().selected = n - 1;
                p.push(Request::Sound(ESCAPE_SOUND));
                self.exit_from_demo_select_track(p);
            }
            _ => {}
        }
        // `LAB_1003a65b`: on line 1, the weather = the list value, every frame.
        if self.screen == SELECT_TRACK_DEMO && self.block().selected == 1 {
            self.game.weather = self.select_track_demo.list_weather;
        }
    }

    /// Enter on line 0: the fields `FUN_1003a480` writes and the gate (`+0x1c = 3`).
    fn run_demo(&mut self, p: &mut Vec<Request>) {
        let j = &mut self.game;
        let car = j.player_car;
        j.grid.car_number = 1;
        j.grid.cars[0] = car;
        j.grid.start_order[0] = car;
        j.fields = DoorFields {
            e44: 1,
            e58: 0,
            e54: 0,
            c78: 0,
            c44: 0,
        };
        j.state = Door::Race;
        p.push(Request::OpenRace);
    }

    /// *Back* (and Esc): screen 7 with the previous one at 0.
    fn exit_from_demo_select_track(&mut self, p: &mut Vec<Request>) {
        p.extend(self.go_to(DEMO_CAR_SETUP));
        self.previous = MAIN_MENU;
    }

    /// One frame of the animations of screen 32 (drawing `FUN_1003a700`); does nothing on other
    /// screens.
    pub fn advance_demo_select_track(&mut self, dt: f32) {
        if self.screen != SELECT_TRACK_DEMO {
            return;
        }
        let fps = 1000.0 / ((dt * 1000.0) as u32 as f32 + 1.0);
        let a = &mut self.select_track_demo.animation;
        if a.mask > 0 {
            a.mask += (-255.0 / (2.0 * fps)) as i32;
            if a.mask < 6 {
                a.mask = 0;
            }
        }
        if a.direction == 0 {
            return;
        }
        a.name_force += ((510 * a.name_sign) as f32 / fps) as i32;
        a.angle += TURN_32_SPEED / fps;
        a.name_force = a.name_force.max(5);
        let swap = a.angle >= 3.136_592_7 && a.pending_swap;
        if swap {
            a.angle = 3.151_592_7;
            a.pending_swap = false;
            a.name_sign = -a.name_sign;
        }
        a.name_force = a.name_force.min(0xfa);
        let direction = a.direction;
        if a.angle >= std::f32::consts::TAU {
            a.direction = 0;
            a.angle = 0.0;
            a.name_force = 0xfa;
        }
        if swap {
            self.turn_demo_track(direction);
        }
    }

    /// `FUN_1003a190`: the previous/next track with wrap-around, the counter and the lock.
    fn turn_demo_track(&mut self, direction: i32) {
        let current = self.game.track_number;
        let s = &mut self.select_track_demo;
        let n = s.tracks.len();
        if direction < 0 {
            if let Some(i) = s.tracks.iter().rposition(|&x| x == current) {
                if i == 0 {
                    self.game.track_number = s.tracks[n - 1];
                    s.counter = n as i32;
                } else {
                    self.game.track_number = s.tracks[i - 1];
                }
                s.counter -= 1;
            }
        } else if let Some(i) = s.tracks.iter().position(|&x| x == current) {
            s.counter += 1;
            if i + 1 >= n {
                self.game.track_number = s.tracks[0];
                s.counter = 0;
            } else {
                self.game.track_number = s.tracks[i + 1];
            }
        }
        s.brake = brake_from_list(s.counter, n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frontend::FOOTER_CHOOSE;

    const DT: f32 = 1.0 / 60.0;

    fn finish_turn(m: &mut Menus) -> usize {
        let mut n = 0;
        while m.select_track_demo.animation.direction != 0 {
            m.advance_demo_select_track(DT);
            n += 1;
            assert!(n < 200, "the page turn does not end");
        }
        n
    }

    #[test]
    fn screen_32_opens_in_1a_track_with_previous_7_and_background_track() {
        let mut m = Menus::default();
        m.open_demo_select_track(&[2, 5, 9]);
        assert_eq!(m.screen, SELECT_TRACK_DEMO);
        assert_eq!(m.previous, DEMO_CAR_SETUP);
        assert_eq!(m.game.track_number, 2);
        assert_eq!(m.items(), SELECT_ITEMS_TRACK_DEMO.to_vec());
        assert_eq!(m.description().background, Some("track.f24"));
        assert_eq!(m.description().visible, 5);
        let r = m.footer();
        assert_eq!(
            r.left, None,
            "Left/Right - Previous/Next is up to the app, on line 0"
        );
        assert_eq!(r.right, Some(FOOTER_CHOOSE[0]));
        assert_eq!(m.select_track_demo.animation.name_force, 0xfa);
    }

    #[test]
    fn screen_32_turns_track_in_1_s_and_brakes_in_tips() {
        let mut m = Menus::default();
        m.open_demo_select_track(&[2, 5, 9]);
        m.run_step(Input::Left);
        assert_eq!(
            m.select_track_demo.animation.direction, 0,
            "← locked at the start"
        );
        m.run_step(Input::Right);
        assert_eq!(m.select_track_demo.animation.direction, 1);
        for _ in 0..20 {
            m.advance_demo_select_track(DT);
        }
        assert_eq!(m.game.track_number, 2, "only changes halfway");
        m.run_step(Input::Low);
        assert_eq!(m.block().selected, 0, "the page turn blocks navigation");
        let f = 20 + finish_turn(&mut m);
        assert!((55..=62).contains(&f), "≈1 s a 60 fps: {f}");
        assert_eq!(m.game.track_number, 5);
        assert_eq!(m.select_track_demo.brake, 1);
        m.run_step(Input::Right);
        finish_turn(&mut m);
        assert_eq!(m.game.track_number, 9);
        assert_eq!(m.select_track_demo.brake, 2);
        m.run_step(Input::Right);
        assert_eq!(m.select_track_demo.animation.direction, 0, "→ locked at the end");
        m.run_step(Input::Left);
        finish_turn(&mut m);
        assert_eq!(m.game.track_number, 5);
    }

    #[test]
    fn screen_32_counter_is_not_restored_and_lap_list() {
        let mut m = Menus::default();
        m.open_demo_select_track(&[2, 5, 9]);
        for _ in 0..2 {
            m.run_step(Input::Right);
            finish_turn(&mut m);
        }
        assert_eq!(m.select_track_demo.counter, 2);
        m.run_step(Input::Return);
        m.open_demo_select_track(&[2, 5, 9]);
        assert_eq!((m.game.track_number, m.select_track_demo.brake), (2, 0));
        m.run_step(Input::Right);
        finish_turn(&mut m);
        assert_eq!(m.game.track_number, 5);
        assert_eq!(m.select_track_demo.counter, 3);
        assert_eq!(m.select_track_demo.brake, 1, "out of phase: → stays free");
        m.run_step(Input::Right);
        finish_turn(&mut m);
        m.run_step(Input::Right);
        finish_turn(&mut m);
        assert_eq!(m.game.track_number, 2, "from 9 it wrapped around to 2");
        assert_eq!(m.select_track_demo.counter, 0);
    }

    #[test]
    fn screen_32_weather_only_writes_weather_in_line_1_and_brakes() {
        let mut m = Menus::default();
        m.game.weather = 2;
        m.open_demo_select_track(&[2, 5]);
        m.run_step(Input::Nothing);
        assert_eq!(m.game.weather, 2, "on line 0 the old weather stays");
        m.run_step(Input::Low);
        assert_eq!(m.game.weather, 0, "the list starts at 0");
        for _ in 0..5 {
            m.run_step(Input::Right);
        }
        assert_eq!(m.game.weather, 3, "stops at the storm");
        assert_eq!(m.game.track_number, 2, "←/→ on line 1 do not change the track");
    }

    #[test]
    fn screen_32_enter_runs_and_back_and_esc_return_to_7() {
        let mut m = Menus::default();
        m.game.player_car = 12;
        m.open_demo_select_track(&[2, 5]);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!(m.game.state, Door::Race);
        assert_eq!(m.game.grid.car_number, 1);
        assert_eq!(m.game.grid.cars[0], 12);
        assert_eq!(m.game.grid.start_order[0], 12);
        assert_eq!((m.game.fields.e44, m.game.fields.c78), (1, 0));
        assert_eq!(m.game.track_number, 2);

        let mut m = Menus::default();
        m.open_demo_select_track(&[2, 5]);
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (DEMO_CAR_SETUP, MAIN_MENU));

        let mut m = Menus::default();
        m.open_demo_select_track(&[2, 5]);
        let p = m.run_step(Input::Return);
        assert!(p.contains(&Request::Sound(ESCAPE_SOUND)));
        assert_eq!((m.screen, m.previous), (DEMO_CAR_SETUP, MAIN_MENU));
    }

    #[test]
    fn screen_32_without_demo_dat_only_has_9_and_arrow_turns_to_same() {
        let mut m = Menus::default();
        m.open_demo_select_track(&[]);
        assert_eq!(m.select_track_demo.tracks, TRACKS_WITHOUT_DEMO_DAT.to_vec());
        assert_eq!(m.game.track_number, 9);
        m.run_step(Input::Right);
        assert_eq!(m.select_track_demo.animation.direction, 1);
        finish_turn(&mut m);
        assert_eq!(m.game.track_number, 9);
        assert_eq!(brake_from_list(0, 1), 0);
    }
}
