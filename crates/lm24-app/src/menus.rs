//! The frontend in the app: the game starts in the menus.
//!
//! The flow of the 50 screens lives in the engine ([`lm24_engine::frontend`]: the `SCREENS` table,
//! the `Menus` state machine and the door to the race). This module presents it and connects it:
//! the keyboard ([`keyboard_input`]), the drawing ([`create_menu`], [`frontend_step`]), the lists
//! read from the installation ([`fill_install`]), the way into the race and back, and the headless
//! run of the menus ([`run_headless`], `LM24_MENUS=<seconds>`).

use std::collections::HashMap;
use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilitySystems;
use bevy::core_pipeline::schedule::Core2d;
use bevy::prelude::*;
use bevy::render::camera::CameraRenderGraph;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use lm24_data::f24::{ChannelOrder, F24Image};
use lm24_data::frontend_flows;
use lm24_data::pck::PckFile;
use lm24_data::sam::SampleBank;
use lm24_data::video_avi::VideoFlow;
use lm24_engine::audio::{bank_samples, Scene, Format, PlayingVoice};
use lm24_engine::frontend::{
    self, BoxAction, Application, RaceDuration, Input, Menus, Request, CONFIRMATION_NO,
    SIM_CONFIRMATION, MESSAGES,
};

use crate::lmf_text::{self, MenuFonts, Line};
use crate::Game;

// The phases of the application.

/// Where the game is (a resource): in the menus, mounting the race, or in the race. It is what
/// separates the two regimes of the systems.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Drawing the menus (the engine's frontend is running).
    Menus,
    /// The race was requested: `mount_scene` runs once.
    RunningMounting,
    /// The race is running.
    Race,
    /// The lap entered the best 6: the record name screen runs in place of the normal frame.
    RecordName,
}

impl Phase {
    /// The name for the logs.
    pub fn name(self) -> &'static str {
        match self {
            Phase::Menus => "menus",
            Phase::RunningMounting => "mounting the race",
            Phase::Race => "race",
            Phase::RecordName => "record name",
        }
    }
}

/// The engine's frontend as a Bevy resource (`Application` is plain Rust).
#[derive(Resource)]
pub struct AppMenus(pub Application);

// Run conditions of the systems.

/// Runs while the game is in the menus.
pub fn in_menus(phase: Res<Phase>) -> bool {
    *phase == Phase::Menus
}

/// Runs when the race was requested (`mount_scene`, once).
pub fn mounting(phase: Res<Phase>) -> bool {
    *phase == Phase::RunningMounting
}

/// Runs while the game is in the race.
pub fn in_race(phase: Res<Phase>) -> bool {
    *phase == Phase::Race
}

/// In the race, or with no race at all. The systems that keep entities between frames (lights,
/// particles, shadow, marks, …) must also run in the menus: that is where they let go of the ones
/// [`return_to_menus`] deleted. Otherwise the second race of the session would write to dead
/// entities.
pub fn in_race_or_without_it(phase: Res<Phase>, race: Option<Res<crate::Race>>) -> bool {
    *phase == Phase::Race || race.is_none()
}

/// In the race, on the record name screen or with no race (the sign flag: on the name screen it
/// only clears itself).
pub fn in_race_name_or_without_it(phase: Res<Phase>, race: Option<Res<crate::Race>>) -> bool {
    matches!(*phase, Phase::Race | Phase::RecordName) || race.is_none()
}

/// In the race or on the record name screen (the HUD draws both).
pub fn in_race_or_in_name(phase: Res<Phase>) -> bool {
    matches!(*phase, Phase::Race | Phase::RecordName)
}

/// The choice made by the frontend, which the race will use.
#[derive(Resource, Clone, Debug, PartialEq)]
pub struct Choice {
    /// The requested track (number, 1..40 → `trackNN`); `None` = the first installed.
    pub track: Option<u32>,
    /// The player's car (its name in `lmcars.trk`, e.g. `LMCAR02`).
    pub car: String,
    /// `true` when the choice came from the menu, `false` for the shortcut.
    pub from_menu: bool,
    /// The chosen race duration: 24 h, 12 min or no limit.
    pub duration: RaceDuration,
    /// The automatic gearbox (`Transmission::Automatic` in the car setup).
    pub automatic: bool,
    /// Pits, pro, Tyres and fuel of the frontend block (default and shortcut = Pits Off).
    pub race_options: crate::simulation::RaceOptions,
    /// The index of the `.coN` and of the sky (`+0x20c44` = `DAT_006eabf8`) drawn by the frontend
    /// ([`frontend_sky_index`]).
    pub sky_index: Option<u32>,
    /// *HD Sky* of screen 8 (**improvement**, `VideoDetail::hd_sky`): the sky of `sky4.dat`.
    pub hd_sky: bool,
    /// *Max Draw Distance* of screen 8 (**improvement**, `VideoDetail::max_draw_distance`): the cells
    /// of the whole map and the cars at any distance ([`crate::race_drawing::whole_map_lod`]).
    pub max_draw_distance: bool,
    /// *Car Detail* of screen 8 (`DAT_006eade8`): `0` Low, `1` Medium, `2` High (the car LOD
    /// thresholds, `lm24_engine::car::thresholds_for_detail`), `3` = Max (**improvement**,
    /// `frontend::CAR_MAXIMUM`): cars always at LOD 0.
    pub car_detail: u8,
    /// The frontend's grid (session kind, list, starting order and player). `None` in the shortcut.
    pub grid: Option<crate::race::FrontendGrid>,
}

/// The `.coN`/sky index of the frontend block (`+0x20c44`): the one of `FUN_10024860` in Practice
/// (kind 0), the one drawn for the race in the other kinds.
pub fn frontend_sky_index(game: &lm24_engine::frontend::Game) -> Option<u32> {
    if game.session_kind == 0 {
        Some(game.fields.c44)
    } else {
        game.frontend_exit_sky
    }
}

/// Reads Pits, pro, Tyres and fuel from the frontend block, as the original does (`+0x20c74`,
/// `+0x20e5c`, …).
pub fn frontend_race_options(
    game: &lm24_engine::frontend::Game,
) -> crate::simulation::RaceOptions {
    let a = game.race_tuning();
    println!(
        "frontend_exit: session {} sky {:?} rain {:?} {a:?}",
        game.session_kind,
        frontend_sky_index(game),
        game.rain_20e60
    );
    crate::simulation::RaceOptions {
        pits_on: game.pits().on(),
        pro: game.pits() == lm24_engine::frontend::Pits::Professional,
        tyres: a.tires as _,
        fuel: a.fuel,
        // `DAT_006eae2c` = `+0x20e78` (Steering 0..2 = `Direction::ALL`); `FUN_004849a0` → `25b8 = 3/4/5`.
        direction_25b8: Some(a.direction as i32),
        // `+0x20e6c`, `+0x20e7c` e `+0x20e80`.
        downforce_1ed8: Some(a.downforce as i32),
        traction_control: game.adjustments.traction_control,
        brake_assist: game.adjustments.brake_assist,
        // `[+0x20e0c, +0x20e18, +0x20e14, +0x20e10]`; `+0x20e18` has no reader in the race.
        ai_factors: lm24_engine::ai::AiFactors {
            c15e0: game.factors[0],
            c15e4: game.factors[3],
            c1a6c: game.factors[2],
        },
    }
}

impl Choice {
    /// The car as a number (its id in `lmcars.trk`), for the reports.
    pub fn car_number(&self) -> Option<u32> {
        car_number(&self.car)
    }
}

/// The [`Choice`] of the shortcut (`LM24_NO_MENUS=1`), from `LM24_TRACK` and `LM24_CAR`. Without
/// them, the defaults are used.
pub fn shortcut_choice() -> Choice {
    let track = std::env::var("LM24_TRACK")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let car = std::env::var("LM24_CAR")
        .ok()
        .and_then(|v| car_number(&v))
        .map(car_name)
        .unwrap_or_else(|| "LMCAR01".to_string());
    // `LM24_DURATION` (minutes; `0` or absent = no limit).
    let duration = match std::env::var("LM24_DURATION")
        .ok()
        .map(|v| v.trim().to_lowercase())
        .as_deref()
    {
        Some("24h") | Some("1440") => RaceDuration::Minutes(1440),
        Some("12") => RaceDuration::Minutes(12),
        Some("") | Some("0") | None => RaceDuration::WithoutLimit,
        Some(v) => v
            .parse::<u32>()
            .ok()
            .filter(|m| *m > 0)
            .map(RaceDuration::Minutes)
            .unwrap_or(RaceDuration::WithoutLimit),
    };
    Choice {
        track,
        car,
        from_menu: false,
        duration,
        // The shortcut uses the manual gearbox: there is no menu to choose it.
        automatic: false,
        race_options: crate::simulation::RaceOptions::default(),
        sky_index: None,
        hd_sky: false,
        max_draw_distance: false,
        car_detail: 2,
        grid: None,
    }
}

// Keyboard and car names.

/// The rate of the frontend in headless mode (30 Hz).
pub const FRONTEND_HZ: f32 = 30.0;

/// The car name from the model id: `1` → `LMCAR01` (the section names of `lmcars.trk`).
pub fn car_name(id: u32) -> String {
    format!("LMCAR{:02}", id.max(1))
}

/// The model id from the name (`LMCAR02` → `2`; a bare number is also accepted).
pub fn car_number(name: &str) -> Option<u32> {
    let n = name.trim();
    let digits = n
        .strip_prefix("LMCAR")
        .or_else(|| n.strip_prefix("lmcar"))
        .unwrap_or(n);
    digits
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|v| (1..100).contains(v))
}

/// What the keyboard asks of the frontend (arrows, `Enter` and `Esc`). The navigation itself is the
/// engine's.
pub fn keyboard_input(keys: &ButtonInput<KeyCode>) -> Input {
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        Input::Confirm
    } else if keys.just_pressed(KeyCode::Escape) {
        Input::Return
    } else if keys.just_pressed(KeyCode::ArrowUp) {
        Input::Top
    } else if keys.just_pressed(KeyCode::ArrowDown) {
        Input::Low
    } else if keys.just_pressed(KeyCode::ArrowLeft) {
        Input::Left
    } else if keys.just_pressed(KeyCode::ArrowRight) {
        Input::Right
    } else {
        Input::Nothing
    }
}

/// ←/→ held in this frame (`pressed`, not `just_pressed`), for the volume bars of
/// [`frontend::Menus`].
pub fn loaded_arrows(keys: &ButtonInput<KeyCode>) -> (bool, bool) {
    (
        keys.pressed(KeyCode::ArrowLeft),
        keys.pressed(KeyCode::ArrowRight),
    )
}

/// The DirectInput scancode (`DIK_*`) of a Bevy key, for the capture of screen 5 (*Define Keys*).
/// `None` when the key has none.
pub fn key_scancode(t: KeyCode) -> Option<u8> {
    use KeyCode::*;
    Some(match t {
        Escape => 0x01,
        Digit1 => 0x02,
        Digit2 => 0x03,
        Digit3 => 0x04,
        Digit4 => 0x05,
        Digit5 => 0x06,
        Digit6 => 0x07,
        Digit7 => 0x08,
        Digit8 => 0x09,
        Digit9 => 0x0a,
        Digit0 => 0x0b,
        Minus => 0x0c,
        Equal => 0x0d,
        Backspace => 0x0e,
        Tab => 0x0f,
        KeyQ => 0x10,
        KeyW => 0x11,
        KeyE => 0x12,
        KeyR => 0x13,
        KeyT => 0x14,
        KeyY => 0x15,
        KeyU => 0x16,
        KeyI => 0x17,
        KeyO => 0x18,
        KeyP => 0x19,
        BracketLeft => 0x1a,
        BracketRight => 0x1b,
        Enter => 0x1c,
        ControlLeft => 0x1d,
        KeyA => 0x1e,
        KeyS => 0x1f,
        KeyD => 0x20,
        KeyF => 0x21,
        KeyG => 0x22,
        KeyH => 0x23,
        KeyJ => 0x24,
        KeyK => 0x25,
        KeyL => 0x26,
        Semicolon => 0x27,
        Quote => 0x28,
        Backquote => 0x29,
        ShiftLeft => 0x2a,
        Backslash => 0x2b,
        KeyZ => 0x2c,
        KeyX => 0x2d,
        KeyC => 0x2e,
        KeyV => 0x2f,
        KeyB => 0x30,
        KeyN => 0x31,
        KeyM => 0x32,
        Comma => 0x33,
        Period => 0x34,
        Slash => 0x35,
        ShiftRight => 0x36,
        NumpadMultiply => 0x37,
        AltLeft => 0x38,
        Space => 0x39,
        CapsLock => 0x3a,
        F1 => 0x3b,
        F2 => 0x3c,
        F3 => 0x3d,
        F4 => 0x3e,
        F5 => 0x3f,
        F6 => 0x40,
        F7 => 0x41,
        F8 => 0x42,
        F9 => 0x43,
        F10 => 0x44,
        NumLock => 0x45,
        ScrollLock => 0x46,
        Numpad7 => 0x47,
        Numpad8 => 0x48,
        Numpad9 => 0x49,
        NumpadSubtract => 0x4a,
        Numpad4 => 0x4b,
        Numpad5 => 0x4c,
        Numpad6 => 0x4d,
        NumpadAdd => 0x4e,
        Numpad1 => 0x4f,
        Numpad2 => 0x50,
        Numpad3 => 0x51,
        Numpad0 => 0x52,
        NumpadDecimal => 0x53,
        F11 => 0x57,
        F12 => 0x58,
        NumpadEnter => 0x9c,
        ControlRight => 0x9d,
        NumpadDivide => 0xb5,
        AltRight => 0xb8,
        Home => 0xc7,
        ArrowUp => 0xc8,
        PageUp => 0xc9,
        ArrowLeft => 0xcb,
        ArrowRight => 0xcd,
        End => 0xcf,
        ArrowDown => 0xd0,
        PageDown => 0xd1,
        Insert => 0xd2,
        Delete => 0xd3,
        _ => return None,
    })
}

/// The map for the log: the 15 codes in action order (`FF` = empty), as the original's
/// `Bin\lemans.ini` stores them.
pub fn map_text(map: &lm24_engine::input::Mapping) -> String {
    use lm24_engine::input::Binding;
    map.bindings
        .iter()
        .map(|l| match l {
            Binding::Key(sc) => format!("{sc:02X}"),
            Binding::Nothing => "FF".to_string(),
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The newly pressed key that screen 5 takes: the one with the lowest scancode (the original scans
/// the 256 in order).
pub fn key_to_capture(keys: &ButtonInput<KeyCode>) -> Option<u8> {
    key_to_capture_(keys)
}

/// Line 0 of screen 3 with the gamepad next to the keyboard (improvement): the list gets one entry
/// per connected device.
pub fn sync_controls(
    o: &mut frontend::Options,
    controller: Option<&crate::controller::ControllerOn>,
) {
    match controller.filter(|c| c.reading.is_some()) {
        Some(c) => {
            o.controller_family = c.family;
            let name = c.name.clone().unwrap_or_else(|| "Controller".to_string());
            if !o.controller_to_side || o.controls.get(1) != Some(&name) {
                o.controls = vec!["Keyboard".to_string(), name];
                o.controller_to_side = true;
            }
        }
        None => {
            if o.controller_to_side {
                o.controls.clear();
                o.controller = 0;
                o.controller_to_side = false;
            }
        }
    }
}

fn key_to_capture_(keys: &ButtonInput<KeyCode>) -> Option<u8> {
    keys
        .get_just_pressed()
        .filter(|t| **t != KeyCode::Escape)
        .filter_map(|t| key_scancode(*t))
        .min()
}

/// The title of the current screen. Screen 0 shows "Main Menu" in capitals (`FUN_10048730`).
pub fn menu_title(menus: &Menus) -> String {
    let title = match menus.screen {
        frontend::MAIN_MENU => "MAIN MENU".to_string(),
        // Screen 11 changes its title with the page (`FUN_1003b7a0`: *Select Car* / *Car Setup*).
        // So does 7.
        frontend::SELECT_CAR | frontend::CAR_SETUP_7 if menus.page() == 0 => {
            "Select Car".to_string()
        }
        frontend::SELECT_CAR | frontend::CAR_SETUP_7 | frontend::CAR_SETUP_ADJUSTMENT => {
            "Car Setup".to_string()
        }
        // So does 14 (`DrawViewCar`: *View Car* / *Car Setup*).
        frontend::VIEW_CAR | frontend::CAR_SETUP_17 if menus.page() == 0 => {
            "View Car".to_string()
        }
        frontend::VIEW_CAR | frontend::CAR_SETUP_17 => "Car Setup".to_string(),
        // Screen 4 (cup Select Car) is 11 with another reader: *Select Car* / *Car Setup*.
        frontend::CAR_SETUP if menus.page() == 0 => "Select Car".to_string(),
        // Page 2 of screen 4: *New Car Available* (`0x10085fcc`).
        frontend::CAR_SETUP if menus.page() == 2 => "New Car Available".to_string(),
        frontend::CAR_SETUP => "Car Setup".to_string(),
        // Screen 24 is called *Time Attack* or *Challenge* (`FUN_10037fb0`).
        frontend::CUP_CENTER => menus.cup_title().to_string(),
        // Screen 22 changes its title with the mode (`FUN_1003fe50`: *View Lap/Race Replay* / *Save
        // Replay*).
        frontend::REPLAYS => menus.replay_title().to_string(),
        // Screen 13 is called *Championship* (`PTR_s_Championship_100853e4`).
        frontend::CHAMPIONSHIP_SEASON => "Championship".to_string(),
        // Screen 15 is called *Championship Standings* (`PTR_s_Championship_Standings_10086c10`).
        frontend::STANDINGS => "Championship Standings".to_string(),
        // Screen 20 follows the mode (`DAT_101eca60`): *Load Game* / *Save Game* / *Delete Game*.
        frontend::SAVE_GAME_LIST => match menus.save_mode {
            Some(frontend::SaveMode::Save) => "Save Game",
            Some(frontend::SaveMode::Erase) => "Delete Game",
            _ => "Load Game",
        }
        .to_string(),
        _ => menus
            .description()
            .texts
            .first()
            .map(|s| s.to_string())
            .unwrap_or_else(|| menus.description().name.to_uppercase()),
    };
    // The title in the chosen language (the tables of `frontend.dll`; see [`crate::translations`]).
    crate::translations::translate(&title, menus.options.language)
}

/// The text of an item in the chosen language (the engine holds the English one).
pub fn translated_text(menus: &Menus, item: &frontend::Item) -> String {
    let text = menus.item_text(item);
    let language = menus.options.language;
    use crate::translations::{translate, translate_composite, translate_name};
    use frontend::{ControlLine as L, Label};
    // Composed lines: each part through its own table, like the original's `"%s - %s"` and `"%s:
    // %s"`.
    match item.label {
        Label::Sound(_) | Label::SelectTrackHour | Label::Control(L::ActiveDevice) | Label::DisplayMode => {
            translate_composite(&text, language)
        }
        // The gamepad map (improvement): the glyph of the button in place of its name.
        Label::Key(i) if menus.options.edit_controller() => {
            let name = translate(frontend::ACTION_NAMES[i], language);
            let o = &menus.options;
            match crate::glyphs::binding_glyph(o.controller_controls.bindings[i], o.controller_family) {
                Some(g) => format!("{name} - {}", g.char()),
                None => translate_name(&text, " - ", language),
            }
        }
        // Key names are not translated; only *Empty* is (`0x1008629c`, `FUN_100320b0`).
        Label::Key(_) => match text.strip_suffix(" - Empty") {
            Some(a) => format!("{} - {}", translate(a, language), translate("Empty", language)),
            None => translate_name(&text, " - ", language),
        },
        Label::LoadLeMans(_) => translate_name(&text, " - ", language),
        // The improvements of screen 8 (*HD Sky*, *V-Sync*, *Frame Limit*, *Interpolation*):
        // `"<name> <value>"` like the other lines, each part from its own table (*On*/*Off* comes
        // from the original; the numbers stay).
        Label::Detail(i) if frontend::DETAIL_IMPROVEMENTS.contains(&i) => format!(
            "{} {}",
            translate(frontend::VIDEO_DETAIL_LABEL[i].name, language),
            translate(menus.options.detail.text(i), language)
        ),
        Label::Control(
            L::SensitivityX | L::SensitivityY | L::DeadZoneX | L::DeadZoneY,
        ) => translate_name(&text, "  ", language),
        // `"%s (1 %s)"` e `"%s (3 %s)"` (`0x101e02d4`, `0x101e02c8`): *Qualify* e *Lap*/*Laps*.
        _ => match text.strip_prefix("Qualify (") {
            Some("1 Lap)") => {
                format!("{} (1 {})", translate("Qualify", language), translate("Lap", language))
            }
            Some("3 Laps)") => {
                format!("{} (3 {})", translate("Qualify", language), translate("Laps", language))
            }
            _ => translate(&text, language),
        },
    }
}

/// The visible window of the list (first and last index, inclusive). The screen block says how many
/// items are shown.
pub fn list_window(menus: &Menus) -> (usize, usize) {
    let n = menus.items().len();
    if n == 0 {
        return (0, 0);
    }
    let mut visible = menus.block().visible;
    if visible == 0 || visible > n {
        visible = n;
    }
    let sel = menus.block().selected.min(n - 1);
    let first = if sel < visible {
        0
    } else {
        (sel + 1 - visible).min(n - visible)
    };
    (first, (first + visible).min(n) - 1)
}

/// The list of options of the current screen, one per line, with the selected one marked (`>`).
pub fn menu_list(menus: &Menus) -> String {
    let items = menus.items();
    if items.is_empty() {
        return "(- no navigable options on this screen -)".to_string();
    }
    let sel = menus.block().selected;
    let (from, until) = list_window(menus);
    let mut s = String::new();
    for i in from..=until {
        let Some(item) = items.get(i) else { continue };
        let mark = if i == sel { '>' } else { ' ' };
        // The bars of screen 2 show no number on screen; the text form writes it.
        let bar = menus
            .item_bar(item)
            .map(|v| format!(" [bar {v:.2}]"))
            .unwrap_or_default();
        s.push_str(&format!(
            "{mark} {}{bar}\n",
            translated_text(menus, item)
        ));
    }
    // Scrolling: says that there is more (the original draws arrows).
    if from > 0 {
        s.push_str("  ^ more above\n");
    }
    if until + 1 < items.len() {
        s.push_str("  v more below\n");
    }
    s
}

/// How many positions the original's list draws (`FUN_1000d8c0`: a loop of 5; 6 only during the
/// scroll animation).
pub const LIST_POSITIONS: usize = 5;

/// The scrolling of the list (the original's `_DAT_1024e790`), as in the navigation `FUN_1001aa00`
/// and the drawing `FUN_1000d8c0`: the selected item stays in the middle and the list slides by one
/// line height when the selection changes, while the leaving item fades and the entering one lights
/// up.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct ListScroll {
    /// The screen (changing screens stops the scrolling).
    pub screen: u8,
    /// The selection shown (the middle one).
    pub sel: usize,
    /// The offset in original pixels (`> 0` with ↑, `< 0` with ↓).
    pub displacement: f32,
    /// `−1` = going up (↑), `+1` = going down (↓), `0` = stopped.
    pub direction: i32,
    /// The brightness of the leaving item (`DAT_10084f30`).
    pub output_glow: i32,
    /// The brightness of the entering item (`DAT_10084f34`).
    pub input_glow: i32,
}

impl ListScroll {
    /// Stopped at the engine's selection.
    pub fn new(menus: &Menus) -> Self {
        ListScroll {
            screen: menus.screen,
            sel: menus.block().selected,
            displacement: 0.0,
            direction: 0,
            output_glow: lmf_text::FULL_GLOW as i32,
            input_glow: lmf_text::GLOW_NOT_SELECTED as i32,
        }
    }

    /// One frame of `dt_ms` milliseconds; `h` = the height of the list font.
    pub fn run_step(&mut self, menus: &Menus, h: i32, dt_ms: u32) {
        let target = menus.block().selected;
        if menus.screen != self.screen {
            *self = Self::new(menus);
            return;
        }
        if self.direction == 0 {
            if target + 1 == self.sel {
                self.direction = -1;
            } else if target == self.sel + 1 {
                self.direction = 1;
            } else {
                // Stopped, or a jump of more than one item (Esc → the last one): no scrolling.
                self.sel = target;
                return;
            }
        } else if (target as i64 - self.sel as i64).signum() != self.direction as i64 {
            // The engine went the other way (or jumped): finish now.
            *self = Self::new(menus);
            return;
        }
        let visible = if menus.block().visible > 0 {
            menus.block().visible
        } else {
            LIST_POSITIONS
        };
        let (vis, h) = (visible as f32, h.max(1));
        let this_step = dt_ms as f32 * 0.001 * vis * h as f32;
        self.displacement -= self.direction as f32 * this_step;
        if (self.displacement as i32).abs() >= h {
            // Finished: the selection shown moves by one. If the engine is already further ahead,
            // the next scroll starts at once.
            let sel = (self.sel as i64 + self.direction as i64) as usize;
            *self = Self {
                sel,
                ..Self::new(menus)
            };
            return;
        }
        let fps = 1000.0 / (dt_ms as f32 + 1.0);
        self.output_glow += (-180.0 * vis / fps) as i32;
        self.input_glow += (150.0 * vis / fps) as i32;
    }

    /// The integer offset used for drawing (`__ftol`).
    pub fn deviation(&self) -> i32 {
        self.displacement as i32
    }
}

/// The list for drawing with the game fonts, like `FUN_1000d8c0`: 5 positions, with the selected
/// one always in the middle, plus a sixth while scrolling. Returns each line with its brightness.
pub fn list_lines(menus: &Menus, rol: &ListScroll) -> Vec<Line> {
    let items = menus.items();
    if items.is_empty() {
        return Vec::new();
    }
    let sel = rol.sel.min(items.len() - 1) as isize;
    let e = rol.deviation();
    let middle = (LIST_POSITIONS / 2) as isize;
    let weak = lmf_text::GLOW_NOT_SELECTED;
    let limit = |b: i32| b.clamp(0, 255) as u8;
    (-1..=LIST_POSITIONS as isize)
        .map(|i| {
            let visible = (0..LIST_POSITIONS as isize).contains(&i)
                || (i == -1 && e > 0)
                || (i == LIST_POSITIONS as isize && e < 0);
            let k = sel - middle + i;
            let item = usize::try_from(k)
                .ok()
                .and_then(|k| items.get(k))
                .filter(|_| visible);
            let glow = if i == middle {
                if e == 0 {
                    lmf_text::FULL_GLOW
                } else {
                    limit(rol.output_glow)
                }
            } else if (i == middle - 1 && e > 0) || (i == middle + 1 && e < 0) {
                limit(rol.input_glow)
            } else {
                weak
            };
            match item {
                Some(item) => Line {
                    text: translated_text(menus, item),
                    glow,
                    bar: menus.item_bar(item),
                },
                None => Line::full(String::new()),
            }
        })
        .collect()
}

/// The font of the screen's list: the font number is the block's style (`+0x288`, `FUN_1000d8c0`).
pub fn list_font(menus: &Menus) -> u8 {
    menus.block().style.min(lmf_text::LARGE_FONT)
}

/// The title, as in `FUN_10014630`: the text goes to capitals (a..z and the codes ≥ `0xE0`) and is
/// drawn at this corner.
pub const TITLE_CORNER: [f32; 2] = [30.0, 111.0];
/// The colour of the title (`0xffff00`).
pub const TITLE_COLOR: [f32; 3] = [1.0, 1.0, 0.0];
/// The red line under the title: `FUN_100130f0(0xea1212, 0, 135, 639, 135)`.
pub const TITLE_LINE_Y: f32 = 135.0;
/// The colour of the line (`0xea1212`).
pub const TITLE_LINE_COLOR: [u8; 3] = [0xea, 0x12, 0x12];
/// The clock (`FUN_10016630(540, 120)`): the Windows time `HH:MM:SS` (`_strtime`).
pub const CLOCK_CORNER: [f32; 2] = [540.0, 120.0];

/// The footer of screen 0 (end of `FUN_10048730`): a dark strip, `FUN_10015e80(0, 0, 460, 640, 20,
/// 0xa0)`, with one text at the left and one aligned to the right.
pub const FOOTER_STRIP_Y: f32 = 460.0;
/// The height of the strip (20 original pixels).
pub const FOOTER_STRIP_HEIGHT: f32 = 20.0;
/// The strength of the strip (`0xa0` of 256).
pub const FOOTER_STRIP_FORCE: u8 = 0xa0;
/// The corner of the left text.
pub const LEFT_FOOTER_CORNER: [f32; 2] = [30.0, 462.0];
/// The top right corner of the right text.
pub const RIGHT_FOOTER_CORNER: [f32; 2] = [610.0, 462.0];
/// The corner of the left text on screen 21 (`FUN_10042150`: `FUN_100105d0(…, 0x5f, 0x1ce, 0)`);
/// the arrows come before it.
pub const LEFT_FOOTER_21_CORNER: [f32; 2] = [95.0, 462.0];
// The texts per language (EN, FR, DE, ES, IT, PT) live in the engine.

/// The corner of the left text on the current screen.
pub fn left_footer_corner(menus: &Menus) -> [f32; 2] {
    if menus.screen == frontend::DRIVER_HISTORY_PROGRESS {
        LEFT_FOOTER_21_CORNER
    } else {
        LEFT_FOOTER_CORNER
    }
}

/// The strength of the strip in Bevy: the original darkens the stored (sRGB) value to `96/256`;
/// Bevy blends in linear space.
pub fn footer_strip_alpha() -> f32 {
    strip_alpha(FOOTER_STRIP_FORCE)
}

/// The same for any `force` of `FUN_10015e80` (screen 33 uses `0x78` in the footer and 5..250 in
/// its curtain).
pub fn strip_alpha(force: u8) -> f32 {
    let stay = f32::from(255 - force + 1) / 256.0;
    1.0 - stay.powf(2.2)
}

/// The two footer texts (left, right) in the chosen language, from the engine ([`Menus::footer`]).
pub fn footer_texts(menus: &Menus) -> [&'static str; 2] {
    let r = menus.footer();
    [
        r.left.unwrap_or_default(),
        r.right.unwrap_or_default(),
    ]
}

/// "Waiting for Input" of screen 5 (`FUN_10033990`): `FUN_100111f0(0xd6b20b, text, 0x140, 0x96,
/// 2)`, centred on x 320.
pub const WAIT_CORNER: [f32; 2] = [320.0, 150.0];
/// The colour of the notice (`0xd6b20b`). `FUN_1000f7a0` multiplies each channel of the glyph by
/// the colour.
pub const WAIT_COLOR: [f32; 3] = [
    0xd6 as f32 / 255.0,
    0xb2 as f32 / 255.0,
    0x0b as f32 / 255.0,
];
/// The text per language (EN, FR, DE, ES, IT, PT): table `0x10086f28`.
pub const WAIT_NOTICE: [&str; 6] = [
    "Waiting for Input",
    "Attente d'une Donnée",
    "Warten auf Input",
    "A la espera de datos",
    "Attesa di Comandi",
    "Esperando por uma Entrada",
];

/// The "Waiting for Input" notice while screen 5 waits for a key. Empty otherwise.
pub fn wait_notice(menus: &Menus) -> Option<&'static str> {
    let i = (menus.options.language as usize).min(5);
    menus.waiting_key.map(|_| WAIT_NOTICE[i])
}

/// Screen 36 (`FUN_10046a80`) is not a menu: it has no title, red line, clock or footer.
pub fn only_background(menus: &Menus) -> bool {
    menus.screen == frontend::PLAYER_NAME
}

/// Screen 21 (`FUN_10042150`) has no title, red line, clock or footer strip either.
pub fn in_progress(menus: &Menus) -> bool {
    menus.screen == frontend::DRIVER_HISTORY_PROGRESS
}

/// The progress image per language (`DAT_1024f0c0` 0..5), in `Data\frontend\progs`.
pub const PROGRESS_IMAGES: [&str; 6] = [
    "prog_e.f24",
    "prog_f.f24",
    "prog_g.f24",
    "prog_s.f24",
    "prog_i.f24",
    "prog_p.f24",
];

/// The path of the progress image of `language` in the installation (read only).
pub fn progress_path(root: &Path, language: u8) -> std::path::PathBuf {
    root.join("Data")
        .join("frontend")
        .join("progs")
        .join(PROGRESS_IMAGES[(language as usize).min(5)])
}

/// The positions of the markers of the 18 stages (corner of sprite id 82, screen pixels).
pub const MARKER_POSITIONS: [[i32; 2]; frontend::STAGES] = [
    [204, 86],
    [204, 142],
    [204, 198],
    [204, 282],
    [204, 338],
    [204, 394],
    [204, 84],
    [204, 140],
    [204, 196],
    [204, 282],
    [204, 338],
    [204, 392],
    [396, 110],
    [396, 282],
    [590, 190],
    [396, 110],
    [396, 282],
    [592, 190],
];

/// The closed cups covered in black (`FUN_10042150`, `FUN_10013ad0(0, x, y, 0x9d, 0x88)`): the
/// stage and the corner.
pub const PROGRESS_CUPS: [(usize, [i32; 2]); 6] = [
    (12, [254, 119]),
    (13, [254, 290]),
    (14, [449, 199]),
    (15, [894, 119]),
    (16, [894, 290]),
    (17, [1089, 199]),
];
/// The size of the black rectangle of a closed cup (`0x9d × 0x88`).
pub const CLOSED_CUP_SIZE: [i32; 2] = [0x9d, 0x88];

/// The screen corners of the black rectangles of the closed cups, with this frame's origin.
pub fn covered_cups(menus: &Menus) -> Vec<(usize, [i32; 2])> {
    let (ox, oy) = menus.progress_origin();
    PROGRESS_CUPS
        .iter()
        .filter(|(k, _)| !menus.campaign.open_stages[*k])
        .map(|&(k, [x, y])| (k, [ox + x, oy + y]))
        .collect()
}

/// The markers (id 82) of this frame: the stages of [`Menus::marked_stages_in_progress`] at their
/// positions.
pub fn progress_markers(menus: &Menus) -> Vec<(usize, [i32; 2])> {
    let positions: &[[i32; 2]] = match menus.progress_cursor {
        2 => &CHAMPIONSHIP_POSITIONS,
        3 => &LE_MANS_24_POSITIONS,
        _ => {
            return menus
                .marked_stages_in_progress()
                .into_iter()
                .map(|k| (k, MARKER_POSITIONS[k]))
                .collect();
        }
    };
    menus
        .championship_marks_in_progress()
        .into_iter()
        .map(|k| (k, positions[k]))
        .collect()
}

/// The mark positions of **page 2** of screen 21 (the Sprint and Endurance careers): table
/// `0x10095d60 + k×8` (`FUN_10041b40`), read from `frontend.dll`.
pub const CHAMPIONSHIP_POSITIONS: [[i32; 2]; 6] =
    [[20, 140], [226, 140], [432, 140], [20, 364], [226, 364], [432, 364]];

/// The mark positions of **page 3** of screen 21 (the 24 Hours), constants in the code of
/// `FUN_10041b40`: `(0xda, 0x7a)`, `(0xda, 0xf8)`, `(0xda, 0x178)` and `(0x22e, 0xb2)`.
pub const LE_MANS_24_POSITIONS: [[i32; 2]; 4] = [[218, 122], [218, 248], [218, 376], [558, 178]];

/// The name box at the top (end of `FUN_10042150`): `w = name width (font 0) + 40`, black
/// background and red frame.
pub fn progress_name_box(name_width: i32) -> [i32; 4] {
    let w = name_width + 40;
    [0x256 - w, 0x34, w, 0x28]
}

/// The corner of the name inside the box: `FUN_100114b0` centres it on `x = 598 − w/2`, `y = 62`.
pub fn progress_name_corner(name_width: i32) -> [f32; 2] {
    let w = name_width + 40;
    [(0x256 - (w >> 1) - name_width / 2) as f32, 62.0]
}

/// The colour of the name frame (`0xff0000`).
pub const NAME_BOX_COLOR: [f32; 3] = [1.0, 0.0, 0.0];

/// The 4 footer arrows of screen 21 (◄ ► ▲ ▼ = sprites 5, 6, 40, 41), at `x` 30/45/60/75, `y` 462:
/// lit when the view can move that way, dimmed otherwise.
pub fn progress_arrows(cursor: u8) -> [bool; 4] {
    match cursor {
        0 => [false, true, false, true],
        1 => [true, false, false, true],
        2 => [false, true, true, false],
        _ => [true, false, true, false],
    }
}
/// The sprites and the `x` of the 4 footer arrows of screen 21.
pub const FOOTER_21_ARROWS: [(u16, f32); 4] = [(5, 30.0), (6, 45.0), (40, 60.0), (41, 75.0)];
/// The strength of the dimmed arrows of screen 21 (the `0x78` passed to the function of table
/// `0x10084f00`).
pub const ARROW_21_FORCE: u8 = 0x78;

/// Phase 2 of screen 36: the label, `FUN_10011350(0xffff00, table 0x10086344[language], 300, 440,
/// 2)`, aligned to the right.
pub const NAME_LABEL_CORNER: [f32; 2] = [300.0, 440.0];
/// The typed name: `FUN_10010cc0(0xffff00, name, 320, 440, 2)`, corner at `(320, 440)`.
pub const NAME_CORNER: [f32; 2] = [320.0, 440.0];
/// The colour of the label, the name and the cursor (`0xffff00`).
pub const NAME_COLOR: [f32; 3] = [1.0, 1.0, 0.0];
/// The video flag (`flag%d.avi`, 100×50): `FUN_1002b9d0(0, 0x118, 0x17c)`.
pub const FLAG_CORNER: [f32; 2] = [280.0, 380.0];
/// The size of `flag%d.avi`.
pub const FLAG_SIZE: [f32; 2] = [100.0, 50.0];
/// The label per language (EN, FR, DE, ES, IT, PT): table `0x10086344`.
pub const NAME_LABEL: [&str; 6] = [
    "Enter Player Name:",
    "Entrer votre Nom de Joueur:",
    "Namen des Spielers eingeben:",
    "Introducir Nombre del Jugador:",
    "Inserisci il Nome:",
    "Entrar Nome do Jogador:",
];

/// The label and the name of screen 36 in phase 2 (language `DAT_1024f0c0`); empty outside it.
pub fn name_texts(menus: &Menus) -> [String; 2] {
    if let (frontend::REPLAYS, Some(name)) = (menus.screen, &menus.save_name) {
        // Screen 22 while saving: *Enter Name Of Save:* (`FUN_10011350(0xffff00, …, 300, 0x154,
        // 2)`) and the name at (320, 0x154).
        return [
            crate::translations::translate("Enter Name Of Save:", menus.options.language),
            name.clone(),
        ];
    }
    if let (frontend::SAVE_GAME_LIST, Some(name)) = (menus.screen, &menus.save_name) {
        // Screen 20 while saving: *Enter Game Name:* (`FUN_10011350(0xffff00, …, 300, 0x14a, 2)`)
        // and the name at (320, 0x14a).
        return [
            crate::translations::translate("Enter Game Name:", menus.options.language),
            name.clone(),
        ];
    }
    if let (frontend::SAVE_GAME_NAME | frontend::DRIVER_HISTORY, Some(name)) =
        (menus.screen, &menus.save_name)
    {
        // Screen 46, *New Game*: *Enter Player Name:* at (300, 0x154) and the name at (320, 0x154).
        let i = (menus.options.language as usize).min(5);
        return [NAME_LABEL[i].to_string(), name.clone()];
    }
    if only_background(menus) && menus.writing_name {
        let i = (menus.options.language as usize).min(5);
        [NAME_LABEL[i].to_string(), menus.player_name.clone()]
    } else if in_progress(menus) {
        // Screen 21: the name in the red box (`+0x20c1c` of the frontend structure).
        [String::new(), menus.player_name.clone()]
    } else {
        [String::new(), String::new()]
    }
}

/// The blinking cursor (end of `FUN_10046a80`): `t += dt`; it is drawn when `t > 0.25` and the
/// count restarts after the second half.
pub fn cursor_step(t: f32, dt: f32) -> (bool, f32) {
    let t = t + dt;
    match t {
        t if t > 0.5 => (true, 0.0),
        t if t > 0.25 => (true, t),
        t => (false, t),
    }
}

/// The cursor rectangle in original pixels `(x, y, height)`: `FUN_10012b50` measures the name and
/// draws a line after it.
pub fn name_cursor(name_width: i32, font_height: i32) -> (f32, f32, f32) {
    let x = NAME_CORNER[0] + name_width as f32 + 5.0;
    (x, NAME_CORNER[1], (font_height * 3 / 4) as f32)
}

/// The `y` of the label, the name and the cursor: 440 on screen 36, 330 (`0x14a`) for the name of
/// the save (20).
pub fn name_y(menus: &Menus) -> f32 {
    if writing_replay(menus) {
        340.0
    } else if writing_save(menus) {
        if matches!(
            menus.screen,
            frontend::SAVE_GAME_NAME | frontend::DRIVER_HISTORY
        ) {
            340.0
        } else {
            330.0
        }
    } else {
        NAME_CORNER[1]
    }
}

/// Is screen 22 asking for the replay name (*Enter Name Of Save:*)? Unlike screen 20, navigation
/// stays active here.
pub fn writing_replay(menus: &Menus) -> bool {
    menus.screen == frontend::REPLAYS && menus.save_name.is_some()
}

/// The colour of the notice of screen 22 (`0xea1212`, the one of the title line).
pub const REPLAY_NOTICE_COLOR: [f32; 3] = [
    0xea as f32 / 255.0,
    0x12 as f32 / 255.0,
    0x12 as f32 / 255.0,
];

/// The notice of screen 22 in the current language (`FUN_100111f0(0xea1212, text, 0x140, y, 2)`).
pub fn replay_notice(menus: &Menus) -> Option<(String, f32)> {
    menus
        .replay_notice()
        .map(|(t, y)| (crate::translations::translate(t, menus.options.language), y))
}

/// Is screen 20 asking for the name of the save (*Enter Game Name:*)?
pub fn writing_save(menus: &Menus) -> bool {
    matches!(
        menus.screen,
        frontend::SAVE_GAME_LIST | frontend::SAVE_GAME_NAME | frontend::DRIVER_HISTORY
    ) && menus.save_name.is_some()
}

/// Phase 1 of screen 36 (`FUN_10046a80`, `DAT_101e2df4 == 0`): the 6 flags (ids 12, 13, 16, 17, 18,
/// 19, in language order).
pub const N1A_FLAG_CORNER: [f32; 2] = [30.0, 380.0];
/// The step between flags (`0x5f`).
pub const FLAG_STEP: f32 = 95.0;
/// The colour of the language box (`0xffff00`).
pub const BOX_COLOR: [f32; 3] = [1.0, 1.0, 0.0];
/// The language name: `FUN_100117c0(name, 0x140, 0x1b8, 2)`, in `fontlarge` centred on x 320, with
/// the glyph's own colours.
pub const LANGUAGE_NAME_CORNER: [f32; 2] = [320.0, 440.0];

/// The corner of flag `i` in phase 1.
pub fn flag_corner(i: u8) -> [f32; 2] {
    [
        N1A_FLAG_CORNER[0] + i as f32 * FLAG_STEP,
        N1A_FLAG_CORNER[1],
    ]
}

/// The corner of the `flag%d.avi` video: in phase 1 over the chosen flag (`FUN_1002b9d0(0, 0x20 +
/// i×0x5f, …)`), in phase 2 alone.
pub fn flag_video_corner(menus: &Menus) -> [f32; 2] {
    if menus.writing_name {
        FLAG_CORNER
    } else {
        [
            32.0 + menus.pending_language as f32 * FLAG_STEP,
            380.0,
        ]
    }
}

/// The yellow box of the chosen flag `(x, y, width, height)`: `FUN_10012ef0(0xffff00, 0x23 +
/// i×0x5f, 0x17b, …)`.
pub fn language_box(i: u8) -> [f32; 4] {
    [35.0 + i as f32 * FLAG_STEP, 379.0, 95.0, 51.0]
}

/// The box blinks: `FUN_10012ef0` only draws with `DAT_10084f48 != 0` (it starts at 1) and toggles
/// it periodically.
pub fn box_step(lit: bool, t: f32, dt: f32) -> (bool, f32) {
    let t = t + dt;
    if t > 0.5 {
        (!lit, 0.0)
    } else {
        (lit, t)
    }
}

/// The name of the chosen language on screen 36, phase 1 (*English* … *Português*); empty outside
/// it.
pub fn language_name(menus: &Menus) -> String {
    if only_background(menus) && !menus.writing_name {
        frontend::LANGUAGES[(menus.pending_language as usize).min(5)].to_string()
    } else {
        String::new()
    }
}

/// Where screen 20 draws the header of the selected game: `FUN_10044370(0x140, 0x140)`.
pub const SAVE_HEADER_CORNER: [f32; 2] = [320.0, 320.0];

/// The header (`Save: <ctime>`) that screen 20 draws: only with a game of the list selected and its
/// header read.
pub fn header_20(menus: &Menus) -> String {
    if menus.screen != frontend::SAVE_GAME_LIST
        || menus.save_name.is_some()
        || menus.block().selected >= menus.saved_games.len()
    {
        return String::new();
    }
    menus
        .save_header
        .as_deref()
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// The ◄ ► arrows around the language name (`FUN_100117c0`; `w` = text width): `arr_l` (id 5) and
/// `arr_r` (id 6).
pub fn language_arrows(width: i32) -> [[f32; 2]; 2] {
    let [x, y] = LANGUAGE_NAME_CORNER.map(|v| v as i32);
    let start = x - width / 2;
    [
        [(start - 16) as f32, (y + 5) as f32],
        [(width / 2 + x) as f32, (y + 5) as f32],
    ]
}

/// The ◄ ► arrows of the selected item of kind 0 (`FUN_1000d8c0` → `FUN_1000c9a0`, on any list
/// screen).
pub fn kind_0_item_arrows(
    menus: &Menus,
    width: i32,
    height: i32,
    deviation: i32,
) -> [Option<[i32; 2]>; 2] {
    let Some((n, current)) = menus.kind_0_item_values().filter(|_| deviation == 0) else {
        return [None, None];
    };
    let [esq, dir] = frontend::Menus::kind_0_arrows(n, current);
    let x = menus.layout().list[0] as i32;
    let y = menus.layout().list[1] as i32 - height / 2 + 5;
    [
        esq.then_some([x - width / 2 - 16, y]),
        dir.then_some([width / 2 + x, y]),
    ]
}

/// The title on screen: in capitals (the `toupper` and `FUN_1000c980` of `FUN_10014630`).
pub fn drawn_title(menus: &Menus) -> String {
    menu_title(menus).to_uppercase()
}

/// The slide of the title (`FUN_10014630`, `0x100146cb..0x10014725`): when the title changes, the
/// angle restarts and the text comes in from the left until it stops.
pub fn slip_step(angle: f32, dt_ms: u32) -> (i32, f32) {
    if angle as f64 > 0.05 {
        let deviation = (angle.sin() as f64 * 240.0) as i32;
        let fps = 1000.0 / (dt_ms as f32 + 1.0);
        (deviation, angle - std::f32::consts::PI / fps)
    } else {
        (0, 0.0)
    }
}

/// The local time as `HH:MM:SS` (the original's `_strtime`).
pub fn location_hour() -> String {
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemTime {
            year: u16,
            month: u16,
            week_day: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            ms: u16,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetLocalTime(t: *mut SystemTime);
        }
        let mut t = SystemTime::default();
        // SAFETY: `GetLocalTime` only writes the structure we give it (16 bytes, `repr(C)`).
        unsafe { GetLocalTime(&mut t) };
        format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
    }
    #[cfg(not(windows))]
    {
        // Outside Windows: the UTC time (no time zone without a library).
        let s = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("{:02}:{:02}:{:02}", (s / 3600) % 24, (s / 60) % 60, s % 60)
    }
}

/// The screens where `FUN_1000d8c0` does not draw the arrows (`0x1000dffa..0x1000e021`).
pub const SCREENS_WITHOUT_ARROWS: [u8; 5] = [26, 15, 31, 12, 9];
/// The `x` of the two arrows (left corner, `0x138`).
pub const ARROW_X: i32 = 312;
/// The strength of the dimmed arrow (`0x28` ÷ 256, the blend of `FUN_10014800`).
pub const ARROW_OFF_FORCE: u8 = 0x28;

/// A scroll arrow of the list: its top left corner (original pixels) and whether it is dimmed (at
/// the first or last item).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ArrowPosition {
    pub x: i32,
    pub y: i32,
    pub off: bool,
}

/// The ▲▼ arrows of the list, as at the end of `FUN_1000d8c0`: `x = 312`, above and below the
/// visible lines.
pub fn list_arrows(menus: &Menus, font_height: i32) -> Option<[ArrowPosition; 2]> {
    let n = menus.items().len();
    if n == 0 || SCREENS_WITHOUT_ARROWS.contains(&menus.screen) {
        return None;
    }
    let center = menus.layout().list[1] as i32;
    let h = font_height as f64;
    let sel = menus.block().selected;
    Some([
        ArrowPosition {
            x: ARROW_X,
            y: center - (h * 3.5) as i32,
            off: sel == 0,
        },
        ArrowPosition {
            x: ARROW_X,
            y: center - (h * -2.5) as i32,
            off: sel + 1 >= n,
        },
    ])
}

/// The footer on one line (headless mode): the two texts of [`footer_texts`].
pub fn menu_footer(menus: &Menus) -> String {
    let [left, right] = footer_texts(menus);
    format!("{left}    {right}")
}

/// The state of the choice (track, car, time, weather, duration): the engine's values, the ones the
/// race receives. Not drawn; it goes to the log and to the headless mode.
pub fn menu_state(menus: &Menus) -> String {
    let j = &menus.game;
    let (h, m) = j.hour_and_minutes();
    let track = if menus.tracks.is_empty() {
        format!("track {}", j.track_number)
    } else {
        format!(
            "track {} ({} of {})",
            j.track_number,
            (menus.track_index + 1).min(menus.tracks.len()),
            menus.tracks.len()
        )
    };
    format!(
        "{track}   car {}   weather {}   time {h:02}:{m:02}   language {}   duration {} (L changes it)",
        car_name(j.player_car),
        j.weather,
        frontend::LANGUAGES[(menus.options.language as usize).min(5)],
        j.duration.label(),
    )
}

/// The confirmation box (or the pop-up message) as text; `None` when there is none.
pub fn menu_notice(menus: &Menus) -> Option<String> {
    if let Some(c) = &menus.box_ {
        // The *Sign for Team* one is drawn on the e-mail screen
        // ([`crate::email::signature_scene`]).
        if matches!(
            c.action,
            BoxAction::SignTeam | BoxAction::SkipSeason
        ) {
            return None;
        }
        let i = (menus.options.language as usize).min(5);
        let question = match c.action {
            BoxAction::ExitFromGame => "Quit Game - Are You Sure?",
            BoxAction::SaveBeforeOfExit => "Save Game Before Quitting?",
            BoxAction::SignTeam => "Sign for Team - Are You Sure?",
            BoxAction::Overwrite => "Overwrite - Are You Sure?",
            BoxAction::Erase => "Delete Game - Are You Sure?",
            BoxAction::NewGame => "Overwrite Unsaved Data?",
            BoxAction::SkipSeason => "Skip to Next Season?",
        };
        let (sim, not) = if c.affirmative {
            (
                format!("[ {} ]", SIM_CONFIRMATION[i]),
                CONFIRMATION_NO[i].to_string(),
            )
        } else {
            (
                SIM_CONFIRMATION[i].to_string(),
                format!("[ {} ]", CONFIRMATION_NO[i]),
            )
        };
        let question = crate::translations::translate_composite(question, menus.options.language);
        return Some(format!("{question}\n{sim}      {not}"));
    }
    // The pop-up message is drawn in the box ([`draw_output_box`]).
    None
}

/// The colour of the highlighted text of the confirmation box (`FUN_100111f0(0xffff00, …)`).
pub const BOX_HIGHLIGHT_COLOR: [f32; 3] = [1.0, 1.0, 0.0];
/// The colour of the box frame (the 4 lines `FUN_100130f0(0xea1212, …)`).
pub const BOX_FRAME_COLOR: [u8; 3] = [0xea, 0x12, 0x12];

/// The boxes that `ProcessConfirmBox` draws. *Sign for Team* has its own drawing.
pub fn is_output_box(menus: &Menus) -> bool {
    matches!(
        menus.box_.map(|c| c.action),
        Some(
            BoxAction::ExitFromGame
                | BoxAction::SaveBeforeOfExit
                | BoxAction::Overwrite
                | BoxAction::Erase
                | BoxAction::NewGame
        )
    )
}

/// The 3 texts of the box, as `ProcessConfirmBox` draws them (font 0, capitals): the question, the
/// Yes and the No.
pub fn box_texts(menus: &Menus) -> Option<[String; 3]> {
    if !is_output_box(menus) {
        return None;
    }
    let c = menus.box_?;
    let language = menus.options.language;
    let i = (language as usize).min(5);
    let t = |s: &str| crate::translations::translate(s, language);
    let question = match c.action {
        BoxAction::SaveBeforeOfExit => t("Save Game Before Quitting?"),
        BoxAction::Overwrite => format!("{} - {}", t("Overwrite"), t("Are You Sure? ")),
        BoxAction::Erase => format!("{} - {}", t("Delete Game"), t("Are You Sure? ")),
        BoxAction::NewGame => t("Overwrite Unsaved Data?"),
        _ => format!("{} - {}", t("Quit Game"), t("Are You Sure? ")),
    };
    Some(
        [
            question,
            SIM_CONFIRMATION[i].to_string(),
            CONFIRMATION_NO[i].to_string(),
        ]
        .map(|s| s.to_uppercase()),
    )
}

/// Where `ProcessConfirmBox` draws (original pixels, 640×480), with the box `deviation` pixels to
/// the left while it slides in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxGeometry {
    /// `[left, top, right, low]`, lines included.
    pub border: [i32; 4],
    /// The middle (`x`) and the top (`y`) of each text: the question, the Yes and the No.
    pub texts: [[i32; 2]; 3],
}

pub fn box_geometry(question_width: i32, deviation: i32) -> BoxGeometry {
    let half = (question_width + 40) >> 1;
    let cut = |v: i32| v.max(0);
    BoxGeometry {
        border: [
            cut(320 - half - deviation),
            210,
            cut(320 + half - deviation),
            290,
        ],
        texts: [
            [320 - deviation, 230],
            [250 - deviation, 260],
            [390 - deviation, 260],
        ],
    }
}

/// The whole menu as text (title + list + notice + footer), for the headless mode and the log.
pub fn menu_text(menus: &Menus) -> String {
    let mut s = format!("{}\n{}\n", menu_title(menus), menu_list(menus));
    if let Some(a) = wait_notice(menus) {
        s.push_str(&format!("\n{a}\n"));
    }
    if let Some(a) = menu_notice(menus) {
        s.push_str(&format!("\n{a}\n"));
    }
    s.push_str(&format!(
        "\n{}\n{}\n",
        menu_footer(menus),
        menu_state(menus)
    ));
    s
}

/// The diagnostic line of screen 13; it only exists there.
pub fn line_r_fe13(menus: &Menus) -> Option<String> {
    if menus.screen != frontend::CHAMPIONSHIP_SEASON {
        return None;
    }
    Some(format!(
        "screen 13: title \"{}\" selection {} unread {}",
        drawn_title(menus),
        menus.block().selected,
        menus.by_read_from_13
    ))
}

/// The observable state of a screen (what changes and is therefore logged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenState {
    /// The screen number (`DAT_101f9930`).
    pub screen: u8,
    /// The selected index.
    pub selected: usize,
    /// How many items the list has.
    pub items: usize,
    /// The text of the selected item.
    pub item: String,
    /// Is a confirmation box open?
    pub box_: bool,
    /// The text of the notice (box or message); it changes with the box's `←`/`→`.
    pub notice: String,
}

impl ScreenState {
    /// Reads the state of the current screen.
    pub fn from(menus: &Menus) -> Self {
        let item = menus
            .selected_item()
            .map(|i| menus.item_text(&i))
            .unwrap_or_default();
        Self {
            screen: menus.screen,
            selected: menus.block().selected,
            items: menus.items().len(),
            item,
            box_: menus.box_.is_some(),
            notice: menu_notice(menus).unwrap_or_default(),
        }
    }

    /// The short form (for the line of the step).
    pub fn summary(&self) -> String {
        format!(
            "screen {} item {}/{} {:?}",
            self.screen,
            self.selected + 1,
            self.items,
            self.item
        )
    }
}

/// The line of a step (the transition), the same in the app and in headless mode.
pub fn step_line(
    frame: u64,
    input: Input,
    before: &ScreenState,
    after: &ScreenState,
    requests: &[Request],
) -> String {
    let mut p = Vec::new();
    for q in requests {
        p.push(match q {
            Request::Sound(id) => format!("Sound({id})"),
            Request::Video(v) => format!("Video({v})"),
            Request::ChangedFromScreen(e) => format!("ScreenChange({e})"),
            Request::OpenRace => "OPENS THE RACE".to_string(),
            Request::ResumeLeMans(m) => format!("ResumeLeMans({m})"),
            Request::Exit => "Exit".to_string(),
            Request::Save => "Save".to_string(),
            Request::Load => "Load".to_string(),
            Request::SaveMenu(m) => format!("SaveMenu({m:?})"),
            Request::SaveAs(n) => format!("SaveAs({n})"),
            Request::LoadNamed(n) => format!("LoadFrom({n})"),
            Request::EraseNamed(n) => format!("Delete({n})"),
            Request::ReadGames => "ReadGames".to_string(),
            Request::ReadGameHeader(n) => format!("ReadGameHeader({n})"),
            Request::Message(n) => format!("Message({n})"),
            Request::ReadReplays(m) => format!("ReadReplays({m:?})"),
            Request::KeepReplay { name, replace } => {
                format!("SaveReplay({name}, replaces {replace:?})")
            }
            Request::SeeReplay { race, file } => {
                format!("ViewReplay({file}, race {race})")
            }
        });
    }
    format!(
        "frontend: f{frame} {input:?} | {} -> {} | box {} | requests [{}]",
        before.summary(),
        after.summary(),
        if after.box_ { "open" } else { "closed" },
        p.join(", "),
    )
}

// The key plan of the headless run.

/// One step of the plan: the key and the screen it must lead to.
#[derive(Debug, Clone, Copy)]
pub struct Step {
    /// The key.
    pub input: Input,
    /// The screen expected after the key (`None` = nothing is asserted).
    pub wait: Option<u8>,
    /// What this step proves.
    pub note: &'static str,
}

/// The plan that goes from screen 0 to the race (0 → 41 → 11 → 18), with a detour that exercises
/// Esc and the limits of the list.
pub const PLAN: &[Step] = &[
    Step {
        input: Input::Return,
        wait: Some(frontend::MAIN_MENU),
        note: "Esc picks the LAST item (Quit Game): the box opens, the screen does not change",
    },
    Step {
        input: Input::Return,
        wait: Some(frontend::MAIN_MENU),
        note: "Esc answers 'no' and closes the box (stays on screen 0, selection on the last item)",
    },
    Step {
        input: Input::Low,
        wait: None,
        note: "on the last item, down stops (no wrap)",
    },
    Step {
        input: Input::Top,
        wait: None,
        note: "up: Options",
    },
    Step {
        input: Input::Top,
        wait: None,
        note: "up: Driver History",
    },
    Step {
        input: Input::Top,
        wait: None,
        note: "up: Championship",
    },
    Step {
        input: Input::Top,
        wait: None,
        note: "up: Arcade (2nd item)",
    },
    Step {
        input: Input::Confirm,
        wait: Some(frontend::ARCADE),
        note: "enters Arcade",
    },
    Step {
        input: Input::Return,
        wait: Some(frontend::MAIN_MENU),
        note: "Esc picks the last item of Arcade (Main Menu) -> screen 0",
    },
    Step {
        input: Input::Confirm,
        wait: Some(frontend::ARCADE),
        note: "the menu selection stayed on Arcade: enters again",
    },
    Step {
        input: Input::Top,
        wait: None,
        note: "Arcade: Esc left the selection on Main Menu; up to Practice",
    },
    Step {
        input: Input::Confirm,
        wait: Some(frontend::SELECT_CAR),
        note: "Arcade: Practice -> Select Car (screen 11)",
    },
    Step {
        input: Input::Confirm,
        wait: Some(frontend::SELECT_CAR),
        note: "page 1 of screen 11 turns into page 2 (the SAME screen)",
    },
    Step {
        input: Input::Confirm,
        wait: Some(frontend::SELECT_TRACK),
        note: "page 2 -> Select Track (screen 18)",
    },
    Step {
        input: Input::Confirm,
        wait: None,
        note: "the 'Select' line of screen 18 OPENS THE DOOR TO THE RACE (structure+0x1c = 3)",
    },
];

// What is read from the installation.

/// The `trackNN.rec` files (`Data\Records`, read only) of the 14 tracks of screen 39, with
/// `track07.rec` as the fallback. The profile's files win over the installation's.
pub fn read_records(root: &Path) -> HashMap<u8, Vec<lm24_data::rec::RecordBlock>> {
    read_records_of(&[
        crate::branch_binding::profile_record_folder(),
        root.join("Data").join("Records"),
    ])
}

/// [`read_records`] with the given folders, in order of preference (the first file that opens).
pub fn read_records_of(folders: &[std::path::PathBuf]) -> HashMap<u8, Vec<lm24_data::rec::RecordBlock>> {
    frontend::RECORD_TRACKS
        .iter()
        .chain(std::iter::once(&frontend::RECORD_RESOURCE_TRACK))
        .filter_map(|&n| {
            let b = folders.iter().find_map(|p| {
                lm24_data::rec::open_track(p.join(format!("track{n:02}.rec"))).ok()
            })?;
            Some((n, b))
        })
        .collect()
}

/// The end of each `frontend_init` (`0x10019e46`): the weather condition from `june.ws`.
pub fn draw_june_ws(menus: &mut Menus, root: &Path) {
    match std::fs::read(lm24_core::game_dir::data_dir(root).join("Weather").join("june.ws")) {
        Ok(b) => {
            let ws = lm24_data::ws::WeatherScript::from_bytes(&b);
            let weights: Vec<u32> = ws.conditions.iter().map(|c| c.start_chance).collect();
            menus.game.draw_time_condition(&ws.conditions);
            println!(
                "frontend_init: june.ws condition {} (weights {weights:?}), screen 16 icon {}",
                menus.game.time_101ef40c_condition,
                frontend::icon_16(&menus.game.june_ws_weather)
            );
        }
        Err(e) => println!("frontend_init: no june.ws ({e}); the condition stays 0"),
    }
}

/// Fills the engine's lists from the installation: the tracks (`Data\trackNN`), the car models, the
/// teams, the calendar, the cups, the records and the saved games. Without an installation the
/// lists stay empty.
pub fn fill_install(menus: &mut Menus, root: &Path) {
    // The start of `frontend_init` (`FUN_100196a0` + `FUN_10019140`): `srand(time(0))`, the seed at
    // `+0x10` and the `rand()` of the loading screen.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    menus.game.seed_frontend_init(now);
    // `FUN_10019140` (`0x10019142`/`0x10019163`): the demonstration counter goes to 0 and the first
    // frame skips it.
    menus.zero_demo_counter(true);
    println!(
        "frontend_init: srand({now}), seed {} (+0x10), loading screen load{}",
        menus.game.seed_0x10, menus.game.loading_screen
    );
    if !lm24_core::game_dir::exists(root) {
        println!(
            "frontend: no installation at {} - the track and car lists stay empty",
            root.display()
        );
        // Without an installation the original exits (`FUN_1001c7e0`); this port starts with the
        // empty lists.
        menus.campaign.profile_start(&mut menus.game.attract_prng);
        return;
    }
    menus.saved_games = crate::save_game::saved_games(None);
    // The teams that exist (the car table of `frontend.dll`), for the draw of the season's grid.
    match lm24_data::car_table::CarTable::open(root.join("Bin").join("frontend.dll"))
    {
        Ok(t) => menus.teams_that_exist = t.cars.iter().map(|c| c.number as u8).collect(),
        Err(e) => println!(
            "frontend: no car table ({e}) - the season's grid only has the player"
        ),
    }
    println!(
        "frontend: {} teams exist",
        menus.teams_that_exist.len()
    );
    // The calendar of the 2 seasons (`Data\Frontend\lmcds.dat`, read only).
    match frontend::install_calendar() {
        Some(e) => {
            menus.campaign.seasons = e;
            let tracks = |k: usize| e[k].rounds.iter().map(|r| r.track).collect::<Vec<_>>();
            println!(
                "frontend: calendar - Sprint {:?}, Endurance {:?}",
                tracks(0),
                tracks(1)
            );
        }
        None => println!("frontend: no lmcds.dat - the championship rounds have no track"),
    }
    // The profile start (`frontend_init` `0x10019b87` → `FUN_1001c7e0`), after the calendar.
    menus.campaign.profile_start(&mut menus.game.attract_prng);
    draw_june_ws(menus, root);
    println!(
        "frontend: {} saved game(s): {:?}",
        menus.saved_games.len(),
        menus.saved_games
    );
    // The records of screens 38 and 39 (`..\data\records\track%02d.rec`, read only).
    menus.track_records = read_records(root);
    println!("frontend: records read for the tracks {:?}", {
        let mut v: Vec<u8> = menus.track_records.keys().copied().collect();
        v.sort_unstable();
        v
    });
    // The list of screen 18 is the original's: the tracks available at the start, limited to the
    // installed ones.
    let installed: Vec<u32> = lm24_core::game_dir::tracks(root)
        .iter()
        .map(|t| t.number)
        .collect();
    menus.installed_tracks = installed.clone();
    let requested = std::env::var("LM24_TRACK")
        .ok()
        .and_then(|v| v.trim().parse::<u32>().ok());
    let mut tracks: Vec<u32> = installed
        .iter()
        .copied()
        .filter(|n| frontend::AVAILABLE_TRACKS_IN_START.contains(n) || Some(*n) == requested)
        .collect();
    tracks.sort_unstable();
    println!(
        "frontend: tracks of screen 18 {:?} (installed {:?})",
        tracks
            .iter()
            .map(|n| format!("{n} {}", frontend::track_name(*n)))
            .collect::<Vec<_>>(),
        installed
    );
    if !tracks.is_empty() {
        menus.track_index = requested
            .and_then(|n| tracks.iter().position(|p| *p == n))
            .unwrap_or(0);
        menus.game.track_number = tracks[menus.track_index];
        menus.tracks = tracks;
    }
    let path = lm24_core::game_dir::cars_trk(root);
    match std::fs::read(&path) {
        Ok(bytes) => {
            let models: Vec<u32> = lm24_engine::car::Car::names(&bytes)
                .iter()
                .filter_map(|n| car_number(n))
                .collect();
            if !models.is_empty() {
                let request = std::env::var("LM24_CAR")
                    .ok()
                    .and_then(|v| car_number(&v));
                menus.model_index = request
                    .and_then(|n| models.iter().position(|m| *m == n))
                    .unwrap_or(0);
                menus.game.player_car = models[menus.model_index];
                menus.models = models;
            }
        }
        Err(e) => println!(
            "frontend: could not read lmcars.trk ({e}) - the model list stays empty (the player's car stays {})",
            car_name(menus.game.player_car)
        ),
    }
    let lmcds = lm24_core::game_dir::data_dir(root)
        .join("Frontend")
        .join("lmcds.dat");
    match lm24_data::unknown_dats::Lmcds::open(&lmcds) {
        Ok(l) => {
            // Section 3: `+0xF4` = number of cars of the cup, `+0xF5..` = their numbers.
            menus.cup_cars = l
                .blocks3
                .iter()
                .map(|b| {
                    let t = b.tail();
                    let n = (t[0] as usize).min(t.len() - 1);
                    t[1..=n].iter().map(|&c| c as u32).collect()
                })
                .collect();
            menus
                .campaign
                .cup_initial_state(&menus.cup_cars);
            // The races (section 3) and the grids (section 2, `codes`) of the cup cycle.
            menus.cup.races = l
                .blocks3
                .iter()
                .map(|b| {
                    b.records()
                        .iter()
                        .map(|r| frontend::CupRace::from_record(&r.raw))
                        .collect()
                })
                .collect();
            menus.cup.grids = l
                .groups
                .iter()
                .map(|g| {
                    let mut v = [0u32; 8];
                    for (d, c) in v.iter_mut().zip(&g.codes) {
                        *d = *c as u32;
                    }
                    v
                })
                .collect();
            menus.cup.factors = l.groups.iter().map(|g| g.floats).collect();
            menus.cup.sky_and_rain =
                l.groups.iter().map(|g| [g.ints[0] as u32, g.ints[2] as u32]).collect();
            // `DAT_10210f60`: the `big` values of the 90 groups in sequence (the Time Attack
            // times).
            menus.cup.targets_10210f60 = l.groups.iter().flat_map(|g| g.big.iter().copied()).collect();
            let list =
                frontend::arcade_car_list(&menus.campaign, &menus.cup_cars);
            let without_model: Vec<u32> = list
                .iter()
                .copied()
                .filter(|c| !menus.models.contains(c))
                .collect();
            println!(
                "frontend: {} cups in lmcds.dat; initial state (FUN_1001f460) - list of screen 11 = {list:?}; without LMCARnn in lmcars.trk: {without_model:?}",
                menus.cup_cars.len(),
            );
        }
        Err(e) => println!(
            "frontend: could not read {} ({e}) - screen 11 uses the models of lmcars.trk",
            lmcds.display()
        ),
    }
    println!(
        "frontend: lists of the installation - {} tracks (chosen {}), {} models (chosen {})",
        menus.tracks.len(),
        menus.game.track_number,
        menus.models.len(),
        car_name(menus.game.player_car),
    );
}

// The screen backgrounds.

/// The screen backgrounds: `lemans.pck` opened once and the images already converted, per screen
/// (the engine says which one each screen uses).
///
/// The `.f24` channel order is `Rgb`, the same as the viewer's; `LM24_MENU_BGR=1` swaps it, only to
/// check.
#[derive(Resource, Default)]
pub struct Backgrounds {
    /// `lemans.pck` (stays open: it is 16 MB).
    package: Option<PckFile>,
    /// The images already loaded, per screen (`None` = the screen has no known background).
    cache: HashMap<u8, Option<Handle<Image>>>,
    /// How many backgrounds came from the `.pck`.
    pub from_pck: usize,
    /// How many screens have no known background.
    pub without_background: usize,
}

impl Backgrounds {
    /// Opens `lemans.pck` (once) and says how many resources it has.
    pub fn open(root: &Path) -> Self {
        let path = lm24_core::game_dir::data_dir(root)
            .join("Frontend")
            .join("lemans.pck");
        let mut f = Self::default();
        match PckFile::open(&path) {
            Ok(p) => {
                println!(
                    "frontend: {} ({} resources) - the screen backgrounds come from here",
                    path.display(),
                    p.entries.len()
                );
                f.package = Some(p);
            }
            Err(e) => println!("frontend: could not open {}: {e}", path.display()),
        }
        f
    }

    /// The open `lemans.pck` (the sprites of screen 11 come from here).
    pub fn package(&self) -> Option<&PckFile> {
        self.package.as_ref()
    }

    /// The background image of the screen, loaded on the first request. `None` when the screen has
    /// no known background.
    pub fn handle(&mut self, images: &mut Assets<Image>, screen: u8) -> Option<Handle<Image>> {
        if let Some(h) = self.cache.get(&screen) {
            return h.clone();
        }
        let handle = self.load(images, screen);
        if handle.is_none() {
            self.without_background += 1;
        }
        self.cache.insert(screen, handle.clone());
        handle
    }

    fn load(&mut self, images: &mut Assets<Image>, screen: u8) -> Option<Handle<Image>> {
        let name = frontend::screen_background(screen)?;
        let package = self.package.as_ref()?;
        let entry = package.entry(name)?;
        let img = F24Image::parse(package.data_of(entry)).ok()?;
        let order = if std::env::var("LM24_MENU_BGR").ok().as_deref() == Some("1") {
            ChannelOrder::Bgr
        } else {
            ChannelOrder::Rgb
        };
        let (l, a) = (img.width(), img.height());
        let image = Image::new(
            Extent3d {
                width: l,
                height: a,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            img.to_rgba8(order),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        self.from_pck += 1;
        println!("frontend: background of screen {screen} = {name} ({l}x{a}, order {order:?})");
        Some(images.add(image))
    }
}

// The menu UI.

/// The entities of the menu UI (the camera and the text nodes).
#[derive(Resource)]
pub struct MenuUi {
    /// The 2D camera that draws the menu UI.
    pub camera: Entity,
    /// The root node (the background and the text columns are below it).
    pub root: Entity,
    /// The background node (the `.pck` image, or the background colour without it).
    pub background: Entity,
    /// The screen title.
    pub title: Entity,
    /// The list of options.
    pub list: Entity,
    /// The confirmation box or the message (empty when there is none).
    pub notice: Entity,
    /// The left footer text ("Up/Down - Move Menu").
    pub left_footer: Entity,
    /// The right footer text ("Enter - Select").
    pub right_footer: Entity,
    /// The clock (Windows time).
    pub clock: Entity,
    /// "Waiting for Input" of screen 5 (empty when not waiting).
    pub wait: Entity,
    /// The "Enter Player Name:" label of screen 36 (empty outside phase 2).
    pub name_label: Entity,
    /// The name typed on screen 36.
    pub name: Entity,
    /// The language name chosen on screen 36, phase 1 (empty outside it).
    pub language_name: Entity,
}

/// The non-text pieces of the menu UI that some screens show or hide.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuPiece {
    /// The footer strip (hidden on 36).
    Border,
    /// The red line of the title (hidden on 36, 21 and in the e-mail inbox).
    TitleLine,
    /// The name cursor (36, phase 2; blinks).
    Cursor,
    /// The video flag (36; in phase 1 over the chosen one, in phase 2 alone).
    Flag,
    /// The still flag of `language` (36, phase 1), at the size of the `.pck` image.
    FixedFlag { language: u8, size: [u16; 2] },
    /// The yellow box of the chosen flag (36, phase 1; blinks).
    Box,
    /// The ◄ (`right = false`) or ► arrow around the language name (36, phase 1).
    LanguageArrow { right: bool, size: [u16; 2] },
    /// The ◄ / ► arrow of the selected item of kind 0 on the list screens ([`kind_0_item_arrows`]).
    ItemArrow { right: bool, size: [u16; 2] },
}

/// The root of the menu UI: the 4:3 rectangle in the middle of the window
/// ([`fit_menus_in_4_per_3`]).
#[derive(Component, Debug, Clone, Copy)]
pub struct MenuRoot;

/// The menus are always 4:3: everything is drawn in the largest 4:3 rectangle that fits in the
/// window, with black at the sides.
pub fn menus_area(j: &Window) -> [f32; 2] {
    crate::introduction::area_4_per_3(j.width(), j.height())
}

/// Puts the menu root in the centred 4:3 rectangle (its children are placed inside it).
pub fn fit_menus_in_4_per_3(
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut root: Query<&mut Node, With<MenuRoot>>,
    mut seen: Local<Option<[f32; 2]>>,
) {
    let Some(j) = window.iter().next() else {
        return;
    };
    let [l, a] = menus_area(j);
    let (esq, top) = (
        Val::Px((j.width() - l) / 2.0),
        Val::Px((j.height() - a) / 2.0),
    );
    for mut node in root.iter_mut() {
        if node.left != esq || node.top != top || node.width != Val::Px(l) || node.height != Val::Px(a) {
            node.left = esq;
            node.top = top;
            node.width = Val::Px(l);
            node.height = Val::Px(a);
        }
    }
    if *seen != Some([j.width(), j.height()]) {
        println!(
            "menus: window {}x{} -> menus 4:3 {l}x{a} centred",
            j.width(),
            j.height()
        );
        *seen = Some([j.width(), j.height()]);
    }
}

/// The pieces of the exit box ([`draw_output_box`]).
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxPiece {
    /// The red frame with the black background.
    Border,
    /// Text `i`: 0 = the question, 1 = Yes, 2 = No.
    Text(usize),
}

/// The pieces of screen 21 (`FUN_10042150`), placed and shown by [`draw_progress`].
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProgressPiece {
    /// The 1280×960 image of the language, at the animation's origin.
    Image,
    /// The black rectangle of the closed cup of stage `k` (12..17).
    Cup(usize),
    /// The marker (id 82) of stage `k`.
    Marker(usize),
    /// The black background and the red frame of the name.
    NameBox,
    /// Footer arrow `i` (0..3 = ◄ ► ▲ ▼), lit or dimmed.
    Arrow {
        i: usize,
        lit: bool,
        size: [u16; 2],
    },
}

/// The system font (no assets in the repository). Without one the texts stay empty but the menu
/// still runs.
pub fn system_font(fonts: &mut Assets<Font>) -> Option<Handle<Font>> {
    let bytes = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf")
        .or_else(|_| std::fs::read(r"C:\Windows\Fonts\arial.ttf"));
    match &bytes {
        Ok(b) => Some(fonts.add(Font::from_bytes(b.clone()))),
        Err(e) => {
            eprintln!(
                "frontend: no system font could be read ({e}) - the menus have no text"
            );
            None
        }
    }
}

/// A text block of the menu (title, list, notice, footer): what it says and how it is drawn.
#[derive(Component, Debug, Clone)]
pub struct MenuText {
    /// The text (the same that headless mode prints: the list with the `>` mark).
    pub text: String,
    /// The lines drawn with the game font (the list without the mark, with brightness).
    pub lines: Vec<Line>,
    /// The `.lmf` font number (0..2).
    pub font: u8,
    /// The tint (multiplies the grey of the glyph).
    pub color: [f32; 3],
    /// Each line centred (`x = 320` in the original) or aligned to the left.
    pub centered: bool,
    /// The block size in original pixels (640×480); `None` without a game font.
    pub size: Option<Vec2>,
    /// The centre of the block in original pixels, when it has a fixed place (the list: `(320,
    /// 240)`).
    pub center: Option<Vec2>,
    /// The top left corner of the block in original pixels (the title `(30, 111)`, the clock `(540,
    /// 120)`…).
    pub corner: Option<Vec2>,
    /// The angle of the title slide ([`slip_step`]); 0 = stopped.
    pub slip: f32,
    /// This frame's shift to the left (original pixels).
    pub deviation: f32,
    /// `corner` is the top right corner (text aligned to the right, `FUN_10012560`).
    pub align_right: bool,
    /// `corner.x` is the middle of the text ("Waiting for Input" at `x = 320`).
    pub to_middle: bool,
}

impl MenuText {
    fn new(text: String, font: u8, color: [f32; 3], centered: bool) -> Self {
        let lines = lines_of(&text);
        MenuText {
            text,
            lines,
            font,
            color,
            centered,
            size: None,
            center: None,
            corner: None,
            slip: 0.0,
            deviation: 0.0,
            align_right: false,
            to_middle: false,
        }
    }
}

/// The lines of a text, all at full brightness.
fn lines_of(text: &str) -> Vec<Line> {
    text.lines().map(Line::full).collect()
}

/// Contents of each block: `(text, lines, font)`.
pub fn show_clock(screen: u8) -> bool {
    !matches!(
        screen,
        frontend::SELECT_CAR
            | frontend::CAR_SETUP
            | frontend::VIEW_CAR
            | frontend::CAR_SETUP_17
            | frontend::CAR_SETUP_7
            | frontend::TELEMETRY
    )
}

/// The drawing of [`crate::trophies`] covers the screen: the trophies 29/34/35 and the *End of
/// Season* notice.
fn covers_the_menus(menus: &Menus) -> bool {
    lm24_engine::trophies::is_trophy(menus.screen) || menus.end_of_season_notice.is_some()
}

fn contents(app: &Application, rol: &ListScroll) -> [(String, Vec<Line>, u8); 10] {
    // Screen 36 has no title, clock or footer ([`only_background`]).
    let border = !only_background(&app.menus) && !covers_the_menus(&app.menus);
    // Screen 21 has the footer, but no title or clock ([`in_progress`]).
    let no_email = crate::email::in_input_box(&app.menus);
    let head = border && !in_progress(&app.menus) && !no_email;
    let title = if head {
        drawn_title(&app.menus)
    } else {
        String::new()
    };
    // Screen 11 (Select Car and Car Setup) has no clock in the original.
    let hour = if head && show_clock(app.menus.screen) {
        location_hour()
    } else {
        String::new()
    };
    // The exit box has its own drawing ([`draw_output_box`]).
    let notice = if is_output_box(&app.menus) {
        String::new()
    } else {
        menu_notice(&app.menus).unwrap_or_default()
    };
    let no_11 = matches!(
        app.menus.screen,
        frontend::SELECT_CAR
            | frontend::CAR_SETUP
            | frontend::CAR_SETUP_ADJUSTMENT
            | frontend::VIEW_CAR
            | frontend::CAR_SETUP_17
            | frontend::CAR_SETUP_7
    );
    // Screen 18 has its own footer per line ([`crate::select_track`]).
    let no_18 = app.menus.screen == frontend::SELECT_TRACK;
    let [left, right] = if border && !no_11 && !no_18 && !no_email {
        // With a gamepad in use (improvement), the footer key becomes the glyph of the button.
        let glyphs = app.menus.options.glyph_family();
        footer_texts(&app.menus).map(|t| crate::glyphs::footer_if(t.to_string(), glyphs))
    } else {
        [String::new(), String::new()]
    };
    let wait = wait_notice(&app.menus)
        .map(str::to_string)
        .or_else(|| replay_notice(&app.menus).map(|(t, _)| t))
        .unwrap_or_default();
    // Screen 22 saving without `replay.rac` does not draw the list (only the notice).
    let without_list_in_22 = app.menus.screen == frontend::REPLAYS && app.menus.replays_without_list();
    let list_font = list_font(&app.menus);
    let [label, name] = name_texts(&app.menus);
    let header = header_20(&app.menus);
    let language = if header.is_empty() {
        language_name(&app.menus)
    } else {
        header
    };
    let language_font = if app.menus.screen == frontend::SAVE_GAME_LIST {
        lmf_text::BIG_FONT
    } else {
        lmf_text::LARGE_FONT
    };
    [
        (title.clone(), lines_of(&title), lmf_text::LARGE_FONT),
        if no_11
            || no_email
            || matches!(app.menus.screen, frontend::LAP_RECORDS | frontend::TELEMETRY)
            || without_list_in_22
        {
            // (38 does not call `FUN_1000d8c0`: it draws no list)
            (String::new(), Vec::new(), list_font)
        } else {
            (
                menu_list(&app.menus),
                list_lines(&app.menus, rol),
                list_font,
            )
        },
        (notice.clone(), lines_of(&notice), lmf_text::LARGE_FONT),
        (hour.clone(), lines_of(&hour), lmf_text::BIG_FONT),
        (left.clone(), lines_of(&left), lmf_text::BIG_FONT),
        (right.clone(), lines_of(&right), lmf_text::BIG_FONT),
        (wait.clone(), lines_of(&wait), lmf_text::LARGE_FONT),
        (label.clone(), lines_of(&label), lmf_text::LARGE_FONT),
        (
            name.clone(),
            lines_of(&name),
            if in_progress(&app.menus) {
                lmf_text::BIG_FONT
            } else {
                lmf_text::LARGE_FONT
            },
        ),
        (language.clone(), lines_of(&language), language_font),
    ]
}

/// Draws the block with the game font into a new image (`None` when the font is missing).
fn text_image(
    t: &MenuText,
    fonts: &MenuFonts,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, Vec2)> {
    let font = fonts.font(t.font)?;
    let block =
        lmf_text::draw_block(font, &t.lines, t.color, t.centered, fonts.bar.as_ref());
    let size = Vec2::new(block.width as f32, block.height as f32);
    let image = Image::new(
        Extent3d {
            width: block.width,
            height: block.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        block.rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    Some((images.add(image), size))
}

/// Creates a text block: with the game font (an image) or, without it, with the system font.
#[allow(clippy::too_many_arguments)]
fn text(
    commands: &mut Commands,
    fonts: &MenuFonts,
    images: &mut Assets<Image>,
    system_font: &Option<Handle<Font>>,
    system_size: f32,
    mut t: MenuText,
) -> Entity {
    let color = Color::srgb(t.color[0], t.color[1], t.color[2]);
    match text_image(&t, fonts, images) {
        Some((h, size)) => {
            t.size = Some(size);
            commands
                .spawn((
                    Node {
                        position_type: if t.center.is_some() || t.corner.is_some() {
                            PositionType::Absolute
                        } else {
                            PositionType::Relative
                        },
                        width: Val::Px(size.x),
                        height: Val::Px(size.y),
                        ..default()
                    },
                    ImageNode {
                        image: h,
                        ..default()
                    },
                    t,
                ))
                .id()
        }
        None => commands
            .spawn((
                Text::new(t.text.clone()),
                TextFont {
                    font: FontSource::Handle(system_font.clone().unwrap_or_default()),
                    font_size: FontSize::Px(system_size),
                    ..default()
                },
                TextColor(color),
                t,
            ))
            .id(),
    }
}

/// Creates the menu UI (2D camera, background, title, list, notice and footer) and returns its
/// entities.
pub fn create_menu(
    commands: &mut Commands,
    fonts: &mut Assets<Font>,
    images: &mut Assets<Image>,
    backgrounds: &mut Backgrounds,
    app: &Application,
) -> MenuUi {
    let scale = app.ui_scale().max(0.1);
    let lmf_fonts = backgrounds
        .package
        .as_ref()
        .map(MenuFonts::from_package)
        .unwrap_or_default();
    let font = system_font(fonts);
    let camera = commands
        .spawn((
            Camera2d::default(),
            Camera {
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            CameraRenderGraph::new(Core2d),
            IsDefaultUiCamera,
        ))
        .id();
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(8.0 * scale),
                padding: UiRect::top(Val::Px(24.0 * scale)),
                ..default()
            },
            // Without an image this is the background (dark, so the text is readable).
            BackgroundColor(Color::srgb(0.05, 0.06, 0.10)),
            MenuRoot,
        ))
        .id();
    let node_background = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
        ))
        .id();
    let scroll = ListScroll::new(&app.menus);
    let [c_title, c_list, c_notice, c_clock, c_left, c_right, c_wait, c_label, c_name, c_language] =
        contents(app, &scroll);
    commands.insert_resource(scroll);
    let list_center = Vec2::from(app.menus.layout().list);
    let mut block =
        |(text, lines, n): (String, Vec<Line>, u8), color, centered, size, center, corner| {
            let mut t = MenuText::new(text, n, color, centered);
            t.lines = lines;
            t.center = center;
            t.corner = corner;
            self::text(commands, &lmf_fonts, images, &font, size * scale, t)
        };
    let title = block(
        c_title,
        TITLE_COLOR,
        false,
        20.0,
        None,
        Some(Vec2::from(TITLE_CORNER)),
    );
    let list = block(
        c_list,
        [1.0, 1.0, 1.0],
        true,
        15.0,
        Some(list_center),
        None,
    );
    let notice = block(c_notice, [1.0, 0.9, 0.6], true, 15.0, None, None);
    let clock = block(
        c_clock,
        [1.0, 1.0, 1.0],
        false,
        12.0,
        None,
        Some(Vec2::from(CLOCK_CORNER)),
    );
    let left_footer = block(
        c_left,
        [1.0, 1.0, 1.0],
        false,
        12.0,
        None,
        Some(Vec2::from(LEFT_FOOTER_CORNER)),
    );
    let right_footer = block(
        c_right,
        [1.0, 1.0, 1.0],
        false,
        12.0,
        None,
        Some(Vec2::from(RIGHT_FOOTER_CORNER)),
    );
    let wait = block(
        c_wait,
        WAIT_COLOR,
        false,
        20.0,
        None,
        Some(Vec2::from(WAIT_CORNER)),
    );
    let name_label = block(
        c_label,
        NAME_COLOR,
        false,
        20.0,
        None,
        Some(Vec2::from(NAME_LABEL_CORNER)),
    );
    let name = block(
        c_name,
        NAME_COLOR,
        false,
        20.0,
        None,
        Some(Vec2::from(NAME_CORNER)),
    );
    let language_name = block(
        c_language,
        [1.0, 1.0, 1.0],
        false,
        20.0,
        None,
        Some(Vec2::from(LANGUAGE_NAME_CORNER)),
    );
    commands
        .entity(language_name)
        .entry::<MenuText>()
        .and_modify(|mut t| {
            t.to_middle = true;
        });
    commands
        .entity(right_footer)
        .entry::<MenuText>()
        .and_modify(|mut t| {
            t.align_right = true;
        });
    commands
        .entity(name_label)
        .entry::<MenuText>()
        .and_modify(|mut t| {
            t.align_right = true;
        });
    commands
        .entity(wait)
        .entry::<MenuText>()
        .and_modify(|mut t| {
            t.to_middle = true;
        });
    // The title slides in (the original compares it with the last title drawn).
    commands
        .entity(title)
        .entry::<MenuText>()
        .and_modify(|mut t| {
            t.slip = std::f32::consts::FRAC_PI_2;
        });
    // The red line: 1 original pixel, full width (in %, so it scales with the window).
    let [r, g, b] = TITLE_LINE_COLOR;
    let title_line = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Percent(TITLE_LINE_Y / 480.0 * 100.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0 / 480.0),
                ..default()
            },
            BackgroundColor(Color::srgb_u8(r, g, b)),
            MenuPiece::TitleLine,
        ))
        .id();
    // The dark footer strip (in %, so it scales with the window).
    let footer_strip = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Percent(FOOTER_STRIP_Y / 480.0 * 100.0),
                width: Val::Percent(100.0),
                height: Val::Percent(FOOTER_STRIP_HEIGHT / 480.0 * 100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, footer_strip_alpha())),
            MenuPiece::Border,
        ))
        .id();
    // Screen 36: the still flags, the video flag, the box, the language arrows and the cursor.
    let mut fixed = Vec::new();
    let mut language_arrows = Vec::new();
    let mut sizes = Vec::new();
    if let Some(package) = backgrounds.package.as_ref() {
        for (i, name) in frontend::FLAGS.iter().enumerate() {
            let Some((h, size)) = sprite_image(package, name, false, images) else {
                continue;
            };
            sizes.push(format!("{name} {}x{}", size[0], size[1]));
            fixed.push(piece_with_image(
                commands,
                h,
                MenuPiece::FixedFlag {
                    language: i as u8,
                    size,
                },
            ));
        }
        for (right, name) in [(false, "arr_l.f24"), (true, "arr_r.f24")] {
            let Some((h, size)) = sprite_image(package, name, true, images) else {
                continue;
            };
            sizes.push(format!("{name} {}x{}", size[0], size[1]));
            language_arrows.push(piece_with_image(
                commands,
                h.clone(),
                MenuPiece::LanguageArrow { right, size },
            ));
            language_arrows.push(piece_with_image(
                commands,
                h,
                MenuPiece::ItemArrow { right, size },
            ));
        }
        println!(
            "frontend: screen 36 - {} flags and {} language arrows from the .pck ({})",
            fixed.len(),
            language_arrows.len(),
            sizes.join(", ")
        );
    }
    let box_ = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb(
                BOX_COLOR[0],
                BOX_COLOR[1],
                BOX_COLOR[2],
            )),
            Visibility::Hidden,
            MenuPiece::Box,
        ))
        .id();
    let flag = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ImageNode::default(),
            Visibility::Hidden,
            MenuPiece::Flag,
        ))
        .id();
    let [r, g, b] = NAME_COLOR;
    let cursor = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            BackgroundColor(Color::srgb(r, g, b)),
            Visibility::Hidden,
            MenuPiece::Cursor,
        ))
        .id();
    // Screen 21 in the order of `FUN_10042150`: the image, the closed cups, the markers, the name
    // box and the arrows.
    let mut progress = Vec::new();
    let hidden = |commands: &mut Commands, piece: ProgressPiece, color: Option<Color>| {
        let mut e = commands.spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Visibility::Hidden,
            piece,
        ));
        match color {
            Some(c) => e.insert(BackgroundColor(c)),
            None => e.insert(ImageNode::default()),
        };
        e.id()
    };
    let image = hidden(commands, ProgressPiece::Image, None);
    // Stretched to the `Node`: `NodeImageMode::Auto` would keep the aspect ratio.
    commands.entity(image).insert(ImageNode {
        image_mode: NodeImageMode::Stretch,
        ..default()
    });
    progress.push(image);
    for &(k, _) in &PROGRESS_CUPS {
        progress.push(hidden(
            commands,
            ProgressPiece::Cup(k),
            Some(Color::BLACK),
        ));
    }
    let marker = backgrounds.package.as_ref().and_then(|package| {
        let sprite = frontend_flows::sprite_per_id(82, frontend_flows::ResourceKind::F24)?;
        sprite_image(package, sprite.name, true, images)
    });
    if let Some((h, _)) = &marker {
        for k in 0..frontend::STAGES {
            let e = hidden(commands, ProgressPiece::Marker(k), None);
            commands.entity(e).insert(ImageNode {
                image: h.clone(),
                ..default()
            });
            progress.push(e);
        }
    }
    let [r, g, b] = NAME_BOX_COLOR;
    let name_box = hidden(commands, ProgressPiece::NameBox, Some(Color::BLACK));
    commands.entity(name_box).insert((
        Node {
            position_type: PositionType::Absolute,
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        BorderColor::all(Color::srgb(r, g, b)),
    ));
    progress.push(name_box);
    if let Some(package) = backgrounds.package.as_ref() {
        for (i, (sprite_id, _)) in FOOTER_21_ARROWS.iter().enumerate() {
            let Some(sprite) =
                frontend_flows::sprite_per_id(*sprite_id, frontend_flows::ResourceKind::F24)
            else {
                continue;
            };
            let Some((lit, off, t)) =
                arrow_images(package, sprite.name, ARROW_21_FORCE, images)
            else {
                continue;
            };
            let size = [t.x as u16, t.y as u16];
            for (h, is_lit) in [(lit, true), (off, false)] {
                let e = hidden(
                    commands,
                    ProgressPiece::Arrow {
                        i,
                        lit: is_lit,
                        size,
                    },
                    None,
                );
                commands.entity(e).insert(ImageNode {
                    image: h,
                    ..default()
                });
                progress.push(e);
            }
        }
    }
    println!(
        "frontend: screen 21 - {} pieces (marker id 82 {})",
        progress.len(),
        marker
            .map(|(_, t)| format!("{}x{}", t[0], t[1]))
            .unwrap_or_else(|| "missing".into())
    );
    // The drawing order: the background first, the rest on top (a later child is drawn above).
    commands.entity(root).add_children(&[node_background]);
    commands.entity(root).add_children(&progress);
    commands.entity(root).add_children(&[
        title_line,
        title,
        list,
        notice,
        clock,
        footer_strip,
        left_footer,
        right_footer,
        wait,
    ]);
    // Screen 36 in the order of `FUN_10046a80`: the flags, the video, the box and the language
    // name.
    commands.entity(root).add_children(&fixed);
    commands
        .entity(root)
        .add_children(&[flag, box_, language_name]);
    commands.entity(root).add_children(&language_arrows);
    commands
        .entity(root)
        .add_children(&[name_label, name, cursor]);
    // The ▲▼ arrows of the list (`.pck` images; placed by `adjust_arrows`).
    let mut arrows = Vec::new();
    if let Some(package) = backgrounds.package.as_ref() {
        for (top, sprite_id) in [(true, 40u16), (false, 41u16)] {
            let Some(sprite) =
                frontend_flows::sprite_per_id(sprite_id, frontend_flows::ResourceKind::F24)
            else {
                continue;
            };
            let Some((normal, off, size)) =
                arrow_images(package, sprite.name, ARROW_OFF_FORCE, images)
            else {
                continue;
            };
            let e = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Px(size.x),
                        height: Val::Px(size.y),
                        ..default()
                    },
                    ImageNode {
                        image: normal.clone(),
                        ..default()
                    },
                    Visibility::Hidden,
                    MenuArrow {
                        top,
                        strip: false,
                        normal,
                        off,
                        size,
                    },
                ))
                .id();
            arrows.push(e);
        }
    }
    // The black bands (under the arrows, over the list).
    let strips: Vec<Entity> = [true, false]
        .into_iter()
        .map(|top| {
            commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        ..default()
                    },
                    BackgroundColor(Color::BLACK),
                    Visibility::Hidden,
                    MenuArrow {
                        top,
                        strip: true,
                        normal: Handle::default(),
                        off: Handle::default(),
                        size: Vec2::ZERO,
                    },
                ))
                .id()
        })
        .collect();
    commands.entity(root).add_children(&strips);
    commands.entity(root).add_children(&arrows);
    // The exit box (`ProcessConfirmBox`): the frame with the black background and the 3 texts.
    let [r, g, b] = BOX_FRAME_COLOR;
    let box_frame = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb_u8(r, g, b)),
            BackgroundColor(Color::BLACK),
            Visibility::Hidden,
            BoxPiece::Border,
        ))
        .id();
    commands.entity(root).add_children(&[box_frame]);
    for i in 0..3 {
        let e = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                ImageNode::default(),
                Visibility::Hidden,
                BoxPiece::Text(i),
            ))
            .id();
        commands.entity(root).add_children(&[e]);
    }
    // The background of screen 0 (the `.pck` image), when known.
    if let Some(h) = backgrounds.handle(images, app.menus.screen) {
        commands.entity(node_background).insert(ImageNode {
            image: h,
            ..default()
        });
    }
    commands.insert_resource(lmf_fonts);
    MenuUi {
        camera,
        root,
        background: node_background,
        title,
        list,
        notice,
        clock,
        left_footer,
        right_footer,
        wait,
        name_label,
        name,
        language_name,
    }
}

/// A piece of screen 36 with an image, hidden until [`draw_name_screen`] places it.
fn piece_with_image(commands: &mut Commands, image: Handle<Image>, piece: MenuPiece) -> Entity {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            ImageNode {
                image: image,
                ..default()
            },
            Visibility::Hidden,
            piece,
        ))
        .id()
}

/// A `.f24` sprite of the `.pck` as an image, with its size in original pixels. With
/// `black_transparent`, black pixels are transparent.
fn sprite_image(
    package: &PckFile,
    name: &str,
    black_transparent: bool,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, [u16; 2])> {
    let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    let (l, a) = (img.width(), img.height());
    let mut rgba = img.to_rgba8(ChannelOrder::Rgb);
    for px in rgba.chunks_exact_mut(4) {
        let black = px[0] < 8 && px[1] < 4 && px[2] < 8;
        px[3] = if black_transparent && black { 0 } else { 255 };
    }
    let h = images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    Some((h, [l as u16, a as u16]))
}

/// A list arrow in the UI: the two images (normal and dimmed) and the size in original pixels.
#[derive(Component, Debug, Clone)]
pub struct MenuArrow {
    pub top: bool,
    /// `true` = the black band at the height of the arrow, not the image: `FUN_1000d8c0` paints it
    /// with `FUN_10013900` before the arrow.
    pub strip: bool,
    pub normal: Handle<Image>,
    pub off: Handle<Image>,
    pub size: Vec2,
}

/// The two images of an arrow of the `.pck` (`arr_up.f24` = id 40, `arr_d.f24` = id 41): normal =
/// opaque copy with black transparent; dimmed = blended with black.
fn arrow_images(
    package: &PckFile,
    name: &str,
    force: u8,
    images: &mut Assets<Image>,
) -> Option<(Handle<Image>, Handle<Image>, Vec2)> {
    let img = F24Image::parse(package.data_of(package.entry(name)?)).ok()?;
    let (l, a) = (img.width(), img.height());
    let normal = img.to_rgba8(ChannelOrder::Rgb);
    let mut off = normal.clone();
    for px in off.chunks_exact_mut(4) {
        // The original's RGB565 "0": the top 5/6/5 bits all zero.
        let black = px[0] < 8 && px[1] < 4 && px[2] < 8;
        px[3] = if black { 0 } else { force };
    }
    let mut new = |rgba| {
        images.add(Image::new(
            Extent3d {
                width: l,
                height: a,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            rgba,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        ))
    };
    let (n, ap) = (new(normal), new(off));
    println!("frontend: arrow {name} ({l}x{a})");
    Some((n, ap, Vec2::new(l as f32, a as f32)))
}

/// The queries of the arrows (without the text blocks, which also have `ImageNode` and `Node`).
pub type MenuArrows<'w, 's> = Query<
    'w,
    's,
    (
        &'static MenuArrow,
        Option<&'static mut ImageNode>,
        &'static mut Node,
        &'static mut Visibility,
    ),
    Without<MenuText>,
>;

/// Puts the arrows where [`list_arrows`] says, at the window scale.
pub fn adjust_arrows(
    arrows: &mut MenuArrows,
    menus: &Menus,
    fonts: &MenuFonts,
    logic_width: f32,
    logic_height: f32,
) {
    let factor = logic_height.max(1.0) / 480.0;
    let factor_x = logic_width.max(1.0) / 640.0;
    let height = fonts
        .font(list_font(menus))
        .map(|f| f.height)
        .unwrap_or(23);
    // Screen 11 (Select Car / Car Setup) has no ↑/↓ list arrows in the original.
    let positions = if matches!(
        menus.screen,
        frontend::SELECT_CAR
            | frontend::CAR_SETUP
            | frontend::CAR_SETUP_ADJUSTMENT
            | frontend::VIEW_CAR
            | frontend::CAR_SETUP_17
            | frontend::CAR_SETUP_7
    ) {
        None
    } else {
        list_arrows(menus, height)
    };
    for (arrow, img, mut node, mut vis) in arrows.iter_mut() {
        let Some(ps) = positions else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let p = ps[if arrow.top { 0 } else { 1 }];
        vis.set_if_neq(Visibility::Inherited);
        if arrow.strip {
            let (top, a) = (Val::Px(p.y as f32 * factor), Val::Px(height as f32 * factor));
            if node.top != top || node.height != a || node.width != Val::Percent(100.0) {
                node.left = Val::Px(0.0);
                node.top = top;
                node.width = Val::Percent(100.0);
                node.height = a;
            }
            continue;
        }
        let h = if p.off {
            &arrow.off
        } else {
            &arrow.normal
        };
        if let Some(mut img) = img {
            if img.image != *h {
                img.image = h.clone();
            }
        }
        let center_x = p.x as f32 + arrow.size.x / 2.0;
        let (esq, top) = (
            Val::Px(center_x * factor_x - arrow.size.x * factor / 2.0),
            Val::Px(p.y as f32 * factor),
        );
        let (l, a) = (
            Val::Px(arrow.size.x * factor),
            Val::Px(arrow.size.y * factor),
        );
        if node.left != esq || node.top != top || node.width != l || node.height != a {
            node.left = esq;
            node.top = top;
            node.width = l;
            node.height = a;
        }
    }
}

/// The text blocks of the menu UI (for [`write_menu`]).
pub type TextBlocks<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut MenuText,
        Option<&'static mut Text>,
        Option<&'static mut ImageNode>,
        &'static mut Node,
    ),
>;

/// Writes the menu texts into the UI entities (title, list, notice and footer): only blocks whose
/// content changed are redrawn.
pub fn write_menu(
    blocks: &mut TextBlocks,
    fonts: &MenuFonts,
    images: &mut Assets<Image>,
    ui: &MenuUi,
    app: &Application,
    rol: &ListScroll,
) {
    let entities = [
        ui.title,
        ui.list,
        ui.notice,
        ui.clock,
        ui.left_footer,
        ui.right_footer,
        ui.wait,
        ui.name_label,
        ui.name,
        ui.language_name,
    ];
    for (entity, (text, lines, font)) in entities.into_iter().zip(contents(app, rol)) {
        let Ok((mut t, text_bevy, image, mut node)) = blocks.get_mut(entity) else {
            continue;
        };
        if entity == ui.left_footer {
            let corner = Some(Vec2::from(left_footer_corner(&app.menus)));
            if t.corner != corner {
                t.corner = corner;
            }
        }
        if entity == ui.wait {
            // The notice of 22 (`0xea1212`, centred on x 320, y 180/240) or *Waiting for Input* of
            // 5.
            let (corner, color) = match replay_notice(&app.menus) {
                Some((_, y)) => ([320.0, y], REPLAY_NOTICE_COLOR),
                None => (WAIT_CORNER, WAIT_COLOR),
            };
            if t.corner != Some(Vec2::from(corner)) {
                t.corner = Some(Vec2::from(corner));
            }
            if t.color != color {
                t.color = color;
                t.font = u8::MAX;
            }
        }
        if entity == ui.language_name {
            // Screen 20 uses this (centred) block for the game header, at (320, 320).
            let corner = Some(Vec2::from(if app.menus.screen == frontend::SAVE_GAME_LIST {
                SAVE_HEADER_CORNER
            } else {
                LANGUAGE_NAME_CORNER
            }));
            if t.corner != corner {
                t.corner = corner;
            }
        }
        if entity == ui.name_label {
            let corner = Some(Vec2::new(NAME_LABEL_CORNER[0], name_y(&app.menus)));
            if t.corner != corner {
                t.corner = corner;
            }
        }
        if entity == ui.name {
            // The name of 21 goes to the red box, with the glyph's own colours; the one of 36 is
            // yellow.
            let (corner, color) = if in_progress(&app.menus) {
                let width = fonts
                    .font(lmf_text::BIG_FONT)
                    .map(|f| f.width(&text))
                    .unwrap_or(0);
                (progress_name_corner(width), [1.0, 1.0, 1.0])
            } else {
                ([NAME_CORNER[0], name_y(&app.menus)], NAME_COLOR)
            };
            if t.corner != Some(Vec2::from(corner)) {
                t.corner = Some(Vec2::from(corner));
            }
            if t.color != color {
                t.color = color;
                t.font = u8::MAX;
            }
        }
        if t.text == text && t.lines == lines && t.font == font {
            continue;
        }
        if entity == ui.title && t.text != text {
            // New title: slides in (`FUN_10014630`).
            t.slip = std::f32::consts::FRAC_PI_2;
        }
        t.text = text;
        t.lines = lines;
        t.font = font;
        if let Some(mut tb) = text_bevy {
            tb.0 = t.text.clone();
        }
        if let Some(mut img) = image {
            if let Some((h, size)) = text_image(&t, fonts, images) {
                let old = std::mem::replace(&mut img.image, h);
                images.remove(&old);
                t.size = Some(size);
                node.width = Val::Px(size.x);
                node.height = Val::Px(size.y);
            }
        }
    }
}

/// The text blocks at the window scale. A block is drawn in original pixels (640×480) and scaled by
/// the window height; its place follows the width and the height.
pub fn adjust_window(blocks: &mut TextBlocks, logic_width: f32, logic_height: f32) {
    let factor = logic_height.max(1.0) / 480.0;
    let factor_x = logic_width.max(1.0) / 640.0;
    for (t, _, _, mut node) in blocks.iter_mut() {
        let Some(size) = t.size else { continue };
        let (l, a) = (Val::Px(size.x * factor), Val::Px(size.y * factor));
        if node.width != l || node.height != a {
            node.width = l;
            node.height = a;
        }
        if let Some(c) = t.corner {
            let left = if t.align_right {
                Val::Px(c.x * factor_x - size.x * factor)
            } else if t.to_middle {
                Val::Px(c.x * factor_x - size.x * factor / 2.0)
            } else {
                Val::Px((c.x - t.deviation) * factor_x)
            };
            let top = Val::Px(c.y * factor);
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
        if let Some(c) = t.center {
            let left = Val::Px(c.x * factor_x - size.x * factor / 2.0);
            let top = Val::Px(c.y * factor - size.y * factor / 2.0);
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
}

// The sound of the menus.

/// The samples of the menu sounds, by id, from `frontend_flows::MENU_SOUNDS` (the id → the `.wav`
/// of the `.pck`).
pub fn menu_sounds_samples(package: &PckFile) -> HashMap<u16, (Vec<i16>, u32)> {
    let mut sounds = HashMap::new();
    for s in frontend_flows::MENU_SOUNDS {
        let Some(entry) = package.entry(s.file) else {
            println!(
                "frontend: the menu sound {} ({}) is not in the .pck",
                s.id, s.file
            );
            continue;
        };
        let sample = SampleBank::parse(package.data_of(entry).to_vec())
            .ok()
            .and_then(|bank| bank_samples(&bank, 0));
        match sample {
            Some(a) => {
                sounds.insert(s.id, a);
            }
            None => println!(
                "frontend: the menu sound {} ({}) is not 16-bit PCM",
                s.id, s.file
            ),
        }
    }
    sounds
}

/// The sound of the menus. The original plays the id's buffer without a position (`FUN_1002ce00`;
/// it returns without playing when the volume is 0). Here each request becomes a voice of a small
/// scene mixed every frame.
#[derive(Resource)]
pub struct MenuSound {
    /// The scene (only the voices of the menu sounds).
    pub scene: Scene,
    /// The output; `None` = mute.
    pub output: Option<lm24_audio_cpal::CpalOutput>,
    sounds: HashMap<u16, (Vec<i16>, u32)>,
    /// How many sounds were played (for the log and the tests).
    pub played: u64,
    /// How many requests had no sample (unknown id or missing `.wav`).
    pub without_sample: u64,
    /// How many requests were silent because *Sound Vol* was `0.0`.
    pub silenced: u64,
    /// The requested device (the device name of screen 2; `None` = the default).
    pub device: Option<String>,
    /// How many times the output was reopened because the device changed.
    pub reopenings: u64,
    /// Is the output really opened? (Not in the tests.)
    with_sign: bool,
}

impl MenuSound {
    /// With the samples and, if `with_sign`, the output `device`; the tests pass `false`.
    pub fn new(
        sounds: HashMap<u16, (Vec<i16>, u32)>,
        with_sign: bool,
        device: Option<&str>,
    ) -> Self {
        let mut scene = Scene::new(Format::FROM_ORIGINAL);
        let output = if with_sign {
            crate::sound::open_sign_node(&mut scene, device)
        } else {
            None
        };
        MenuSound {
            scene,
            output,
            sounds,
            played: 0,
            without_sample: 0,
            silenced: 0,
            device: device.map(str::to_string),
            reopenings: 0,
            with_sign,
        }
    }

    /// The options of screen 2 applied to the menu sound (every frame): *Sound Vol* is the volume
    /// and a new device reopens the output.
    pub fn apply_options(&mut self, o: &frontend::SoundOptions) {
        self.scene.master_volume = o.sound_volume.clamp(0.0, 1.0);
        self.scene.gain_in_heard =
            lm24_data::audio_race::menu_gain(self.scene.master_volume);
        let request = o.device().map(|d| d.name.clone());
        if request.is_some() && request != self.device {
            println!(
                "frontend: the sound device changed {:?} -> {:?}; reopening the output",
                self.device, request
            );
            self.device = request;
            self.reopenings += 1;
            if self.with_sign {
                // The old output is closed (the `Drop` of the stream) before opening the new one.
                self.output = None;
                self.scene.clear();
                self.output = crate::sound::open_sign_node(&mut self.scene, self.device.as_deref());
            }
        }
    }

    /// Plays sound `id` (`Request::Sound`). Returns whether there was a sample.
    pub fn play(&mut self, id: u16) -> bool {
        let Some((samples, rate)) = self.sounds.get(&id) else {
            self.without_sample += 1;
            return false;
        };
        // `FUN_1002ce00`: with *Sound Vol* at 0.0 it returns at once, without playing.
        if self.scene.master_volume == 0.0 {
            self.silenced += 1;
            return true;
        }
        self.played += 1;
        // Without an output no voice is added (nobody would consume it).
        if self.output.is_some() {
            self.scene.join(PlayingVoice::in_heard(
                samples.clone(),
                *rate,
                lm24_data::audio_race::MENU_FREQUENCY,
            ));
        }
        true
    }

    /// One frame of the menu sound: mixes what `dt` needs and hands it to the output.
    pub fn by_frame(&mut self, dt_s: f32) -> usize {
        let Some(output) = self.output.as_mut() else {
            return 0;
        };
        let frames = crate::sound::frame_frames(dt_s, self.scene.format.rate);
        let n = self.scene.play(output, frames, 1);
        self.scene.clear();
        n
    }
}

// The start in the menus and the frontend frame.

/// The start in the menus: fills the lists from the installation and creates the engine's frontend
/// and the menu UI.
pub fn start_frontend(
    mut commands: Commands,
    mut fonts: ResMut<Assets<Font>>,
    mut images: ResMut<Assets<Image>>,
    choice: Res<Choice>,
    mut game: ResMut<Game>,
    profile: Option<Res<crate::profile::PlayerProfile>>,
    (sign, monitores, mut windows): (
        Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
        Query<&bevy::window::Monitor, With<bevy::window::PrimaryMonitor>>,
        Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    ),
) {
    let mut menus = Menus::default();
    // The profile language comes before the career start, because `FUN_1001c7e0` of `frontend_init`
    // already uses it.
    if let Some(ini) = profile.as_deref().and_then(|p| p.read.as_ref()) {
        menus.campaign.language = ini.word_14.min(5) as u8;
        // The end of `FUN_100186d0`: nos. 1, 2, 3 and 6 of the block of 11 `u32`
        // (`+0x20e64/68/6c/78`) go to the saved tuning of the `.sav` (`DAT_1024e198/19c/1a0/1ac`);
        // a `.sav` loaded afterwards replaces it.
        let b = &ini.block;
        menus.campaign.saved_tuning = [b[0], b[1], b[2], b[5]];
    }
    fill_install(&mut menus, &game.runtime.root);
    load_save_in_use(&mut menus, profile.as_deref());
    // The menu texts in the 6 languages (`frontend.dll` of the installation, read only).
    crate::translations::load(&game.runtime.root);
    // The sound devices are the `cpal` outputs (the tests do not query the machine).
    if !cfg!(test) {
        let outputs = lm24_audio_cpal::outputs();
        let (list, standard) = crate::sound::sound_devices(&outputs);
        println!(
            "frontend: {} sound devices (of {} cpal outputs); default {} {:?}",
            list.len(),
            outputs.len(),
            standard,
            list.get(standard).map(|d| d.name.as_str())
        );
        menus.options.sound.devices = list;
        menus.options.sound.device = standard;
    }
    // The wgpu adapter and the monitor modes (the tests do not query the machine).
    let requested = crate::menu_video::requested_resolution();
    let mut video = if cfg!(test) {
        crate::menu_video::MenuVideo::default()
    } else {
        crate::menu_video::MenuVideo::with(
            crate::menu_video::from_machine(sign.as_deref(), &monitores),
            requested,
        )
    };
    video.fill(&mut menus.options);
    // The defaults, with the profile's `lemans.ini` on top, or screen 36 when there is none.
    if let Some(p) = profile.as_deref() {
        println!(
            "{}",
            crate::profile::start(&mut menus, p, &game.runtime.root)
        );
    }
    // `LM24_RES` (the real window size) wins over the profile when it is in the list.
    if let Some(r) = requested {
        if menus.options.mode_list().contains(&r) {
            menus.options.set_resolution(r);
        }
        // With `LM24_RES` (development) the window is that size: windowed.
        menus.options.display_mode = frontend::DisplayMode::Windowed;
    }
    video.after_profile(&mut menus.options);
    video.screen = menus.screen;
    // The window starts with the size of `LM24_RES` (or 640×480); the profile's is applied here.
    let r = menus.options.resolution();
    let mode = menus.options.display_mode;
    let other_window_mode = windows
        .iter()
        .next()
        .is_some_and(|j| crate::menu_video::window_display_mode(j) != mode);
    if (r != game.video.resolution || other_window_mode) && r.is_valid() {
        game.video.resolution = r;
        if let Some(mut j) = windows.iter_mut().next() {
            crate::menu_video::apply_resolution(&mut j, r, mode);
            println!(
                "frontend: start - the window becomes {}x{} ({:?}, profile)",
                r.width, r.height, mode
            );
        }
    }
    println!(
        "frontend: screen 1 - {} adapters, {} modes, mode {} = {}x{}{}",
        menus.options.adapters.len(),
        menus.options.mode_list().len(),
        menus.options.mode,
        menus.options.resolution().width,
        menus.options.resolution().height,
        if menus.options.modes.is_empty() {
            " (fallback: the common resolutions)"
        } else {
            ""
        }
    );
    commands.insert_resource(video);
    // The shortcut preselects the track and the car (the menu can change them with ←/→).
    if let Some(n) = choice.track {
        if let Some(i) = menus.tracks.iter().position(|p| *p == n) {
            menus.track_index = i;
            menus.game.track_number = n;
        }
    }
    if let Some(id) = choice.car_number() {
        if let Some(i) = menus.models.iter().position(|m| *m == id) {
            menus.model_index = i;
            menus.game.player_car = id;
        }
    }
    // `LM24_MENU_SCREEN=<n>` (verification tool): the menu opens directly on that screen.
    if let Some(n) = initial_request_screen(std::env::var("LM24_MENU_SCREEN").ok().as_deref()) {
        menus.go_to(n);
    }
    // `LM24_MENU_WAIT=1` (verification tool): on screen 5, starts already waiting for a key.
    if menus.screen == frontend::SET_KEYS
        && std::env::var("LM24_MENU_WAIT").as_deref() == Ok("1")
    {
        menus.run_step(Input::Confirm);
        println!(
            "frontend: LM24_MENU_WAIT=1 - screen 5 waiting ({:?})",
            menus.waiting_key
        );
    }
    // The menu's output opens on the chosen device (the profile's, or the default).
    let device = menus.options.sound.device().map(|d| d.name.clone());
    let app = Application {
        menus,
        frames: 0,
        races: 0,
    };
    let mut backgrounds = Backgrounds::open(&game.runtime.root);
    let ui = create_menu(&mut commands, &mut fonts, &mut images, &mut backgrounds, &app);
    println!(
        "frontend: starting on screen {} ({}); the menu UI is Bevy UI",
        app.menus.screen,
        app.menus.description().name
    );
    println!(
        "frontend: backgrounds - {} screens with a .pck image, {} without a known background",
        backgrounds.from_pck, backgrounds.without_background
    );
    // The menu sounds (from the same `.pck`); the tests do not open the output.
    let sounds = backgrounds
        .package
        .as_ref()
        .map(menu_sounds_samples)
        .unwrap_or_default();
    let mut sound = MenuSound::new(sounds, !cfg!(test), device.as_deref());
    sound.apply_options(&app.menus.options.sound);
    println!(
        "frontend: menu sounds - {} samples from the .pck; output {}",
        sound.sounds.len(),
        if sound.output.is_some() {
            "on the device"
        } else {
            "MUDA"
        }
    );
    commands.insert_resource(sound);
    commands.insert_resource(backgrounds);
    commands.insert_resource(AppMenus(app));
    commands.insert_resource(ui);
}

/// The screen asked for by `LM24_MENU_SCREEN`: a number 0..49 that is not a multiplayer screen.
pub fn initial_request_screen(value: Option<&str>) -> Option<u8> {
    let v = value?.trim();
    match v.parse::<u8>() {
        Ok(n)
            if (n as usize) < frontend::SCREEN_NUMBER
                && !frontend::MULTIPLAYER_SCREENS.contains(&n) =>
        {
            Some(n)
        }
        _ => {
            println!("frontend: LM24_MENU_SCREEN={v} ignored (0..49, without the multiplayer ones)");
            None
        }
    }
}

/// One frame of the frontend: reads the keyboard, runs the engine's update and refreshes the UI.
/// When the engine opens the door to the race, the phase changes and the menu UI goes away.
#[allow(clippy::too_many_arguments)]
/// The character that a pressed key sends to screen 36 (the original's `FUN_100267b0`, a
/// `ToAsciiEx`).
pub fn key_char(ev: &bevy::input::keyboard::KeyboardInput) -> Option<char> {
    use bevy::input::keyboard::Key;
    if ev.state != bevy::input::ButtonState::Pressed {
        return None;
    }
    match &ev.logical_key {
        Key::Backspace => Some('#'),
        Key::Enter => Some('^'),
        // Esc in `FUN_100267b0` (scancode 1) is `'!'`.
        Key::Escape => Some('!'),
        Key::Space => Some(' '),
        Key::Character(s) => s.chars().next(),
        _ => None,
    }
}

/// The whole milliseconds of this frame for the frontend clocks, keeping the fraction for the next
/// one.
pub(crate) fn frame_ms(rest: &mut f32, dt: f32) -> u32 {
    let t = *rest + dt.max(0.0) * 1000.0;
    let ms = t.floor();
    *rest = t - ms;
    ms as u32
}

/// The `1/60 s` steps that fit in the accumulated time (the rest stays for the next frame).
pub(crate) fn screen_18_fixed_steps(accumulated: &mut f32, dt: f32) -> Vec<f32> {
    const STEP: f32 = 1.0 / 60.0;
    *accumulated = (*accumulated + dt.max(0.0)).min(6.0 * STEP);
    let mut v = Vec::new();
    while *accumulated >= STEP {
        *accumulated -= STEP;
        v.push(STEP);
    }
    v
}

pub fn frontend_step(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    mut output: MessageWriter<AppExit>,
    mut images: ResMut<Assets<Image>>,
    mut backgrounds: ResMut<Backgrounds>,
    mut frontend: ResMut<AppMenus>,
    mut choice: ResMut<Choice>,
    mut phase: ResMut<Phase>,
    ui: Res<MenuUi>,
    mut blocks: TextBlocks,
    lmf_fonts: Res<MenuFonts>,
    mut nodes: Query<&mut ImageNode, (Without<MenuText>, Without<MenuArrow>)>,
    (window, mut arrows, mut scroll): (
        Query<&Window, With<bevy::window::PrimaryWindow>>,
        MenuArrows,
        ResMut<ListScroll>,
    ),
    (time, mut sound, mut map, profile, mut accumulated_18, mut clocks, controller, mut controller_map, steering_wheel): (
        Res<Time>,
        Option<ResMut<MenuSound>>,
        ResMut<crate::input::RaceMap>,
        Option<Res<crate::profile::PlayerProfile>>,
        Local<f32>,
        Local<(f32, f32)>,
        Option<Res<crate::controller::ControllerOn>>,
        Option<ResMut<crate::controller::ControllerMap>>,
        Option<Res<crate::steering_wheel::SteeringWheelOn>>,
    ),
    mut written: MessageReader<bevy::input::keyboard::KeyboardInput>,
) {
    // The screen at the start of the frame: the background is compared with it, because the screen
    // can change below.
    let frame_screen = frontend.0.menus.screen;
    let mut save_requests: Vec<Request> = Vec::new();
    let mut input = keyboard_input(&keys);
    // The gamepad (improvement): × confirms, ○ goes back, the d-pad and the stick move.
    if input == Input::Nothing {
        if let Some(c) = controller.as_deref() {
            input = c.menus_input();
        }
    }
    // Line 0 of screen 3 (improvement): the keyboard and the connected gamepad, in the original's
    // order.
    sync_controls(&mut frontend.0.menus.options, controller.as_deref());
    // The footer glyphs follow the last device used.
    let glyphs = controller.as_deref().is_some_and(|c| c.in_use);
    if frontend.0.menus.options.controller_glyphs != glyphs {
        frontend.0.menus.options.controller_glyphs = glyphs;
    }
    // `LM24_AUTO_FINISH=<s>` (verification tool): the [`PLAN`] is fed one step per frame.
    if std::env::var_os("LM24_AUTO_FINISH").is_some() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static PLANE_STEP: AtomicUsize = AtomicUsize::new(0);
        let i = PLANE_STEP.load(Ordering::Relaxed);
        if i < PLAN.len() {
            input = PLAN[i].input;
            PLANE_STEP.store(i + 1, Ordering::Relaxed);
        }
    }
    // Screen 36, phase 2 (typing the name): the keys reach the engine as characters.
    let writing =
        frontend.0.menus.screen == frontend::PLAYER_NAME && frontend.0.menus.writing_name;
    let chars: Vec<char> = written.read().filter_map(key_char).collect();
    // The name of the save (screen 20): characters as on 36, without navigation.
    if writing_save(&frontend.0.menus) {
        input = Input::Nothing;
        for c in &chars {
            save_requests.extend(frontend.0.menus.written_char(*c));
            println!(
                "frontend: screen 20 - character {c:?}, name {:?}",
                frontend.0.menus.save_name
            );
        }
    }
    // The name of the replay (screen 22): only the characters; Enter and Esc arrive as `input`.
    if writing_replay(&frontend.0.menus) {
        for c in chars.iter().filter(|c| !matches!(c, '^' | '!')) {
            frontend.0.menus.written_char(*c);
            println!(
                "frontend: screen 22 - character {c:?}, name {:?}",
                frontend.0.menus.save_name
            );
        }
    }
    if writing {
        input = Input::Nothing;
        for c in chars {
            frontend.0.menus.written_char(c);
            println!(
                "frontend: screen 36 - character {c:?}, name \"{}\", screen {}",
                frontend.0.menus.player_name, frontend.0.menus.screen
            );
        }
    }
    // Screen 5 waiting for a key (*Waiting for Input*): the pressed key goes to the action.
    let waiting = frontend.0.menus.waiting_key.is_some();
    // The gamepad map (improvement): the capture reads the gamepad; only the keyboard's `Esc`
    // cancels.
    let edit_steering_wheel = frontend.0.menus.options.edit_steering_wheel();
    if waiting && (edit_steering_wheel || frontend.0.menus.options.edit_controller()) {
        if keys.just_pressed(KeyCode::Escape) {
            input = Input::Return;
        } else {
            input = Input::Nothing;
            let action = frontend.0.menus.waiting_key.unwrap_or(0);
            let played = if edit_steering_wheel {
                steering_wheel.as_deref().and_then(|v| v.played_binding(action))
            } else {
                controller.as_deref().and_then(|c| c.played_binding(action))
            };
            if let Some(l) = played {
                frontend.0.menus.captured_key(l);
                println!("frontend: screen 5 - gamepad {l:?} for action {action}");
            }
        }
    } else if waiting && input != Input::Return {
        input = Input::Nothing;
        if let Some(sc) = key_to_capture(&keys) {
            let action = frontend.0.menus.waiting_key.unwrap_or(0);
            frontend
                .0
                .menus
                .captured_key(lm24_engine::input::Binding::Key(sc));
            println!(
                "frontend: screen 5 - key 0x{sc:02X} ({}) for action {action}",
                frontend::scancode_name(sc)
            );
        }
    }
    // The duration: the `L` key goes through no limit → 12 min → 24 h.
    if !waiting
        && !writing
        && !writing_save(&frontend.0.menus)
        && !writing_replay(&frontend.0.menus)
        && keys.just_pressed(KeyCode::KeyL)
    {
        let d = frontend.0.menus.game.duration.next();
        frontend.0.menus.game.duration = d;
        write_menu(
            &mut blocks,
            &lmf_fonts,
            &mut images,
            &ui,
            &frontend.0,
            &scroll,
        );
        println!(
            "frontend: race duration -> {} ({} laps with the reference lap of {} s)",
            d.label(),
            d.laps(crate::race::REFERENCE_S_LAP),
            crate::race::REFERENCE_S_LAP
        );
    }
    let before = ScreenState::from(&frontend.0.menus);
    // ←/→ held (not only tapped): the volume bars of screen 2 move 0.01 per step.
    let (mut left, mut right) = loaded_arrows(&keys);
    if let Some(c) = controller.as_deref() {
        let (e, d) = c.loaded_arrows();
        left |= e;
        right |= d;
    }
    let notice_before = frontend.0.menus.end_of_season_notice;
    let mut requests = frontend.0.step_with_keys(input, left, right);
    // The *End of Season* notice (5 s, `timeGetTime`): at the end it goes to 13 (before `after`,
    // for the background).
    requests.extend(
        frontend
            .0
            .menus
            .advance_end_of_season_notice(time.delta_secs()),
    );
    let notice_now = frontend.0.menus.end_of_season_notice;
    if notice_before.is_some() != notice_now.is_some() {
        match notice_before {
            None => println!("frontend: End of Season notice opened"),
            Some(t) => println!("frontend: End of Season notice closed at {t:.2} s"),
        }
    }
    let after = ScreenState::from(&frontend.0.menus);
    let changed = before != after;
    // The *CD Drive* line (improvement): the drives with a music CD, queried when entering the
    // screen.
    if before.screen != after.screen && after.screen == frontend::SOUND_OPTIONS && !cfg!(test) {
        let l = crate::music::readers_with_audio_strips();
        println!("music: CD drives with audio tracks: {l:?}");
        frontend.0.menus.options.sound.cd_readers = l;
    }
    // On entering 13: the title drawn, the selection and the unread e-mails.
    if before.screen != after.screen {
        if let Some(l) = line_r_fe13(&frontend.0.menus) {
            println!("{l}");
        }
    }
    if input != Input::Nothing || changed {
        println!(
            "{}",
            step_line(frontend.0.frames, input, &before, &after, &requests)
        );
    }
    // The track turn of screen 18 (the track changes halfway).
    let track_before = frontend.0.menus.game.track_number;
    let turned = frontend.0.menus.track_animation.direction != 0;
    // In fixed 1/60 s steps: the original's count (`255 / (2·fps)` truncated to an integer) would
    // depend on the frame rate.
    for dt in screen_18_fixed_steps(&mut accumulated_18, time.delta_secs()) {
        frontend.0.menus.advance_track(dt);
    }
    {
        let m = &frontend.0.menus;
        if m.game.track_number != track_before && m.screen == frontend::SELECT_TRACK {
            println!(
                "select track: halfway through the turn changed {} -> {} ({}), position {}/{}, time {:?}",
                track_before,
                m.game.track_number,
                frontend::track_name(m.game.track_number),
                m.track_index + 1,
                m.tracks.len(),
                m.game.hour_and_minutes()
            );
        }
        if turned && m.track_animation.direction == 0 {
            println!(
                "select track: turn finished (name at {})",
                m.track_animation.name_force
            );
        }
    }
    // The 1 s of an accepted code (the jump to 9/12/41 only comes after the flash).
    let _ = frontend.0.menus.advance_code(time.delta_secs());
    // The corner animation of screen 21 moves with the real time of this frame.
    let animated = frontend.0.menus.progress_animation.direction != 0;
    frontend.0.menus.advance_progress(time.delta_secs());
    // The clocks in ms (the fraction goes to the next frame) and the accumulator of the fixed
    // steps.
    let (rest_ms, list_accumulated) = &mut *clocks;
    let ms = frame_ms(rest_ms, time.delta_secs());
    // The *New Car Available* page of screen 4 lasts 11 s.
    let _ = frontend.0.menus.advance_new_car(ms);
    // The clock of the "New Cup Available" notice of screen 10.
    frontend
        .0
        .menus
        .advance_new_cup_notice(ms);
    // The rotation of the carousel of 26 (text alpha).
    frontend.0.menus.advance_26(time.delta_secs());
    // The blink clock (ms) of the "New Car Available" notice of page 0 of 4.
    frontend
        .0
        .menus
        .advance_new_car_notice(ms);
    if animated && frontend.0.menus.progress_animation.direction == 0 {
        let m = &frontend.0.menus;
        println!(
            "frontend: screen 21 stopped at corner {} (origin {:?})",
            m.progress_cursor,
            m.progress_origin()
        );
    }
    // Screen 38: the slide between modes and classes moves with real time.
    frontend.0.menus.advance_records(time.delta_secs());
    // Screen 33: the blink, the exit of the left panel and the curtain of the right one.
    frontend.0.menus.advance_telemetry(time.delta_secs());
    // Screen 20 compares a new name with the *Empty* of the current language (`DrawSaveGameMenu`).
    let empty = crate::translations::translate("Empty", frontend.0.menus.options.language);
    if frontend.0.menus.empty_in_language != empty {
        frontend.0.menus.empty_in_language = empty;
    }
    // The scrolling of the list in fixed 1/60 s steps (16 ms), like screen 18.
    let dt_ms = 16;
    let h_list = lmf_fonts
        .font(list_font(&frontend.0.menus))
        .map(|f| f.height)
        .unwrap_or(23);
    let direction_before = scroll.direction;
    for _ in screen_18_fixed_steps(list_accumulated, time.delta_secs()) {
        scroll.run_step(&frontend.0.menus, h_list, dt_ms);
    }
    if scroll.direction != direction_before {
        println!(
            "frontend: list scroll {} (shown sel {}, offset {}, dt {dt_ms} ms, h {h_list})",
            match scroll.direction {
                -1 => "starts going up",
                1 => "starts going down",
                _ => "finished",
            },
            scroll.sel,
            scroll.deviation()
        );
    }
    if let Ok((mut t, _, _, _)) = blocks.get_mut(ui.list) {
        let y = frontend.0.menus.layout().list[1] + scroll.deviation() as f32;
        if let Some(c) = t.center.as_mut() {
            c.y = y;
        }
    }
    // Every frame: the clock changes every second (blocks that do not change are skipped).
    write_menu(
        &mut blocks,
        &lmf_fonts,
        &mut images,
        &ui,
        &frontend.0,
        &scroll,
    );
    // The title slide (one step per frame, as in `FUN_10014630`).
    for (mut t, _, _, _) in blocks.iter_mut() {
        if t.slip > 0.0 || t.deviation != 0.0 {
            let (deviation, angle) = slip_step(t.slip, dt_ms);
            t.deviation = deviation as f32;
            t.slip = angle;
        }
    }
    // The text at the window scale (read every frame, in case the window changes).
    if let Some(j) = window.iter().next() {
        let [l, a] = menus_area(j);
        adjust_window(&mut blocks, l, a);
        adjust_arrows(&mut arrows, &frontend.0.menus, &lmf_fonts, l, a);
    }
    if after.screen != frame_screen {
        // The background changes with the screen (the `.f24` of the `.pck`); without an image it
        // stays dark.
        if let Some(h) = backgrounds.handle(&mut images, after.screen) {
            if let Ok(mut node) = nodes.get_mut(ui.background) {
                node.image = h;
            } else {
                commands.entity(ui.background).insert(ImageNode {
                    image: h,
                    ..default()
                });
            }
        }
    }
    // *Sound Vol* and the device of screen 2 in the menu sound (before playing the requests).
    if let Some(s) = sound.as_mut() {
        s.apply_options(&frontend.0.menus.options.sound);
    }
    save_requests.extend(requests.iter().cloned());
    let requests = save_requests;
    // The time of the pop-up message (3 s); the one of a "save and exit" asks for `Exit` on
    // closing.
    let mut requests = requests;
    requests.extend(
        frontend
            .0
            .menus
            .message_step(ms),
    );
    // The demonstration counter (`FUN_1001a070`): the update (`FUN_1001bad0`) resets it while a key
    // is held.
    {
        use bevy::input::keyboard::KeyCode as K;
        if keys.any_pressed([K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight])
            || keys.just_pressed(K::Enter)
            || keys.just_pressed(K::NumpadEnter)
        {
            frontend.0.menus.had_input_in_frontend();
        }
        let demo = frontend
            .0
            .menus
            .count_stopped_time(ms);
        if !demo.is_empty() {
            println!("demonstration: 120 s idle in the main menu -> the attract mode (kind 8)");
        }
        requests.extend(demo);
    }
    // Screen 28: which *Load* entries exist (on entering, `FUN_1003f130`) and the chosen one
    // (`FUN_1003eb20`).
    if requests.contains(&Request::ChangedFromScreen(frontend::SELECT_MODE)) {
        let name = frontend.0.menus.current_save_name.clone();
        frontend.0.menus.snapshots_le_mans = [0, 1]
            .map(|m| crate::save_game::recorded_race(profile.as_deref(), &name, m).is_some());
    }
    let mut resume = None;
    if let Some(m) = requests.iter().find_map(|p| match p {
        Request::ResumeLeMans(m) => Some(u32::from(*m)),
        _ => None,
    }) {
        let name = frontend.0.menus.current_save_name.clone();
        resume = crate::save_game::recorded_race(profile.as_deref(), &name, m)
            .and_then(|c| std::fs::read(c).ok());
        let r = frontend.0.menus.resumed_le_mans(resume.as_deref());
        println!(
            "24 Hours: resume {name} (mode {m}): {}",
            if r.is_empty() { "NO" } else { "yes" }
        );
        requests.extend(r);
    }
    let mut responses = Vec::new();
    let mut loadings = Vec::new();
    let mut off = Vec::new();
    let mut read_replays = None;
    let mut kept_replays = Vec::new();
    let mut reread_games = false;
    let mut headers = Vec::new();
    for p in &requests {
        match p {
            Request::ReadGames => reread_games = true,
            Request::ReadGameHeader(name) => headers.push(name.clone()),
            Request::ReadReplays(mode) => read_replays = Some(*mode),
            Request::KeepReplay { name, replace } => {
                let r = crate::replays::keep(profile.as_deref(), name, replace.as_deref());
                match &r {
                    Ok(c) => println!("frontend: replay saved to {}", c.display()),
                    Err(e) => println!("frontend: replay NOT saved ({name}) - {e}"),
                }
                kept_replays.push(r.is_ok());
            }
            Request::SeeReplay { race, file } => {
                // TODO: the playback (`FUN_1003f8f0` sets the session and `+0x1c = 3`; the race of
                // the `.exe` plays it). Here only the header is read and shown.
                match crate::replays::header(profile.as_deref(), *race, file) {
                    Ok(s) => println!(
                        "frontend: view replay {file} - track {} kind {} cars {} (TODO: the playback)",
                        s.track, s.session_kind, s.n_cars
                    ),
                    Err(e) => println!("frontend: view replay {file} - {e}"),
                }
            }
            Request::LoadNamed(name) => loadings.push(name.clone()),
            Request::EraseNamed(name) => {
                let r = crate::save_game::erase(profile.as_deref(), name);
                match &r {
                    Ok(()) => println!("frontend: game deleted ({name})"),
                    Err(e) => println!("frontend: NOT deleted ({name}) - {e}"),
                }
                off.push((name.clone(), r.is_ok()));
            }
            Request::SaveAs(name) => {
                let r = crate::save_game::save(profile.as_deref(), &frontend.0.menus, name);
                match &r {
                    Ok(c) => {
                        println!("frontend: game saved to {}", c.display());
                        // `DrawSaveGameMenu` moves (`default`) or copies the `.lma`/`.lmp` files to
                        // the name of the save.
                        let n = crate::save_game::update_snapshots(
                            profile.as_deref(),
                            &frontend.0.menus.current_save_name,
                            name,
                        );
                        println!(".lma/.lmp snapshots copied: {n}");
                    }
                    Err(e) => println!("frontend: NOT saved ({name}) - {e}"),
                }
                responses.push((name.clone(), r.is_ok()));
            }
            Request::OpenRace => {
                frontend.0.menus.frontend_exit_easy();
                *choice = Choice {
                    track: Some(frontend.0.menus.game.track_number),
                    // In the demonstration (kind 8) there is no player car (`DAT_004bd988 = 0`):
                    // `Race::player` only holds the car the camera follows.
                    car: car_name(if frontend.0.menus.game.session_kind == 8 {
                        frontend.0.menus.game.grid.cars[0]
                    } else {
                        frontend.0.menus.game.player_car
                    }),
                    from_menu: true,
                    duration: frontend.0.menus.game.duration,
                    automatic: frontend.0.menus.game.adjustments.box_
                        == lm24_engine::frontend::Transmission::Automatic,
                    race_options: frontend_race_options(&frontend.0.menus.game),
                    sky_index: frontend_sky_index(&frontend.0.menus.game),
                    hd_sky: frontend.0.menus.options.detail.hd_sky,
                    max_draw_distance: frontend.0.menus.options.detail.max_draw_distance,
                    car_detail: frontend.0.menus.options.detail.value(lm24_engine::frontend::CAR_DETAIL),
                    grid: Some(crate::race::FrontendGrid::from_game(
                        &frontend.0.menus.game,
                    )),
                };
                // The keys of screen 5 go to the race.
                *map = crate::input::RaceMap(frontend.0.menus.options.control_list.clone());
                // The gamepad map (improvement): what screen 5 edited.
                if let Some(m) = controller_map.as_deref_mut() {
                    m.0 = frontend.0.menus.options.controller_controls.clone();
                }
                println!(
                    "frontend: the key map of the race -> {}",
                    map_text(&map.0)
                );
                // The device and the volumes of screen 2 go to the race.
                let sound_options =
                    crate::sound::RaceSoundOptions::from_options(&frontend.0.menus.options.sound);
                println!("frontend: the sound of the race -> {sound_options:?}");
                commands.insert_resource(sound_options);
                // The session kind and the track, for the openings and the `.rec`.
                commands.insert_resource(crate::branch_binding::RaceSession {
                    session_kind: frontend.0.menus.game.session_kind as i32,
                    track: frontend.0.menus.game.track_number,
                    driver_name: crate::branch_binding::name_16(
                        &frontend.0.menus.player_name,
                    ),
                    rec_base: frontend.0.menus.game.record_base(),
                    rec_class: choice.car_number().and_then(|n| {
                        crate::race_hud::record_class(
                            frontend.0.menus.game.record_base(),
                            n,
                        )
                    }),
                });
                // The 24 Hours are saved in the pits and resumed on screen 28.
                let game = &frontend.0.menus.game;
                if game.session_kind == 5 {
                    commands.insert_resource(crate::recorded_race::RecordableRace {
                        header: game.race_header(),
                        path: crate::save_game::save_folder(profile.as_deref()).join(
                            crate::save_game::race_name(
                                &frontend.0.menus.current_save_name,
                                game.mode_le_mans,
                            ),
                        ),
                        resume: resume.take(),
                    });
                } else {
                    commands.remove_resource::<crate::recorded_race::RecordableRace>();
                }
                // The branches of the previous race (replays, opening, name) are not carried over.
                commands.remove_resource::<crate::branch_binding::BranchesInRace>();
                // The original writes `lemans.ini` at the end of `frontend_exit`.
                if let Some(p) = profile.as_deref() {
                    crate::profile::save_and_say(p, &frontend.0.menus, "open the race");
                }
                *phase = Phase::RunningMounting;
                // The menu UI goes away (the race brings its own camera and HUD).
                commands.entity(ui.camera).despawn();
                commands.entity(ui.root).despawn();
                // The menu sound closes (the race opens its own `sound::Sound`).
                commands.remove_resource::<MenuSound>();
                let (h, m) = frontend.0.menus.game.hour_and_minutes();
                println!(
                    "frontend: THE DOOR TO THE RACE OPENED - track {} car {} (session kind {}, time {h:02}:{m:02}); mounting the scene on the next frame",
                    choice.track.unwrap_or(0),
                    choice.car,
                    frontend.0.menus.game.session_kind,
                );
            }
            Request::Exit => {
                println!("frontend: the menu asked to EXIT the game");
                output.write(AppExit::Success);
            }
            // The menu sound (ids 11..15 of the `.pck`) plays in `MenuSound`.
            Request::Sound(id) => {
                let was_played = sound.as_mut().is_some_and(|s| s.play(*id));
                if !was_played {
                    println!("frontend: menu sound requested (id {id}) - no sample");
                }
            }
            Request::Video(v) => println!("frontend: menu video requested ({v}) - not played"),
            Request::Message(n) => println!(
                "frontend: pop-up message {n} ({})",
                MESSAGES[(*n).min(MESSAGES.len() - 1)]
            ),
            _ => {}
        }
    }
    for (name, ok) in off {
        frontend.0.menus.cleared(&name, ok);
    }
    // Screen 22 opened: reads the folders (the original's `FindFirstFileA`, on the first frame).
    if let Some(mode) = read_replays {
        let files = crate::replays::list(profile.as_deref(), mode);
        let has = crate::replays::has_to_keep(profile.as_deref());
        let empty = crate::translations::translate("Empty", frontend.0.menus.options.language);
        println!(
            "frontend: screen 22 ({mode:?}) - {} file(s), replay.rac {}",
            files.len(),
            if has { "exists" } else { "does not exist" }
        );
        frontend.0.menus.set_replays(&files, has, &empty);
    }
    for ok in kept_replays {
        for p in frontend.0.menus.kept_replay(ok) {
            if let Request::Message(n) = p {
                println!(
                    "frontend: message {n} ({})",
                    MESSAGES[n.min(MESSAGES.len() - 1)]
                );
            }
        }
    }
    // Screen 20 opened: reads the folder again and asks for the header of the selection.
    let mut responses_20 = Vec::new();
    if reread_games {
        let games = crate::save_game::saved_games(profile.as_deref());
        responses_20.extend(frontend.0.menus.set_games(games));
    }
    for p in &responses_20 {
        if let Request::ReadGameHeader(name) = p {
            headers.push(name.clone());
        }
    }
    for name in headers {
        let c = crate::save_game::game_header(profile.as_deref(), &name);
        let m = &mut frontend.0.menus;
        println!(
            "screen 20 mode {:?} games {} sel {} header {:?}",
            m.save_mode,
            m.saved_games.len(),
            m.block().selected,
            c
        );
        m.set_header(c);
    }
    for name in loadings {
        let c = crate::save_game::load(profile.as_deref(), &name);
        match &c {
            Ok(c) => println!("frontend: game loaded ({name}) - {}", c.summary()),
            Err(e) => println!("frontend: NOT loaded ({name}) - {e}"),
        }
        frontend.0.menus.loaded(&name, c.ok());
    }
    for (name, ok) in responses {
        for p in frontend.0.menus.saved(&name, ok) {
            if let Request::Message(n) = p {
                println!(
                    "frontend: message {n} ({})",
                    MESSAGES[n.min(MESSAGES.len() - 1)]
                );
            }
        }
    }
    // The menu sound: mixes what this frame needs (the sounds requested above are included).
    if let Some(s) = sound.as_mut() {
        s.by_frame(time.delta_secs());
    }
}

// The return from the race to the menus.

/// The return of the cup race to `Menus` (session kinds 1/2): stores the result, marks *Re-Race*
/// and chooses the next screen.
pub fn cup_return(menus: &mut Menus, position: u8) -> Vec<Request> {
    if !matches!(menus.game.session_kind, 1 | 2) {
        return Vec::new();
    }
    menus.after_cup_race(position)
}

/// `RaceFrame` asked to leave (`P::ExitToFrontend` / `P::Teardown`): the same path as
/// [`return_to_menus`].
#[derive(Resource, Default)]
pub struct ReturnRequest;

/// The root entities that already existed when the door to the race opened (the window, the
/// monitor, the gamepad…): the return must not delete them.
#[derive(Resource, Default)]
pub struct RootsBeforeRace(pub std::collections::HashSet<Entity>);

/// Stores [`RootsBeforeRace`] on the first frame of [`Phase::RunningMounting`], before the loading
/// screen is created.
pub fn guard_roots_before_race(
    mut commands: Commands,
    phase: Res<Phase>,
    already: Option<Res<RootsBeforeRace>>,
    roots: Query<Entity, Without<ChildOf>>,
) {
    if *phase != Phase::RunningMounting || already.is_some() {
        return;
    }
    let r: std::collections::HashSet<Entity> = roots.iter().collect();
    println!("return: {} roots kept from before the race", r.len());
    commands.insert_resource(RootsBeforeRace(r));
}

/// What sends the race back to the menus: only the end of the session (`RaceFrame` asked for
/// `ExitToFrontend`).
pub fn must_return(request: bool, _from_menu: bool, _session_kind: u32, meta: bool) -> bool {
    let _ = meta;
    request
}

/// The race ended → back to the menus (the `frontend_init` after the session): stores the results,
/// closes the door, removes the race scene and creates the menu UI and sound again.
#[allow(clippy::too_many_arguments)]
pub fn return_to_menus(
    mut commands: Commands,
    request: Option<Res<ReturnRequest>>,
    before: Option<Res<RootsBeforeRace>>,
    race: Option<Res<crate::Race>>,
    choice: Res<Choice>,
    mut phase: ResMut<Phase>,
    frontend: Option<ResMut<AppMenus>>,
    backgrounds: Option<ResMut<Backgrounds>>,
    mut fonts: ResMut<Assets<Font>>,
    mut images: ResMut<Assets<Image>>,
    drawing: Option<Res<crate::drawing_bevy::FrameDrawing>>,
    (profile, race_event): (
        Option<Res<crate::profile::PlayerProfile>>,
        Option<Res<crate::recorded_race::RecordableRace>>,
    ),
    roots: Query<
        Entity,
        (
            Without<ChildOf>,
            Without<Window>,
            Without<bevy::window::Monitor>,
            // In Bevy 0.20 resources are root entities too (`IsResource`): they must not be
            // deleted.
            Without<bevy::ecs::resource::IsResource>,
        ),
    >,
) {
    let (Some(race), Some(mut frontend), Some(mut backgrounds)) = (race, frontend, backgrounds) else {
        return;
    };
    let request = request.is_some();
    if !must_return(
        request,
        choice.from_menu,
        frontend.0.menus.game.session_kind,
        race.0.phase() == crate::laps::RacePhase::Meta,
    ) {
        return;
    }
    // The door to the race closes (`structure+0x1c = 0`): with `Door::Race` the menu engine ignores
    // the input.
    frontend.0.finish_race();
    // The race's `0x6eae14` is the frontend's `+0x20e60` (the same memory): the next race inherits
    // it.
    if let Some(d) = &drawing {
        let e14 = d.rain_class();
        frontend.0.menus.game.rain_race_end(u32::from(e14));
        println!("return: +0x20e60 = 0x6eae14 of the race = {e14}");
    }
    // The `frontend_init` of the return (`+0x18 != 0`): `srand(time(0))` and the `rand()` of the
    // loading screen.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32);
    frontend.0.menus.game.seed_return_to_frontend(now);
    // `frontend_init` (`0x10019e3c`): the demonstration counter goes back to 0.
    frontend.0.menus.zero_demo_counter(false);
    println!(
        "frontend_init (return): srand({now}), loading screen load{}",
        frontend.0.menus.game.loading_screen
    );
    // The name screen may have written a new `.rec` in the profile: 38/39 read them again.
    frontend.0.menus.track_records = read_records(&lm24_core::game_dir::root());
    // `+0x20d44` is the same memory as the engine's `DAT_006eacf8`: the finishing order.
    for (p, number) in race.0.arrival.order_6eacf8.iter().enumerate() {
        if let (Some(n), Some(e)) = (number, frontend.0.menus.game.grid.start_order.get_mut(p)) {
            *e = *n;
        }
    }
    // The position comes from the order itself, as in `FUN_1001fed0`/`FUN_1001fc30`.
    let position = frontend.0.menus.place_by_order();
    println!(
        "return: order +0x20d44 {:?}, player {}, position {position}",
        &frontend.0.menus.game.grid.start_order[..8],
        frontend.0.menus.game.player_car
    );
    let mut requests = cup_return(&mut frontend.0.menus, position);
    // The menu build of `frontend_init` (`FUN_10025e80`): the text of item 0 of screen 24.
    frontend.0.menus.build_24_text(true);
    // Kinds 3/4: the championship branch of `frontend_init` (`FUN_100196a0` → `FUN_10022e20`).
    let arrival = frontend.0.menus.game.grid.start_order;
    requests.extend(frontend.0.menus.after_championship_race(&arrival));
    // Kind 0: the *Test Car* branch (18; 14 or 17 with fewer than 11 samples; otherwise 33), with
    // the recorded telemetry.
    requests.extend(
        frontend
            .0
            .menus
            .after_test_race(race.0.telemetry.data()),
    );
    // Kind 8: the demonstration (attract) returns to the main menu (screen 0).
    requests.extend(frontend.0.menus.after_demo());
    draw_june_ws(&mut frontend.0.menus, &lm24_core::game_dir::root());
    // Improvement (autosave): the career saves into the save in use after each race, in every
    // mode but the demonstration. A 24 Hours race that reached the end deletes the race saved
    // midway (`<save>.lma`/`.lmp`), so the next one starts from zero.
    if let Some(p) = profile.as_deref() {
        let kind = frontend.0.menus.game.session_kind;
        if kind == 5 && race.0.phase() == crate::laps::RacePhase::Meta {
            if let Some(g) = race_event.as_deref() {
                if std::fs::remove_file(&g.path).is_ok() {
                    println!("autosave: 24 Hours finished, {} deleted", g.path.display());
                }
            }
        }
        if kind != 8 {
            crate::save_game::autosave(Some(p), &frontend.0.menus, "end of race");
        }
    }
    println!(
        "after the race: the race ended (position {position}); back to the menus on screen {} ({} requests)",
        frontend.0.menus.screen,
        requests.len()
    );
    // The race scene goes away (the recursive `despawn` takes the children): only the roots the
    // race created.
    let before = before.map(|a| a.0.clone()).unwrap_or_default();
    let mut off = 0;
    for e in &roots {
        if !before.contains(&e) {
            commands.entity(e).try_despawn();
            off += 1;
        }
    }
    println!(
        "return: {off} race roots deleted ({} kept from before)",
        before.len()
    );
    commands.remove_resource::<RootsBeforeRace>();
    commands.remove_resource::<crate::Race>();
    commands.remove_resource::<crate::start::FrameState>();
    commands.remove_resource::<crate::start::FrameInput>();
    commands.remove_resource::<ReturnRequest>();
    commands.remove_resource::<crate::engine_screens::ScreenState>();
    commands.remove_resource::<crate::branch_binding::BranchesInRace>();
    // The demonstration camera persists between races (globals in the original).
    if let Some(d) = &drawing {
        commands.insert_resource(crate::demo_camera::KeptDemoCamera(d.demo.clone()));
    }
    commands.remove_resource::<crate::drawing_bevy::FrameDrawing>();
    commands.remove_resource::<crate::car_glow::CarsGlow>();
    commands.remove_resource::<crate::car_wheels::CarsWheels>();
    commands.remove_resource::<crate::AppSound>();
    // The `DLLClose` of `RaceTeardown`: the CD stops (the `Drop` of the reader).
    commands.remove_resource::<crate::music::RaceMusic>();

    commands.remove_resource::<crate::sound::RaceSoundOptions>();
    // The menu UI and sound come back (`Menus` is the same: the campaign state stays).
    let ui = create_menu(
        &mut commands,
        &mut fonts,
        &mut images,
        &mut backgrounds,
        &frontend.0,
    );
    let device = frontend
        .0
        .menus
        .options
        .sound
        .device()
        .map(|d| d.name.clone());
    let sounds = backgrounds
        .package
        .as_ref()
        .map(menu_sounds_samples)
        .unwrap_or_default();
    let mut sound = MenuSound::new(sounds, !cfg!(test), device.as_deref());
    sound.apply_options(&frontend.0.menus.options.sound);
    commands.insert_resource(sound);
    commands.insert_resource(ui);
    *phase = Phase::Menus;
}

// The registration of the systems.

/// Registers all systems of the app: the drawing plugin, the frontend (starting in `Phase::Menus`),
/// the mounting of the race and the race itself.
pub fn log_systems(app: &mut App) {
    app.add_plugins(lm24_render_bevy::PluginSceneRender)
        // The key map of the race (the game's default until the menu opens the door).
        .init_resource::<crate::input::RaceMap>()
        // The gamepad (improvement): read right after Bevy's input.
        .init_resource::<crate::controller::ControllerOn>()
        .init_resource::<crate::controller::ControllerMap>()
        .add_systems(
            PreUpdate,
            (crate::controller::read_controller, crate::steering_wheel::read_steering_wheel)
                .chain()
                .after(bevy::input::InputSystems),
        )
        .add_systems(Startup, start_frontend.run_if(in_menus))
        // `SetFogMode` (`0x10008060`): linear fog measures depth, not the distance to the eye.
        .add_systems(PostUpdate, crate::time_bevy::fog_by_depth)
        // The car with the raw matrix of the physics (as the original), after the transform
        // propagation.
        .add_systems(
            PostUpdate,
            crate::car_with_raw_matrix
                .after(bevy::transform::TransformSystems::Propagate)
                .before(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                .run_if(in_race_or_in_name),
        )
        .add_systems(
            Update,
            (
                // The frontend (menu), the mounting of the race and the capture.
                crate::introduction::run_intro
                    .before(frontend_step)
                    .run_if(in_menus),
                frontend_step.run_if(crate::introduction::visible_menus),
                draw_name_screen
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                draw_progress
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                draw_lap_records
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus)
                    .run_if(not(resource_exists::<crate::Race>)),
                crate::telemetry::draw_telemetry
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::trophies::draw_trophies
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::select_car::draw_select_car
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::select_track::draw_select_track
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::email::draw_email
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::standings::draw_standings
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                crate::championship::draw_arrows_13
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                draw_output_box
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                fit_menus_in_4_per_3.run_if(in_menus),
                log_progress_layout
                    .after(draw_progress)
                    .run_if(in_menus),
                // The mode list of the adapter and the window when leaving screen 1.
                crate::menu_video::video_per_frame
                    .after(frontend_step)
                    .run_if(crate::introduction::visible_menus),
                // After the loading screen appeared (the original's `DLLOpen`).
                crate::mount_scene
                    .run_if(mounting)
                    .run_if(crate::loading::ready_screen),
                // The capture (`LM24_SCREENSHOT`) runs in both regimes.
                crate::capture_if_requested,
            ),
        )
        // The music state (`4b0768`/`4b0700`/`4b076c`) lasts the whole session.
        .init_resource::<crate::music::MusicState>()
        // Outside any phase: the list of roots before the race and the return to the menus.
        .add_systems(
            Update,
            (
                guard_roots_before_race
                    .after(frontend_step)
                    .before(crate::loading::show),
                crate::frame_binding::capture_after_end,
                // The *V-Sync* and *Frame Limit* of screen 8 apply in the menus and in the race.
                crate::apply_limiter,
            ),
        )
        .add_systems(
            Update,
            (
                // The race: one system per original frame.
                crate::frame_binding::auto_end_keys
                    .before(crate::start::read_frame_input)
                    .before(crate::frame_binding::frame_system),
                crate::frame_binding::frame_system
                    .after(crate::start::read_frame_input)
                    .after(crate::camera_keys)
                    .after(crate::camera_mouse),
                crate::identify_drawn_cars,
                crate::diagnostics::log_drawing,
                crate::session_keys,
                // The order matters: the systems that move the `View` run before `apply_camera`;
                // otherwise `check_visibility` (`PostUpdate`) would cull the cars with the camera
                // of the previous frame.
                crate::camera_keys,
                crate::camera_mouse,
                crate::apply_camera
                    .after(crate::camera_keys)
                    .after(crate::camera_mouse)
                    .after(crate::frame_binding::frame_system),
                // The music (CD or folder): the requests of the pause and the end of the tracks.
                crate::music::music_system
                    .after(crate::frame_binding::frame_system),
            )
                .run_if(in_race),
        )
        // The drawing of the frame: `P::Draw` writes visibility and ambient light.
        .add_systems(
            Update,
            (
                crate::drawing_bevy::apply_summary
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                (
                    crate::car_lights::car_lights
                        .run_if(crate::interpolation::new_image_or_interpolated)
                        .after(crate::frame_binding::frame_system)
                        .after(crate::apply_camera),
                    // `FUN_004150f0`: the second pass of the lights (the glow, without z-buffer).
                    crate::car_lights::lights_glows
                        .run_if(crate::interpolation::new_image_or_interpolated)
                        .after(crate::frame_binding::frame_system)
                        .after(crate::car_follows_simulation)
                        .after(crate::apply_camera),
                ),
                // `DrawAmbientLayer` (`0x45b530`) and `SetFog*`: rain and fog.
                (
                    crate::time_bevy::draw_rain
                        .run_if(crate::drawing_bevy::new_image)
                        .after(crate::frame_binding::frame_system)
                        .after(crate::apply_camera),
                    crate::time_bevy::apply_fog
                        .run_if(crate::drawing_bevy::new_image)
                        .after(crate::frame_binding::frame_system),
                ),
                // `FUN_00411020` and `FUN_00457810`: the headlights lighting the track.
                crate::headlight_light::light_track
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `FUN_0044fa50`: the lit windows and signs follow the hour.
                crate::track_light::light_the_lit_pass
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `FUN_00457560`: the lens flare of the headlights of the camera's car.
                crate::lens_reflection::headlight_reflection
                    .run_if(crate::interpolation::new_image_or_interpolated)
                    .after(crate::frame_binding::frame_system)
                    .after(crate::apply_camera),
                // `FUN_0045aab0` and step 10 of `RaceRender`: the disc, the flare and the glare of
                // the sun.
                crate::sun::draw_sun
                    .after(crate::frame_binding::frame_system)
                    .after(crate::apply_camera),
                // `FUN_004062d0`: the wheel particles (dust, smoke, spray) as squares.
                crate::particles_bevy::draw_particles
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `FUN_00479c30`: the body mesh dented by damage.
                crate::dents_bevy::dent_cars
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `FUN_004031c0`: the sparks of collisions between cars, one line each.
                crate::sparks_bevy::draw_sparks
                    .after(crate::frame_binding::frame_system)
                    .after(crate::apply_camera),
                (
                    // `FUN_004126c0`: the fireworks.
                    crate::fireworks::draw_fireworks
                        .after(crate::frame_binding::frame_system)
                        .after(crate::apply_camera),
                ),
                // `FUN_00413c10`: the tyre marks on the ground.
                crate::tire_marks_bevy::draw_marks
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `FUN_00414380` (`[0x6fd7d0]`): the rain trail on the ground.
                crate::rain_trail_bevy::draw_trail
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `DrawObjectOverlay` (`0x4605c0`): the car shadow.
                crate::car_shadow_bevy::draw_shadow
                    .run_if(crate::interpolation::new_image_or_interpolated)
                    .after(crate::frame_binding::frame_system)
                    .after(crate::car_follows_simulation)
                    .after(crate::apply_camera),
                // `FUN_0045e4e0` + `DrawModelBlend*`: the car shine ("Car Specular").
                (
                    crate::car_glow::update_glow
                        .run_if(crate::drawing_bevy::new_image)
                        // The shine meshes are also `DrawnCarOf`: this one has the last word.
                        .after(crate::drawing_bevy::apply_summary)
                        .after(crate::car_follows_simulation)
                        .after(crate::apply_camera),
                ),
                // `FUN_00416240`: the chequered strip of the next gate (kinds 0 and 1).
                crate::gate_strip::draw_strip
                    .run_if(crate::drawing_bevy::new_image)
                    .after(crate::frame_binding::frame_system),
                // `com_Play` (`sound.dll` `0x10001a20`): the 3-2-1, the laps and the radio.
                crate::commentator::race_commentary
                    .after(crate::frame_binding::frame_system),
            )
                .run_if(in_race_or_without_it)
                .after(crate::drawing_bevy::mark_the_new_image),
        )
        // The drawing systems above with `new_image` only run when the race took a step (or the
        // camera changed size); between steps they would write the same. Left out are the ones
        // that count the window's frames: the sun (waiting for the graphics card's answer), the
        // sparks (the previous frame's camera), the fireworks (they use the frame rng) and the
        // sound. With *Interpolation* (improvement) the four tied to the cars (the lights, the
        // glows, the lens flare and the shadow) run in every frame: the pose changes in each one.
        .init_resource::<crate::drawing_bevy::NewImage>()
        // Improvement: the poses of the last two steps, after the step and before the camera. It
        // also runs on the name screen and outside the race, to clear itself.
        .init_resource::<crate::interpolation::Interpolation>()
        .add_systems(
            Update,
            crate::interpolation::store_the_poses
                .after(crate::frame_binding::frame_system)
                .after(crate::name_showcase::name_showcase)
                .before(crate::apply_camera),
        )
        .add_systems(
            Update,
            crate::drawing_bevy::mark_the_new_image
                .after(crate::frame_binding::frame_system)
                .after(crate::apply_camera),
        )
        // `FUN_00416b20` + `FUN_00417460`: the sign flag in the top right corner. It also runs on
        // the record name screen, where it only clears the pieces of the last race frame (it is the
        // only 2D piece of the scene; the showcase hides the 3D ones).
        .add_systems(
            Update,
            crate::sign_flag::draw_sign_flag
                .after(crate::frame_binding::frame_system)
                .run_if(in_race_name_or_without_it),
        )
        // The race HUD. It also runs in `Phase::RecordName`.
        .init_resource::<crate::race_hud_bevy::HudLines>()
        .add_systems(
            Update,
            (
                crate::race_hud_bevy::draw_race_hud
                    .after(crate::frame_binding::frame_system)
                    .after(crate::branch_binding::name_system)
                    .run_if(in_race_or_in_name),
                // The previous HUD tree stays if the new one is equal (no condition: it only acts
                // when the HUD made a new root).
                crate::race_hud_bevy::swap_the_hud.after(crate::race_hud_bevy::draw_race_hud),
            ),
        )
        // Behind the name screen, the player's car rotates over black (`FUN_0040dbb0`).
        .add_systems(
            Update,
            crate::name_showcase::name_showcase.after(crate::branch_binding::name_system),
        )
        // The mesh, the light and the wheels follow the car in the race and on the name screen.
        .add_systems(
            Update,
            (
                crate::car_follows_simulation
                    .after(crate::frame_binding::frame_system)
                    .after(crate::name_showcase::name_showcase),
                // `SetupObjectRender` + `CarRegionFlags`: the body light every frame.
                crate::car_light::relight_cars
                    .after(crate::frame_binding::frame_system)
                    .after(crate::car_follows_simulation),
                // `DrawObjectSprites`: the palette of the cells with the light of the clock.
                crate::track_light::repaint_track
                    .after(crate::frame_binding::frame_system)
                    // The headlights add to the colour of the cell already repainted.
                    .before(crate::headlight_light::light_track),
                // `DrawObjectQuads` (`0x45fba0`): the wheels, 5 pieces, spinning.
                crate::car_wheels::update_wheels
                    .after(crate::car_follows_simulation)
                    .after(crate::apply_camera),
            )
                .run_if(in_race_or_in_name),
        )
        // The pit menu reads the keys before the frame (which runs `menu_step`).
        .add_systems(
            Update,
            (
                crate::branch_binding::pit_system
                    .before(crate::frame_binding::frame_system)
                    .run_if(in_race),
                crate::branch_binding::name_system.run_if(crate::branch_binding::in_name),
            ),
        )
        .init_resource::<crate::frame_binding::PendingDoors>()
        .init_resource::<crate::frame_binding::FrameRecord>()
        // The race ended → back to the menus.
        .add_systems(
            Update,
            return_to_menus
                .after(crate::frame_binding::frame_system)
                // Whoever creates entities every frame must run BEFORE the cleanup; otherwise those
                // of the last frame would be left behind.
                .after(crate::race_hud_bevy::draw_race_hud)
                .after(crate::race_hud_bevy::swap_the_hud)
                .after(crate::gate_strip::draw_strip)
                .after(crate::sign_flag::draw_sign_flag)
                .after(crate::car_lights::car_lights)
                .after(crate::car_lights::lights_glows)
                .after(crate::lens_reflection::headlight_reflection)
                .after(crate::sun::draw_sun)
                .after(crate::car_wheels::update_wheels)
                .run_if(in_race),
        )
        // The input of the frame, read before the engine step.
        .add_systems(
            Update,
            crate::start::read_frame_input
                .before(crate::frame_binding::frame_system)
                .run_if(in_race),
        )
        // The same log, but in `PostUpdate` and after Bevy's culling: it is the value of the
        // finished frame.
        .add_systems(
            PostUpdate,
            crate::diagnostics::log_drawing_in_post_update
                .after(VisibilitySystems::CheckVisibility),
        )
        // Saves the options on exit (the original's `gameExit`/`frontend_exit`).
        .add_systems(Last, save_to_exit)
        .add_systems(Update, keep_save_in_use);
}

// Screen 38: Lap Records (`DrawLapRecords`, `0x10043700`).
//
// The drawing fills the screen with black, writes 3 classes (GT1/GT2/Prototype, 480 px high each) ×
// 2 modes (*Arcade/Amateur* and *Professional*, 640 px wide each) shifted by `(DAT_101ece28,
// DAT_101ece30)` and then puts the `no3` background back at y 0..140 and 358..480 (`FUN_1000e660`),
// which clips the contents. The title, the clock, the footer and the track name
// (`FUN_10011350(0xffff00, name, 600, 0x8c, 2)`) come last.

/// The visible window between the two pieces of the background (`FUN_1000e660(0, 0x8c)` and
/// `(0x166, 0x1e0)`).
pub const RECORD_WINDOW: (i32, i32) = (0x8c, 0x166);
const RECORD_YELLOW: [u8; 3] = [0xff, 0xff, 0x00];
const RECORD_WHITE: [u8; 3] = [0xff, 0xff, 0xff];
/// How many pieces the screen can have (black, 3 classes, 2 headers, 3×2×6×3 lines, the track
/// name).
const RECORD_PIECES: usize = 1 + 3 + 2 + 3 * 2 * 6 * 3 + 1;

/// What screen 38 draws, in original pixels (640×480).
#[derive(Debug, Clone, PartialEq)]
pub enum RecordElement {
    /// The black rectangle between the two bands of the background.
    Black { y: i32, a: i32 },
    /// A text (font `font`); `align_right` = `x` is the right corner.
    Text {
        text: String,
        color: [u8; 3],
        x: i32,
        y: i32,
        font: u8,
        align_right: bool,
    },
    /// A lap time, with fixed advance (`FUN_100107a0`, font 2).
    Time { text: String, x: i32, y: i32 },
}

/// The scene of screen 38 in this frame (without the background, title, clock and footer).
/// `width(text)` measures a text in the game font.
pub fn lap_record_scene(
    menus: &Menus,
    width: impl Fn(&str) -> i32,
) -> Vec<RecordElement> {
    use RecordElement as E;
    let language = menus.options.language;
    let t = |s: &str| crate::translations::translate(s, language);
    let (dx, dy) = menus.record_displacement();
    let (top, background) = RECORD_WINDOW;
    let mut v = vec![E::Black {
        y: top,
        a: background - top,
    }];
    let classes = ["GT1", "GT2", "Prototype"].map(t);
    let modes = [
        format!("{}/{}", t("Arcade"), t("Amateur")),
        t("Professional"),
    ];
    for (k, class) in classes.iter().enumerate() {
        let y = k as i32 * 480 + dy + 0x9b;
        if 100 < y && y < 400 {
            v.push(E::Text {
                text: class.clone(),
                color: RECORD_YELLOW,
                x: 30,
                y,
                font: lmf_text::LARGE_FONT,
                align_right: false,
            });
        }
    }
    for (c, mode) in modes.iter().enumerate() {
        let xoff = c as i32 * 640;
        if 0 < xoff + 0x14 + dx && xoff + 0x14 + dx < 0x280 {
            v.push(E::Text {
                text: mode.clone(),
                color: RECORD_YELLOW,
                x: xoff + 0x1e + dx,
                y: 0x8c,
                font: lmf_text::LARGE_FONT,
                align_right: false,
            });
        }
    }
    let track = menus.record_track;
    if let Some(blocks) = menus.track_records() {
        for k in 0..frontend::RECORD_LINES as usize {
            for c in 0..frontend::RECORD_COLUMNS as usize {
                let Some(b) = blocks.get(2 * k + c) else {
                    continue;
                };
                let xoff = c as i32 * 640;
                if !(0 < xoff + 0x8c + dx && xoff + 0x8c + dx < 0x280) {
                    continue;
                }
                let names: Vec<String> =
                    (0..frontend::TIMES_PER_BLOCK).map(|i| b.name(i)).collect();
                let w = names.iter().map(|n| width(n)).max().unwrap_or(0);
                for (i, name) in names.iter().enumerate() {
                    let y = dy + 0xaa + k as i32 * 480 + 25 * i as i32;
                    if y < top || y + 23 > background {
                        continue;
                    }
                    let esq = xoff - w / 2 + dx;
                    v.push(E::Text {
                        text: format!("{}.", i + 1),
                        color: RECORD_WHITE,
                        x: esq + 0xe6,
                        y,
                        font: lmf_text::LARGE_FONT,
                        align_right: false,
                    });
                    v.push(E::Text {
                        text: name.clone(),
                        color: RECORD_WHITE,
                        x: esq + 0x118,
                        y,
                        font: lmf_text::LARGE_FONT,
                        align_right: false,
                    });
                    v.push(E::Time {
                        text: frontend::record_time(b.times[i], track),
                        x: xoff + w / 2 + 0x172 + dx,
                        y,
                    });
                }
            }
        }
    }
    v.push(E::Text {
        text: t(frontend::track_name(u32::from(track))),
        color: RECORD_YELLOW,
        x: 600,
        y: 0x8c,
        font: lmf_text::LARGE_FONT,
        align_right: true,
    });
    v
}

/// A piece of screen 38 (a UI node with an image), by index.
#[derive(Component, Debug, Clone, Copy)]
pub struct RecordPiece(pub usize);

/// The drawing memory of 38 (the images of the texts already made).
#[derive(Default)]
pub struct RecordState {
    texts: HashMap<String, (Handle<Image>, Vec2)>,
    pixel: Option<Handle<Image>>,
    inside: bool,
}

/// Draws screen 38 (a fixed set of pieces that each frame configures with [`lap_record_scene`]).
#[allow(clippy::too_many_arguments)]
pub fn draw_lap_records(
    mut commands: Commands,
    frontend: Res<AppMenus>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    root: Query<Entity, With<MenuRoot>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<(&RecordPiece, &mut Node, &mut Visibility, &mut ImageNode)>,
    mut state: Local<RecordState>,
) {
    let menus: &Menus = &frontend.0.menus;
    if pieces.is_empty() {
        if let Some(r) = root.iter().next() {
            for i in 0..RECORD_PIECES {
                let e = commands
                    .spawn((
                        Node {
                            position_type: PositionType::Absolute,
                            ..default()
                        },
                        ImageNode::default(),
                        Visibility::Hidden,
                        RecordPiece(i),
                    ))
                    .id();
                commands.entity(r).add_children(&[e]);
            }
        }
        return;
    }
    if menus.screen != frontend::LAP_RECORDS {
        if state.inside {
            println!("lap records: left screen 38");
            state.inside = false;
        }
        for (_, _, mut vis, _) in pieces.iter_mut() {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    if !state.inside {
        state.inside = true;
        println!(
            "lap records: entered - track {} ({}), {} block(s) read",
            menus.record_track,
            frontend::track_name(u32::from(menus.record_track)),
            menus.track_records().map_or(0, |b| b.len())
        );
    }
    let (Some(fonts), Some(w)) = (fonts, window.iter().next()) else {
        return;
    };
    let Some(f0) = fonts.font(lmf_text::BIG_FONT) else {
        return;
    };
    let scene = lap_record_scene(menus, |s| f0.width(s));
    let factor = menus_area(w)[1] / 480.0;
    for (piece, mut node, mut vis, mut img) in pieces.iter_mut() {
        let Some(el) = scene.get(piece.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        // (x, y, w, h, image, tint)
        let (x, y, l, a, h, ink) = match el {
            RecordElement::Black { y, a } => {
                let h = state
                    .pixel
                    .get_or_insert_with(|| {
                        images.add(Image::new(
                            Extent3d {
                                width: 1,
                                height: 1,
                                depth_or_array_layers: 1,
                            },
                            TextureDimension::D2,
                            vec![255; 4],
                            TextureFormat::Rgba8UnormSrgb,
                            RenderAssetUsages::default(),
                        ))
                    })
                    .clone();
                (0.0, *y as f32, 640.0, *a as f32, h, Color::BLACK)
            }
            RecordElement::Text {
                text,
                color,
                x,
                y,
                font,
                align_right,
            } => {
                let key = format!("t|{font}|{text}");
                if !state.texts.contains_key(&key) {
                    let Some(f) = fonts.font(*font) else {
                        continue;
                    };
                    let b = lmf_text::draw_block(
                        f,
                        &[Line::full(text.clone())],
                        [1.0; 3],
                        false,
                        None,
                    );
                    let h = images.add(Image::new(
                        Extent3d {
                            width: b.width,
                            height: b.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        b.rgba,
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    ));
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[&key].clone();
                let x = if *align_right {
                    *x as f32 - s.x
                } else {
                    *x as f32
                };
                (
                    x,
                    *y as f32,
                    s.x,
                    s.y,
                    h,
                    Color::srgb_u8(color[0], color[1], color[2]),
                )
            }
            RecordElement::Time { text, x, y } => {
                let key = format!("m|{text}");
                if !state.texts.contains_key(&key) {
                    let Some(f) = fonts.font(lmf_text::LARGE_FONT) else {
                        continue;
                    };
                    let b = lmf_text::draw_monospaced_block(f, text, [1.0; 3]);
                    let h = images.add(Image::new(
                        Extent3d {
                            width: b.width,
                            height: b.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        b.rgba,
                        TextureFormat::Rgba8UnormSrgb,
                        RenderAssetUsages::default(),
                    ));
                    state.texts.insert(
                        key.clone(),
                        (h, Vec2::new(b.width as f32, b.height as f32)),
                    );
                }
                let (h, s) = state.texts[&key].clone();
                (*x as f32, *y as f32, s.x, s.y, h, Color::WHITE)
            }
        };
        if img.image != h {
            img.image = h;
        }
        if img.color != ink {
            img.color = ink;
        }
        let (esq, top, lv, av) = (
            Val::Px(x * factor),
            Val::Px(y * factor),
            Val::Px(l * factor),
            Val::Px(a * factor),
        );
        if node.left != esq || node.top != top || node.width != lv || node.height != av {
            node.left = esq;
            node.top = top;
            node.width = lv;
            node.height = av;
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

/// The flag playing on screen 36: `flag%d.avi` of the language (raw BI_RGB, no FFmpeg).
pub struct AnimatedFlag {
    /// The language of this video (`DAT_101e2df0`).
    language: u8,
    /// The open video (`None` = it did not open; not tried again for this language).
    flow: Option<VideoFlow>,
    /// The image shown by the node.
    image: Handle<Image>,
    /// The time accumulated since the last frame of the video.
    accumulated: f32,
}

/// Opens `Data\avi\flag<language>.avi` (read only) and the image it is drawn into.
fn open_flag(root: &Path, language: u8, images: &mut Assets<Image>) -> AnimatedFlag {
    let path = root
        .join("Data")
        .join("avi")
        .join(format!("flag{language}.avi"));
    let flow = match VideoFlow::open(&path, None) {
        Ok(f) => {
            println!(
                "frontend: screen 36 - flag {} ({}x{})",
                path.display(),
                f.width(),
                f.height()
            );
            Some(f)
        }
        Err(e) => {
            println!(
                "frontend: screen 36 - no flag ({}: {e})",
                path.display()
            );
            None
        }
    };
    let [l, a] = FLAG_SIZE.map(|v| v as u32);
    let (l, a) = flow
        .as_ref()
        .map(|f| (f.width(), f.height()))
        .unwrap_or((l, a));
    let image = images.add(Image::new(
        Extent3d {
            width: l,
            height: a,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0u8; (l * a * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    ));
    AnimatedFlag {
        language,
        flow,
        image,
        accumulated: f32::INFINITY,
    }
}

/// Screen 36 without the frame of the menus (`FUN_10046a80`): hides the red line and the footer
/// strip. In phase 1 it places the flags, the box and the language arrows; in phase 2 the video
/// flag and the cursor.
#[allow(clippy::too_many_arguments)]
pub fn draw_name_screen(
    frontend: Res<AppMenus>,
    game: Res<Game>,
    time: Res<Time>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<
        (
            &MenuPiece,
            &mut Node,
            &mut Visibility,
            Option<&mut ImageNode>,
        ),
        (Without<MenuText>, Without<MenuArrow>),
    >,
    scroll: Option<Res<ListScroll>>,
    mut flag: Local<Option<AnimatedFlag>>,
    mut cursor: Local<f32>,
    mut box_: Local<Option<(bool, f32)>>,
    mut seen: Local<Option<(bool, bool, u8)>>,
) {
    let menus = &frontend.0.menus;
    let no_36 = only_background(menus);
    let phase_2 = (no_36 && menus.writing_name)
        || writing_save(menus)
        || writing_replay(menus);
    let phase_1 = no_36 && !menus.writing_name;
    // The log: the phase and the language of 36 whenever they change.
    let now = (no_36, phase_2, menus.pending_language);
    if no_36 && *seen != Some(now) {
        let [x, ..] = language_box(menus.pending_language);
        if phase_1 {
            println!(
                "frontend: screen 36 phase 1 - language {} ({}), box at x {x}, video at {:?}",
                menus.pending_language,
                language_name(menus),
                flag_video_corner(menus)
            );
        } else {
            println!(
                "frontend: screen 36 phase 2 - the name; video at {:?}",
                flag_video_corner(menus)
            );
        }
    }
    *seen = Some(now);
    let dt = time.delta_secs();
    let (lit, t) = if phase_2 {
        cursor_step(*cursor, dt)
    } else {
        (false, 0.0)
    };
    *cursor = t;
    // The blink of the box is a global clock in the original (it does not restart on entering the
    // screen).
    let (lit_box, t) = {
        let (is_lit, t) = box_.unwrap_or((true, 0.0));
        box_step(is_lit, t, dt)
    };
    *box_ = Some((lit_box, t));

    // The flag of the pending language: opened when it changes, and it advances at the video's
    // rate.
    if no_36 {
        let language = menus.pending_language;
        if flag.as_ref().map(|b| b.language) != Some(language) {
            *flag = Some(open_flag(&game.runtime.root, language, &mut images));
        }
        if let Some(b) = flag.as_mut() {
            if let Some(flow) = b.flow.as_mut() {
                let fps = flow.info().fps();
                let this_step = if fps > 0.0 {
                    (1.0 / fps) as f32
                } else {
                    1.0 / 30.0
                };
                b.accumulated += dt;
                if b.accumulated >= this_step {
                    b.accumulated = if b.accumulated.is_finite() {
                        b.accumulated % this_step
                    } else {
                        0.0
                    };
                    // The video loops.
                    let board = match flow.next() {
                        Ok(Some(q)) => Some(q),
                        _ => flow
                            .restart()
                            .ok()
                            .and_then(|_| flow.next().ok().flatten()),
                    };
                    if let (Some(q), Some(mut img)) = (board, images.get_mut(&b.image)) {
                        if let Some(data) = img.data.as_mut() {
                            if data.len() == q.len() {
                                data.copy_from_slice(&q);
                            }
                        }
                    }
                }
            }
        }
    }

    let Some(j) = window.iter().next() else {
        return;
    };
    let [l, a] = menus_area(j);
    let factor = a / 480.0;
    let factor_x = l / 640.0;
    let font_height = fonts
        .as_deref()
        .and_then(|f| f.font(lmf_text::LARGE_FONT))
        .map(|f| f.height)
        .unwrap_or(23);
    let name_width = fonts
        .as_deref()
        .and_then(|f| f.font(lmf_text::LARGE_FONT))
        .map(|f| f.width(&name_texts(menus)[1]))
        .unwrap_or(0);
    let language_width = fonts
        .as_deref()
        .and_then(|f| f.font(lmf_text::LARGE_FONT))
        .map(|f| f.width(&language_name(menus)))
        .unwrap_or(0);
    // The arrows of the kind 0 item on the generic list screens that this system draws.
    let item_arrows = if matches!(
        menus.screen,
        frontend::VIDEO_OPTIONS | frontend::SOUND_OPTIONS | frontend::CONTROLLER_OPTIONS | frontend::VIDEO_DETAIL
    ) {
        let font = fonts.as_deref().and_then(|f| f.font(list_font(menus)));
        let item = menus.items().get(menus.block().selected).cloned();
        match (font, item) {
            (Some(f), Some(i)) => kind_0_item_arrows(
                menus,
                f.width(&translated_text(menus, &i)),
                f.height,
                scroll.as_deref().map_or(0, ListScroll::deviation),
            ),
            _ => [None, None],
        }
    } else {
        [None, None]
    };
    let size = |t: [u16; 2]| Some(t.map(f32::from));
    for (piece, mut node, mut vis, image) in pieces.iter_mut() {
        let (show, corner, size) = match *piece {
            MenuPiece::Border => (
                !no_36
                    && !in_progress(menus)
                    && menus.screen != frontend::TELEMETRY
                    && !covers_the_menus(menus),
                None,
                None,
            ),
            MenuPiece::TitleLine => (
                !no_36
                    && !in_progress(menus)
                    && !crate::email::in_input_box(menus)
                    && !covers_the_menus(menus),
                None,
                None,
            ),
            MenuPiece::Cursor => {
                let (x, _, a) = name_cursor(name_width, font_height);
                (lit, Some([x, name_y(menus)]), Some([1.0, a]))
            }
            MenuPiece::Flag => {
                let has = no_36 && flag.as_ref().is_some_and(|b| b.flow.is_some());
                if let (Some(b), Some(mut img)) = (flag.as_ref(), image) {
                    if img.image != b.image {
                        img.image = b.image.clone();
                    }
                }
                (
                    has,
                    Some(flag_video_corner(menus)),
                    Some(FLAG_SIZE),
                )
            }
            MenuPiece::FixedFlag { language, size: t } => {
                (phase_1, Some(flag_corner(language)), size(t))
            }
            MenuPiece::Box => {
                // The 4 lines go from `x` to `x + 95` inclusive: 96×52 pixels.
                let [x, y, l, a] = language_box(menus.pending_language);
                let edge = Val::Px(factor.max(1.0));
                if node.border.left != edge {
                    node.border = UiRect::all(edge);
                }
                (
                    phase_1 && lit_box,
                    Some([x, y]),
                    Some([l + 1.0, a + 1.0]),
                )
            }
            MenuPiece::LanguageArrow {
                right,
                size: t,
            } => {
                let corner = language_arrows(language_width)[right as usize];
                (phase_1, Some(corner), size(t))
            }
            MenuPiece::ItemArrow {
                right,
                size: t,
            } => match item_arrows[right as usize] {
                Some([x, y]) => (true, Some([x as f32, y as f32]), size(t)),
                None => (false, None, None),
            },
        };
        let new = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != new {
            *vis = new;
        }
        if let (true, Some([x, y]), Some([l, a])) = (show, corner, size) {
            let (esq, top) = (Val::Px(x * factor_x), Val::Px(y * factor));
            let (lv, av) = (Val::Px((l * factor).max(1.0)), Val::Px(a * factor));
            if node.left != esq || node.top != top || node.width != lv || node.height != av {
                node.left = esq;
                node.top = top;
                node.width = lv;
                node.height = av;
            }
        }
    }
}

/// The loaded progress image: the language and the image (`None` = it did not open).
pub struct ProgressImage {
    language: u8,
    image: Option<Handle<Image>>,
}

/// Reads the `prog_X.f24` of the language (read only) into an image.
fn open_progress_image(
    root: &Path,
    language: u8,
    images: &mut Assets<Image>,
) -> ProgressImage {
    let path = progress_path(root, language);
    let read = std::fs::read(&path)
        .map_err(|e| e.to_string())
        .and_then(|b| F24Image::parse(&b).map_err(|e| e.to_string()));
    let image = match read {
        Ok(img) => {
            let (l, a) = (img.width(), img.height());
            println!(
                "frontend: screen 21 - image {} ({l}x{a})",
                path.display()
            );
            Some(images.add(Image::new(
                Extent3d {
                    width: l,
                    height: a,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                img.to_rgba8(ChannelOrder::Rgb),
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            )))
        }
        Err(e) => {
            println!(
                "frontend: screen 21 - no image ({}: {e})",
                path.display()
            );
            None
        }
    };
    ProgressImage { language, image }
}

/// What the exit box has drawn ([`draw_output_box`]).
#[derive(Default)]
pub struct BoxInScreen {
    /// The current box (the slide restarts when it opens or moves to the second question).
    action: Option<BoxAction>,
    /// The current pop-up message (`DAT_1024e700`), which also restarts the slide.
    message: Option<usize>,
    /// The angle of the slide (`_DAT_101e296c`).
    angle: f32,
    /// The time not yet spent in fixed 1/60 s steps (the slide does not depend on the frame rate).
    accumulated: f32,
    /// The texts and the highlight drawn (redrawn only when they change).
    drawn: Option<([String; 3], bool)>,
    /// The width of each text in original pixels.
    widths: [f32; 3],
    /// The font height.
    height: f32,
    /// Was the stop of the box already logged?
    stop: bool,
}

/// The exit box (`ProcessConfirmBox`, `0x1001c0e0`): slides in from the left, with the frame, the
/// question and the two answers.
#[allow(clippy::too_many_arguments)]
pub fn draw_output_box(
    frontend: Res<AppMenus>,
    fonts: Option<Res<MenuFonts>>,
    time: Res<Time>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<
        (
            &BoxPiece,
            &mut Node,
            &mut Visibility,
            Option<&mut ImageNode>,
        ),
        Without<MenuText>,
    >,
    mut state: Local<BoxInScreen>,
) {
    let menus = &frontend.0.menus;
    // The pop-up message (`FUN_10025670`) uses the same box: frame `0xea1212` at 210..290 and the
    // same slide.
    let message = if menus.box_.is_none() {
        menus.message.map(|n| {
            crate::translations::translate(MESSAGES[n.min(MESSAGES.len() - 1)], menus.options.language)
                .to_uppercase()
        })
    } else {
        None
    };
    let Some(texts) = box_texts(menus)
        .or_else(|| message.clone().map(|m| [m, String::new(), String::new()]))
    else {
        if state.action.is_some() {
            println!("box: closed");
        }
        *state = BoxInScreen::default();
        for (_, _, mut vis, _) in pieces.iter_mut() {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
        }
        return;
    };
    let (action, affirmative) = match menus.box_ {
        Some(c) => (Some(c.action), c.affirmative),
        None => (None, false),
    };
    let is_message = message.is_some();
    if is_message && state.message != menus.message {
        println!("message: opens {:?} {:?}", menus.message, texts[0]);
        state.message = menus.message;
        state.action = None;
        state.angle = 0.0;
        state.stop = false;
    }
    if let Some(box_) = menus.box_.filter(|_| state.action != action) {
        state.message = None;
        println!(
            "box: opens {:?} (highlight {})",
            box_.action,
            if box_.affirmative { "yes" } else { "no" }
        );
        state.action = Some(box_.action);
        state.angle = 0.0;
        state.stop = false;
    }
    // In fixed 1/60 s steps (16 ms): the original's count is `π / fps`.
    let mut deviation = 320 - (state.angle.sin() as f64 * 320.0) as i32;
    let mut accumulated = state.accumulated;
    for _ in screen_18_fixed_steps(&mut accumulated, time.delta_secs()) {
        let (d, angle) = frontend::box_slip_step(state.angle, 16);
        deviation = d;
        state.angle = angle;
    }
    state.accumulated = accumulated;
    let Some(font) = fonts
        .as_deref()
        .and_then(|f| f.font(lmf_text::BIG_FONT))
    else {
        return;
    };
    let key = (texts.clone(), affirmative);
    let redraw = state.drawn.as_ref() != Some(&key);
    if redraw && state.drawn.as_ref().map(|d| &d.0) == Some(&texts) {
        println!(
            "box: highlight {}",
            if affirmative { "yes" } else { "no" }
        );
    }
    let mut geo = box_geometry(font.width(&texts[0]), deviation);
    if is_message {
        geo.texts[0][1] = 240;
    }
    if deviation == 0 && !state.stop {
        println!(
            "box: stopped - frame {:?}, texts {:?} {:?}",
            geo.border, geo.texts, texts
        );
        state.stop = true;
    }
    let Some(j) = window.iter().next() else {
        return;
    };
    let [l, a] = menus_area(j);
    let factor = a / 480.0;
    let factor_x = l / 640.0;
    let edge = Val::Px(factor.max(1.0));
    for (piece, mut node, mut vis, image) in pieces.iter_mut() {
        let (middle, top_edge, width, height) = match *piece {
            BoxPiece::Border => {
                if node.border.left != edge {
                    node.border = UiRect::all(edge);
                }
                let [e, t, d, b] = geo.border;
                // The middle follows the window width; the size follows the height (like the text).
                (
                    (e + d) as f32 / 2.0,
                    t as f32,
                    (d - e + 1) as f32,
                    (b - t + 1) as f32,
                )
            }
            BoxPiece::Text(i) if is_message && i > 0 => {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
                continue;
            }
            BoxPiece::Text(i) => {
                if redraw {
                    let color = match (i, affirmative) {
                        (1, true) | (2, false) => BOX_HIGHLIGHT_COLOR,
                        _ => [1.0, 1.0, 1.0],
                    };
                    let t = MenuText::new(texts[i].clone(), lmf_text::BIG_FONT, color, false);
                    if let (Some(mut img), Some((h, size))) = (
                        image,
                        fonts
                            .as_deref()
                            .and_then(|f| text_image(&t, f, &mut images)),
                    ) {
                        let old = std::mem::replace(&mut img.image, h);
                        images.remove(&old);
                        state.widths[i] = size.x;
                        state.height = size.y;
                    }
                }
                let [x, y] = geo.texts[i];
                (x as f32, y as f32, state.widths[i], state.height)
            }
        };
        let esq = Val::Px(middle * factor_x - width * factor / 2.0);
        let (top, l, a) = (
            Val::Px(top_edge * factor),
            Val::Px(width * factor),
            Val::Px(height * factor),
        );
        if node.left != esq || node.top != top || node.width != l || node.height != a {
            node.left = esq;
            node.top = top;
            node.width = l;
            node.height = a;
        }
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
    }
    if redraw {
        state.drawn = Some(key);
    }
}

/// Screen 21 (`FUN_10042150`): the 1280×960 image of the language at the animation's origin, the
/// closed cups, the markers, the name box and the footer arrows.
#[allow(clippy::too_many_arguments)]
pub fn draw_progress(
    frontend: Res<AppMenus>,
    game: Res<Game>,
    fonts: Option<Res<MenuFonts>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut images: ResMut<Assets<Image>>,
    mut pieces: Query<
        (
            &ProgressPiece,
            &mut Node,
            &mut Visibility,
            Option<&mut ImageNode>,
        ),
        Without<MenuText>,
    >,
    mut loaded: Local<Option<ProgressImage>>,
    mut seen: Local<Option<(u8, usize, usize)>>,
) {
    let menus = &frontend.0.menus;
    let no_21 = in_progress(menus);
    if no_21 && loaded.as_ref().map(|c| c.language) != Some(menus.options.language) {
        *loaded = Some(open_progress_image(
            &game.runtime.root,
            menus.options.language,
            &mut images,
        ));
    }
    let markers = if no_21 {
        progress_markers(menus)
    } else {
        Vec::new()
    };
    let cups = if no_21 {
        covered_cups(menus)
    } else {
        Vec::new()
    };
    // The log: the corner, the markers and the covered cups when they change.
    let now = (menus.progress_cursor, markers.len(), cups.len());
    if no_21 && menus.progress_animation.direction == 0 && *seen != Some(now) {
        println!(
            "frontend: screen 21 drawn at corner {} (origin {:?}): markers {:?}, covered cups {:?}, lit arrows {:?}",
            menus.progress_cursor,
            menus.progress_origin(),
            markers.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            cups.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
            progress_arrows(menus.progress_cursor)
        );
        *seen = Some(now);
    }
    if !no_21 {
        *seen = None;
    }
    let Some(j) = window.iter().next() else {
        return;
    };
    let [l, a] = menus_area(j);
    let factor = a / 480.0;
    let factor_x = l / 640.0;
    let (ox, oy) = menus.progress_origin();
    let name_width = fonts
        .as_deref()
        .and_then(|f| f.font(lmf_text::BIG_FONT))
        .map(|f| f.width(&menus.player_name))
        .unwrap_or(0);
    let arrows = progress_arrows(menus.progress_cursor);
    let edge = Val::Px(factor.max(1.0));
    for (piece, mut node, mut vis, image) in pieces.iter_mut() {
        // (shown, [x, y, width, height] in original pixels)
        let (show, box_) = match *piece {
            ProgressPiece::Image => {
                let h = loaded.as_ref().and_then(|c| c.image.clone());
                if let (Some(h), Some(mut img)) = (h.as_ref(), image) {
                    if img.image != *h {
                        img.image = h.clone();
                    }
                }
                (no_21 && h.is_some(), [ox as f32, oy as f32, 1280.0, 960.0])
            }
            ProgressPiece::Cup(k) => match cups.iter().find(|(t, _)| *t == k) {
                Some((_, [x, y])) => (
                    true,
                    [
                        *x as f32,
                        *y as f32,
                        CLOSED_CUP_SIZE[0] as f32,
                        CLOSED_CUP_SIZE[1] as f32,
                    ],
                ),
                None => (false, [0.0; 4]),
            },
            ProgressPiece::Marker(k) => match markers.iter().find(|(m, _)| *m == k) {
                Some((_, [x, y])) => {
                    let t = image
                        .and_then(|i| images.get(&i.image).map(|im| im.size_f32()))
                        .unwrap_or(Vec2::ZERO);
                    (true, [*x as f32, *y as f32, t.x, t.y])
                }
                None => (false, [0.0; 4]),
            },
            ProgressPiece::NameBox => {
                if node.border.left != edge {
                    node.border = UiRect::all(edge);
                }
                let [_, y, l, a] = progress_name_box(name_width);
                // The name scales with the height and has its corner at `x × factor_x`
                // ([`adjust_window`]); the box follows it.
                let [nx, _] = progress_name_corner(name_width);
                let center = nx * factor_x + name_width as f32 * factor / 2.0;
                let left = (center - l as f32 * factor / 2.0) / factor_x;
                (
                    no_21,
                    [
                        left,
                        y as f32,
                        (l + 1) as f32 * factor / factor_x,
                        (a + 1) as f32,
                    ],
                )
            }
            ProgressPiece::Arrow { i, lit, size } => {
                // The footer sprites scale with the height, like the texts beside them.
                let width = size[0] as f32 * factor / factor_x;
                (
                    no_21 && arrows[i] == lit,
                    [
                        FOOTER_21_ARROWS[i].1,
                        462.0,
                        width,
                        size[1] as f32,
                    ],
                )
            }
        };
        let new = if show {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != new {
            *vis = new;
        }
        if show {
            let [x, y, l, a] = box_;
            let (esq, top) = (Val::Px(x * factor_x), Val::Px(y * factor));
            let (lv, av) = (Val::Px((l * factor_x).max(1.0)), Val::Px(a * factor));
            if node.left != esq || node.top != top || node.width != lv || node.height != av {
                node.left = esq;
                node.top = top;
                node.width = lv;
                node.height = av;
            }
        }
    }
}

/// The layout log of 21: once per second, where Bevy really placed the image, the cups and the name
/// box.
pub fn log_progress_layout(
    frontend: Res<AppMenus>,
    time: Res<Time>,
    ui: Option<Res<MenuUi>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    pieces: Query<(
        &ProgressPiece,
        &ComputedNode,
        &bevy::ui::UiGlobalTransform,
        &Visibility,
    )>,
    texts: Query<(&ComputedNode, &bevy::ui::UiGlobalTransform)>,
    mut accumulated: Local<f32>,
) {
    if !in_progress(&frontend.0.menus) {
        return;
    }
    *accumulated += time.delta_secs();
    if *accumulated < 1.0 {
        return;
    }
    *accumulated = 0.0;
    let Some(j) = window.iter().next() else {
        return;
    };
    let (fx, fy) = (
        j.physical_width().max(1) as f32 / 640.0,
        j.physical_height().max(1) as f32 / 480.0,
    );
    let box_ = |c: &ComputedNode, t: &bevy::ui::UiGlobalTransform| {
        let tam = c.size();
        let center = t.translation;
        [
            ((center.x - tam.x / 2.0) / fx).round(),
            ((center.y - tam.y / 2.0) / fy).round(),
            (tam.x / fx).round(),
            (tam.y / fy).round(),
        ]
    };
    let mut lines = Vec::new();
    for (p, c, t, v) in &pieces {
        if matches!(
            p,
            ProgressPiece::Image | ProgressPiece::Cup(12) | ProgressPiece::NameBox
        ) && *v != Visibility::Hidden
        {
            lines.push(format!("{p:?} {:?}", box_(c, t)));
        }
    }
    if let Some((c, t)) = ui.and_then(|ui| texts.get(ui.name).ok()) {
        lines.push(format!("Name {:?}", box_(c, t)));
    }
    println!(
        "layout: window {}x{} (physical {}x{}, scale {}): {}",
        j.width(),
        j.height(),
        j.physical_width(),
        j.physical_height(),
        j.scale_factor(),
        lines.join("; ")
    );
}

/// Writes the profile's `lemans.ini` when the app is about to exit (an `AppExit` in this frame).
pub fn save_to_exit(
    mut outputs: MessageReader<AppExit>,
    profile: Option<Res<crate::profile::PlayerProfile>>,
    frontend: Option<Res<AppMenus>>,
) {
    if outputs.read().next().is_none() {
        return;
    }
    if let (Some(p), Some(f)) = (profile.as_deref(), frontend.as_deref()) {
        crate::profile::save_and_say(p, &f.0.menus, "exit");
        // Improvement (autosave): the career is also saved on exit.
        crate::save_game::autosave(Some(p), &f.0.menus, "exit");
    }
}

/// **Improvement (autosave): the save in use is loaded at startup**
/// ([`crate::save_game::save_in_use`]), without a message or a screen change. The original always
/// starts with a new career and the `"default"` save. Without a profile (the tests) it does nothing.
fn load_save_in_use(menus: &mut Menus, profile: Option<&crate::profile::PlayerProfile>) {
    let Some(p) = profile else { return };
    let Some(name) = crate::save_game::save_in_use(Some(p)) else {
        println!("autosave: no save in use — new career (default)");
        return;
    };
    match crate::save_game::load(Some(p), &name) {
        Ok(c) => {
            println!("autosave: save in use loaded ({name}) — {}", c.summary());
            menus.apply_loaded_game(&name, c);
        }
        Err(e) => println!("autosave: save in use NOT loaded ({name}) — {e}"),
    }
}

/// **Improvement (autosave): the save in use is kept** whenever `Menus::current_save_name` changes
/// (load, save as, *New Game*), so the next startup loads it. Without a profile it does nothing.
pub fn keep_save_in_use(
    profile: Option<Res<crate::profile::PlayerProfile>>,
    frontend: Option<Res<AppMenus>>,
    mut seen: Local<Option<String>>,
) {
    let (Some(p), Some(f)) = (profile.as_deref(), frontend.as_deref()) else {
        return;
    };
    let name = &f.0.menus.current_save_name;
    if seen.as_deref() == Some(name.as_str()) {
        return;
    }
    match crate::save_game::keep_save_in_use(Some(p), name) {
        Ok(()) => println!("autosave: save in use = {name}"),
        Err(e) => println!("autosave: save in use NOT kept ({name}) — {e}"),
    }
    *seen = Some(name.clone());
}

// The headless run of the menus.

/// `LM24_MENUS=<seconds>`: runs the frontend for N seconds of frontend time (30 Hz) with the key
/// [`PLAN`], without a window, and prints each step: the screen, the item and the transitions.
/// When the door opens it also builds and runs the chosen race. Returns the number of failures.
pub fn run_headless(seconds: f32) -> i32 {
    let root = lm24_core::game_dir::root();
    let mut menus = Menus::default();
    fill_install(&mut menus, &root);
    let mut app = Application {
        menus,
        frames: 0,
        races: 0,
    };
    println!("== LM24_MENUS ==");
    println!("installation: {}", root.display());
    println!(
        "plan: {} steps (arrows/Enter/Esc fed to the engine's frontend)",
        PLAN.len()
    );
    println!("frontend rate: {FRONTEND_HZ} Hz  |  requested seconds: {seconds}");
    println!(
        "first screen {} ({}) - what the game shows:",
        app.menus.screen,
        app.menus.description().name
    );
    for line in menu_text(&app.menus).lines() {
        println!("            | {line}");
    }

    let max = ((seconds.max(0.0) * FRONTEND_HZ).round() as u64).max(1);
    let mut visited: Vec<u8> = vec![app.menus.screen];
    let mut i = 0usize;
    let mut gaps = 0usize;
    while app.frames < max {
        let (input, wait, note) = match PLAN.get(i) {
            Some(p) => {
                i += 1;
                (p.input, p.wait, p.note)
            }
            None => (Input::Nothing, None, ""),
        };
        let before = ScreenState::from(&app.menus);
        let requests = app.run_step(input);
        let after = ScreenState::from(&app.menus);
        let changed = before != after;
        if input != Input::Nothing || changed {
            println!(
                "{}",
                step_line(app.frames, input, &before, &after, &requests)
            );
            if !note.is_empty() {
                println!("            note: {note}");
            }
        }
        // What the screen shows: the menu as text.
        if after.screen != before.screen {
            for line in menu_text(&app.menus).lines() {
                println!("            | {line}");
            }
        }
        if !visited.contains(&after.screen) {
            visited.push(after.screen);
        }
        if let Some(expected) = wait {
            if after.screen != expected {
                gaps += 1;
                println!(
                    "            FAIL: expected screen {expected} and stayed on {}",
                    after.screen
                );
            }
        }
        if app.in_race() {
            println!(
                "THE DOOR TO THE RACE OPENED at step {i}/{}, at frame {} ({:.2} s of frontend)",
                PLAN.len(),
                app.frames,
                app.frames as f32 / FRONTEND_HZ,
            );
            break;
        }
    }
    // The frames left over from the plan: the frontend stays idle.
    while app.frames < max && !app.in_race() {
        app.run_step(Input::Nothing);
    }

    println!("---");
    println!("{}", app.report());
    println!("screens visited: {visited:?}");
    let choice = Choice {
        track: Some(app.menus.game.track_number),
        car: car_name(app.menus.game.player_car),
        from_menu: app.races > 0,
        duration: app.menus.game.duration,
        automatic: app.menus.game.adjustments.box_ == lm24_engine::frontend::Transmission::Automatic,
        race_options: frontend_race_options(&app.menus.game),
        sky_index: frontend_sky_index(&app.menus.game),
        hd_sky: app.menus.options.detail.hd_sky,
        max_draw_distance: app.menus.options.detail.max_draw_distance,
        car_detail: app.menus.options.detail.value(lm24_engine::frontend::CAR_DETAIL),
        grid: Some(crate::race::FrontendGrid::from_game(&app.menus.game)),
    };
    let (h, m) = app.menus.game.hour_and_minutes();
    println!(
        "menu choice: track {} car {} (session kind {}, time {h:02}:{m:02}, weather {})",
        choice.track.unwrap_or(0),
        choice.car,
        app.menus.game.session_kind,
        app.menus.game.weather,
    );
    if !app.in_race() {
        println!(
            "RESULT: did NOT enter the race (stayed on screen {})",
            app.menus.screen
        );
        return 1;
    }
    println!(
        "RESULT: entered the race with track {} and car {}",
        choice.track.unwrap_or(0),
        choice.car
    );
    // The real race: the same path as the app (`Race::from_world`).
    (gaps + menu_race(&root, &choice)) as i32
}

/// Builds and runs the race of the menu choice (headless). Returns the number of failures.
fn menu_race(root: &Path, choice: &Choice) -> usize {
    if !lm24_core::game_dir::exists(root) {
        println!("[skip] no installation - the real race is not built (the plan already proved the flow)");
        return 0;
    }
    let Some(number) = choice.track else {
        println!("[skip] the choice has no track number");
        return 0;
    };
    let world = match lm24_engine::world::World::from_install(root, number) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("[error] could not mount the world of track {number}: {e}");
            return 1;
        }
    };
    let how_many: usize = std::env::var("LM24_AI_CARS")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(crate::race::CARS_PER_DEFAULT)
        .clamp(1, 32);
    // The frontend's grid (Practice only has the player); `LM24_AI_CARS` only applies to the
    // shortcut.
    let mut grid = crate::race::choice_grid(root, choice.grid.as_ref(), how_many);
    // The race options reach the load (the mode variant and the pits before the settling).
    grid.race_options = Some(choice.race_options);
    let how_many = grid.n as usize;
    let mut race = crate::race::Race::from_grid_world(
        &world,
        root,
        &choice.car,
        &grid,
        choice.duration,
    );
    // The race starts with the grid held; this run only checks that the car moves, so it is
    // released.
    race.release_start();
    // The same input as `LM24_SMOKE`: full throttle (the keyboard map).
    race.player.input.device = lm24_engine::input::Device::new();
    race
        .player
        .input
        .device
        .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
    let seconds: f32 = std::env::var("LM24_MENUS_RACE")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(2.0);
    println!(
        "race of the choice: {} | car {} ({} modelled wheels) | {} cars | {} nodes of the path",
        world.track.name,
        choice.car,
        race.player.wheels.len(),
        how_many,
        race.path.nodes.len()
    );
    println!(
        "{}",
        crate::simulation::session_line(
            &world.track.name,
            world.track.dims,
            world.track.this_step,
            how_many,
            &choice.car,
        )
    );
    let steps = (seconds.max(0.0) * FRONTEND_HZ).round() as usize;
    for _ in 0..steps {
        race.one_step();
    }
    let h = race.hud();
    println!(
        "race: {}",
        crate::simulation::hud_text(&h, &world.track.name, &choice.car)
    );
    let p = race.world_position();
    println!(
        "race: {} steps ({:.2} s of simulated time) | position {p:?} | distance {:.3} E | wheels on the ground {}/4",
        race.steps,
        race.steps as f32 * lm24_core::fixed_timestep::SIM_STEP,
        race.player.walked_distance(),
        h.wheels_in_ground,
    );
    // The criterion: the chosen car moves and stays on the ground (the same as `LM24_SMOKE`).
    if h.distance_e > 0.0 && h.wheels_in_ground == 4 {
        println!("race: OK (the track and the car of the menu choice run)");
        0
    } else {
        println!(
            "race: FAIL (distance {:.3} E, wheels {}/4)",
            h.distance_e, h.wheels_in_ground
        );
        1
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_records_read_first_profile() {
        let base = std::env::temp_dir().join("lm24_16b_records");
        let (profile, game) = (base.join("profile"), base.join("game"));
        let write = |folder: &std::path::Path, t: u32| {
            std::fs::create_dir_all(folder).unwrap();
            let mut b = vec![0u8; 0x300];
            b[..4].copy_from_slice(&t.to_le_bytes());
            std::fs::write(folder.join("track02.rec"), b).unwrap();
        };
        write(&profile, 111);
        write(&game, 222);
        let r = read_records_of(&[profile.clone(), game.clone()]);
        assert_eq!(r[&2][0].times[0], 111);
        std::fs::remove_file(profile.join("track02.rec")).unwrap();
        let r = read_records_of(&[profile, game]);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(r[&2][0].times[0], 222);
    }
    use crate::simulation;
    use crate::Race;

    #[test]
    fn select_track_mask_goes_down_same_500_fps() {
        let mut m = lm24_engine::frontend::Menus::default();
        m.screen = lm24_engine::frontend::SELECT_TRACK;
        m.track_animation.mask = 0xff;
        let mut without = m.clone();
        for _ in 0..1000 {
            without.advance_track(0.002);
        }
        assert_eq!(without.track_animation.mask, 0xff, "the original's truncation at 500 fps");
        let mut acc = 0.0f32;
        for _ in 0..1250 {
            for dt in screen_18_fixed_steps(&mut acc, 0.002) {
                m.advance_track(dt);
            }
        }
        assert_eq!(m.track_animation.mask, 0, "2.5 s at 500 fps: the mask already came down");
    }

    #[test]
    fn race_options_per_default_are_pits_off() {
        let o = frontend_race_options(&lm24_engine::frontend::Game::default());
        assert!(!o.pits_on && !o.pro);
    }

    #[test]
    fn race_pits_amateur_options_is_professional() {
        let mut j = lm24_engine::frontend::Game {
            players: 1,
            ..Default::default()
        };
        j.fields.e54 = 0x27_8d00;
        let o = frontend_race_options(&j);
        assert!(o.pits_on && !o.pro);
        j.mode_le_mans = 1;
        let o = frontend_race_options(&j);
        assert!(o.pits_on && o.pro);
    }

    #[test]
    fn race_tire_options_is_fuel() {
        use lm24_engine::frontend::Tires;
        let mut j = lm24_engine::frontend::Game {
            players: 1,
            ..Default::default()
        };
        for (p, n) in [
            (Tires::Hard, 0),
            (Tires::Soft, 1),
            (Tires::Intermediate, 2),
            (Tires::Rain, 3),
        ] {
            j.adjustments.tires = p;
            j.adjustments.fuel = 0.5;
            let o = frontend_race_options(&j);
            assert_eq!(o.tyres, n);
            assert_eq!(o.fuel, 0.5);
        }
    }

    fn key_of(e: Input) -> Option<KeyCode> {
        match e {
            Input::Top => Some(KeyCode::ArrowUp),
            Input::Low => Some(KeyCode::ArrowDown),
            Input::Left => Some(KeyCode::ArrowLeft),
            Input::Right => Some(KeyCode::ArrowRight),
            Input::Confirm => Some(KeyCode::Enter),
            Input::Return => Some(KeyCode::Escape),
            Input::Nothing => None,
        }
    }


    #[test]
    fn frontend_plane_arrives_race() {
        let mut app = Application::start();
        let mut visited = vec![app.menus.screen];
        for (i, this_step) in PLAN.iter().enumerate() {
            app.run_step(this_step.input);
            if !visited.contains(&app.menus.screen) {
                visited.push(app.menus.screen);
            }
            if let Some(expected) = this_step.wait {
                assert_eq!(
                    app.menus.screen, expected,
                    "step {i} ({:?}, {}): expected screen {expected} and is on {}",
                    this_step.input, this_step.note, app.menus.screen
                );
            }
        }
        assert!(app.in_race(), "the plan must OPEN THE DOOR TO THE RACE");
        assert_eq!(app.races, 1, "the door opens only once");
        assert_eq!(
            visited,
            vec![0, 41, 11, 18],
            "the screens visited by the plan"
        );
        assert_eq!(app.menus.game.state, frontend::Door::Race);
        assert_eq!(app.menus.game.grid.car_number, 1);
        assert_eq!(
            app.menus.game.grid.cars[0],
            app.menus.game.player_car
        );
        let r = app.report();
        assert!(r.contains("races in this application 1"), "{r}");
        assert!(r.contains("gate Race"), "{r}");
    }

    #[test]
    fn menu_mark_selected_item_text() {
        let mut menus = Menus::new();
        let t = menu_text(&menus);
        assert!(t.contains("MAIN MENU"), "the title in capitals:\n{t}");
        assert!(t.contains("> Le Mans 24 Hours"), "the 1st item marked:\n{t}");
        assert!(t.contains("  Arcade"), "the others without a mark:\n{t}");
        assert!(t.contains("Enter - Select"), "the footer:\n{t}");
        menus.run_step(Input::Low);
        menus.run_step(Input::Low);
        let t = menu_text(&menus);
        assert!(
            t.contains("> Championship"),
            "the mark followed the selected item:\n{t}"
        );
        assert!(
            t.contains("  Le Mans 24 Hours"),
            "the 1st is no longer marked:\n{t}"
        );
        menus.mut_block().selected = 5; // Quit Game
        let t = menu_text(&menus);
        assert!(t.contains("> Quit Game"), "{t}");
        menus.run_step(Input::Confirm);
        let t = menu_text(&menus);
        assert!(t.contains("Are You Sure?"), "the question of the box:\n{t}");
        assert!(t.contains("[ No ]"), "No is the default:\n{t}");
        menus.run_step(Input::Return);
        assert!(menus.box_.is_none(), "Esc closes the box");
    }

    #[test]
    fn title_slides_and_clock_has_original_format() {
        let menus = Menus::new();
        assert_eq!(drawn_title(&menus), "MAIN MENU");
        let mut a = std::f32::consts::FRAC_PI_2;
        let mut deviations = Vec::new();
        loop {
            let (d, new) = slip_step(a, 33);
            deviations.push(d);
            a = new;
            if d == 0 {
                break;
            }
        }
        assert_eq!(deviations[0], 240);
        assert!(
            deviations.windows(2).all(|w| w[1] <= w[0]),
            "always goes down: {deviations:?}"
        );
        assert!(
            (15..=17).contains(&deviations.len()),
            "about half a second at 30 per second: {deviations:?}"
        );
        let (mut a, mut n) = (std::f32::consts::FRAC_PI_2, 0);
        while a > 0.0 {
            a = slip_step(a, 16).1;
            n += 1;
        }
        assert!((28..=34).contains(&n), "{n}");
        let h = location_hour();
        assert_eq!(h.len(), 8, "{h}");
        assert_eq!((&h[2..3], &h[5..6]), (":", ":"), "{h}");
    }

    #[test]
    fn list_arrows_follow_original_function() {
        let mut menus = Menus::new();
        let [top, low] = list_arrows(&menus, 23).expect("screen 0 has arrows");
        assert_eq!((top.x, top.y, top.off), (312, 160, true));
        assert_eq!((low.x, low.y, low.off), (312, 297, false));
        menus.mut_block().selected = 2;
        let [top, low] = list_arrows(&menus, 23).unwrap();
        assert!(!top.off && !low.off);
        menus.mut_block().selected = 5;
        let [top, low] = list_arrows(&menus, 23).unwrap();
        assert!(!top.off && low.off);
        menus.screen = 9;
        assert_eq!(list_arrows(&menus, 23), None);
    }

    #[test]
    fn drawing_list_puts_selected_to_middle() {
        let mut menus = Menus::new();
        let lines = |m: &Menus| list_lines(m, &ListScroll::new(m));
        let texts = |m: &Menus| lines(m).into_iter().map(|l| l.text).collect::<Vec<_>>();
        let t = texts(&menus);
        assert_eq!(t.len(), LIST_POSITIONS + 2);
        assert_eq!(&t[..4], &["", "", "", "Le Mans 24 Hours"], "{t:?}");
        assert_eq!(t[4], "Arcade");
        assert_eq!(t[5], "Championship");
        assert_eq!(t[6], "", "position 5 is only seen while scrolling");
        assert_eq!(lines(&menus)[3].glow, lmf_text::FULL_GLOW);
        assert_eq!(lines(&menus)[4].glow, lmf_text::GLOW_NOT_SELECTED);
        menus.mut_block().selected = 5;
        let t = texts(&menus);
        assert_eq!(t[3], "Quit Game", "{t:?}");
        assert_eq!(&t[4..], &["", "", ""], "after the last one, empty");
    }

    #[test]
    fn list_and_clocks_move_5000_fps() {
        let mut menus = Menus::new();
        let mut rol = ListScroll::new(&menus);
        menus.run_step(Input::Low);
        let mut held = rol.clone();
        for _ in 0..5000 {
            held.run_step(&menus, 23, (0.0002f32 * 1000.0) as u32);
        }
        assert_eq!(held.sel, 0, "the old count at 5000 fps");
        let mut acc = 0.0f32;
        for _ in 0..5000 {
            for _ in screen_18_fixed_steps(&mut acc, 0.0002) {
                rol.run_step(&menus, 23, 16);
            }
        }
        assert_eq!((rol.sel, rol.direction), (1, 0), "finished scrolling");
        let mut rest = 0.0f32;
        let total: u32 = (0..5000).map(|_| frame_ms(&mut rest, 0.0002)).sum();
        assert!((999..=1000).contains(&total), "{total}");
        let mut rest = 0.0f32;
        let total: u32 = (0..1000).map(|_| frame_ms(&mut rest, 0.0029)).sum();
        assert!((2899..=2900).contains(&total), "{total}");
    }

    #[test]
    fn list_scrolls_how_original() {
        let mut menus = Menus::new();
        let mut rol = ListScroll::new(&menus);
        menus.run_step(Input::Low);
        assert_eq!(menus.block().selected, 1, "the engine changes at once");
        rol.run_step(&menus, 23, 33);
        assert_eq!(rol.sel, 0, "the selection shown lags behind");
        assert_eq!(rol.direction, 1);
        assert_eq!(rol.deviation(), -3);
        assert_eq!((rol.output_glow, rol.input_glow), (225, 125));
        let l = list_lines(&menus, &rol);
        assert_eq!(
            (l[3].text.as_str(), l[3].glow),
            ("Le Mans 24 Hours", 225)
        );
        assert_eq!((l[4].text.as_str(), l[4].glow), ("Arcade", 125));
        assert_eq!(
            l[6].text, "Driver History",
            "position 5 is seen while scrolling down"
        );
        let mut n = 1;
        while rol.direction != 0 {
            rol.run_step(&menus, 23, 33);
            n += 1;
        }
        assert_eq!(n, 7, "23 / 3.795 -> 7 frames");
        assert_eq!((rol.sel, rol.deviation()), (1, 0));
        assert_eq!((rol.output_glow, rol.input_glow), (255, 100), "stopped");
        menus.run_step(Input::Top);
        rol.run_step(&menus, 23, 33);
        assert!(rol.deviation() > 0);
        let mut rol = ListScroll::new(&menus);
        menus.mut_block().selected = 5;
        rol.run_step(&menus, 23, 33);
        assert_eq!((rol.sel, rol.direction), (5, 0));
    }

    #[test]
    fn list_window_shows_selected() {
        let mut menus = Menus::new();
        assert_eq!(menus.items().len(), 6);
        assert_eq!(menus.block().visible, 5);
        assert_eq!(list_window(&menus), (0, 4));
        for sel in 0..6 {
            menus.mut_block().selected = sel;
            let (from, until) = list_window(&menus);
            assert!(
                from <= sel && sel <= until,
                "selection {sel} outside the window {from}..{until}"
            );
            assert_eq!(until - from + 1, 5, "the window has the 5 visible ones");
        }
        menus.screen = frontend::ARCADE;
        menus.mut_block().selected = 0;
        let (from, until) = list_window(&menus);
        assert_eq!((from, until), (0, menus.items().len() - 1));
    }

    #[test]
    fn rounds_and_cups_bring_laps_and_pace() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            return;
        }
        let mut m = Menus::default();
        fill_install(&mut m, &root);
        for (k, e) in m.campaign.seasons.iter().enumerate().take(2) {
            let v: Vec<_> = e.rounds.iter().filter(|r| r.track != 0).map(|r| r.e44).collect();
            println!("season {k}: laps {v:?}");
            assert!(v.iter().all(|&v| (1..200).contains(&v)), "{v:?}");
        }
        for (k, c) in m.cup.races.iter().enumerate() {
            for (i, c) in c.iter().enumerate().take(5) {
                let f = m.cup.factors[k * 5 + i];
                let [sky, rain] = m.cup.sky_and_rain[k * 5 + i];
                println!(
                    "cup {k} race {i}: track {} laps {} time {} scale {} e58 {} weather {} e0c/e14/e18/e10 {f:?} sky {sky} rain {rain}",
                    c.track, c.e44, c.hour, c.e54, c.e58, c.weather
                );
                if c.track == 0 {
                    continue;
                }
                assert!((1..=0x21).contains(&sky), "{sky}");
                assert_eq!(rain < 3, matches!(c.weather, 1 | 3), "cup {k} race {i}");
            }
        }
    }

    #[test]
    fn state_shows_race_duration() {
        let mut m = Menus::new();
        assert!(menu_state(&m).contains("no limit"));
        m.game.duration = RaceDuration::Minutes(12);
        assert!(menu_state(&m).contains("12 min"));
        assert!(menu_state(&m).contains("(L changes it)"));
    }

    #[test]
    fn footer_and_from_original() {
        let mut m = Menus::new();
        assert_eq!(
            footer_texts(&m),
            ["Up/Down - Move Menu", "Enter - Select"]
        );
        m.options.language = 5;
        assert_eq!(
            footer_texts(&m),
            ["Acima/Abaixo - Mover Menu", "Entrar - Seleccionar"]
        );
        m.options.language = 1;
        assert_eq!(footer_texts(&m)[1], "Entrée - Valider");
        let a = footer_strip_alpha();
        let stay_linear = 1.0 - a;
        assert!(
            (stay_linear.powf(1.0 / 2.2) - 96.0 / 256.0).abs() < 1e-4,
            "alfa {a}"
        );
    }

    #[test]
    fn output_box_has_texts_and_process_confirm_box_place() {
        let mut m = Menus::new();
        assert_eq!(box_texts(&m), None);
        m.mut_block().selected = 5; // Quit Game
        m.run_step(Input::Confirm);
        let t = box_texts(&m).expect("the exit box");
        assert_eq!(
            t,
            ["QUIT GAME - ARE YOU SURE? ", "YES", "NO"].map(String::from)
        );
        assert!(is_output_box(&m));
        m.run_step(Input::Left);
        m.run_step(Input::Confirm);
        assert_eq!(
            box_texts(&m).unwrap()[0],
            "SAVE GAME BEFORE QUITTING?"
        );

        let g = box_geometry(300, 0);
        assert_eq!(g.border, [150, 210, 490, 290]);
        assert_eq!(g.texts, [[320, 230], [250, 260], [390, 260]]);
        let g = box_geometry(300, 200);
        assert_eq!(g.border, [0, 210, 290, 290]);
        assert_eq!(g.texts[1], [50, 260]);
    }

    #[test]
    fn wait_notice_only_appears_in_wait_and_hides_footer() {
        let mut m = Menus::new();
        m.goes_to(frontend::OPTIONS);
        m.goes_to(frontend::CONTROLLER_OPTIONS);
        m.goes_to(frontend::SET_KEYS);
        assert_eq!(wait_notice(&m), None);
        assert_ne!(footer_texts(&m), ["", ""]);
        m.run_step(Input::Confirm);
        assert_eq!(m.waiting_key, Some(0));
        assert_eq!(wait_notice(&m), Some("Waiting for Input"));
        assert_eq!(footer_texts(&m), ["", ""]);
        assert!(menu_text(&m).contains("Waiting for Input"));
        m.options.language = 5;
        assert_eq!(wait_notice(&m), Some("Esperando por uma Entrada"));
        m.options.language = 1;
        assert_eq!(wait_notice(&m), Some("Attente d'une Donnée"));
        m.options.language = 0;
        assert_eq!(WAIT_CORNER, [320.0, 150.0]);
        assert_eq!(
            WAIT_COLOR.map(|c| (c * 255.0).round() as u8),
            [0xd6, 0xb2, 0x0b]
        );
        m.captured_key(lm24_engine::input::Binding::Key(0x25));
        assert_eq!(wait_notice(&m), None);
        assert!(!menu_text(&m).contains("Waiting for Input"));
    }

    #[test]
    fn name_and_car_number_match_right() {
        assert_eq!(car_name(1), "LMCAR01");
        assert_eq!(car_name(2), "LMCAR02");
        assert_eq!(car_name(49), "LMCAR49");
        assert_eq!(car_number("LMCAR01"), Some(1));
        assert_eq!(car_number("lmcar31"), Some(31));
        assert_eq!(car_number("2"), Some(2));
        assert_eq!(car_number("LMCAR00"), None);
        assert_eq!(car_number("LMCAR100"), None);
        assert_eq!(car_number("BODY"), None);
        assert_eq!(car_number(""), None);
        for id in [1u32, 7, 48] {
            assert_eq!(car_number(&car_name(id)), Some(id));
        }
    }

    #[test]
    fn menu_keyboard_only_from_engine_inputs() {
        let mut t = ButtonInput::<KeyCode>::default();
        assert_eq!(keyboard_input(&t), Input::Nothing);
        t.press(KeyCode::ArrowUp);
        assert_eq!(keyboard_input(&t), Input::Top);
        t.clear();
        t.press(KeyCode::ArrowDown);
        assert_eq!(keyboard_input(&t), Input::Low);
        t.clear();
        t.press(KeyCode::Enter);
        assert_eq!(keyboard_input(&t), Input::Confirm);
        t.clear();
        t.press(KeyCode::Escape);
        assert_eq!(keyboard_input(&t), Input::Return);
        t.clear();
        t.press(KeyCode::KeyA);
        assert_eq!(keyboard_input(&t), Input::Nothing);
    }

    #[test]
    fn sound_vol_to_zero_silences_menu_and_device_reopens_sign() {
        let mut sounds = HashMap::new();
        sounds.insert(frontend::VALUE_SOUND, (vec![1000i16; 64], 22_050));
        let mut sound = MenuSound::new(sounds, false, None);
        let mut o = frontend::SoundOptions::default();
        o.sound_volume = 0.0;
        sound.apply_options(&o);
        assert!(
            sound.play(frontend::VALUE_SOUND),
            "the original returns success without playing"
        );
        assert_eq!((sound.played, sound.silenced), (0, 1));
        assert!(sound.scene.voices.is_empty(), "at 0.0 no voice is added");
        o.sound_volume = 0.5;
        sound.apply_options(&o);
        assert!(sound.play(frontend::VALUE_SOUND));
        assert_eq!((sound.played, sound.silenced), (1, 1));
        assert_eq!(sound.scene.master_volume, 0.5);

        let outputs = [
            lm24_audio_cpal::OutputInfo {
                name: "Speakers".into(),
                channels: 2,
                by_default: false,
            },
            lm24_audio_cpal::OutputInfo {
                name: "Headphones".into(),
                channels: 2,
                by_default: true,
            },
        ];
        let (list, standard) = crate::sound::sound_devices(&outputs);
        o.devices = list;
        o.device = standard;
        sound.apply_options(&o);
        assert_eq!(
            (sound.device.as_deref(), sound.reopenings),
            (Some("Headphones"), 1)
        );
        o.device = 0;
        sound.apply_options(&o);
        assert_eq!(
            (sound.device.as_deref(), sound.reopenings),
            (Some("Speakers"), 2)
        );
        sound.apply_options(&o);
        assert_eq!(sound.reopenings, 2, "the same device does not reopen");

        let mut m = Menus::new();
        m.options.sound = o;
        m.go_to(frontend::SOUND_OPTIONS);
        let text = menu_list(&m);
        assert!(text.contains("Speakers"), "{text}");
        assert!(!text.contains("No Sound Available"), "{text}");
    }

    #[test]
    fn menu_sounds_exit_from_real_pck() {
        let root = lm24_core::game_dir::root();
        let path = lm24_core::game_dir::data_dir(&root)
            .join("Frontend")
            .join("lemans.pck");
        let Ok(package) = PckFile::open(&path) else {
            eprintln!("NOTE: no lemans.pck - menu sound test skipped");
            return;
        };
        let sounds = menu_sounds_samples(&package);
        assert_eq!(sounds.len(), 5, "the 5 .wav files of the menu");
        for id in 11u16..=15 {
            let (samples, rate) = &sounds[&id];
            assert_eq!(*rate, 22_050, "sound {id}");
            assert!(
                samples.len() > 1000,
                "sound {id}: {} samples",
                samples.len()
            );
        }
        let mut sizes: Vec<usize> = sounds.values().map(|(a, _)| a.len()).collect();
        sizes.sort();
        assert_eq!(sizes, vec![3751, 3825, 21_999, 23_936, 112_121]);
        let mut sound = MenuSound::new(sounds, false, None);
        assert!(sound.play(frontend::ESCAPE_SOUND));
        assert!(sound.play(frontend::VALUE_SOUND));
        assert!(!sound.play(99), "unknown id");
        assert_eq!((sound.played, sound.without_sample), (2, 1));
        assert!(sound.scene.voices.is_empty());
        assert_eq!(sound.by_frame(1.0 / 60.0), 0);
    }

    #[test]
    fn initial_screen_request_refuses_multiplayer_and_outside_gama() {
        assert_eq!(initial_request_screen(None), None);
        assert_eq!(initial_request_screen(Some("9")), Some(frontend::EMAIL_LIST));
        assert_eq!(
            initial_request_screen(Some(" 18 ")),
            Some(frontend::SELECT_TRACK)
        );
        assert_eq!(
            initial_request_screen(Some("43")),
            None,
            "multiplayer"
        );
        assert_eq!(initial_request_screen(Some("50")), None);
        assert_eq!(initial_request_screen(Some("abc")), None);
    }

    #[test]
    fn main_menu_background_comes_from_real_pck() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("NOTE: no installation - .pck background test skipped");
            return;
        }
        let mut backgrounds = Backgrounds::open(&root);
        assert!(backgrounds.package.is_some(), "lemans.pck should open");
        let bytes = {
            let package = backgrounds.package.as_ref().unwrap();
            let entry = package
                .entry("no4.f24")
                .expect("no4.f24 (the background of screen 0) in the .pck");
            let img = F24Image::parse(package.data_of(entry)).expect("no4.f24 is a valid .f24");
            assert_eq!(
                (img.width(), img.height()),
                (640, 480),
                "the background of screen 0 is 640x480"
            );
            let rgba = img.to_rgba8(ChannelOrder::Rgb);
            assert_eq!(rgba.len(), 640 * 480 * 4);
            rgba
        };
        let mut images = Assets::<Image>::default();
        let h = backgrounds.handle(&mut images, frontend::MAIN_MENU);
        assert!(h.is_some(), "screen 0 has a known background");
        assert_eq!(backgrounds.from_pck, 1);
        assert!(backgrounds
            .handle(&mut images, frontend::MAIN_MENU)
            .is_some());
        assert_eq!(backgrounds.from_pck, 1, "the cache avoids decoding twice");
        let without = (0u8..50)
            .find(|e| {
                frontend::SCREENS
                    .get(*e as usize)
                    .is_some_and(|d| d.background.is_none())
            })
            .expect("some screens have no known background");
        assert!(
            backgrounds.handle(&mut images, without).is_none(),
            "screen {without} has no background"
        );
        assert_eq!(backgrounds.without_background, 1);
        assert_eq!(bytes[3], 255, "alpha is opaque");
    }

    #[test]
    fn menu_choice_feeds_race() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            eprintln!("NOTE: no installation - race of the choice test skipped");
            return;
        }
        let mut menus = Menus::default();
        fill_install(&mut menus, &root);
        assert!(!menus.tracks.is_empty(), "no tracks installed");
        assert!(
            !menus.models.is_empty(),
            "no car models in lmcars.trk"
        );
        let choice = Choice {
            track: Some(menus.game.track_number),
            car: car_name(menus.game.player_car),
            from_menu: true,
            duration: menus.game.duration,
            automatic: menus.game.adjustments.box_ == lm24_engine::frontend::Transmission::Automatic,
            race_options: crate::simulation::RaceOptions::default(),
            sky_index: None,
            hd_sky: false,
            max_draw_distance: false,
            car_detail: 2,
            grid: None,
        };
        let world =
            lm24_engine::world::World::from_install(&root, choice.track.unwrap()).unwrap();
        let mut race = crate::race::Race::from_world(
            &world,
            &root,
            &choice.car,
            1,
            choice.duration,
        );
        race.release_start();
        race.player.input.device = lm24_engine::input::Device::new();
        race
            .player
            .input
            .device
            .load_key(lm24_data::keydll::KEYBOARD_DEFAULTS[0]);
        for _ in 0..(FRONTEND_HZ as usize * 5) {
            race.one_step();
        }
        let h = race.hud();
        let p = race.player.world_position();
        assert!(h.distance_e > 0.0, "the chosen car did not move: {h:?}");
        assert_eq!(
            h.wheels_in_ground, 4,
            "the chosen car did not stay on the ground: {h:?} pos {p:?} track {:?} car {}",
            choice.track, choice.car
        );
        eprintln!(
            "NOTE: the menu choice ({}/{}): {:.3} E in 5 s, wheels {}/4",
            choice.track.unwrap(),
            choice.car,
            h.distance_e,
            h.wheels_in_ground
        );
    }


    fn menus_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_message::<bevy::input::mouse::MouseWheel>()
            .add_message::<bevy::input::keyboard::KeyboardInput>()
            .insert_resource(Assets::<Image>::default())
            .insert_resource(Assets::<Font>::default())
            .insert_resource(Assets::<Mesh>::default())
            .insert_resource(Assets::<StandardMaterial>::default())
            .init_resource::<Time>()
            .insert_resource(Phase::Menus)
            .insert_resource(Choice {
                track: None,
                car: "LMCAR01".to_string(),
                from_menu: false,
                duration: RaceDuration::default(),
                automatic: false,
                race_options: crate::simulation::RaceOptions::default(),
                sky_index: None,
                hd_sky: false,
                max_draw_distance: false,
                car_detail: 2,
                grid: None,
            })
            .insert_resource(crate::View {
                focus: Vec3::ZERO,
                az: 0.0,
                el: 0.0,
                dist: 1.0,
                radius: 1.0,
                free: false,
                pack: false,
                focal: None,
                top: Vec3::Y,
            })
            .insert_resource(crate::Game {
                runtime: crate::Runtime::boot(),
                video: crate::ConfigVideo::from_original(),
            });
        log_systems(&mut app);
        app
    }

    #[test]
    fn screen_22_draws_title_notice_and_name_how_original() {
        use frontend::ReplayMode::{Race, Keep, Lap};
        let mut app = Application::start();
        app.menus
            .open_replays(Lap, frontend::CHAMPIONSHIP_SEASON);
        app.menus.set_replays(&[], false, "Empty");
        let rol = ListScroll::new(&app.menus);
        let c = contents(&app, &rol);
        app.menus.options.controller_glyphs = true;
        assert_eq!(
            contents(&app, &rol)[5].0,
            format!("{} Select", crate::glyphs::Glyph::Cross.char())
        );
        app.menus.options.controller_glyphs = false;
        assert_eq!(c[0].0, "VIEW LAP REPLAY");
        assert_eq!(c[1].0.trim(), "> Back", "the list only has Back");
        assert_eq!(c[6].0, "No Lap Replays to View", "the notice");
        assert_eq!((c[4].0.as_str(), c[5].0.as_str()), ("", "Enter - Select"));
        assert_eq!(
            replay_notice(&app.menus),
            Some(("No Lap Replays to View".to_string(), 180.0))
        );
        assert_eq!(REPLAY_NOTICE_COLOR[0], 234.0 / 255.0);
        app.menus.replay_mode = Race;
        assert_eq!(c_title(&app), "VIEW RACE REPLAY");
        assert_eq!(
            replay_notice(&app.menus).map(|(t, _)| t).as_deref(),
            Some("No Race Replays To View")
        );
        app.menus.replay_mode = Keep;
        app.menus.set_replays(&[], false, "Empty");
        let rol = ListScroll::new(&app.menus);
        let c = contents(&app, &rol);
        assert_eq!(c[0].0, "SAVE REPLAY");
        assert_eq!(c[1].0, "", "the list is not drawn");
        assert_eq!(
            replay_notice(&app.menus),
            Some(("No Race Replays to Save".to_string(), 240.0))
        );
        app.menus
            .set_replays(&["a.rac".to_string()], true, "Empty");
        assert!(!writing_replay(&app.menus));
        app.menus.run_step(Input::Confirm);
        assert!(writing_replay(&app.menus));
        assert!(!writing_save(&app.menus), "navigation does not stop");
        assert_eq!(name_texts(&app.menus), ["Enter Name Of Save:", "a"]);
        assert_eq!(name_y(&app.menus), 340.0);
        let rol = ListScroll::new(&app.menus);
        let c = contents(&app, &rol);
        assert_eq!(
            (c[7].0.as_str(), c[8].0.as_str()),
            ("Enter Name Of Save:", "a")
        );
        assert_eq!(c[6].0, "", "no warning");
    }

    fn c_title(app: &Application) -> String {
        drawn_title(&app.menus)
    }

    #[test]
    fn screen_36_only_has_background_label_and_name() {
        let mut m = Menus::new();
        assert!(!only_background(&m));
        assert_eq!(name_texts(&m), [String::new(), String::new()]);
        m.go_to(frontend::PLAYER_NAME);
        assert!(only_background(&m));
        assert_eq!(
            name_texts(&m),
            [String::new(), String::new()],
            "phase 1: no label"
        );
        m.options.language = 5;
        m.writing_name = true;
        m.written_char('I');
        assert_eq!(
            name_texts(&m),
            ["Entrar Nome do Jogador:".to_string(), "I".to_string()]
        );

        let app = Application {
            menus: m,
            frames: 0,
            races: 0,
        };
        let c = contents(&app, &ListScroll::new(&app.menus));
        for (i, name) in [
            (0, "title"),
            (3, "clock"),
            (4, "left footer"),
            (5, "right footer"),
        ] {
            assert!(c[i].0.is_empty(), "screen 36 has no {name}: {:?}", c[i].0);
        }
        assert_eq!(c[7].0, "Entrar Nome do Jogador:");
        assert_eq!(c[8].0, "I");

        assert_eq!(cursor_step(0.0, 0.2), (false, 0.2));
        assert_eq!(cursor_step(0.2, 0.1), (true, 0.3));
        assert_eq!(cursor_step(0.45, 0.1), (true, 0.0));
        assert_eq!(name_cursor(0, 23), (325.0, 440.0, 17.0));
        assert_eq!(NAME_LABEL[0], "Enter Player Name:");
    }

    #[test]
    fn phase_1_36_puts_flags_box_and_language_name() {
        let xs: Vec<f32> = (0..6).map(|i| flag_corner(i)[0]).collect();
        assert_eq!(xs, [30.0, 125.0, 220.0, 315.0, 410.0, 505.0]);
        assert_eq!(flag_corner(5)[1], 380.0);
        assert_eq!(language_box(0), [35.0, 379.0, 95.0, 51.0]);
        assert_eq!(language_box(2), [225.0, 379.0, 95.0, 51.0]);

        let mut m = Menus::new();
        assert_eq!(language_name(&m), "", "outside 36: nothing");
        m.go_to(frontend::PLAYER_NAME);
        let names: Vec<String> = (0..6)
            .map(|i| {
                m.pending_language = i;
                language_name(&m)
            })
            .collect();
        assert_eq!(
            names,
            [
                "English",
                "Français",
                "Deutsch",
                "Español",
                "Italiano",
                "Português"
            ]
        );
        m.pending_language = 3;
        assert_eq!(flag_video_corner(&m), [317.0, 380.0]);
        m.writing_name = true;
        assert_eq!(language_name(&m), "", "phase 2: no language name");
        assert_eq!(flag_video_corner(&m), FLAG_CORNER);

        assert_eq!(language_arrows(80), [[264.0, 445.0], [360.0, 445.0]]);
        assert_eq!(
            language_arrows(81),
            [[264.0, 445.0], [360.0, 445.0]],
            "w/2 truncates"
        );

        assert_eq!(box_step(true, 0.0, 0.3), (true, 0.3));
        assert_eq!(box_step(true, 0.3, 0.3), (false, 0.0));
        assert_eq!(box_step(false, 0.5, 0.1), (true, 0.0));
    }

    #[test]
    fn screen_1_shows_adapter_and_mode_and_swap_modes() {
        use crate::menu_video::{VideoAdapter, MenuVideo};
        use lm24_engine::video::Resolution;
        let r = Resolution::new;
        let mut app = menus_app();
        app.update();
        let mut video = MenuVideo::with(
            vec![
                VideoAdapter {
                    name: "Card A".into(),
                    modes: vec![r(640, 480), r(800, 600)],
                },
                VideoAdapter {
                    name: "Card B".into(),
                    modes: vec![r(1024, 768), r(1920, 1080)],
                },
            ],
            None,
        );
        {
            let m = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            video.fill(&mut m.options);
            m.go_to(frontend::VIDEO_OPTIONS);
        }
        app.insert_resource(video);
        app.update();
        let text = |app: &App| {
            let list = app.world().resource::<MenuUi>().list;
            app.world()
                .get::<MenuText>(list)
                .expect("the list block")
                .text
                .clone()
        };
        let t = text(&app);
        assert!(t.contains("> Card A") && t.contains("800x600x32"), "{t}");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ArrowRight);
        app.update();
        {
            let o = &app.world().resource::<AppMenus>().0.menus.options;
            assert_eq!(o.adapter, 1);
            assert_eq!(o.modes, vec![r(1024, 768), r(1920, 1080)]);
            assert_eq!(o.resolution(), r(1024, 768));
        }
        assert_eq!(app.world().resource::<MenuVideo>().swaps, 1);
        let t = text(&app);
        assert!(t.contains("> Card B") && t.contains("1024x768x32"), "{t}");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowLeft);
        app.update();
        let o = &app.world().resource::<AppMenus>().0.menus.options;
        assert_eq!((o.adapter, o.resolution()), (0, r(800, 600)));
    }

    #[test]
    fn screen_2_lines_2_3_4_are_bars_without_percentage() {
        let mut app = menus_app();
        app.update();
        {
            let m = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            m.options.sound.devices =
                crate::sound::sound_devices(&[lm24_audio_cpal::OutputInfo {
                    name: "Speakers".into(),
                    channels: 2,
                    by_default: true,
                }])
                .0;
            m.options.sound.sound_volume = 0.42;
            m.go_to(frontend::SOUND_OPTIONS);
            m.mut_block().selected = 2;
        }
        app.update();
        app.update();
        let list = app.world().resource::<MenuUi>().list;
        let t = app
            .world()
            .get::<MenuText>(list)
            .expect("the list block");
        assert!(!t.text.contains('%'), "{}", t.text);
        assert!(t.text.contains("> Sound Vol [bar 0.42]"), "{}", t.text);
        let bars: Vec<_> = t
            .lines
            .iter()
            .filter(|l| l.bar.is_some())
            .map(|l| (l.text.as_str(), l.bar))
            .collect();
        assert_eq!(
            bars,
            vec![
                ("Sound Vol", Some(0.42)),
                ("Music Vol", Some(1.0)),
                ("Commentary Vol", Some(1.0))
            ]
        );
        assert!(t.lines.iter().all(|l| !l.text.contains('%')));
        let fonts = app.world().resource::<MenuFonts>();
        match (&fonts.bar, t.size) {
            (Some(b), Some(size)) => {
                println!(
                    "test: voldark {}x{}, vollight {}x{}, list block {size:?}",
                    b.background.width, b.background.height, b.full.width, b.full.height
                );
                assert_eq!(size.x, 640.0, "with bars the block is the whole screen");
            }
            _ => eprintln!("NOTE: no lemans.pck - the bar images were not checked"),
        }
    }

    #[test]
    fn without_profile_starts_in_36_and_saves_to_exit() {
        let folder = std::env::temp_dir().join(format!("lm24-r18-{}-app", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let path = folder.join("profile").join("lemans.ini");

        let mut app = menus_app();
        app.insert_resource(crate::profile::PlayerProfile::open(path.clone()));
        app.update();
        {
            let m = &app.world().resource::<AppMenus>().0.menus;
            assert_eq!(
                m.screen,
                frontend::PLAYER_NAME,
                "without the profile's lemans.ini: screen 36"
            );
            assert_eq!(m.options.sound.sound_volume, 1.0, "the defaults of FUN_10019140");
        }
        assert!(!path.exists(), "nothing is written just by starting");
        {
            let ui = app.world().resource::<MenuUi>();
            let (root, background, label, name) = (ui.root, ui.background, ui.name_label, ui.name);
            let children: Vec<Entity> = app.world().get::<Children>(root).unwrap().iter().collect();
            let pos = |e: Entity| children.iter().position(|f| *f == e).expect("child of the root");
            assert_eq!(pos(background), 0, "the background first");
            assert!(pos(label) > pos(background) && pos(name) > pos(background));
            let mut pieces = app.world_mut().query::<(Entity, &MenuPiece)>();
            let pieces: Vec<Entity> = pieces.iter(app.world()).map(|(e, _)| e).collect();
            let from_pck = if app.world().resource::<Backgrounds>().package.is_some() {
                10
            } else {
                0
            };
            assert_eq!(
                pieces.len(),
                5 + from_pck,
                "2 frames, the cursor, the flag and the box"
            );
            for e in pieces {
                assert!(pos(e) > pos(background), "{e:?} above the background");
            }
        }

        let background_of = |app: &mut App, screen: u8| {
            app.world_mut()
                .resource_scope(|world, mut backgrounds: Mut<Backgrounds>| {
                    backgrounds.handle(&mut world.resource_mut::<Assets<Image>>(), screen)
                })
        };
        let shown_background = |app: &App| {
            let ui = app.world().resource::<MenuUi>();
            app.world()
                .get::<ImageNode>(ui.background)
                .map(|i| i.image.clone())
        };
        if let Some(h) = background_of(&mut app, frontend::PLAYER_NAME) {
            assert_eq!(shown_background(&app), Some(h), "36 starts with lang.f24");
        }

        {
            let m = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            m.options.language = 2;
            m.writing_name = true;
        }
        {
            use bevy::input::keyboard::{Key, KeyboardInput};
            use bevy::input::ButtonState;
            for (k, l) in [
                (KeyCode::KeyD, Key::Character("D".into())),
                (KeyCode::KeyU, Key::Character("u".into())),
                (KeyCode::KeyK, Key::Character("k".into())),
                (KeyCode::KeyE, Key::Character("e".into())),
                (KeyCode::Enter, Key::Enter),
            ] {
                {
                    let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                    keys.reset_all();
                    keys.press(k);
                }
                app.world_mut().write_message(KeyboardInput {
                    key_code: k,
                    logical_key: l,
                    state: ButtonState::Pressed,
                    text: None,
                    repeat: false,
                    window: Entity::PLACEHOLDER,
                });
                app.update();
            }
        }
        assert_eq!(
            app.world().resource::<AppMenus>().0.menus.screen,
            frontend::MAIN_MENU
        );
        if let Some(h) = background_of(&mut app, frontend::MAIN_MENU) {
            assert_eq!(
                shown_background(&app),
                Some(h),
                "back on 0, the background of the main menu"
            );
        }
        app.world_mut().write_message(AppExit::Success);
        app.update();
        assert!(path.exists(), "AppExit writes {}", path.display());

        let mut lap = menus_app();
        lap.insert_resource(crate::profile::PlayerProfile::open(path.clone()));
        lap.update();
        let m = &lap.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.screen, frontend::MAIN_MENU);
        assert_eq!(m.options.language, 2);
        assert_eq!(m.player_name, "Duke");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn practice_lap_end_to_menus_and_does_not_close_app() {
        let root = lm24_core::game_dir::root();
        if !lm24_core::game_dir::exists(&root) {
            println!("[skip] no game installation");
            return;
        }
        let mut app = menus_app();
        app.update();
        for this_step in PLAN.iter() {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if let Some(t) = key_of(this_step.input) {
                keys.press(t);
            }
            app.update();
        }
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
        let mut arrived = false;
        for _ in 0..400 {
            app.update();
            if *app.world().resource::<Phase>() == Phase::Race
                && app.world().get_resource::<crate::start::FrameState>().is_some()
            {
                arrived = true;
                break;
            }
        }
        assert!(arrived, "the race was mounted: {:?}", app.world().resource::<Phase>());
        for _ in 0..2000 {
            if app
                .world()
                .get_resource::<crate::loading::LoadingScreen>()
                .is_none_or(|c| *c == crate::loading::LoadingScreen::Nil)
            {
                break;
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(34));
            app.update();
        }
        {
            let mut e = app.world_mut().resource_mut::<crate::start::FrameState>();
            e.end = true;
            e.arrival = true;
            e.abandoned = true;
            e.automatic_driver = true;
            e.counter_end = 295;
        }
        let mut outputs = 0;
        // The race clock adds the real time of each Bevy update: how many updates the ~300 end
        // steps need depends on the speed of the machine (the updates without a step are faster
        // now, and up to ~1300 were needed). The loop leaves as soon as it reaches the menus.
        for k in 0..6000 {
            {
                let mut t = app.world_mut().resource_mut::<Time>();
                t.advance_by(std::time::Duration::from_millis(34));
            }
            app.update();
            outputs += app
                .world()
                .resource::<bevy::ecs::message::Messages<AppExit>>()
                .iter_current_update_messages()
                .count();
            if *app.world().resource::<Phase>() != Phase::Race {
                println!("phase {:?} at frame {k}", app.world().resource::<Phase>());
            }
            if *app.world().resource::<Phase>() == Phase::Menus {
                break;
            }
        }
        assert_eq!(outputs, 0, "the app asked to close");
        assert_eq!(*app.world().resource::<Phase>(), Phase::Menus);
        for _ in 0..30 {
            app.update();
        }
        assert_eq!(*app.world().resource::<Phase>(), Phase::Menus);
        assert!(app.world().get_resource::<AppMenus>().is_some());
        let screen = app.world().resource::<AppMenus>().0.menus.screen;
        for t in [KeyCode::Escape, KeyCode::Escape] {
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(t);
            app.update();
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset_all();
            app.update();
        }
        let after = app.world().resource::<AppMenus>().0.menus.screen;
        println!("menu after the return: screen {screen} -> {after}");
        assert_ne!(screen, after, "the menu did not answer Esc");
    }

    #[test]
    fn screen_5_key_arrives_race() {
        use crate::input::RaceMap;
        use lm24_engine::input::{Binding, Mapping};
        let mut app = menus_app();
        app.update();
        assert_eq!(
            app.world().resource::<RaceMap>().0,
            Mapping::keyboard()
        );
        {
            let menus = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            menus.goes_to(frontend::OPTIONS);
            menus.goes_to(frontend::CONTROLLER_OPTIONS);
            menus.goes_to(frontend::SET_KEYS);
            menus.run_step(Input::Confirm);
            assert_eq!(menus.waiting_key, Some(0));
        }
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(KeyCode::KeyQ);
        }
        app.update();
        {
            let menus = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            assert_eq!(menus.options.control_list.bindings[0], Binding::Key(0x10));
            menus.goes_to(frontend::MAIN_MENU);
            assert_eq!(menus.screen, frontend::MAIN_MENU);
        }
        assert_eq!(
            app.world().resource::<RaceMap>().0,
            Mapping::keyboard()
        );
        for this_step in PLAN.iter() {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            if let Some(t) = key_of(this_step.input) {
                keys.press(t);
            }
            app.update();
        }
        assert_eq!(
            *app.world().resource::<Phase>(),
            Phase::RunningMounting,
            "the door opened"
        );
        let map = &app.world().resource::<RaceMap>().0;
        assert_eq!(
            map.bindings[0],
            Binding::Key(0x10),
            "Q accelerates in the race"
        );
        assert!(
            !map.bindings.contains(&Binding::Key(0x1e)),
            "A is no longer in the map"
        );
        assert_eq!(
            map_text(map),
            "10 2C CB CD 1F 2D C8 D0 D2 C9 D1 18 26 17 25"
        );
    }

    #[test]
    fn app_catches_screen_5_key() {
        let mut app = menus_app();
        app.update();
        {
            let menus = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            menus.goes_to(frontend::OPTIONS);
            menus.goes_to(frontend::CONTROLLER_OPTIONS);
            menus.goes_to(frontend::SET_KEYS);
            menus.run_step(Input::Confirm);
            assert_eq!(menus.waiting_key, Some(0));
        }
        let texts = |app: &App| {
            let ui = app.world().resource::<MenuUi>();
            [ui.wait, ui.left_footer, ui.right_footer].map(|e| {
                app.world()
                    .entity(e)
                    .get::<MenuText>()
                    .unwrap()
                    .text
                    .clone()
            })
        };
        let load = |app: &mut App, t: KeyCode| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.reset_all();
            keys.press(t);
            app.update();
        };
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert_eq!(
            texts(&app),
            ["Waiting for Input", "", ""],
            "the wait on screen"
        );
        load(&mut app, KeyCode::KeyK);
        assert_eq!(texts(&app)[0], "", "the notice goes away after the key");
        assert_eq!(texts(&app)[1], "Up/Down - Move Menu", "the footer comes back");
        assert_eq!(
            texts(&app)[2],
            "Enter - Change Key",
            "the right side of screen 5"
        );
        {
            let m = &app.world().resource::<AppMenus>().0.menus;
            assert_eq!(m.waiting_key, None);
            assert_eq!(
                m.options.control_list.bindings[0],
                lm24_engine::input::Binding::Key(0x25)
            );
            assert_eq!(
                m.options.control_list.bindings[14],
                lm24_engine::input::Binding::Nothing,
                "K changed place"
            );
            assert_eq!(m.screen, frontend::SET_KEYS);
        }
        app.world_mut()
            .resource_mut::<AppMenus>()
            .0
            .menus
            .run_step(Input::Confirm);
        load(&mut app, KeyCode::ArrowDown);
        {
            let m = &app.world().resource::<AppMenus>().0.menus;
            assert_eq!(
                m.options.control_list.bindings[0],
                lm24_engine::input::Binding::Key(0xd0)
            );
            assert_eq!(m.block().selected, 0, "the arrow did not navigate");
        }
        app.world_mut()
            .resource_mut::<AppMenus>()
            .0
            .menus
            .run_step(Input::Confirm);
        load(&mut app, KeyCode::Escape);
        let m = &app.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.waiting_key, None);
        assert_eq!(
            m.options.control_list.bindings[0],
            lm24_engine::input::Binding::Key(0xd0)
        );
        assert_eq!(m.screen, frontend::CONTROLLER_OPTIONS);
        assert_eq!(key_scancode(KeyCode::KeyA), Some(0x1e));
        assert_eq!(key_scancode(KeyCode::ArrowLeft), Some(0xcb));
    }

    #[test]
    fn app_writes_name_in_screen_36() {
        use bevy::input::keyboard::{Key, KeyboardInput};
        use bevy::input::ButtonState;
        let mut app = menus_app();
        app.update();
        {
            let menus = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            menus.goes_to(frontend::PLAYER_NAME);
            menus.run_step(Input::Right);
            menus.run_step(Input::Confirm);
            assert!(menus.writing_name);
        }
        let duration = app.world().resource::<AppMenus>().0.menus.game.duration;
        let write = |app: &mut App, k: KeyCode, l: Key| {
            {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                keys.press(k);
            }
            let window = Entity::PLACEHOLDER;
            app.world_mut().write_message(KeyboardInput {
                key_code: k,
                logical_key: l,
                state: ButtonState::Pressed,
                text: None,
                repeat: false,
                window,
            });
            app.update();
        };
        write(&mut app, KeyCode::KeyL, Key::Character("L".into()));
        write(&mut app, KeyCode::KeyX, Key::Character("x".into()));
        write(&mut app, KeyCode::KeyY, Key::Character("y".into()));
        write(&mut app, KeyCode::Backspace, Key::Backspace);
        {
            let m = &app.world().resource::<AppMenus>().0.menus;
            assert_eq!(m.player_name, "Lx");
            assert_eq!(m.game.duration, duration, "L types, it does not change the duration");
            assert_eq!(m.screen, frontend::PLAYER_NAME);
        }
        write(&mut app, KeyCode::Enter, Key::Enter);
        let m = &app.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.screen, frontend::MAIN_MENU);
        assert_eq!(m.player_name, "Lx");
        assert_eq!(m.options.language, 1);
        assert_eq!(
            m.block().selected,
            0,
            "the Enter of the name did not confirm an item of menu 0"
        );
    }

    #[test]
    fn texts_of_all_screens_translate_if() {
        crate::translations::load(&lm24_core::game_dir::root());
        if crate::translations::translate("Options", 5) == "Options" {
            return;
        }
        let equal = ["Arcade", "Le Mans", "Adapter", "640x480x32", ""];
        let mut miss = Vec::new();
        for e in 0..frontend::SCREEN_NUMBER as u8 {
            if frontend::MULTIPLAYER_SCREENS.contains(&e) {
                continue;
            }
            let mut m = Menus::new();
            m.go_to(e);
            let texts = |m: &Menus| -> Vec<String> {
                let mut v = vec![menu_title(m)];
                v.extend(m.items().iter().map(|i| translated_text(m, i)));
                v
            };
            let en = texts(&m);
            let mut changed = vec![false; en.len()];
            for i in 1..6 {
                m.options.language = i;
                for (k, t) in texts(&m).iter().enumerate() {
                    changed[k] |= *t != en[k];
                }
            }
            for (k, t) in en.iter().enumerate() {
                let track = frontend::TRACK_NAMES.contains(&t.as_str());
                let own = matches!(e, frontend::SELECT_CAR | frontend::CAR_SETUP_ADJUSTMENT)
                    && matches!(t.as_str(), "Transmission" | "Speedo");
                let card = e == frontend::EMAIL_LIST && k > 0;
                let without_title = k == 0 && only_background(&m);
                if !changed[k] && !without_title && !track && !own && !card && !equal.contains(&t.as_str()) {
                    miss.push((e, t.clone()));
                }
            }
        }
        assert!(miss.is_empty(), "untranslated: {miss:?}");
        let mut m = Menus::new();
        m.go_to(frontend::SET_KEYS);
        m.options.language = 5;
        assert_eq!(translated_text(&m, &m.items()[2]), "Esquerda - LEFT");
    }

    #[test]
    fn with_portuguese_main_menu_exits_translated() {
        let mut app = menus_app();
        app.update();
        app.world_mut()
            .resource_mut::<AppMenus>()
            .0
            .menus
            .options
            .language = 5;
        app.update();
        let m = &app.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.screen, frontend::MAIN_MENU);
        if crate::translations::translate("Options", 5) == "Options" {
            return;
        }
        assert_eq!(drawn_title(m), "MENU PRINCIPAL");
        let ui = app.world().resource::<MenuUi>();
        let list = app.world().get::<MenuText>(ui.list).expect("the list");
        let texts: Vec<&str> = list.lines.iter().map(|l| l.text.as_str()).collect();
        assert!(texts.contains(&"Campeonato"), "{texts:?}");
        assert!(texts.contains(&"As 24 Horas de Le Mans"), "{texts:?}");
    }

    #[test]
    fn intro_covers_menus_and_esc_its_does_not_arrive_to_menu() {
        let mut app = menus_app();
        app.insert_resource(crate::introduction::Intro::new(Path::new(
            "no-installation",
        )));
        app.update();
        let (screen, f0) = {
            let m = &app.world().resource::<AppMenus>().0.menus;
            (m.screen, m.frames)
        };
        app.update();
        assert!(
            app.world()
                .resource::<crate::introduction::Intro>()
                .state
                .active
        );
        assert_eq!(
            app.world().resource::<AppMenus>().0.menus.frames,
            f0,
            "the menus did not run"
        );
        app.update();
        assert!(
            !app.world()
                .resource::<crate::introduction::Intro>()
                .state
                .active
        );
        assert_eq!(
            app.world().resource::<AppMenus>().0.menus.frames,
            f0 + 1,
            "they run on the frame of the end"
        );
        let mut app = menus_app();
        app.insert_resource(crate::introduction::Intro::new(Path::new(
            "no-installation",
        )));
        for _ in 0..3 {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Escape);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(KeyCode::Escape);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        }
        assert!(
            !app.world()
                .resource::<crate::introduction::Intro>()
                .state
                .active
        );
        app.update();
        let m = &app.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.screen, screen, "the intro's Esc did not change the screen");
        assert!(m.frames > f0, "after the intro the menus run");
    }

    #[test]
    fn intro_initial_canvas_arrives_to_screen() {
        let root = Path::new(r"C:\Infogrames Games\Le Mans 24 Hours");
        if !root.is_dir() {
            return;
        }
        let mut app = menus_app();
        app.insert_resource(crate::introduction::Intro::new(root));
        app.update();
        app.update();
        let mut q = app.world_mut().query::<&ImageNode>();
        let sizes: Vec<_> = q
            .iter(app.world())
            .filter_map(|n| {
                app.world()
                    .resource::<Assets<Image>>()
                    .get(&n.image)
                    .map(|i| (i.width(), i.height()))
            })
            .collect();
        assert!(
            sizes.contains(&(640, 480)),
            "int0 is in an ImageNode: {sizes:?}"
        );
        assert!(
            app.world()
                .resource::<crate::introduction::Intro>()
                .state
                .active
        );
    }

    #[test]
    fn pieces_21_follow_original_tables() {
        let mut m = Menus::default();
        m.goes_to(frontend::DRIVER_HISTORY_PROGRESS);
        assert!(in_progress(&m));
        assert_eq!(
            drawn_title(&m).is_empty(),
            false,
            "the engine's title exists; 21 just does not draw it"
        );
        let root = Path::new("R");
        assert!(progress_path(root, 0).ends_with("Data/frontend/progs/prog_e.f24"));
        assert!(progress_path(root, 5).ends_with("Data/frontend/progs/prog_p.f24"));
        assert_eq!(progress_name_box(60), [498, 52, 100, 40]);
        assert_eq!(progress_name_corner(60), [518.0, 62.0]);
        assert_eq!(progress_arrows(0), [false, true, false, true]);
        assert_eq!(progress_arrows(3), [true, false, true, false]);
        m.campaign.open_stages = [true; frontend::STAGES];
        for k in 12..18 {
            m.campaign.open_stages[k] = false;
        }
        let t = covered_cups(&m);
        assert_eq!(t.len(), 6);
        assert_eq!(t[0], (12, [254, 119]));
        assert_eq!(t[3], (15, [894, 119]), "outside the screen at corner 0");
        m.campaign.done_stages[0] = true;
        m.campaign.done_stages[14] = true;
        m.campaign.done_stages[7] = true;
        assert_eq!(
            progress_markers(&m),
            vec![(0, [204, 86]), (14, [590, 190])]
        );
        // Page 2: the best places of careers 0 and 1 (`DAT_1022eb24..`, table 0x10095d60).
        m.progress_cursor = 2;
        m.campaign.careers[0].best_place_in_class = [1, 0, 1];
        m.campaign.careers[1].best_place_in_class = [0, 1, 2];
        assert_eq!(
            progress_markers(&m),
            vec![(2, [432, 140]), (0, [20, 140]), (4, [226, 364])]
        );
        // Page 3: the 24 Hours (`DAT_1024de34/38/3c == 1`, `DAT_1024de30 == 100`).
        m.progress_cursor = 3;
        m.campaign.careers[2].best_place_in_class = [0, 1, 1];
        m.campaign.careers[2].note_sum = 100;
        assert_eq!(
            progress_markers(&m),
            vec![(1, [218, 248]), (2, [218, 376]), (3, [558, 178])]
        );
        m.campaign.careers[2].note_sum = 99;
        assert_eq!(progress_markers(&m).len(), 2);
    }

    #[test]
    fn in_21_arrow_slides_image_until_minus_640() {
        use bevy::time::TimeUpdateStrategy;
        use bevy::window::{PrimaryWindow, WindowResolution};
        let mut app = menus_app();
        app.insert_resource(TimeUpdateStrategy::ManualDuration(
            std::time::Duration::from_millis(33),
        ));
        app.world_mut().spawn((
            Window {
                resolution: WindowResolution::new(640, 480),
                ..default()
            },
            PrimaryWindow,
        ));
        app.update();
        {
            let m = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            m.options.language = 0;
            m.player_name = "DUKE".into();
            m.campaign.done_stages[7] = true;
            m.campaign.open_stages = [true; frontend::STAGES];
            m.goes_to(frontend::DRIVER_HISTORY_PROGRESS);
        }
        app.update();
        let pieces = |app: &mut App| {
            let mut q = app
                .world_mut()
                .query::<(&ProgressPiece, &Node, &Visibility)>();
            q.iter(app.world())
                .map(|(p, n, v)| (*p, n.left, *v))
                .collect::<Vec<_>>()
        };
        let visible = |v: &Visibility| *v != Visibility::Hidden;
        let has_image = pieces(&mut app)
            .iter()
            .any(|(p, _, v)| *p == ProgressPiece::Image && visible(v));
        let box_ = pieces(&mut app)
            .into_iter()
            .find(|(p, ..)| *p == ProgressPiece::NameBox)
            .expect("the name box");
        assert!(visible(&box_.2), "the name box on 21");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ArrowRight);
        let mut origins = Vec::new();
        for _ in 0..15 {
            app.update();
            origins.push(
                app.world()
                    .resource::<AppMenus>()
                    .0
                    .menus
                    .progress_origin(),
            );
        }
        println!("test: origins {origins:?}; game image {has_image}");
        {
            let ui = app.world().resource::<MenuUi>();
            let list = app.world().get::<MenuText>(ui.list).expect("the list");
            let title = app.world().get::<MenuText>(ui.title).expect("the title");
            assert!(list.lines.is_empty(), "21 draws no list");
            assert!(title.text.is_empty(), "21 draws no title");
        }
        assert!(
            origins.iter().any(|o| o.0 < 0 && o.0 > -640),
            "goes through intermediate points: {origins:?}"
        );
        assert_eq!(*origins.last().unwrap(), (-640, 0));
        assert!(
            origins.windows(2).all(|w| w[1].0 <= w[0].0),
            "only moves to the left"
        );
        let end = pieces(&mut app);
        if has_image {
            let img = end
                .iter()
                .find(|(p, ..)| *p == ProgressPiece::Image)
                .unwrap();
            assert_eq!(img.1, Val::Px(-640.0), "the image drawn at the origin");
        }
        let markers: Vec<_> = end
            .iter()
            .filter(|(p, _, v)| matches!(p, ProgressPiece::Marker(_)) && visible(v))
            .map(|(p, l, _)| (*p, *l))
            .collect();
        if end
            .iter()
            .any(|(p, ..)| matches!(p, ProgressPiece::Marker(_)))
        {
            assert_eq!(
                markers,
                vec![(ProgressPiece::Marker(7), Val::Px(204.0))]
            );
        }
    }

    #[test]
    fn screen_36_draws_flags_and_box_follows_arrows() {
        use bevy::window::{PrimaryWindow, WindowResolution};
        let mut app = menus_app();
        app.world_mut().spawn((
            Window {
                resolution: WindowResolution::new(640, 480),
                ..default()
            },
            PrimaryWindow,
        ));
        app.update();
        {
            let m = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            m.options.language = 0;
            m.goes_to(frontend::PLAYER_NAME);
            assert!(!m.writing_name);
            assert_eq!(m.pending_language, 0);
        }
        app.update();
        let load = |app: &mut App, k: KeyCode| {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(k);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .release(k);
            app.update();
        };
        load(&mut app, KeyCode::ArrowRight);
        load(&mut app, KeyCode::ArrowRight);
        assert_eq!(
            app.world().resource::<AppMenus>().0.menus.pending_language,
            2
        );

        let text = |app: &App, e: fn(&MenuUi) -> Entity| {
            let ui = app.world().resource::<MenuUi>();
            app.world()
                .get::<MenuText>(e(ui))
                .expect("text block")
                .text
                .clone()
        };
        let pieces = |app: &mut App| {
            let mut q = app.world_mut().query::<(&MenuPiece, &Node, &Visibility)>();
            q.iter(app.world())
                .map(|(p, n, v)| (*p, *v != Visibility::Hidden, n.left, n.top))
                .collect::<Vec<_>>()
        };
        assert_eq!(text(&app, |ui| ui.language_name), "Deutsch");
        assert_eq!(
            text(&app, |ui| ui.name_label),
            "",
            "phase 1: no label"
        );
        let phase_1 = pieces(&mut app);
        let box_ = phase_1
            .iter()
            .find(|p| p.0 == MenuPiece::Box)
            .expect("the box");
        assert_eq!(
            (box_.2, box_.3),
            (Val::Px(35.0 + 2.0 * 95.0), Val::Px(379.0))
        );
        assert!(box_.1, "the box starts lit");
        let fixed: Vec<_> = phase_1
            .iter()
            .filter(|p| matches!(p.0, MenuPiece::FixedFlag { .. }))
            .collect();
        if app.world().resource::<Backgrounds>().package.is_some() {
            assert_eq!(fixed.len(), 6, "the 6 flags of the .pck");
            for p in &fixed {
                let MenuPiece::FixedFlag { language, .. } = p.0 else {
                    unreachable!()
                };
                assert!(p.1, "flag {language} appears in phase 1");
                assert_eq!(p.2, Val::Px(30.0 + language as f32 * 95.0));
                assert_eq!(p.3, Val::Px(380.0));
            }
            let arrows: Vec<_> = phase_1
                .iter()
                .filter(|p| matches!(p.0, MenuPiece::LanguageArrow { .. }))
                .collect();
            assert_eq!(arrows.len(), 2);
            assert!(arrows.iter().all(|p| p.1 && p.3 == Val::Px(445.0)));
        }

        load(&mut app, KeyCode::Enter);
        {
            let m = &app.world().resource::<AppMenus>().0.menus;
            assert!(m.writing_name, "Enter: phase 2");
            assert_eq!(m.options.language, 2);
        }
        assert_eq!(text(&app, |ui| ui.name_label), NAME_LABEL[2]);
        assert_eq!(
            text(&app, |ui| ui.language_name),
            "",
            "phase 2: no language name"
        );
        for p in pieces(&mut app) {
            if matches!(
                p.0,
                MenuPiece::FixedFlag { .. }
                    | MenuPiece::Box
                    | MenuPiece::LanguageArrow { .. }
            ) {
                assert!(!p.1, "{:?} disappears in phase 2", p.0);
            }
        }
    }

    #[test]
    fn app_passes_screen_2_loaded_arrow_bars() {
        let mut app = menus_app();
        app.update();
        {
            let menus = &mut app.world_mut().resource_mut::<AppMenus>().0.menus;
            menus.options.sound.devices = vec![frontend::SoundDevice {
                name: "A".into(),
                has_3d: false,
                som3d: false,
                speakers: 4,
            }];
            menus.options.sound.sound_volume = 0.5;
            menus.goes_to(frontend::OPTIONS);
            menus.goes_to(frontend::SOUND_OPTIONS);
            menus.mut_block().selected = 2;
        }
        let volume = |app: &App| {
            app.world()
                .resource::<AppMenus>()
                .0
                .menus
                .options
                .sound
                .sound_volume
        };
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
        assert_eq!(volume(&app), 0.5, "without a key the bar stays");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ArrowRight);
        for _ in 0..10 {
            app.update();
        }
        let m = &app.world().resource::<AppMenus>().0.menus;
        assert_eq!(m.screen, frontend::SOUND_OPTIONS);
        assert!((volume(&app) - 0.6).abs() < 1e-4, "volume {}", volume(&app));
        assert_eq!(
            loaded_arrows(app.world().resource::<ButtonInput<KeyCode>>()),
            (false, true)
        );
    }

    #[test]
    fn app_writes_footer_of_each_line() {
        let mut app = menus_app();
        app.update();
        let texts = |app: &App| {
            let ui = app.world().resource::<MenuUi>();
            [ui.left_footer, ui.right_footer].map(|e| {
                app.world()
                    .entity(e)
                    .get::<MenuText>()
                    .unwrap()
                    .text
                    .clone()
            })
        };
        fn menus(app: &mut App) -> &mut Menus {
            &mut app
                .world_mut()
                .resource_mut::<AppMenus>()
                .into_inner()
                .0
                .menus
        }
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        {
            let m = menus(&mut app);
            m.goes_to(frontend::OPTIONS);
            m.goes_to(frontend::SOUND_OPTIONS);
        }
        app.update();
        assert_eq!(
            texts(&app),
            ["Up/Down - Move Menu", ""],
            "no devices, line 0"
        );
        {
            let m = menus(&mut app);
            m.options.sound.devices = vec![frontend::SoundDevice {
                name: "A".into(),
                has_3d: false,
                som3d: false,
                speakers: 4,
            }];
            m.goes_to(frontend::SOUND_OPTIONS);
            m.mut_block().selected = 2;
        }
        app.update();
        assert_eq!(
            texts(&app),
            ["Up/Down - Move Menu", "Left/Right - Increase/Decrease"]
        );
        menus(&mut app).mut_block().selected = 7;
        app.update();
        assert_eq!(texts(&app)[1], "Left/Right - Select", "a Music Source");
        menus(&mut app).mut_block().selected = 8;
        app.update();
        assert_eq!(texts(&app)[1], "Enter - Select", "o Back");
        let corner = |app: &App| {
            let e = app.world().resource::<MenuUi>().left_footer;
            app.world().entity(e).get::<MenuText>().unwrap().corner
        };
        assert_eq!(corner(&app), Some(Vec2::new(30.0, 462.0)));
        menus(&mut app).goes_to(frontend::DRIVER_HISTORY_PROGRESS);
        app.update();
        assert_eq!(texts(&app), ["- Cycle", "Enter - Back"]);
        assert_eq!(
            corner(&app),
            Some(Vec2::new(95.0, 462.0)),
            "21 writes the left text at x 95"
        );
    }

    #[test]
    fn app_schedule_builds_and_runs() {
        let mut app = menus_app();
        app.update();
        assert_eq!(*app.world().resource::<Phase>(), Phase::Menus);
        assert!(
            app.world().get_resource::<MenuUi>().is_some(),
            "the menu UI was created"
        );
        assert!(
            app.world().get_resource::<AppMenus>().is_some(),
            "the engine's frontend was created"
        );
        {
            let ui = app.world().resource::<MenuUi>();
            let (camera, background, title, list) = (ui.camera, ui.background, ui.title, ui.list);
            assert!(
                app.world().entity(camera).contains::<Camera2d>(),
                "the menu camera is the 2D one (the menu UI)"
            );
            assert!(
                app.world().entity(camera).contains::<IsDefaultUiCamera>(),
                "and it is the default UI camera"
            );
            if lm24_core::game_dir::exists(&lm24_core::game_dir::root()) {
                assert!(
                    app.world().entity(background).contains::<ImageNode>(),
                    "the background of screen 0 (no4.f24 of the .pck) must be mounted"
                );
            }
            assert_eq!(
                app.world()
                    .entity(title)
                    .get::<MenuText>()
                    .unwrap()
                    .text,
                "MAIN MENU"
            );
            let block = app.world().entity(list).get::<MenuText>().unwrap();
            assert_eq!(
                block.font,
                lmf_text::LARGE_FONT,
                "screen 0 has style 2 = fontlarge"
            );
            if lm24_core::game_dir::exists(&lm24_core::game_dir::root()) {
                assert!(
                    app.world().entity(list).contains::<ImageNode>(),
                    "with the .pck the list is drawn with the game font"
                );
            }
            let list = &block.text;
            assert!(
                list.contains("> Le Mans 24 Hours"),
                "the marked list:\n{list}"
            );
            assert!(list.contains("  Arcade"), "the list:\n{list}");
        }
        let mut visited = vec![app.world().resource::<AppMenus>().0.menus.screen];
        for (i, this_step) in PLAN.iter().enumerate() {
            if let Some(t) = key_of(this_step.input) {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset_all();
                keys.press(t);
            } else {
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .reset_all();
            }
            app.update();
            let screen = app.world().resource::<AppMenus>().0.menus.screen;
            if !visited.contains(&screen) {
                visited.push(screen);
            }
            if let Some(expected) = this_step.wait {
                assert_eq!(
                    screen, expected,
                    "step {i} ({:?}, {})",
                    this_step.input, this_step.note
                );
            }
        }
        assert_eq!(
            visited,
            vec![0, 41, 11, 18],
            "the screens visited by the app"
        );
        let phase = *app.world().resource::<Phase>();
        assert_eq!(
            phase,
            Phase::RunningMounting,
            "the menu must ask for the race (the phase stayed in {})",
            phase.name()
        );
        let choice = app.world().resource::<Choice>().clone();
        assert!(choice.from_menu, "the choice came from the menu");
        assert!(choice.track.is_some(), "the chosen track");
        assert_eq!(
            choice.car,
            car_name(car_number(&choice.car).unwrap())
        );
        let application = &app.world().resource::<AppMenus>().0;
        assert!(application.in_race(), "the door to the race opened");
        assert_eq!(application.races, 1);
        let ui = app.world().resource::<MenuUi>();
        let entities = [
            ui.camera,
            ui.root,
            ui.background,
            ui.title,
            ui.list,
            ui.notice,
            ui.left_footer,
            ui.right_footer,
            ui.wait,
        ];
        for e in entities {
            assert!(
                app.world().get_entity(e).is_err(),
                "entity {e:?} of the menu UI stayed alive after the door opened"
            );
        }
        let mut query = {
            let world = app.world_mut();
            world.query_filtered::<Entity, Or<(With<Text>, With<MenuText>)>>()
        };
        let texts = query.iter(app.world()).count();
        assert_eq!(texts, 0, "the menu texts stayed in the world");
        let before = ScreenState::from(&Menus::new());
        let after = ScreenState {
            screen: 41,
            ..before.clone()
        };
        let line = step_line(7, Input::Confirm, &before, &after, &[]);
        assert!(line.contains("f7"), "{line}");
        assert!(line.contains("screen 0 item 1/6"), "{line}");
        assert!(line.contains("screen 41"), "{line}");
        assert!(
            simulation::hud_text(&empty_hud_race(), "track02", "LMCAR01").contains("track02")
        );
    }

    fn empty_hud_race() -> simulation::Hud {
        simulation::Hud {
            speed_u_per_step: 0,
            speed_and_per_step: 0.0,
            speed_and_per_s: 0.0,
            speed_km_h: 0.0,
            gear: 1,
            time_s: 0.0,
            steps: 0,
            lap: 1,
            phase: crate::laps::RacePhase::Running,
            gate: None,
            next_gate: None,
            distance_e: 0.0,
            ground_e_deviation: None,
            wheels_in_ground: 0,
        }
    }

    #[test]
    fn cup_fe48_return_goes_to_24_to_29_and_does_not_move_outside_cup() {
        let mut m = Menus::new();
        m.campaign.stage = 1;
        m.game.session_kind = 2;
        m.campaign.cup_race[1] = 0;
        cup_return(&mut m, 3);
        assert_eq!(m.screen, lm24_engine::frontend::CUP_CENTER);
        assert_eq!(
            m.campaign.done_races[1][0], 0,
            "Challenge: who does not win does not write"
        );
        m.campaign.done_races[1] = [1; 10];
        cup_return(&mut m, 1);
        assert_eq!(m.screen, frontend::CHALLENGE_TROPHY);
        m.game.session_kind = 3;
        let before = m.screen;
        assert!(cup_return(&mut m, 1).is_empty());
        assert_eq!(m.screen, before);
    }

    #[test]
    fn lap_lf07_end_is_not_session_end() {
        assert!(!must_return(false, true, 1, true));
        assert!(!must_return(false, true, 2, true));
        assert!(must_return(true, true, 1, false));
        assert!(must_return(true, false, 5, false));
    }

    #[test]
    fn phase_separates_two_regimes() {
        let mut app = menus_app();
        app.update();
        assert_eq!(app.world().resource::<AppMenus>().0.frames, 1);
        assert!(app.world().get_resource::<Race>().is_none());
        *app.world_mut().resource_mut::<Phase>() = Phase::Race;
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<AppMenus>().0.frames,
            1,
            "the frontend cannot run during the race"
        );
    }

    #[test]
    fn drawings_with_reserve_run_also_in_menus_to_release_entities() {
        let mut app = App::new();
        app.insert_resource(Phase::Menus).init_resource::<Count>().add_systems(
            Update,
            (|mut c: ResMut<Count>| c.0 += 1).run_if(in_race_or_without_it),
        );
        app.update();
        assert_eq!(app.world().resource::<Count>().0, 1);
    }

    #[derive(Resource, Default)]
    struct Count(u32);

    #[test]
    fn lf01_frame_exists_and_this_full_in_race() {
        use crate::start::{MountingData, FrameInput, FrameState};
        let mut app = menus_app();
        app.update();
        app.world_mut()
            .insert_resource(FrameState::from_mounting(MountingData {
                session_kind: 5,
                hour: 43_200,
                n_cars: 4,
                door: true,
            }));
        app.world_mut()
            .insert_resource(FrameInput::default());
        *app.world_mut().resource_mut::<Phase>() = Phase::Race;
        app.world_mut()
            .resource_mut::<bevy::input::ButtonInput<bevy::prelude::KeyCode>>()
            .press(bevy::prelude::KeyCode::Escape);
        app.update();
        let e = *app.world().resource::<FrameState>();
        assert_eq!(e.session_kind, 5);
        assert!(e.has_player, "the player's car");
        assert_eq!(e.hour, 43_200);
        assert_eq!(e.n_cars, 4);
        assert!(
            app.world().resource::<FrameInput>().keys[crate::start::key::ESC],
            "Esc reaches the input of the frame"
        );
    }

    fn menus_in_38() -> Menus {
        use lm24_data::rec::RecordBlock;
        let mut m = Menus::new();
        let block = |base: u32| {
            let mut b = RecordBlock {
                times: [0; 6],
                names: [[0; 16]; 6],
                extra: [0; 2],
            };
            for i in 0..6 {
                b.times[i] = base + 30 * i as u32;
                let n = format!("P{i}");
                b.names[i][..n.len()].copy_from_slice(n.as_bytes());
            }
            b
        };
        m.track_records
            .insert(2, (0..6).map(|k| block(2164 + 100 * k)).collect());
        m.record_track = 2;
        m.go_to(frontend::LAP_RECORDS);
        m
    }

    #[test]
    fn scene_38_puts_code_positions() {
        use RecordElement as E;
        let m = menus_in_38();
        let v = lap_record_scene(&m, |_| 10);
        assert_eq!(v[0], E::Black { y: 140, a: 218 });
        let text = |t: &str, x: i32, y: i32| {
            v.iter().any(|e| matches!(e, E::Text { text, x: ex, y: ey, .. } if text == t && *ex == x && *ey == y))
        };
        assert!(text("GT1", 30, 155));
        assert!(!v
            .iter()
            .any(|e| matches!(e, E::Text { text, .. } if text == "GT2")));
        assert!(text("Arcade/Amateur", 30, 140));
        assert!(!v
            .iter()
            .any(|e| matches!(e, E::Text { text, .. } if text == "Professional")));
        assert!(text("1.", 225, 170));
        assert!(text("P0", 275, 170));
        assert!(v.contains(&E::Time {
            text: "1:12.13".into(),
            x: 5 + 0x172,
            y: 170
        }));
        assert!(text("6.", 225, 295));
        assert_eq!(
            v.last(),
            Some(&E::Text {
                text: "Maison Blanche".into(),
                color: RECORD_YELLOW,
                x: 600,
                y: 140,
                font: 2,
                align_right: true
            })
        );
        assert!(v.len() <= RECORD_PIECES);
    }

    #[test]
    fn scene_38_slides_with_column_and_line() {
        use RecordElement as E;
        let mut m = menus_in_38();
        m.record_column = -1;
        let v = lap_record_scene(&m, |_| 10);
        assert!(v.iter().any(
            |e| matches!(e, E::Text { text, x: 30, y: 140, .. } if text == "Professional")
        ));
        assert!(!v
            .iter()
            .any(|e| matches!(e, E::Text { text, .. } if text == "Arcade/Amateur")));
        assert!(v.iter().any(
            |e| matches!(e, E::Time { text, .. } if text == &frontend::record_time(2264, 2))
        ));
        m.record_column = 0;
        m.record_line = -1;
        let v = lap_record_scene(&m, |_| 10);
        assert!(v
            .iter()
            .any(|e| matches!(e, E::Text { text, x: 30, y: 155, .. } if text == "GT2")));
        assert!(!v
            .iter()
            .any(|e| matches!(e, E::Text { text, .. } if text == "GT1")));
        assert!(v.iter().any(|e| matches!(e, E::Time { text, y: 170, .. } if text == &frontend::record_time(2364, 2))));
    }

    #[test]
    fn title_20_follows_mode_and_name_stays_in_y_330() {
        use lm24_engine::frontend::SaveMode;
        let mut m = Menus::default();
        m.go_to(frontend::SAVE_GAME_LIST);
        for (mode, t) in [
            (SaveMode::Load, "LOAD GAME"),
            (SaveMode::Save, "SAVE GAME"),
            (SaveMode::Erase, "DELETE GAME"),
        ] {
            m.save_mode = Some(mode);
            assert_eq!(drawn_title(&m), t);
        }
        m.save_name = Some(String::new());
        assert_eq!(name_y(&m), 330.0);
        m.go_to(frontend::SAVE_GAME_NAME);
        m.save_name = Some(String::new());
        assert_eq!(name_y(&m), 340.0);
    }

    #[test]
    fn header_20_draws_if_only_with_one_selected_game() {
        let mut m = Menus::default();
        m.go_to(frontend::SAVE_GAME_LIST);
        m.save_mode = Some(frontend::SaveMode::Load);
        m.saved_games = vec!["A".into(), "B".into()];
        m.set_header(Some("Save: Thu Jan  1 00:00:00 1970\n".into()));
        assert_eq!(SAVE_HEADER_CORNER, [320.0, 320.0]);
        m.blocks[frontend::SAVE_GAME_LIST as usize].selected = 0;
        assert_eq!(header_20(&m), "Save: Thu Jan  1 00:00:00 1970");
        m.blocks[frontend::SAVE_GAME_LIST as usize].selected = 2;
        assert_eq!(header_20(&m), "");
        m.blocks[frontend::SAVE_GAME_LIST as usize].selected = 1;
        m.set_header(None);
        assert_eq!(header_20(&m), "");
        m.set_header(Some("Save: x".into()));
        m.go_to(frontend::SAVE_GAME_NAME);
        assert_eq!(header_20(&m), "");
    }

    #[test]
    fn empty_list_notice_draws_if_in_320_300() {
        let mut m = Menus::default();
        m.go_to(frontend::SAVE_GAME_LIST);
        m.save_mode = Some(frontend::SaveMode::Load);
        m.saved_games.clear();
        let (t, y) = replay_notice(&m).expect("notice");
        assert_eq!((t.as_str(), y), ("No Games To Load", 300.0));
    }

    #[test]
    fn the_42_has_title_clock_and_original_footer() {
        let mut m = Menus::new();
        m.go_to(frontend::CHAMPIONSHIP);
        assert_eq!(drawn_title(&m), "CHAMPIONSHIP");
        assert_eq!(
            footer_texts(&m),
            ["Up/Down - Move Menu", "Enter - Select"]
        );
        assert_eq!(
            frontend::screen_background(frontend::CHAMPIONSHIP),
            Some("no4.f24")
        );
        assert!(show_clock(frontend::CHAMPIONSHIP));
        assert!(!location_hour().is_empty());
        assert_eq!(m.items().len(), 3);
    }

    #[test]
    fn label_45_stays_in_300_340() {
        let mut m = Menus::default();
        m.go_to(frontend::DRIVER_HISTORY);
        m.save_name = Some("DUKE".into());
        assert_eq!(name_y(&m), 340.0);
        assert_eq!(NAME_LABEL_CORNER[0], 300.0);
        let [label, name] = name_texts(&m);
        assert!(!label.is_empty(), "name label");
        assert_eq!(name, "DUKE");
    }

    #[test]
    fn n13_flame_if_championship() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert_eq!(menu_title(&m), "Championship");
        assert_eq!(drawn_title(&m), "CHAMPIONSHIP");
        let t13 = menu_title(&m);
        m.go_to(frontend::CHAMPIONSHIP);
        assert_eq!(menu_title(&m), t13, "42 gives the same title");
    }

    #[test]
    fn line_r_fe13_only_exists_in_13_and_has_brief_format() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP);
        assert_eq!(line_r_fe13(&m), None);
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert_eq!(
            line_r_fe13(&m).as_deref(),
            Some("screen 13: title \"CHAMPIONSHIP\" selection 0 unread 0")
        );
    }

    #[test]
    fn the_45_draws_label_name_and_yellow_cursor_0xffff00() {
        assert_eq!(NAME_COLOR, [1.0, 1.0, 0.0]);
        assert_eq!(BOX_COLOR, NAME_COLOR);
        let mut m = Menus::default();
        m.go_to(frontend::DRIVER_HISTORY);
        m.save_name = Some("DUKE".into());
        assert_eq!(name_y(&m), 340.0);
    }

    #[test]
    fn the_15_flame_if_championship_standings() {
        let mut m = Menus::default();
        m.go_to(frontend::STANDINGS);
        assert_eq!(menu_title(&m), "Championship Standings");
        assert_eq!(drawn_title(&m), "CHAMPIONSHIP STANDINGS");
        assert!(!drawn_title(&m).starts_with("AFTER RACE"));
    }

    #[test]
    fn n15_shows_clock() {
        assert!(show_clock(frontend::STANDINGS));
        for e in [11u8, 14, 17, 7] {
            assert!(!show_clock(e), "screen {e}");
        }
        assert!(!show_clock(frontend::TELEMETRY));
    }

    #[test]
    fn the_15_has_no_list_arrows() {
        let mut m = Menus::default();
        m.go_to(frontend::STANDINGS);
        assert!(list_arrows(&m, 23).is_none());
    }

    #[test]
    fn n13_has_original_footer() {
        let mut m = Menus::default();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        assert_eq!(
            footer_texts(&m),
            ["Up/Down - Move Menu", "Enter - Select"]
        );
    }

    #[test]
    fn the_13_has_list_arrows_in_x_312() {
        assert!(!SCREENS_WITHOUT_ARROWS.contains(&frontend::CHAMPIONSHIP_SEASON));
        let mut m = Menus::default();
        m.campaign.emails.clear();
        m.go_to(frontend::CHAMPIONSHIP_SEASON);
        let [top, low] = list_arrows(&m, 23).expect("13 draws the arrows");
        assert_eq!((top.x, low.x), (ARROW_X, ARROW_X));
        assert_eq!(ARROW_X, 312);
        assert!(top.y < low.y);
        assert!(top.off, "1st item: the top one dimmed (alpha 0x28)");
        assert!(!low.off);
        assert_eq!(ARROW_OFF_FORCE, 0x28);
        m.mut_block().selected = 4;
        let [top, low] = list_arrows(&m, 23).unwrap();
        assert!(
            !top.off && low.off,
            "last item: the bottom one dimmed"
        );
    }

    #[test]
    fn the_38_does_not_draw_list_and_has_mode_footer() {
        let m = menus_in_38();
        assert_eq!(
            footer_texts(&m),
            ["Left/Right - Modes", "Up/Down - Classes"]
        );
        assert_eq!(drawn_title(&m), "LAP RECORDS");
        let app = Application {
            menus: m,
            frames: 0,
            races: 0,
        };
        let rol = ListScroll::new(&app.menus);
        assert!(contents(&app, &rol)[1].1.is_empty());
    }

    #[test]
    fn folder_data_record_records_lem_tracks() {
        let root = std::env::temp_dir().join(format!("lm24_records_{}", std::process::id()));
        let folder = root.join("Data").join("Records");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("track02.rec"), vec![0u8; 768]).unwrap();
        std::fs::write(folder.join("track07.rec"), vec![1u8; 768]).unwrap();
        std::fs::write(folder.join("track03.rec"), vec![0u8; 10]).unwrap();
        // Only the test folder: `read_records` also reads the profile folder, where a real record
        // of the player (e.g. `track08.rec`) would enter the test.
        let r = read_records_of(&[folder.clone()]);
        std::fs::remove_dir_all(&root).ok();
        let mut keys: Vec<u8> = r.keys().copied().collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [2, 7],
            "03 has the wrong size and 04 does not exist"
        );
        assert_eq!(r[&2].len(), 6);
    }
}
