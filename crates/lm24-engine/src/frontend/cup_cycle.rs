//! The cup cycle: screens 10 → 4 → 24 → 25/26 (Challenge / Time Attack).
//!
//! - 10 (`FUN_10034b00`/`FUN_100353f0`): GT2 · Prototype · GT1 (Amateur/Pro each) · reverse cups
//!   (if open) · *Back* (→ 41). Enter → screen 4 with `DAT_1021f201` ([`Championship::stage`]).
//! - 4 (`FUN_10035a00`): the unlocked cars of the cup; page 0 / 1 (4 toggles) / 2 (*New Car
//!   Available*, 11 s). Enter on page 1 → `+0x20e04` = car, screen 24.
//! - 24 (`FUN_10037d50`): *Race*/*Re-Race* · *Change Car* · … · *Back*.
//! - 25 (Challenge): the next race. 26 (Time Attack): carousel with the races of the cup.

use super::*;

/// Screen 24, the cup centre.
pub const CUP_CENTER: u8 = 24;
/// Screen 26, *Select Track* of the Time Attack.
pub const TIME_ATTACK_TRACK: u8 = 26;
/// Duration of the *New Car Available* page of screen 4, in ms.
pub const NEW_CAR_MS: u32 = 11_000;
/// Alpha of the text of screen 26 on entry (`DAT_10095a80 = 255.0`).
pub const INITIAL_ALPHA_26: f32 = 255.0;
/// Bottom of the fade (`0x1006f2c8 = 3.0`): there the carousel moves and the alpha goes up again.
pub const MINIMUM_ALPHA_26: f32 = 3.0;
/// Rest value after a rotation (`0x1006fb34 = 250.0`).
pub const REST_26_ALPHA: f32 = 250.0;
/// Alpha change per second (`0x1006fb38 = 512.0`).
pub const ALPHA_26_STEP: f32 = 512.0;
/// The "New Car Available" notice is lit while `DAT_101ee2a8 < 1500`.
pub const LIT_NOTICE_MS: i32 = 1500;
/// …and the accumulator goes back to 0 at 3000 (1500 ms on, 1500 ms off).
pub const NOTICE_CYCLE_MS: i32 = 3000;
/// The "New Cup Available" notice of screen 10: lit while `DAT_101ee2a8 < 1000`…
pub const LIT_CUP_NOTICE_MS: i32 = 1000;
/// …and the accumulator goes back to 0 at 2000.
pub const CUP_NOTICE_CYCLE_MS: i32 = 2000;
/// How many races fit in the record of a cup (`+0x12..+0x1B`).
pub const RACES_PER_CUP: usize = 10;
/// Races per cup in the grid table (`(cup × 5 + race) × 8`).
pub const GRID_RACES: usize = 5;

/// A race of a cup (the 24 B record of section 3 of `lmcds.dat`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CupRace {
    /// `+0x00`: the track (`+0x20c7c`).
    pub track: u8,
    /// `+0x04`: the time of day (`+0x20e50`).
    pub hour: u32,
    /// `+0x08` (`+0x20e58`).
    pub e58: u32,
    /// `+0x0c` (`+0x20e54`).
    pub e54: u32,
    /// `+0x10`: the weather (`+0x20e4c`).
    pub weather: u8,
    /// `+0x15` (`+0x20e44`).
    pub e44: u8,
}

impl CupRace {
    /// Reads the 24-byte record.
    pub fn from_record(r: &[u8; 24]) -> Self {
        let u32_in = |o: usize| u32::from_le_bytes([r[o], r[o + 1], r[o + 2], r[o + 3]]);
        Self {
            track: r[0],
            hour: u32_in(4),
            e58: u32_in(8),
            e54: u32_in(0xc),
            weather: r[0x10],
            e44: r[0x15],
        }
    }
}

/// What the cup gate (`FUN_1001f570`) needs, prepared by the menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CupData {
    /// `true` = Time Attack (session type 1), `false` = Challenge (type 2).
    pub time_attack: bool,
    /// The race (track, time, weather…).
    pub race: CupRace,
    /// The 8 car numbers of the grid (`0x10207c00[(k + cup×5)×8 + i]`, with `k` = the race in the
    /// Challenge and the races already done in the Time Attack).
    pub grid: [u32; 8],
    /// The 32 Time Attack times (`DAT_10210f60[…] × 0x1e`, `0x1001f88a..`); `None` in the
    /// Challenge.
    pub targets: Option<[i32; 32]>,
    /// The bits of the factors, in the order of [`Game::factors`] ([`CupCycle::factors`]).
    pub factors: Option<[u32; 4]>,
    /// The sky (`+0x20c44`) and the rain (`+0x20e60`) of the race ([`CupCycle::sky_and_rain`]).
    pub sky_and_rain: Option<[u32; 2]>,
}

/// The state of the cycle that is neither in the `.sav` nor in `Game`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CupCycle {
    /// The races of each cup (`lmcds.dat` section 3), filled by the host.
    pub races: Vec<Vec<CupRace>>,
    /// The grids (`lmcds.dat` section 2, `codes`), by `cup × 5 + race`.
    pub grids: Vec<[u32; 8]>,
    /// `DAT_10210f60`: the 160 integers of each group of section 2 (`big`), in sequence (90 × 160).
    pub targets_10210f60: Vec<i32>,
    /// The 4 `float` of each group of section 2, by `cup × 5 + race`, in file order
    /// (`0x1001e88f..0x1001e8c9`): `0x10210de0` (`+0x20e0c`), `0x10210a20` (`+0x20e14`),
    /// `0x10210c00` (`+0x20e18`) and the last one.
    pub factors: Vec<[f32; 4]>,
    /// `int` 0 and 2 of the same group: `0x10210720` (`+0x20c44`) and `0x1021f060` (`+0x20e60`).
    pub sky_and_rain: Vec<[u32; 2]>,
    /// The value (`false` = Amateur, `true` = Pro) of the 3 lists of screen 10.
    pub pro_level: [bool; 3],
    /// `DAT_101ee71c`: the previous cup (before choosing on screen 10). Only screen 10 writes it;
    /// the race saves and restores it (`bin\reload.dat`).
    pub previous_cup: u8,
    /// `DAT_101e2984`: the number of the car won (`0` = none); activates page 2 of screen 4.
    /// Written on the return from the race (`FUN_1001fed0`/`FUN_1001fc30`).
    pub new_car: u32,
    /// How many ms page 2 of screen 4 has lasted.
    pub new_car_ms: u32,
    /// `DAT_101ee2a8`: the accumulator (ms) of the blinking notices, shared by the screens and
    /// never reset on entry.
    pub notice_ms: i32,
    /// Item 0 of screen 24 says *Re-Race* (`DAT_101f4f48`, the stored item text). Only written by
    /// the menu build ([`Menus::build_24_text`]) and by entering 24 with the cup changed
    /// ([`Menus::enter_in_24`]).
    pub re_race: bool,
    /// `DAT_101e2cd0`: the position in the carousel of screen 26.
    pub carousel: usize,
    /// `DAT_10095a80`: alpha of the text of screen 26: 255 on entry, 250 at rest after any
    /// rotation.
    pub alpha_26: f32,
    /// `DAT_101edc70` with `DAT_101e2cc4 != 0`: the rotation in progress on screen 26 (`-1` left,
    /// `+1` right, `0` stopped).
    pub rotation_26: i8,
    /// `DAT_101edc68`: direction of the alpha during the rotation (`true` = going down to 3).
    pub going_down_alpha: bool,
    /// `DAT_101e2cc8` (double): the carousel angle: 0 on entry, never reduced.
    pub angle_26: f64,
    /// `DAT_101edc60` (double): the angle when the key was pressed (the target is this `± 2π/n`).
    pub start_26: f64,
    /// `DAT_101e2988`: the "New Cup Available" notice of screen 10 (`FUN_100351d0`); cleared by any
    /// choice on that screen.
    pub news_notice: bool,
}

impl Menus {
    /// Whether cup `k` (`0..18`) is open.
    fn open_cup(&self, k: usize) -> bool {
        self.campaign
            .open_stages
            .get(k)
            .copied()
            .unwrap_or(false)
    }

    /// The current cup as an index (`DAT_1021f201`), clamped to 0..18.
    pub fn current_cup(&self) -> usize {
        (self.campaign.stage as usize).min(STAGES - 1)
    }

    /// The title of screen 24 (`FUN_10037fb0`): *Time Attack* or *Challenge*.
    pub fn cup_title(&self) -> &'static str {
        if self.game.time_attack {
            "Time Attack"
        } else {
            "Challenge"
        }
    }

    // --- screen 10

    /// Which of the 3 reverse cups appear (`FUN_100353f0`): GT2 and Prototype if their cups are
    /// open; GT1 only if the other two are too.
    fn reverse_10(&self) -> Vec<u8> {
        let base = if self.game.time_attack { 15 } else { 12 };
        let [g, p, t] = [0, 1, 2].map(|j| self.open_cup(base + j));
        let mut v = Vec::new();
        if g {
            v.push(0);
        }
        if p {
            v.push(1);
        }
        if g && p && t {
            v.push(2);
        }
        v
    }

    /// The items of screen 10: the 3 lists, the open reverse cups and *Back*.
    pub(super) fn items_10(&self) -> Vec<Item> {
        let mut v: Vec<Item> = (0..3u8)
            .map(|k| Item {
                label: Label::Cup(k),
                action: Action::ChooseCup(k),
            })
            .collect();
        v.extend(self.reverse_10().into_iter().map(|j| Item {
            label: Label::Cup(3 + j),
            action: Action::ChooseCup(3 + j),
        }));
        v.push(item("Back", Action::Screen(ARCADE)));
        v
    }

    /// The text of an item of screen 10 (`PTR_s_GT2_Amateur_10085c84` onwards).
    pub(super) fn cup_text(&self, slot: u8) -> String {
        const CLASSES: [&str; 3] = ["GT2", "Prototype", "GT1"];
        let class = CLASSES[usize::from(slot % 3)];
        if slot >= 3 {
            return format!("Reverse {class}");
        }
        let level = if self.cup.pro_level[usize::from(slot)] {
            "Pro"
        } else {
            "Amateur"
        };
        format!("{class} {level}")
    }

    /// The cup (`DAT_1021f201`) that item `slot` of screen 10 selects: `(Challenge 0 / Time Attack
    /// 6) + k`, Pro `+3`; reverse cups 12.. (Challenge) / 15.. (Time Attack).
    ///
    /// Reproduces a defect of the original in the reverse cups of the Challenge.
    pub fn slot_cup(&self, slot: u8) -> u8 {
        if slot >= 3 {
            let base = if self.game.time_attack { 15 } else { 12 };
            if !self.game.time_attack && slot == 4 && self.reverse_10() == [1] {
                return base;
            }
            return base + (slot - 3);
        }
        let base = if self.game.time_attack { 6 } else { 0 };
        base + slot
            + if self.cup.pro_level[usize::from(slot)] {
                3
            } else {
                0
            }
    }

    /// On entry the constructor rebuilds the lists (Amateur) and the selection goes back to 0.
    pub(super) fn enter_in_10(&mut self) {
        self.cup.pro_level = [false; 3];
        self.blocks[TIME_ATTACK_CHALLENGE as usize].selected = 0;
    }

    /// The update of screen 10: ←/→ switch Amateur/Pro (no wrap; sound `0xe` only when it changes);
    /// the rest is the generic navigation (Esc chooses *Back*).
    pub(super) fn screen_10(&mut self, e: Input, p: &mut Vec<Request>) {
        match e {
            Input::Left | Input::Right => {
                let sel = self.block().selected;
                if sel < 3 {
                    let new = e == Input::Right;
                    if self.cup.pro_level[sel] != new {
                        self.cup.pro_level[sel] = new;
                        p.push(Request::Sound(VALUE_SOUND));
                    }
                }
            }
            _ => {
                self.navigate_list(e, p);
                if self.screen != TIME_ATTACK_CHALLENGE {
                    self.clear_cup_notices();
                }
            }
        }
    }

    /// Every item of screen 10, *Back* included, clears the two notices (`FUN_10034b00`).
    fn clear_cup_notices(&mut self) {
        self.cup.news_notice = false;
        self.cup.new_car = 0;
    }

    /// Enter on a cup item: `DAT_101ee71c` = the old cup, `DAT_1021f201` = the new one, screen 4.
    pub(super) fn choose_cup(&mut self, slot: u8, p: &mut Vec<Request>) {
        self.clear_cup_notices();
        self.cup.previous_cup = self.campaign.stage;
        self.campaign.stage = self.slot_cup(slot);
        p.extend(self.go_to(CAR_SETUP));
    }

    // --- screen 4

    /// On entering screen 4: the list is the unlocked cars of the cup (`0x1024de9d + cup×0x28 + i`,
    /// until a 0); shows `+0x20e04` if it is in the list, otherwise the first. With a new car
    /// (`DAT_101e2984`) it opens page 2.
    pub(super) fn enter_in_4(&mut self) {
        let k = self.current_cup();
        self.select_cars = self.campaign.unlocked_cars[k]
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| u32::from(b))
            .collect();
        self.car_position = self
            .select_cars
            .iter()
            .position(|c| *c == self.game.player_car)
            .unwrap_or(0);
        self.car_setup_line = 0;
        self.cup.new_car_ms = 0;
        if self.cup.new_car != 0 {
            self.mut_block().sub_state = 2;
        }
    }

    /// Goes from page 2 to page 0 with the new car selected (by time or Enter).
    fn close_new_car(&mut self, p: &mut Vec<Request>) {
        if let Some(i) = self
            .select_cars
            .iter()
            .position(|c| *c == self.cup.new_car)
        {
            self.car_position = i;
        }
        self.cup.new_car = 0;
        self.cup.new_car_ms = 0;
        self.mut_block().sub_state = 0;
        p.push(Request::Video(format!("{}.avi", self.shown_car())));
    }

    /// Whether the "New Car Available" notice of page 0 of screen 4 is lit (`0x10036208`): with
    /// `DAT_101e2984 != 0`, while `ee2a8 < 1500`.
    pub fn new_visible_car_notice(&self) -> bool {
        self.cup.new_car != 0 && self.cup.notice_ms < LIT_NOTICE_MS
    }

    /// The clock of the "New Car Available" notice, to be called after drawing page 0 of screen 4.
    pub fn advance_new_car_notice(&mut self, ms: u32) {
        if self.screen != CAR_SETUP || self.page() != 0 || self.cup.new_car == 0 {
            return;
        }
        if self.cup.notice_ms >= NOTICE_CYCLE_MS {
            self.cup.notice_ms = 0;
        }
        self.cup.notice_ms = self.cup.notice_ms.wrapping_add(ms as i32);
        if self.shown_car() == self.cup.new_car {
            self.cup.new_car = 0;
        }
    }

    /// Whether the "New Cup Available" notice of screen 10 (`FUN_100351d0`) is lit: only with
    /// `DAT_101e2988 != 0`, centred at (320,160), while `ee2a8 < 1000`.
    pub fn new_visible_cup_notice(&self) -> bool {
        self.screen == TIME_ATTACK_CHALLENGE
            && self.cup.news_notice
            && self.cup.notice_ms < LIT_CUP_NOTICE_MS
    }

    /// Whether the cup of the selected line of screen 10 is already done (`FUN_10034930`, byte
    /// `+0x10` of the item): `done_stages` (`0x1024deb9 + cup·0x28`).
    pub fn n10_done_cup(&self) -> bool {
        let sel = self.block().selected;
        let done = |t: usize| self.campaign.done_stages.get(t).copied().unwrap_or(false);
        let (classes, reverse) = if self.game.time_attack { (6, 15) } else { (0, 12) };
        match sel {
            0..=2 => done(classes + sel + if self.cup.pro_level[sel] { 3 } else { 0 }),
            3 => (self.reverse_10() == [1] && done(reverse + 1)) || done(reverse),
            4 => done(reverse + 1),
            5 => done(reverse + 2),
            _ => false,
        }
    }

    /// The values of the selected item of screen 10 when it is a list (`FUN_100353f0`): `(how_many,
    /// current)`. The 3 classes have 2 (Amateur, Pro), the reverse cups 1; `None` for *Back*.
    pub fn item_10_values(&self) -> Option<(usize, usize)> {
        if self.screen != TIME_ATTACK_CHALLENGE {
            return None;
        }
        let sel = self.block().selected;
        match self.items().get(sel)?.label {
            Label::Cup(k) if k < 3 => Some((2, usize::from(self.cup.pro_level[usize::from(k)]))),
            Label::Cup(_) => Some((1, 0)),
            _ => None,
        }
    }

    /// The clock of the notice of screen 10: the same accumulator `DAT_101ee2a8`, reset at 2000 ms.
    pub fn advance_new_cup_notice(&mut self, ms: u32) {
        if self.screen != TIME_ATTACK_CHALLENGE || !self.cup.news_notice {
            return;
        }
        if self.cup.notice_ms >= CUP_NOTICE_CYCLE_MS {
            self.cup.notice_ms = 0;
        }
        self.cup.notice_ms = self.cup.notice_ms.wrapping_add(ms as i32);
    }

    /// The time of page 2 of screen 4: after 11 000 ms it goes to the normal page.
    pub fn advance_new_car(&mut self, ms: u32) -> Vec<Request> {
        let mut p = Vec::new();
        if self.screen == CAR_SETUP && self.page() == 2 {
            self.cup.new_car_ms = self.cup.new_car_ms.saturating_add(ms);
            if self.cup.new_car_ms >= NEW_CAR_MS {
                self.close_new_car(&mut p);
            }
        }
        p
    }

    /// The update of screen 4 (`FUN_10035a00`, reader `FUN_1001b470` like screen 11).
    pub(super) fn screen_4(&mut self, e: Input, p: &mut Vec<Request>) {
        match (self.page(), e) {
            // Page 2: Enter → page 0; Esc → screen 24.
            (2, Input::Confirm) => self.close_new_car(p),
            (2, Input::Return) => {
                self.cup.new_car = 0;
                p.extend(self.go_to(CUP_CENTER));
            }
            (2, _) => {}
            (0, Input::Left | Input::Right) => {
                let new = if e == Input::Left {
                    self.car_position.checked_sub(1)
                } else {
                    Some(self.car_position + 1).filter(|&i| i < self.select_cars.len())
                };
                if let Some(i) = new {
                    self.car_position = i;
                    p.push(Request::Video(format!("{}.avi", self.shown_car())));
                }
            }
            (0, Input::Confirm) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 1;
            }
            // Esc on page 0 → `DAT_101e29a0` (10 from screen 10; 24 from "Change Car") and
            // `DAT_101e29a0 = 4`.
            (0, Input::Return) => {
                let a = self.previous;
                p.extend(self.go_to(a));
                self.previous = CAR_SETUP;
            }
            (0, _) => {}
            (_, Input::Left | Input::Right) => self.invert_car_adjustment(),
            (_, Input::Top) => {
                if self.car_setup_line > 0 {
                    self.car_setup_line -= 1;
                    p.push(Request::Sound(MOVE_SOUND));
                }
            }
            (_, Input::Low) => {
                if self.car_setup_line < 3 {
                    self.car_setup_line += 1;
                    p.push(Request::Sound(MOVE_SOUND));
                }
            }
            // Enter on page 1: `+0x20e04` = the car, screen 24.
            (_, Input::Confirm) => {
                self.game.player_car = self.shown_car();
                p.extend(self.go_to(CUP_CENTER));
            }
            (_, Input::Return) => {
                p.push(Request::Sound(ESCAPE_SOUND));
                self.mut_block().sub_state = 0;
            }
            (_, Input::Nothing) => {}
        }
    }

    // --- screen 24

    /// Item 0 of screen 24 says *Re-Race*: the text stored by the menu build ([`CupCycle::re_race`]).
    fn is_re_race(&self) -> bool {
        self.cup.re_race
    }

    /// The text of item 0 of screen 24 when the menus are built (constructor `0x10038220`, called
    /// by `FUN_10025d50` in `frontend_init` and on the *Options* language change): *Re-Race* in
    /// the Challenge (`DAT_1009332c != 0`), with `+0x20d44[0]` different from `+0x20e04`, coming
    /// back from a race (`+0x18 != 0`: `returning`) and the current screen not 36
    /// (`DAT_101f9930 != 0x24`); otherwise *Race*. Afterwards only entering 24 with the cup
    /// changed changes it.
    pub fn build_24_text(&mut self, returning: bool) {
        self.cup.re_race = returning
            && !self.game.time_attack
            && self.game.grid.start_order[0] != self.game.player_car
            && self.screen != PLAYER_NAME;
    }

    /// The 4 items that screen 24 draws (*Back* takes the place of the 4th).
    pub(super) fn items_24(&self) -> Vec<Item> {
        vec![
            item(
                if self.is_re_race() { "Re-Race" } else { "Race" },
                Action::CupRace,
            ),
            item("Change Car", Action::Screen(CAR_SETUP)),
            item(
                "Save Game",
                Action::OpenSaveWith {
                    mode: SaveMode::Save,
                    previous: CUP_CENTER,
                },
            ),
            item("Back", Action::Screen(TIME_ATTACK_CHALLENGE)),
        ]
    }

    /// On entry the selection goes to 0 and, with the cup changed (`DAT_101ee71c !=
    /// DAT_1021f201`), item 0 becomes *Race* (`FUN_10037fb0`, first frame). With the same cup the
    /// text that was there stays.
    pub(super) fn enter_in_24(&mut self) {
        self.blocks[CUP_CENTER as usize].selected = 0;
        if self.cup.previous_cup != self.campaign.stage {
            self.cup.re_race = false;
        }
    }

    /// *Race* on screen 24 (`FUN_10037d50` case 0). Time Attack: adds 1 to the race index
    /// (`0x1024dead`) and goes to 26. Challenge: reads the race byte (`0x1024deae + index`): `1`
    /// adds 1 to the index and goes to 25; `0` goes to 25; any other value stays.
    pub(super) fn cup_race(&mut self, p: &mut Vec<Request>) {
        let k = self.current_cup();
        // `DAT_101e2984 = 0` in both modes (`0x10037df1`); in the Challenge only when leaving
        // screen 24.
        if self.game.time_attack || self.challenge_race_per_make(k) {
            self.cup.new_car = 0;
        }
        if self.game.time_attack {
            self.campaign.cup_race[k] = self.campaign.cup_race[k].wrapping_add(1);
            p.extend(self.go_to(TIME_ATTACK_TRACK));
            return;
        }
        let i = usize::from(self.campaign.cup_race[k]);
        match self.campaign.done_races[k]
            .get(i)
            .copied()
            .unwrap_or(0)
        {
            0 => p.extend(self.go_to(CHALLENGE_TRACK)),
            1 => {
                self.campaign.cup_race[k] = self.campaign.cup_race[k].wrapping_add(1);
                p.extend(self.go_to(CHALLENGE_TRACK));
            }
            _ => {}
        }
    }

    /// The byte of the current race is 0 or 1: *Race* of the Challenge leaves screen 24.
    fn challenge_race_per_make(&self, k: usize) -> bool {
        let i = usize::from(self.campaign.cup_race[k]);
        self.campaign.done_races[k].get(i).copied().unwrap_or(0) <= 1
    }

    // --- screen 25

    /// The drawing of screen 25 on entry: the race index = the first `i` (up to 10) whose race byte
    /// is 0; stores it in `0x1024dead` and writes the weather (`+0x20e4c`) and the track
    /// (`+0x20c7c`).
    pub(super) fn enter_in_25(&mut self) {
        let k = self.current_cup();
        let i = (0..RACES_PER_CUP)
            .find(|&i| self.campaign.done_races[k][i] == 0)
            .unwrap_or(RACES_PER_CUP);
        self.campaign.cup_race[k] = i as u8;
        if let Some(c) = self.cup.races.get(k).and_then(|v| v.get(i)) {
            self.game.weather = u32::from(c.weather);
            self.game.track_number = u32::from(c.track);
        }
    }

    // --- screen 26

    /// On entering 26 (`FUN_1003e2e0`, first frame) the carousel starts at the first race
    /// (`DAT_101e2cd0 = 0`), with the angle at 0 and the alpha at 255. The selection
    /// (`DAT_101f56ec`) does **not** go back to 0: only constructor `FUN_1003e9c0` sets it, when
    /// the menus are built. The rotation (`DAT_101e2cc4`) is not reset either, but it is never half
    /// way on exit (the keys are off while it runs).
    pub(super) fn enter_in_26(&mut self) {
        self.cup.carousel = 0;
        self.cup.alpha_26 = INITIAL_ALPHA_26;
        self.cup.rotation_26 = 0;
        self.cup.going_down_alpha = false;
        self.cup.angle_26 = 0.0;
        self.cup.start_26 = 0.0;
    }

    /// The poses of the tracks in the carousel of 26 in this frame, in drawing order (race order,
    /// not sorted by depth: `0x1003e615..0x1003e6b1`).
    pub fn poses_26(&self) -> Vec<CarouselPose> {
        let n = self.cup.races.get(self.current_cup()).map_or(0, Vec::len);
        carousel_poses(n, self.cup.angle_26)
    }

    /// The alpha (0..255) of the text of screen 26: `ftol(DAT_10095a80)`.
    pub fn alpha_26(&self) -> u8 {
        self.cup.alpha_26.clamp(0.0, 255.0) as u8
    }

    /// The animation of 26 (`FUN_1003e2e0`, `0x1003e4c9..0x1003e5f4`), per frame of `dt` seconds,
    /// in the original's order:
    /// 1. the angle moves `π/2·dt` in the direction of the key, up to `± 2π/n`;
    /// 2. the alpha goes down to 3, where the index changes, and up again.
    pub fn advance_26(&mut self, dt: f32) {
        if self.screen != TIME_ATTACK_TRACK || self.cup.rotation_26 == 0 {
            return;
        }
        let n = self
            .cup
            .races
            .get(self.current_cup())
            .map_or(0, Vec::len);
        // `DAT_101edc70`: the ← key (request 2) gives +1, → (request 3) gives −1.
        let sense = -f64::from(self.cup.rotation_26);
        self.cup.angle_26 += ANGLE_26_SPEED * f64::from(dt) * sense;
        let d = ALPHA_26_STEP * dt;
        if self.cup.going_down_alpha {
            self.cup.alpha_26 -= d;
        } else {
            self.cup.alpha_26 += d;
        }
        let target = sense * carousel_step(n) + self.cup.start_26;
        if (sense > 0.0 && target <= self.cup.angle_26)
            || (sense < 0.0 && self.cup.angle_26 <= target)
        {
            self.cup.angle_26 = target;
        }
        if self.cup.alpha_26 < MINIMUM_ALPHA_26 {
            self.cup.alpha_26 = MINIMUM_ALPHA_26;
            self.cup.going_down_alpha = false;
            if n > 0 {
                let c = self.cup.carousel.min(n - 1);
                self.cup.carousel = if self.cup.rotation_26 > 0 {
                    (c + 1) % n
                } else {
                    (c + n - 1) % n
                };
            }
        } else if self.cup.alpha_26 > REST_26_ALPHA {
            self.cup.alpha_26 = REST_26_ALPHA;
            if self.cup.angle_26 == target {
                self.cup.rotation_26 = 0;
            }
        }
    }

    /// The text of 26 at (320, 150) (`0x1003e6b7..0x1003e7bf`): "Completed and Won" (flag
    /// `0x1024deba` ≠ 0, `Championship::cup_victory`), "Completed, Position %d" (byte `0x1024deae`
    /// ≠ 0), or nothing.
    pub fn carousel_text(&self) -> String {
        let k = self.current_cup();
        let i = self.cup.carousel;
        let races = self.cup.races.get(k);
        let track = races.and_then(|v| v.get(i)).map(|c| c.track);
        let j = races
            .and_then(|v| v.iter().position(|c| Some(c.track) == track))
            .unwrap_or(i);
        if self.campaign.cup_victory[k]
            .get(j)
            .copied()
            .unwrap_or(false)
        {
            return "Completed and Won".to_string();
        }
        match self.campaign.done_races[k].get(j).copied().unwrap_or(0) {
            0 => track
                .map(|p| track_name(u32::from(p)).to_string())
                .unwrap_or_default(),
            n => format!("Completed, Position {n}"),
        }
    }

    /// The update of 26: ←/→ on *Select* turn the carousel; the rest is the generic navigation (Esc
    /// chooses *Back*). The drawing and the requests have no sound; the `0xe` of the arrows comes
    /// from the generic handler `FUN_1001aa00`: both items of the constructor `FUN_1003e9c0` are of
    /// **type 1**, and in a type 1 the arrows play `0xe` when the text has `+0x40`, `+0x44` or
    /// `+0x48` ≠ 0 (outside screens 21/33/38). *Select* has `+0x44 = +0x48 = 1` and plays; *Back* has
    /// all three at 0 and does not.
    pub(super) fn screen_26(&mut self, e: Input, p: &mut Vec<Request>) {
        // The generic input (`FUN_1001aa00`) is off during the rotation (`e2cc4 != 0`).
        if self.cup.rotation_26 != 0 {
            return;
        }
        match e {
            Input::Left | Input::Right => {
                let n = self
                    .cup
                    .races
                    .get(self.current_cup())
                    .map_or(0, Vec::len);
                if self.block().selected == 0 {
                    // The arrows on item 0 play `0xe`; on item 1 they do not. `+0x20a04 ≠ 0` (sound
                    // on) is applied by whoever runs the request.
                    p.push(Request::Sound(VALUE_SOUND));
                    if n > 0 {
                        // `FUN_1003e0b0`, requests 2/3: starts the rotation; the index only changes
                        // halfway (`alpha < 3`), in [`Menus::advance_26`].
                        self.cup.rotation_26 = if e == Input::Right { 1 } else { -1 };
                        self.cup.going_down_alpha = true;
                        self.cup.start_26 = self.cup.angle_26;
                    }
                }
            }
            _ => self.navigate_list(e, p),
        }
    }

    // --- the gate

    /// *Race* of 25 / *Select* of 26 → the gate `FUN_1001f570`.
    pub(super) fn open_cup_race(&mut self, p: &mut Vec<Request>) {
        let k = self.current_cup();
        let races = self.cup.races.get(k).cloned().unwrap_or_default();
        let mut index = usize::from(self.campaign.cup_race[k]);
        if self.game.time_attack {
            // 26: Enter → `+0x20c7c` = the chosen track; the gate looks for the race with that
            // track.
            if self.screen == TIME_ATTACK_TRACK {
                if let Some(c) = races.get(self.cup.carousel) {
                    self.game.track_number = u32::from(c.track);
                }
            }
            if let Some(i) = races
                .iter()
                .position(|c| u32::from(c.track) == self.game.track_number)
            {
                index = i;
                self.campaign.cup_race[k] = i as u8;
            }
        }
        let race = races.get(index).copied().unwrap_or_default();
        // `FUN_1001f520(cup)`: the races already done in the cup (bytes `≠ 0` from `+0x12..` up to
        // the number of races `DAT_10208740[cup×0x104]`).
        let n = races.len().min(RACES_PER_CUP);
        let done = self.campaign.done_races[k][..n]
            .iter()
            .filter(|&&b| b != 0)
            .count();
        // The grid (`0x1001f5dd..`): in the Time Attack the offset is the number of races done, in
        // the Challenge the race (`DAT_1024dead`).
        let g = k * GRID_RACES + if self.game.time_attack { done } else { index };
        let grid = self.cup.grids.get(g).copied().unwrap_or_default();
        let targets = self.game.time_attack.then(|| {
            let base = ((done + (index + k * GRID_RACES) * 5) * 0x20) as usize;
            let mut a = [0i32; 32];
            for (i, v) in a.iter_mut().enumerate() {
                *v = self
                    .cup
                    .targets_10210f60
                    .get(base + i)
                    .copied()
                    .unwrap_or(0)
                    .wrapping_mul(0x1e);
            }
            a
        });
        let data = CupData {
            time_attack: self.game.time_attack,
            race,
            grid,
            targets,
            // The index is always that of the race (`0x1001f963..0x1001fa34`), also in the Time
            // Attack.
            factors: self
                .cup
                .factors
                .get(k * GRID_RACES + index)
                .map(|&[e0c, e14, e18, e10]| [e0c, e18, e14, e10].map(f32::to_bits)),
            sky_and_rain: self.cup.sky_and_rain.get(k * GRID_RACES + index).copied(),
        };
        self.open_door(RaceOrigin::Cup(data), p);
    }

    /// The race shown by screens 25/26: the next of the cup on 25, the carousel one on 26. `None`
    /// outside them or without `lmcds.dat`.
    pub fn shown_race(&self) -> Option<CupRace> {
        let k = self.current_cup();
        let i = match self.screen {
            CHALLENGE_TRACK => usize::from(self.campaign.cup_race[k]),
            TIME_ATTACK_TRACK => self.cup.carousel,
            _ => return None,
        };
        self.cup.races.get(k)?.get(i).copied()
    }

    /// The player's place taken from the order `+0x20d44` on the return (the same memory as
    /// `DAT_006eacf8`): `[0] == +0x20e04` → 1; otherwise the place in the list, only in the Time
    /// Attack.
    pub fn place_by_order(&self) -> u8 {
        let order = &self.game.grid.start_order;
        let player = self.game.player_car;
        if order[0] == player {
            return 1;
        }
        if self.game.session_kind != 1 || order[0] == u32::MAX {
            return 0;
        }
        order[..8]
            .iter()
            .position(|&c| c == player)
            .map_or(0, |i| i as u8 + 1)
    }

    /// The return from a cup race (`FUN_100196a0` → `FUN_1001fed0`/`FUN_1001fc30`): `position` is
    /// the player's place (1 = won). Computes the car won (see [`Menus::cup_gain_car`]), stores the
    /// result, completes the cup and opens new ones.
    pub fn after_cup_race(&mut self, position: u8) -> Vec<Request> {
        if !matches!(self.game.session_kind, 1 | 2) {
            return Vec::new();
        }
        let k = self.current_cup();
        let i = usize::from(self.campaign.cup_race[k]);
        // Step 1 (before writing deae/deba): looks for the car won.
        let gain_car = if position == 1 {
            self.cup_gain_car(k, i)
        } else {
            0
        };
        // FUN_1001fed0/fc30: winner → 1; Time Attack without winning → the place (2..8, only if the
        // player is in the arrival order); Challenge without winning → writes nothing.
        let value = match (position, self.game.session_kind) {
            (1, _) => Some(1),
            (2..=8, 1) => Some(position),
            _ => None,
        };
        if let (Some(v), Some(b)) = (value, self.campaign.done_races[k].get_mut(i)) {
            *b = v;
        }
        if position == 1 {
            if let Some(f) = self.campaign.cup_victory[k].get_mut(i) {
                *f = true;
            }
        }
        // `DAT_101e2984` stays even when the cup ends (goes to 29): screen 4 shows it later.
        if gain_car != 0 {
            self.cup.new_car = gain_car;
        }
        let total = self
            .cup
            .races
            .get(k)
            .map_or(RACES_PER_CUP, Vec::len)
            .min(RACES_PER_CUP);
        let all = self.campaign.done_races[k][..total]
            .iter()
            .all(|&b| b != 0);
        self.game.state = Door::Menus;
        if all {
            // Cup complete (FUN_1001fed0): `deb9[cup] = 1` and `dead[cup] = 0`.
            self.campaign.done_stages[k] = true;
            self.campaign.cup_race[k] = 0;
            self.unlocks_per_progress();
            // With the 18 cups complete, sets `DAT_1024e1c8`.
            if self.campaign.done_stages.iter().all(|&b| b) {
                self.campaign.extra_offers[1] = true;
            }
            return self.go_to(CHALLENGE_TROPHY);
        }
        if gain_car != 0 {
            return self.go_to(CAR_SETUP);
        }
        self.go_to(CUP_CENTER)
    }

    /// The unlocks by progress (`FUN_1001fed0`). Addresses → fields: `0x1024de9c + t×0x28` is the
    /// record of cup `t`; `+0x1d` = `done_stages[t]` (`deb9`), `+0x00` = `open_stages[t]`.
    fn unlocks_per_progress(&mut self) {
        if self.game.session_kind == 2 {
            return self.challenge_unlocks();
        }
        let f = self.campaign.done_stages;
        let a = self.campaign.open_stages;
        // 6∧7∧8 open cup 15 (`e0f4`), 9∧10∧11 cup 16 (`e11c`): the 5 track flags and the notice.
        for (done, open) in [([6, 7, 8], 15), ([9, 10, 11], 16)] {
            if done.iter().all(|&t: &usize| f[t]) && !a[open] {
                self.campaign.open_stages[open] = true;
                self.open_tracks(&CUP_TRACKS);
                self.cup.news_notice = true;
            }
        }
        // 15∧16 → `e144` (`open_stages[17]`) and the notice.
        if f[15] && f[16] && !a[17] {
            self.campaign.open_stages[17] = true;
            self.cup.news_notice = true;
        }
    }

    /// The unlocks of the Challenge (`FUN_1001fc30`): 0∧1∧2 done with `e07c == 0` open cup 12;
    /// 3∧4∧5 with `e0a4 == 0` open cup 13; both set the 5 track flags and the notice
    /// `DAT_101e2988`; 12∧13 open cup 14.
    fn challenge_unlocks(&mut self) {
        let f = self.campaign.done_stages;
        for (done, open, flags) in [([0, 1, 2], 12, true), ([3, 4, 5], 13, true)] {
            if done.iter().all(|&t| f[t]) && !self.campaign.open_stages[open] {
                self.campaign.open_stages[open] = true;
                if flags {
                    self.open_tracks(&CUP_TRACKS);
                }
                self.cup.news_notice = true;
            }
        }
        if f[12] && f[13] && !self.campaign.open_stages[14] {
            self.campaign.open_stages[14] = true;
            self.cup.news_notice = true;
        }
    }

    /// Leaving screen 29 (`FUN_100375f0`): clears, for each race `j` of the current cup, the bytes
    /// `+0x12 + j` (`done_races`) and `+0x1e + j` (`cup_victory`).
    pub(crate) fn clear_cup_done_races(&mut self) {
        let k = self.current_cup();
        let n = self
            .cup
            .races
            .get(k)
            .map_or(RACES_PER_CUP, Vec::len)
            .min(RACES_PER_CUP);
        self.campaign.done_races[k][..n].fill(0);
        self.campaign.cup_victory[k][..n].fill(false);
    }

    /// The search for the car won (`FUN_1001fed0`/`FUN_1001fc30`): only if `deba[cup][race] == 0`
    /// (first victory in this race) looks for the first `j` with `de9d[cup][j] == 0` and takes the
    /// next car of the cup list.
    fn cup_gain_car(&mut self, k: usize, race: usize) -> u32 {
        if self.campaign.cup_victory[k].get(race).copied() != Some(false) {
            return 0;
        }
        let table = self.cup_cars.get(k).map_or(&[][..], Vec::as_slice);
        for j in 0..CARS_PER_STAGE.min(table.len()) {
            let car = table[j];
            if self.campaign.unlocked_cars[k][j] == 0 && car != 0 {
                self.campaign.unlocked_cars[k][j] = car as u8;
                return car;
            }
        }
        0
    }
}

/// The weather icon of screens 25/26 (`FUN_100385e0`): like that of 18, but a clear sky gives the
/// sun if the race time (`+0x20e50`) is between 21 600 and 75 600 s (exclusive), except on two
/// tracks.
pub fn cup_weather_icon(weather: u32, track: u32, hour: u32) -> &'static str {
    match weather {
        0 if hour > 21_600 && hour < 75_600 && track != 6 && track != 16 => WEATHER_ICONS[0],
        0 => NIGHT_ICON,
        c => WEATHER_ICONS[(c as usize).min(3)],
    }
}

impl Game {
    /// The cup gate (`FUN_1001f570`).
    pub(super) fn open_cup_race(&mut self, d: CupData) {
        // 2. The grid: 8 cars; the player's swaps with the last one or takes the last place.
        let mut g = d.grid;
        match g.iter().position(|&c| c == self.player_car) {
            Some(i) => g.swap(i, 7),
            None => g[7] = self.player_car,
        }
        self.grid.car_number = 8;
        // Copied in reverse to `+0x20d44` (`0x1001f6a0..0x1001f6c0`), then `d[1..8)` is sorted by
        // the key `DAT_1006ef7c`, highest first (`0x1001f6c2..0x1001f70e`).
        let mut order = [0u32; super::GRID_PLACES];
        for (i, c) in g.iter().rev().enumerate() {
            order[i] = *c;
        }
        crate::attract_24h::sort_by_key_with_player_head(
            &mut order[..8],
            self.player_car,
        );
        self.grid.start_order = order;
        // `+0x20c84..` sorted by number.
        g.sort_unstable();
        self.grid.cars = [0; super::GRID_PLACES];
        self.grid.cars[..8].copy_from_slice(&g);
        // 4. The cup race.
        let c = d.race;
        self.track_number = u32::from(c.track);
        self.day_hour = c.hour;
        self.weather = u32::from(c.weather);
        self.qualifying_laps = 0; // `+0x20e48 = 0`
        if let Some(f) = d.factors {
            self.factors = f.map(f32::from_bits);
        }
        self.fields = DoorFields {
            e44: u32::from(c.e44),
            e58: c.e58,
            e54: c.e54,
            c78: 0,
            c44: self.fields.c44,
        };
        // The sky and the rain of the race (`0x1001f8f7`, `0x1001f9f8`): `FUN_10024cf0` draws
        // nothing in types 1/2.
        if let Some([c44, e60]) = d.sky_and_rain {
            self.fields.c44 = c44;
            self.frontend_exit_sky = Some(c44);
            self.rain_20e60 = e60;
        }
        // 6. Clears `+0x20c74` (pits off) and `+0x20e5c`; resets the tuning.
        self.players = 0;
        self.mode_le_mans = 0;
        self.one_player = OnePlayer {
            e78: 1,
            e6c: 1,
            e68: 0.5,
        };
        // 7. The session type: 1 = Time Attack, 2 = Challenge. `+0x1c = 3` (the gate) comes at the
        //   end of `open_race`.
        self.session_kind = if d.time_attack { 1 } else { 2 };
        // 3. The Time Attack times (`+0x20a0c..+0x20a88`).
        if let Some(a) = d.targets {
            self.targets_20a0c = a;
        }
    }
}

/// The step between tracks in the carousel of 26 (`DAT_101edcb8 = 6.2831855f / n`, kept as
/// `double`, `0x1003e46a`).
pub fn carousel_step(n: usize) -> f64 {
    f64::from(std::f32::consts::TAU) / n as f64
}

/// Speed of the carousel angle, in rad/s (`0x1006e06c = 3.1415927f` divided by `2·fps`, per frame).
pub const ANGLE_26_SPEED: f64 = std::f32::consts::PI as f64 / 2.0;

/// Radius of the carousel arc (`0x1006fb28 = 200.0`).
pub const CAROUSEL_RADIUS: f64 = 200.0;
/// Centre x of the arc (`0x1006e0d0 = 320.0`).
pub const CAROUSEL_CENTER_X: f64 = 320.0;
/// The fixed y of each track (`0xb4`, `0x1003e61a`).
pub const CAROUSEL_Y: i32 = 180;

/// The pose of a track in the carousel of 26: position `(x, y)` and drawing scales `(sx, sy)`
/// (`FUN_1000fae0`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CarouselPose {
    pub x: i32,
    pub y: i32,
    pub sx: f32,
    pub sy: f32,
}

/// The carousel arc (`0x1003e61a`–`0x1003e687`): for track `i` of `n`, `a = i·2π/n + angle` (minus
/// `2π` if `≥ 2π`), `x = ftol(sin a·200 + 320)`, `y = 180`, with the scales from `1 + cos a`.
pub fn pose_in_carousel(i: usize, n: usize, angle: f64) -> Option<CarouselPose> {
    if n == 0 {
        return None;
    }
    let mut a = i as f64 * carousel_step(n) + angle;
    // `0x1006e040`: `2π` as `float` (6.2831854820251465), subtracted only once.
    let lap = f64::from(std::f32::consts::TAU);
    if a >= lap {
        a -= lap;
    }
    let (s, c) = a.sin_cos();
    Some(CarouselPose {
        x: (s * CAROUSEL_RADIUS + CAROUSEL_CENTER_X) as i32,
        y: CAROUSEL_Y,
        sx: ((1.0 + c) * c * 0.5) as f32,
        sy: ((1.0 + c) * 0.5) as f32,
    })
}

/// The poses of the `n` tracks at angle `angle`.
pub fn carousel_poses(n: usize, angle: f64) -> Vec<CarouselPose> {
    (0..n)
        .filter_map(|i| pose_in_carousel(i, n, angle))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carousel_arc_puts_track_of_front_in_center_and_whole() {
        let p = pose_in_carousel(0, 4, 0.0).unwrap();
        assert_eq!((p.x, p.y), (320, 180));
        assert!((p.sx - 1.0).abs() < 1e-6 && (p.sy - 1.0).abs() < 1e-6);
        let p = pose_in_carousel(1, 4, 0.0).unwrap();
        assert!((519..=520).contains(&p.x));
        assert!((p.sy - 0.5).abs() < 1e-5 && p.sx.abs() < 1e-5);
        let p = pose_in_carousel(2, 4, 0.0).unwrap();
        assert!(p.sy.abs() < 1e-5 && (319..=320).contains(&p.x));
        // i=3: a = 3π/2 → x = 120.
        assert!((119..=120).contains(&pose_in_carousel(3, 4, 0.0).unwrap().x));
    }

    #[test]
    fn angle_dá_lap_and_n_zero_does_not_draw() {
        let p = pose_in_carousel(3, 4, std::f64::consts::FRAC_PI_2).unwrap();
        assert!((319..=320).contains(&p.x) && (p.sy - 1.0).abs() < 1e-4);
        assert_eq!(pose_in_carousel(0, 0, 0.0), None);
        assert!(carousel_poses(0, 1.0).is_empty());
        assert_eq!(carousel_poses(5, 0.3).len(), 5);
        let p = pose_in_carousel(1, 3, 0.0).unwrap(); // a = 120°, cos = -0.5
        assert!(p.sx < 0.0 && (p.sy - 0.25).abs() < 1e-5);
        assert_eq!(p.x, (120f64.to_radians().sin() * 200.0 + 320.0) as i32);
    }

    fn menus() -> Menus {
        let mut m = Menus::default();
        for k in 0..12 {
            m.campaign.open_stages[k] = true;
        }
        m.campaign.unlocked_cars[6][..3].copy_from_slice(&[12, 18, 45]);
        m.campaign.unlocked_cars[0][..2].copy_from_slice(&[49, 50]);
        let race = |track, weather| CupRace {
            track,
            hour: 0xc4e0,
            e58: 2,
            e54: 0,
            weather,
            e44: 3,
        };
        m.cup.races = (0..STAGES)
            .map(|_| vec![race(2, 0), race(5, 1), race(9, 2)])
            .collect();
        m.cup.grids = (0..STAGES * GRID_RACES)
            .map(|i| [10 + i as u32, 20, 30, 40, 50, 60, 70, 80])
            .collect();
        m.cup.factors =
            (0..STAGES * GRID_RACES).map(|i| [i as f32, 0.2, 0.3, 0.4]).collect();
        m.cup.sky_and_rain = (0..STAGES * GRID_RACES).map(|i| [100 + i as u32, 1]).collect();
        m
    }

    #[test]
    fn time_attack_door_writes_targets_and_done_race_grid() {
        let mut m = menus();
        m.game.time_attack = true;
        m.campaign.stage = 6;
        m.campaign.cup_race[6] = 2;
        m.campaign.done_races[6] = [0, 3, 0, 0, 0, 0, 0, 0, 0, 0];
        m.game.track_number = 9;
        m.cup.targets_10210f60 = (0..90 * 160).collect();
        let mut p = Vec::new();
        m.open_cup_race(&mut p);
        assert_eq!(m.game.targets_20a0c[0], 5152 * 30);
        assert_eq!(m.game.targets_20a0c[31], (5152 + 31) * 30);
        assert_eq!(m.game.session_kind, 1);
        assert!(m.game.grid.cars[..8].contains(&41));
        let before = m.game.targets_20a0c;
        m.game.time_attack = false;
        m.open_cup_race(&mut p);
        assert_eq!(m.game.targets_20a0c, before);
        assert!(m.game.grid.cars[..8].contains(&42));
    }

    fn labels(m: &Menus) -> Vec<String> {
        m.items().iter().map(|i| m.item_text(i)).collect()
    }

    #[test]
    fn the_10_list_three_reverse_open_classes_and_back() {
        let mut m = menus();
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_CHALLENGE);
        assert_eq!(
            labels(&m),
            ["GT2 Amateur", "Prototype Amateur", "GT1 Amateur", "Back"]
        );
        m.campaign.open_stages[17] = true;
        assert_eq!(m.items().len(), 4, "only GT1 open: nothing");
        m.campaign.open_stages[15] = true;
        m.campaign.open_stages[16] = true;
        assert_eq!(
            labels(&m),
            [
                "GT2 Amateur",
                "Prototype Amateur",
                "GT1 Amateur",
                "Reverse GT2",
                "Reverse Prototype",
                "Reverse GT1",
                "Back"
            ]
        );
        m.game.time_attack = false;
        assert_eq!(m.items().len(), 4);
        m.campaign.open_stages[13] = true;
        assert_eq!(labels(&m)[3], "Reverse Prototype");
    }

    #[test]
    fn the_10_amateur_pro_brakes_and_cup_follows_formula() {
        for (time_attack, base) in [(false, 0u8), (true, 6)] {
            let mut m = menus();
            m.game.time_attack = time_attack;
            m.go_to(TIME_ATTACK_CHALLENGE);
            assert!(m.run_step(Input::Left).is_empty());
            assert_eq!(m.run_step(Input::Right), vec![Request::Sound(VALUE_SOUND)]);
            assert!(m.run_step(Input::Right).is_empty());
            assert_eq!(m.item_text(&m.items()[0]), "GT2 Pro");
            m.run_step(Input::Low);
            m.run_step(Input::Low);
            m.run_step(Input::Right); // GT1 Pro
            let before = m.campaign.stage;
            m.run_step(Input::Confirm);
            assert_eq!((m.screen, m.previous), (CAR_SETUP, TIME_ATTACK_CHALLENGE));
            assert_eq!(m.campaign.stage, base + 2 + 3, "GT1 Pro");
            assert_eq!(m.cup.previous_cup, before, "DAT_101ee71c");
        }
        let mut m = menus();
        m.game.time_attack = true;
        assert_eq!(m.slot_cup(1), 7);
        m.game.time_attack = false;
        m.cup.pro_level[0] = true;
        assert_eq!(m.slot_cup(0), 3);
        assert_eq!((m.slot_cup(3), m.slot_cup(5)), (12, 14));
        m.game.time_attack = true;
        assert_eq!((m.slot_cup(3), m.slot_cup(5)), (15, 17));
    }

    #[test]
    fn the_10_plays_line_3_default_with_only_reverse_prototype() {
        let mut m = menus();
        m.campaign.open_stages[13] = true;
        m.campaign.open_stages[16] = true;
        m.game.time_attack = false;
        assert_eq!(m.slot_cup(4), 12, "Challenge: defect of the original");
        m.game.time_attack = true;
        assert_eq!(m.slot_cup(4), 16, "Time Attack: works");
        m.campaign.open_stages[12] = true;
        m.game.time_attack = false;
        assert_eq!((m.slot_cup(3), m.slot_cup(4)), (12, 13));
        m.campaign.open_stages[14] = true;
        assert_eq!((m.slot_cup(4), m.slot_cup(5)), (13, 14));
    }

    #[test]
    fn the_10_back_and_esc_return_to_41() {
        let mut m = menus();
        m.go_to(ARCADE);
        m.run_step(Input::Confirm);
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, ARCADE);
        m.run_step(Input::Confirm);
        m.run_step(Input::Return);
        assert_eq!(m.screen, ARCADE, "Esc chooses Back");
    }

    #[test]
    fn the_4_shows_cup_cars_brakes_and_follows_pages() {
        let mut m = menus();
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_CHALLENGE);
        m.run_step(Input::Confirm);
        assert_eq!(m.select_cars, vec![12, 18, 45]);
        assert_eq!((m.shown_car(), m.page()), (12, 0));
        m.game.player_car = 45;
        m.go_to(CAR_SETUP);
        assert_eq!(m.shown_car(), 45);
        m.car_position = 0;
        assert!(m.run_step(Input::Left).is_empty(), "← stops at the first");
        let p = m.run_step(Input::Right);
        assert_eq!(p, vec![Request::Video("18.avi".into())]);
        m.run_step(Input::Right);
        assert!(m.run_step(Input::Right).is_empty(), "→ stops at the last");
        assert_eq!(m.shown_car(), 45);
        m.car_position = 1;
        m.game.player_car = 12;
        assert_eq!(m.run_step(Input::Confirm), vec![Request::Sound(ESCAPE_SOUND)]);
        assert_eq!((m.page(), m.game.player_car), (1, 12));
        for _ in 0..5 {
            m.run_step(Input::Low);
        }
        assert_eq!(m.car_setup_line, 3);
        m.run_step(Input::Left);
        assert_eq!(m.game.adjustments.speedometer, Speedometer::Mph);
        assert_eq!(m.run_step(Input::Return), vec![Request::Sound(ESCAPE_SOUND)]);
        assert_eq!(m.page(), 0);
        m.run_step(Input::Confirm);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.game.player_car), (CUP_CENTER, 18));
    }

    #[test]
    fn the_4_esc_in_page_0_lap_to_10_with_previous_4() {
        let mut m = menus();
        m.go_to(TIME_ATTACK_CHALLENGE);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CAR_SETUP);
        m.run_step(Input::Return);
        assert_eq!((m.screen, m.previous), (TIME_ATTACK_CHALLENGE, CAR_SETUP));
    }

    #[test]
    fn the_4_with_new_car_opens_page_2_that_passes_to_11_s() {
        let mut m = menus();
        m.game.time_attack = true;
        m.cup.new_car = 45;
        m.campaign.stage = 6;
        m.go_to(CAR_SETUP);
        assert_eq!(m.page(), 2);
        assert!(m.advance_new_car(10_999).is_empty());
        assert_eq!(m.page(), 2);
        let p = m.advance_new_car(1);
        assert_eq!(p, vec![Request::Video("45.avi".into())]);
        assert_eq!(
            (m.page(), m.shown_car(), m.cup.new_car),
            (0, 45, 0)
        );
        m.cup.new_car = 18;
        m.go_to(CAR_SETUP);
        m.run_step(Input::Confirm);
        assert_eq!((m.page(), m.shown_car()), (0, 18));
        m.cup.new_car = 18;
        m.go_to(CAR_SETUP);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CUP_CENTER);
    }

    #[test]
    fn the_10_clears_notices_to_exit_and_new_car_24() {
        let with_notices = || {
            let mut m = menus();
            m.go_to(TIME_ATTACK_CHALLENGE);
            m.cup.news_notice = true;
            m.cup.new_car = 45;
            m
        };
        let mut m = with_notices();
        m.run_step(Input::Low);
        assert!(m.cup.news_notice, "moving in the list does not clear it");
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.page()), (CAR_SETUP, 0), "without the new car page");
        assert!(!m.cup.news_notice && m.cup.new_car == 0);
        let mut m = with_notices();
        m.run_step(Input::Return);
        assert_eq!(m.screen, ARCADE);
        assert!(!m.cup.news_notice && m.cup.new_car == 0);
        let mut m = menus();
        m.cup.new_car = 18;
        m.go_to(CAR_SETUP);
        m.run_step(Input::Return);
        assert_eq!((m.screen, m.cup.new_car), (CUP_CENTER, 0));
        m.cup.new_car = 18;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.cup.new_car), (CHALLENGE_TRACK, 0));
    }

    #[test]
    fn the_24_has_race_change_car_save_game_and_back() {
        let mut m = menus();
        m.campaign.stage = 0;
        m.go_to(CUP_CENTER);
        assert_eq!(labels(&m), ["Race", "Change Car", "Save Game", "Back"]);
        assert_eq!(m.cup_title(), "Challenge");
        m.game.time_attack = true;
        assert_eq!(m.cup_title(), "Time Attack");
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (CAR_SETUP, CUP_CENTER));
        m.run_step(Input::Return);
        assert_eq!(m.screen, CUP_CENTER);
        m.blocks[CUP_CENTER as usize].selected = 2;
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.previous), (SAVE_GAME_LIST, CUP_CENTER));
        assert_eq!(m.save_mode, Some(SaveMode::Save));
        // Back (e o Esc) → 10.
        m.go_to(CUP_CENTER);
        m.run_step(Input::Return);
        assert_eq!(m.screen, TIME_ATTACK_CHALLENGE);
    }

    #[test]
    fn the_24_re_race_is_chosen_on_menu_build_and_only_a_changed_cup_clears_it() {
        let mut m = menus();
        m.campaign.stage = 2;
        m.cup.previous_cup = 2;
        m.game.player_car = 45;
        m.game.grid.start_order[0] = 12;
        m.go_to(CUP_CENTER);
        assert_eq!(labels(&m)[0], "Race", "startup (`+0x18 == 0`) builds Race");
        m.build_24_text(true);
        assert_eq!(labels(&m)[0], "Re-Race", "returning, Challenge, 1st != player");
        // The built text stays: changing the car or the order afterwards does not change it (the
        // original only chooses it in constructor `0x10038220`).
        m.game.grid.start_order[0] = 45;
        m.go_to(CUP_CENTER);
        assert_eq!(labels(&m)[0], "Re-Race");
        m.build_24_text(true);
        assert_eq!(labels(&m)[0], "Race", "won");
        m.game.grid.start_order[0] = 12;
        m.game.time_attack = true;
        m.build_24_text(true);
        assert_eq!(labels(&m)[0], "Race", "Time Attack");
        m.game.time_attack = false;
        m.build_24_text(false);
        assert_eq!(labels(&m)[0], "Race", "not returning");
        m.build_24_text(true);
        m.screen = PLAYER_NAME;
        m.build_24_text(true);
        assert!(!m.cup.re_race, "built with screen 36 active");
        // Entering with the cup changed gives Race; with the same cup the text stays.
        m.screen = CUP_CENTER;
        m.build_24_text(true);
        m.cup.previous_cup = 3;
        m.go_to(CUP_CENTER);
        assert_eq!(labels(&m)[0], "Race", "the cup changed");
        m.cup.previous_cup = 2;
        m.go_to(CUP_CENTER);
        assert_eq!(labels(&m)[0], "Race", "back to the same cup: stays Race until the next build");
    }

    #[test]
    fn race_24_goes_to_26_in_time_attack_and_to_25_in_challenge() {
        let mut m = menus();
        m.campaign.stage = 6;
        m.game.time_attack = true;
        m.go_to(CUP_CENTER);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, TIME_ATTACK_TRACK);
        assert_eq!(m.campaign.cup_race[6], 1, "adds 1 to the index");
        let mut m = menus();
        m.campaign.stage = 0;
        m.go_to(CUP_CENTER);
        m.campaign.done_races[0] = [1, 3, 0, 0, 0, 0, 0, 0, 0, 0];
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CHALLENGE_TRACK);
        assert_eq!(
            m.campaign.cup_race[0], 2,
            "screen 25 rewrites the index"
        );
        let mut m = menus();
        m.campaign.stage = 0;
        m.go_to(CUP_CENTER);
        m.campaign.done_races[0] = [3, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.campaign.cup_race[0]), (CUP_CENTER, 0));
        let mut m = menus();
        m.campaign.stage = 0;
        m.go_to(CUP_CENTER);
        m.campaign.done_races[0] = [0; 10];
        m.run_step(Input::Confirm);
        assert_eq!(
            (m.screen, m.campaign.cup_race[0]),
            (CHALLENGE_TRACK, 0)
        );
        let mut m = menus();
        m.campaign.stage = 6;
        m.game.time_attack = true;
        m.go_to(CUP_CENTER);
        m.campaign.done_races[6] = [5; 10];
        m.campaign.cup_race[6] = 3;
        m.run_step(Input::Confirm);
        assert_eq!(
            (m.screen, m.campaign.cup_race[6]),
            (TIME_ATTACK_TRACK, 4)
        );
    }

    #[test]
    fn place_exits_from_order_how_in_fun_1001fed0_and_in_fun_1001fc30() {
        let mut m = menus();
        m.game.player_car = 45;
        m.game.grid.start_order[..8].copy_from_slice(&[12, 3, 45, 7, 0, 0, 0, 0]);
        m.game.session_kind = 1;
        assert_eq!(m.place_by_order(), 3, "Time Attack: the index + 1");
        m.game.session_kind = 2;
        assert_eq!(m.place_by_order(), 0, "Challenge: only the victory counts");
        m.game.grid.start_order[0] = 45;
        assert_eq!(m.place_by_order(), 1);
        m.game.session_kind = 1;
        m.game.grid.start_order[0] = u32::MAX;
        assert_eq!(m.place_by_order(), 0, "a retirement (−1) is not stored");
    }

    #[test]
    fn the_25_finds_next_race_and_race_opens_challenge_door() {
        let mut m = menus();
        m.campaign.stage = 1;
        m.game.player_car = 45;
        m.campaign.done_races[1] = [1, 2, 0, 0, 0, 0, 0, 0, 0, 0];
        m.go_to(CHALLENGE_TRACK);
        assert_eq!(m.campaign.cup_race[1], 2);
        assert_eq!((m.game.track_number, m.game.weather), (9, 2));
        assert_eq!(labels(&m), ["Race", "Back"]);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        let j = &m.game;
        assert_eq!(j.state, Door::Race);
        assert_eq!(j.session_kind, 2, "Challenge = 2");
        assert_eq!(j.grid.car_number, 8);
        let g = &j.grid.cars[..8];
        assert!(g.contains(&45) && g.windows(2).all(|w| w[0] <= w[1]));
        assert_eq!(j.grid.start_order[0], 45);
        let keys: Vec<u8> = j.grid.start_order[1..8]
            .iter()
            .map(|&c| crate::attract_24h::grid_key(c))
            .collect();
        assert!(keys.windows(2).all(|w| w[0] >= w[1]), "{keys:?}");
        assert!(g.contains(&17));
        assert_eq!((j.fields.e44, j.fields.e58, j.day_hour), (3, 2, 0xc4e0));
        assert_eq!(j.factors, [7.0, 0.3, 0.2, 0.4], "cup 1 x 5 + race 2");
        assert_eq!((j.fields.c44, j.frontend_exit_sky, j.rain_20e60), (107, Some(107), 1));
        assert_eq!(j.race_tuning().tires, 2, "Intermediates with rain 1");
        assert_eq!((j.players, j.mode_le_mans, j.fields.c78), (0, 0, 0));
        assert_eq!(
            j.one_player,
            OnePlayer {
                e78: 1,
                e6c: 1,
                e68: 0.5
            }
        );
    }

    #[test]
    fn the_25_back_and_esc_return_to_24() {
        let mut m = menus();
        m.go_to(CHALLENGE_TRACK);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CUP_CENTER);
        m.go_to(CHALLENGE_TRACK);
        m.run_step(Input::Low);
        m.run_step(Input::Confirm);
        assert_eq!(m.screen, CUP_CENTER);
    }

    #[test]
    fn line_10_mark_done_cup_and_item_values() {
        let mut m = menus();
        m.go_to(TIME_ATTACK_CHALLENGE);
        assert_eq!(m.item_10_values(), Some((2, 0)));
        assert!(!m.n10_done_cup());
        m.campaign.done_stages[3] = true;
        assert!(!m.n10_done_cup());
        m.cup.pro_level[0] = true;
        assert_eq!(m.item_10_values(), Some((2, 1)));
        assert!(m.n10_done_cup());
        m.game.time_attack = true;
        assert!(!m.n10_done_cup());
        m.run_step(Input::Low);
        m.campaign.done_stages[7] = true;
        assert!(m.n10_done_cup());
        while m.items()[m.block().selected].label != Label::Fixed("Back") {
            m.run_step(Input::Low);
        }
        assert_eq!(m.item_10_values(), None);
    }

    #[test]
    fn the_26_wheel_angle_one_step_and_next_track_stays_front() {
        let mut m = menus();
        m.campaign.stage = 6;
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_TRACK);
        let n = m.cup.races[m.current_cup()].len();
        assert!(n > 1);
        assert_eq!(m.poses_26().len(), n);
        let p = m.poses_26()[0];
        assert_eq!((p.x, p.y, p.sx, p.sy), (320, 180, 1.0, 1.0));
        m.run_step(Input::Right);
        let mut frames = 0;
        while m.cup.rotation_26 != 0 {
            m.advance_26(1.0 / 60.0);
            frames += 1;
            assert!(frames < 600);
        }
        assert_eq!(m.cup.angle_26, -carousel_step(n));
        assert_eq!(m.cup.carousel, 1);
        let p = m.poses_26()[1];
        assert!((319..=320).contains(&p.x), "{p:?}");
        assert!((p.sy - 1.0).abs() < 1e-5);
        let expected = ((4.0 / n as f64) * 60.0).max(59.0);
        assert!((frames as f64 - expected).abs() <= 2.0, "{frames} vs {expected}");
        m.run_step(Input::Left);
        while m.cup.rotation_26 != 0 {
            m.advance_26(1.0 / 60.0);
        }
        assert!(m.cup.angle_26.abs() < 1e-12);
        assert_eq!(m.cup.carousel, 0);
    }

    #[test]
    fn lap_26_shows_race_state_and_select_opens_time_attack_door() {
        let mut m = menus();
        m.campaign.stage = 6;
        m.game.time_attack = true;
        m.game.player_car = 12;
        m.campaign.done_races[6] = [0, 1, 4, 0, 0, 0, 0, 0, 0, 0];
        m.campaign.cup_victory[6][1] = true;
        m.go_to(TIME_ATTACK_TRACK);
        assert_eq!(m.cup.carousel, 0);
        assert_eq!(m.carousel_text(), track_name(2));
        assert_eq!(labels(&m), ["Select", "Back"]);
        let wheel = |m: &mut Menus, e: Input| {
            m.run_step(e);
            m.advance_26(1.0);
            m.advance_26(1.0);
        };
        assert_eq!(m.alpha_26(), 255);
        m.run_step(Input::Left);
        assert_eq!(m.cup.carousel, 0);
        m.advance_26(1.0 / 30.0);
        assert_eq!((m.cup.carousel, m.alpha_26()), (0, 237));
        m.run_step(Input::Right);
        m.advance_26(1.0);
        assert_eq!((m.cup.carousel, m.alpha_26()), (2, 3));
        m.advance_26(1.0);
        assert_eq!((m.cup.rotation_26, m.alpha_26()), (0, 250));
        assert_eq!(m.carousel_text(), "Completed, Position 4");
        wheel(&mut m, Input::Right);
        wheel(&mut m, Input::Right);
        assert_eq!(m.cup.carousel, 1);
        assert_eq!(m.carousel_text(), "Completed and Won");
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
        assert_eq!((m.game.track_number, m.game.session_kind), (5, 1));
        assert_eq!(m.campaign.cup_race[6], 1);
        assert_eq!(m.game.weather, 1);
    }

    #[test]
    fn item_0_26_arrows_play_0xe_and_item_1_no() {
        let mut m = menus();
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_TRACK);
        assert!(m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)));
        m.advance_26(1.0);
        m.advance_26(1.0);
        assert!(m.run_step(Input::Left).contains(&Request::Sound(VALUE_SOUND)));
        m.advance_26(1.0);
        m.advance_26(1.0);
        m.mut_block().selected = 1;
        assert!(!m.run_step(Input::Right).contains(&Request::Sound(VALUE_SOUND)));
    }

    #[test]
    fn the_26_back_and_esc_return_to_24() {
        let mut m = menus();
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_TRACK);
        m.run_step(Input::Return);
        assert_eq!(m.screen, CUP_CENTER);
        // Entering does not reset the selection (only constructor `FUN_1003e9c0` sets it to 0).
        m.blocks[TIME_ATTACK_TRACK as usize].selected = 1;
        m.go_to(TIME_ATTACK_TRACK);
        assert_eq!(m.block().selected, 1);
    }

    #[test]
    fn complete_cycle_41_10_4_24_25() {
        let mut m = menus();
        m.game.player_car = 49;
        m.go_to(ARCADE);
        m.run_step(Input::Confirm); // Challenge
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.campaign.stage), (CAR_SETUP, 0));
        m.run_step(Input::Confirm);
        m.run_step(Input::Confirm);
        assert_eq!((m.screen, m.game.player_car), (CUP_CENTER, 49));
        m.run_step(Input::Confirm); // Race
        assert_eq!(m.screen, CHALLENGE_TRACK);
        let p = m.run_step(Input::Confirm);
        assert!(p.contains(&Request::OpenRace));
    }

    #[test]
    fn page_2_4_shows_new_car_and_race_screen_25_26() {
        let mut m = menus();
        m.campaign.stage = 6;
        m.cup.new_car = 45;
        m.go_to(CAR_SETUP);
        assert_eq!((m.page(), m.shown_car()), (2, 45));
        m.advance_new_car(NEW_CAR_MS);
        assert_eq!(
            (m.page(), m.shown_car(), m.cup.new_car),
            (0, 45, 0)
        );
        m.campaign.stage = 1;
        m.campaign.done_races[1] = [1, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        m.go_to(CHALLENGE_TRACK);
        assert_eq!(m.shown_race().map(|c| c.track), Some(5));
        m.game.time_attack = true;
        m.go_to(TIME_ATTACK_TRACK);
        m.run_step(Input::Left);
        m.advance_26(1.0);
        assert_eq!(m.shown_race().map(|c| c.track), Some(9));
        m.go_to(CUP_CENTER);
        assert_eq!(m.shown_race(), None);
    }

    #[test]
    fn cup_weather_icon_follows_hour_and_track() {
        assert_eq!(cup_weather_icon(0, 2, 0xc4e0), "sun.f24");
        assert_eq!(cup_weather_icon(0, 2, 21_600), NIGHT_ICON);
        assert_eq!(cup_weather_icon(0, 2, 75_600), NIGHT_ICON);
        assert_eq!(cup_weather_icon(0, 6, 0xc4e0), NIGHT_ICON);
        assert_eq!(cup_weather_icon(0, 16, 0xc4e0), NIGHT_ICON);
        assert_eq!(cup_weather_icon(1, 2, 0), "rain.f24");
        assert_eq!(cup_weather_icon(3, 2, 0), "storm.f24");
    }

    #[test]
    fn race_return_saves_result_and_chooses_screen() {
        let mut m = menus();
        m.cup_cars = vec![Vec::new(); STAGES];
        m.cup_cars[1] = vec![49, 50, 45];
        m.campaign.unlocked_cars[1][..2].copy_from_slice(&[49, 50]);
        m.campaign.stage = 1;
        m.game.session_kind = 2;
        m.campaign.cup_race[1] = 0;
        m.game.state = Door::Race;
        m.after_cup_race(3);
        assert_eq!((m.screen, m.game.state), (CUP_CENTER, Door::Menus));
        assert_eq!(m.campaign.done_races[1][0], 0);
        m.game.session_kind = 1;
        m.after_cup_race(3);
        assert_eq!(m.campaign.done_races[1][0], 3);
        m.game.session_kind = 2;
        assert_eq!(m.cup.previous_cup, 0, "only screen 10 writes it");
        m.campaign.cup_race[1] = 1;
        m.after_cup_race(1);
        assert_eq!(
            (m.screen, m.page(), m.campaign.done_races[1][1]),
            (CAR_SETUP, 2, 1)
        );
        m.campaign.done_races[1] = [1, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        m.campaign.cup_race[1] = 2;
        m.after_cup_race(1);
        assert_eq!(m.screen, CHALLENGE_TROPHY);
        m.game.session_kind = 0;
        assert!(m.after_cup_race(1).is_empty());
    }

    #[test]
    fn fe48_position_0_and_minus_original_1_and_does_not_write() {
        let mut m = menus();
        m.cup_cars = vec![Vec::new(); STAGES];
        m.cup_cars[1] = vec![49, 50, 45];
        m.campaign.stage = 1;
        m.campaign.cup_race[1] = 0;
        m.game.session_kind = 1;
        m.after_cup_race(0);
        assert_eq!(m.campaign.done_races[1][0], 0);
        assert!(!m.campaign.cup_victory[1][0]);
        assert_eq!(m.cup.new_car, 0);
        m.after_cup_race(8);
        assert_eq!(m.campaign.done_races[1][0], 8);
        assert!(!m.campaign.cup_victory[1][0]);
        assert_eq!(m.cup.new_car, 0);
    }

    #[test]
    fn fe48_complete_cup_mark_deb9_and_puts_dead_to_zero() {
        let mut m = menus();
        m.cup_cars = vec![Vec::new(); STAGES];
        m.campaign.stage = 1;
        m.game.session_kind = 1;
        let total = m
            .cup
            .races
            .get(1)
            .map_or(RACES_PER_CUP, Vec::len)
            .min(RACES_PER_CUP);
        for b in m.campaign.done_races[1][..total - 1].iter_mut() {
            *b = 2;
        }
        m.campaign.cup_race[1] = (total - 1) as u8;
        m.campaign.done_stages[1] = false;
        m.after_cup_race(0);
        assert!(!m.campaign.done_stages[1]);
        assert_eq!(m.campaign.cup_race[1], (total - 1) as u8);
        m.after_cup_race(4);
        assert!(m.campaign.done_stages[1]);
        assert_eq!(m.campaign.cup_race[1], 0);
        assert_eq!(m.screen, CHALLENGE_TROPHY);
    }

    #[test]
    fn fe48_18_complete_cups_turn_on_e1c8_and_minus_18_no() {
        let mut m = menus();
        m.cup_cars = vec![Vec::new(); STAGES];
        m.campaign.stage = 1;
        m.game.session_kind = 1;
        let total = m
            .cup
            .races
            .get(1)
            .map_or(RACES_PER_CUP, Vec::len)
            .min(RACES_PER_CUP);
        m.campaign.done_races[1][..total - 1].fill(2);
        m.campaign.cup_race[1] = (total - 1) as u8;
        m.campaign.done_stages = [true; STAGES];
        m.campaign.done_stages[5] = false;
        m.after_cup_race(4);
        assert!(!m.campaign.extra_offers[1], "cup 5 is missing");
        m.campaign.done_stages[5] = true;
        m.campaign.done_races[1][..total - 1].fill(2);
        m.campaign.done_races[1][total - 1] = 0;
        m.campaign.cup_race[1] = (total - 1) as u8;
        m.after_cup_race(4);
        assert!(m.campaign.extra_offers[1]);
    }

    #[test]
    fn fe48_output_29_clears_done_races_only_from_current_cup() {
        let mut m = menus();
        m.campaign.stage = 1;
        let total = m
            .cup
            .races
            .get(1)
            .map_or(RACES_PER_CUP, Vec::len)
            .min(RACES_PER_CUP);
        m.campaign.done_races[1] = [3; RACES_PER_CUP];
        m.campaign.cup_victory[1] = [true; RACES_PER_CUP];
        m.campaign.done_races[2] = [3; RACES_PER_CUP];
        m.campaign.cup_victory[2] = [true; RACES_PER_CUP];
        m.screen = CHALLENGE_TROPHY;
        let mut p = Vec::new();
        m.trophy_screen(Input::Confirm, &mut p);
        assert!(m.campaign.done_races[1][..total]
            .iter()
            .all(|&b| b == 0));
        assert!(m.campaign.cup_victory[1][..total].iter().all(|&b| !b));
        assert_eq!(m.campaign.done_races[2], [3; RACES_PER_CUP]);
        assert!(m.campaign.cup_victory[2][0]);
        assert_eq!(m.screen, TIME_ATTACK_CHALLENGE);
        assert!(!m.accepted_code, "without DAT_1024e1c8 the flash stays off");
        // With `DAT_1024e1c8` (all 18 cups) it turns `DAT_101e2e10` on.
        m.campaign.extra_offers[1] = true;
        m.screen = CHALLENGE_TROPHY;
        m.trophy_screen(Input::Confirm, &mut p);
        assert!(m.accepted_code);
        assert_eq!((m.screen, m.previous), (TIME_ATTACK_CHALLENGE, MAIN_MENU));
    }

    #[test]
    fn car_gain_and_table_first_free_slot_only_in_first_victory() {
        let mut m = menus();
        m.cup_cars = vec![Vec::new(); STAGES];
        m.cup_cars[1] = vec![49, 50, 0, 7, 9];
        m.campaign.unlocked_cars[1][..2].copy_from_slice(&[49, 50]);
        m.campaign.stage = 1;
        m.game.session_kind = 2;
        m.campaign.cup_race[1] = 0;
        m.after_cup_race(2);
        assert_eq!(m.campaign.unlocked_cars[1][2..4], [0, 0]);
        m.after_cup_race(1);
        assert_eq!(m.campaign.unlocked_cars[1][..5], [49, 50, 0, 7, 0]);
        assert_eq!((m.screen, m.cup.new_car), (CAR_SETUP, 7));
        assert!(m.campaign.cup_victory[1][0] && m.campaign.done_races[1][0] == 1);
        m.cup.new_car = 0;
        m.after_cup_race(1);
        assert_eq!(m.campaign.unlocked_cars[1][..5], [49, 50, 0, 7, 0]);
        assert_eq!(m.cup.new_car, 0);
        m.campaign.cup_race[1] = 1;
        m.after_cup_race(1);
        assert_eq!(m.campaign.unlocked_cars[1][..5], [49, 50, 0, 7, 9]);
        assert_eq!(m.cup.new_car, 9);
    }

    #[test]
    fn fe48_unlocks_per_progress_turn_on_notices_and_e144() {
        let mut m = menus();
        m.campaign.done_stages = [false; STAGES];
        m.campaign.done_stages[6..=8].fill(true);
        m.campaign.open_stages[15] = false;
        m.unlocks_per_progress();
        assert!(m.cup.news_notice && m.open_tracks == CUP_TRACKS);
        assert!(!m.campaign.open_stages[17]);
        m.tracks = AVAILABLE_TRACKS_IN_START.to_vec();
        m.installed_tracks = vec![2, 3, 12, 13, 15, 16, 18, 19];
        m.go_to(SELECT_TRACK);
        assert_eq!(m.tracks, [2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 15, 18, 19]);
        let mut m = menus();
        m.campaign.done_stages = [false; STAGES];
        m.campaign.done_stages[6..=8].fill(true);
        m.campaign.open_stages[15] = true;
        m.unlocks_per_progress();
        assert!(!m.cup.news_notice);
        let mut m = menus();
        m.campaign.done_stages = [false; STAGES];
        m.campaign.done_stages[15] = true;
        m.campaign.done_stages[16] = true;
        m.campaign.open_stages[17] = false;
        m.unlocks_per_progress();
        assert!(m.campaign.open_stages[17] && m.cup.news_notice);
    }

    #[test]
    fn challenge_round16_unlocks_open_cups_12_13_and_14() {
        let mut m = menus();
        m.game.session_kind = 2;
        m.campaign.done_stages = [false; STAGES];
        m.campaign.open_stages[12..=14].fill(false);
        m.campaign.done_stages[0..=2].fill(true);
        m.unlocks_per_progress();
        assert!(m.campaign.open_stages[12] && !m.campaign.open_stages[13]);
        assert!(m.cup.news_notice && m.open_tracks == CUP_TRACKS);
        m.campaign.done_stages[3..=5].fill(true);
        m.unlocks_per_progress();
        assert!(m.campaign.open_stages[13] && !m.campaign.open_stages[14]);
        m.campaign.done_stages[12] = true;
        m.campaign.done_stages[13] = true;
        m.cup.news_notice = false;
        m.unlocks_per_progress();
        assert!(m.campaign.open_stages[14] && m.cup.news_notice);
        m.cup.news_notice = false;
        m.unlocks_per_progress();
        assert!(!m.cup.news_notice);
    }

    #[test]
    fn new_car_round16_notice_blinks_1500_in_3000_ms() {
        let mut m = menus();
        m.go_to(CAR_SETUP);
        m.cup.new_car = 250;
        assert_eq!(m.page(), 0);
        assert!(m.new_visible_car_notice());
        m.advance_new_car_notice(1499);
        assert!(m.new_visible_car_notice());
        m.advance_new_car_notice(1);
        assert!(!m.new_visible_car_notice());
        m.advance_new_car_notice(1500);
        assert!(!m.new_visible_car_notice());
        m.advance_new_car_notice(10);
        assert_eq!(m.cup.notice_ms, 10);
        assert!(m.new_visible_car_notice());
    }

    #[test]
    fn new_cup_round16_notice_blinks_1000_in_2000_ms_and_shares_clock() {
        let mut m = menus();
        m.go_to(TIME_ATTACK_CHALLENGE);
        assert!(!m.new_visible_cup_notice());
        m.cup.news_notice = true;
        m.cup.notice_ms = 2999;
        assert!(!m.new_visible_cup_notice());
        m.advance_new_cup_notice(5);
        assert_eq!(m.cup.notice_ms, 5);
        assert!(m.new_visible_cup_notice());
        m.advance_new_cup_notice(995);
        assert!(!m.new_visible_cup_notice());
    }
}
